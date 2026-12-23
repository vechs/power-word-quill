//! Live publication. The player edits a create-only page. Only the embedded source changes.
use crate::{archive, chapters::Notes, invalid, references, StorageResult};
use chrono::{DateTime, Utc};
use ring::digest::{digest, SHA256};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

mod cleanup;
pub(crate) use cleanup::with_note_cleanup;
pub use cleanup::NoteAction;

// Serialize paired publication and Bin cleanup, including note discovery.
static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());

// Old player pages embed the generated folder by its exact path. Keep using
// that layout in existing vaults without moving or rewriting anyone's notes.
pub(crate) struct Layout {
    pub folder: &'static str,
    namespace: &'static str,
    session_key: &'static str,
}

pub(crate) const CURRENT: Layout = Layout {
    folder: "Power Word Quill",
    namespace: "power-word-quill",
    session_key: "power_word_quill_session",
};
pub(crate) const LEGACY: Layout = Layout {
    folder: "Call Notes",
    namespace: "call-notes",
    session_key: "call_notes_session",
};

pub(crate) fn layout(vault: &Path) -> StorageResult<Layout> {
    let old = vault.join(LEGACY.folder);
    if !vault.join(CURRENT.folder).try_exists()? && (old.is_symlink() || old.try_exists()?) {
        return Ok(LEGACY);
    }
    Ok(CURRENT)
}

fn literal(text: &str) -> String {
    let mut out = String::new();
    for ch in text.trim().chars() {
        if ch.is_control() {
            out.push(' ');
            continue;
        }
        if r"\[]<>!*_`#^|~{}".contains(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

// Only create links to bare page names, never embeds, paths or URIs from speech.
fn link(name: &str) -> String {
    let name = name.trim();
    if !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 160
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -'’.,()".contains(c))
    {
        format!("[[{name}]]")
    } else {
        literal(name)
    }
}

// Match only unambiguous, complete mentions. Keep the note body private
// and make the link target independent of how the name was spoken.
fn related(vault: &Path, rows: &[Value]) -> StorageResult<BTreeSet<String>> {
    use crate::vault::Vocabulary;
    let mut names = HashMap::<String, Option<String>>::new();
    Vocabulary::scan(vault, |file, header| {
        let Ok(path) = file.strip_prefix(vault) else {
            return true;
        };
        let Some(target) = path.with_extension("").to_str().map(str::to_owned) else {
            return true;
        };
        if target.contains(['[', ']', '|', '#', '^', ':', '\\'])
            || target.chars().any(char::is_control)
        {
            return true;
        }
        let mut register = |term: &str| {
            let term = term.trim().trim_matches(['\'', '"']);
            if term.chars().count() < 5
                || term.len() > 80
                || !term
                    .chars()
                    .all(|c| c.is_alphabetic() || " -'’".contains(c))
            {
                return;
            }
            names
                .entry(term.to_lowercase())
                .and_modify(|old| {
                    if old.as_ref() != Some(&target) {
                        *old = None;
                    }
                })
                .or_insert_with(|| Some(target.clone()));
        };
        if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
            register(stem);
        }
        Vocabulary::aliases(header, register);
        names.len() < 20_000
    })?;
    let mut links = BTreeSet::new();
    if names.is_empty() {
        return Ok(links);
    }
    for row in rows {
        let text = row["text"].as_str().unwrap_or("").to_lowercase();
        let words = text
            .split_whitespace()
            .map(|s| s.trim_matches(|c: char| !c.is_alphanumeric()))
            .collect::<Vec<_>>();
        for i in 0..words.len() {
            for n in 1..=4.min(words.len() - i) {
                let phrase = words[i..i + n].join(" ");
                if let Some(Some(path)) = names.get(&phrase) {
                    let label = path.rsplit('/').next().unwrap_or(path);
                    links.insert(format!("[[{path}|{label}]]"));
                    if links.len() >= 60 {
                        return Ok(links);
                    }
                }
            }
        }
    }
    Ok(links)
}

fn timestamp(row: &Value) -> String {
    let seconds = row["recordingOffset"].as_f64().unwrap_or_else(|| {
        row["time"].as_f64().unwrap_or_default() - row["sessionStart"].as_f64().unwrap_or_default()
    }) as u64;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

pub(crate) struct SessionNote<'a> {
    pub folder: &'a Path,
    pub campaign: &'a str,
    pub session: Uuid,
    pub rows: &'a [Value],
    pub notes: &'a Notes,
}

fn note(
    layout: &Layout,
    related_vault: Option<&Path>,
    data: &SessionNote<'_>,
    time: DateTime<Utc>,
) -> StorageResult<String> {
    let &SessionNote {
        folder,
        campaign,
        session,
        rows,
        notes,
    } = data;
    let package = archive::package(folder, session);
    let label = archive::read_json(&package.join("session-name.json"))?;
    let merged = archive::read_json(&package.join("merged-session.json"))?;
    let fallback = format!("{campaign} · {}", time.format("%Y-%m-%d %H:%M UTC"));
    let name = label
        .as_str()
        .or_else(|| merged["name"].as_str())
        .unwrap_or(&fallback);
    let mut actors = BTreeSet::new();
    let mut speakers = BTreeSet::new();
    let mut times = HashMap::new();
    for row in rows {
        if let Some(actor) = row["actor"].as_str().filter(|s| !s.is_empty()) {
            actors.insert(actor);
        }
        if let Some(speaker) = row["speaker"].as_str() {
            speakers.insert(speaker);
        }
        if let Some(id) = archive::line_id(row, "id") {
            times.insert(id, timestamp(row));
        }
    }
    let mut out = format!("---\n{}: \"{session}\"\ncampaign: {}\naliases: {}\nstarted: {}\nactors: {}\nspeakers: {}\ntags: [{}/session]\n---\n\n# Session summary\n\n**{}**\n\n",
        layout.session_key,
        serde_json::to_string(campaign)?, serde_json::to_string(&[name])?, time.to_rfc3339(),
        serde_json::to_string(&actors)?, serde_json::to_string(&speakers)?, layout.namespace, literal(name)
    );
    writeln!(
        out,
        "{} · {}\n",
        link(campaign),
        time.format("%Y-%m-%d %H:%M UTC")
    )?;
    if !actors.is_empty() {
        writeln!(
            out,
            "**Cast**  {}\n",
            actors
                .iter()
                .map(|a| link(a))
                .collect::<Vec<_>>()
                .join(", ")
        )?;
    }
    if rows.is_empty() {
        out.push_str("_Waiting for transcript entries._\n\n# Transcript\n");
        return Ok(out);
    }
    // Defer scanning the rest of the vault until the recording has drained.
    let links = related_vault
        .map(|vault| related(vault, rows))
        .transpose()?
        .unwrap_or_default();
    if !links.is_empty() {
        writeln!(
            out,
            "**Related vault notes**  {}\n",
            links.into_iter().collect::<Vec<_>>().join(", ")
        )?;
    }
    let source = notes
        .model
        .as_deref()
        .map(literal)
        .unwrap_or_else(|| "Transcript excerpts".into());
    writeln!(
        out,
        "_Draft · {source} · Follow each timestamp to check the source._\n"
    )?;
    for (heading, items) in [
        ("Summary", &notes.report.summary),
        ("NPCs", &notes.report.npcs),
        ("Lore", &notes.report.lore),
        ("Quests", &notes.report.quests),
    ] {
        if items.is_empty() {
            continue;
        }
        writeln!(out, "## {heading}\n")?;
        for item in items {
            if let Some(at) = times.get(&item.line_id) {
                writeln!(
                    out,
                    "- {} [[#^line-{}|{}]]",
                    literal(&item.text),
                    item.line_id,
                    at
                )?;
            }
        }
        out.push('\n');
    }
    let mut markers = HashMap::<_, Vec<_>>::new();
    if !notes.markers.is_empty() {
        out.push_str("## Chapters and scenes\n\n");
        for marker in &notes.markers {
            if let Some(at) = times.get(&marker.line) {
                let kind = if marker.kind == "scene" {
                    "Scene"
                } else {
                    "Chapter"
                };
                writeln!(
                    out,
                    "- [[#^line-{}|{}]] · {kind} · {}",
                    marker.line,
                    at,
                    literal(&marker.title)
                )?;
                markers.entry(marker.line).or_default().push(marker);
            }
        }
        out.push('\n');
    }
    let library = references::Library::load(folder)?;
    let mut cited = BTreeMap::new();
    out.push_str("# Transcript\n\n");
    for row in rows {
        let id = archive::line_id(row, "id").ok_or_else(|| invalid("Missing transcript entry."))?;
        if let Some(items) = markers.get(&id) {
            for m in items {
                writeln!(
                    out,
                    "{} {}\n",
                    if m.kind == "scene" { "####" } else { "###" },
                    literal(&m.title)
                )?;
            }
        }
        let mut who = literal(row["speaker"].as_str().unwrap_or_default());
        if row["source"] == "Foundry" {
            who = format!("Foundry · {who}");
        }
        if let Some(actor) = row["actor"].as_str().filter(|s| !s.is_empty()) {
            write!(who, " · {}", literal(actor))?;
        }
        let text = row["text"].as_str().unwrap_or_default();
        write!(out, "**{} · {who}**  {}", times[&id], literal(text))?;
        for citation in library.matches(text) {
            if let Some((doc, section)) = library.get(&citation) {
                let key = format!("ref-{}-{}", doc.id, citation.section);
                write!(out, " [[#^{key}|{}]]", literal(section.label()))?;
                cited.insert(key, (doc, section));
            }
        }
        writeln!(out, " ^line-{id}\n")?;
    }
    if !cited.is_empty() {
        out.push_str("## References\n\n");
        for (key, (doc, section)) in cited {
            writeln!(
                out,
                "**{} · {}**  {} ^{key}\n",
                link(&doc.title),
                literal(&section.heading),
                literal(&section.preview())
            )?;
        }
    }
    Ok(out)
}

fn footer(namespace: &str, body: &str) -> String {
    let hash: String = digest(&SHA256, body.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("<!-- {namespace}-generated {hash} -->\n")
}

const FOLDERS: &[&str] = &[
    "Power Word Quill/Sessions",
    "Power Word Quill/Transcripts",
    "Power Word Quill/Highlights",
    "Power Word Quill/References",
    "Power Word Quill/Generated/NPCs",
    "Power Word Quill/Generated/Locations",
    "Power Word Quill/Generated/Factions",
    "Power Word Quill/Generated/Quests",
    "Power Word Quill/Generated/Lore",
    "Power Word Quill/Pending Changes",
    "Player Notes/Sessions",
    "System/Items",
    "System/Creatures",
    "System/Spells",
    "Characters",
    "Maps",
    "Attachments",
];

fn directory(root: &Path, relative: &str) -> StorageResult<PathBuf> {
    let mut path = root.to_owned();
    for part in relative.split('/') {
        path.push(part);
        if path.is_symlink() || (path.try_exists()? && !path.is_dir()) {
            return Err(invalid(format!(
                "Expected an ordinary vault folder at {}",
                path.display()
            )));
        }
        if !path.try_exists()? {
            fs::create_dir(&path)?;
        }
    }
    Ok(path)
}

fn check_root(vault: &Path) -> StorageResult<()> {
    if !vault.is_absolute() || !vault.is_dir() || vault.is_symlink() {
        return Err(invalid(
            "Choose an existing local vault folder in Campaign Settings.",
        ));
    }
    Ok(())
}

/// Obsidian creates its preferences before a new vault contains any notes.
/// Also allow an empty, partially initialized tree to be resumed safely.
///
/// # Errors
/// Rejects an unavailable or unsafe vault path and reports failures to create the managed
/// folders.
pub fn initialize(vault: &Path) -> StorageResult<()> {
    check_root(vault)?;
    let mut pending = vec![vault.to_owned()];
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(dir)? {
            let item = item?;
            if matches!(
                item.file_name().to_str(),
                Some(".obsidian" | ".trash" | ".DS_Store")
            ) {
                continue;
            }
            let path = item.path();
            if !item.file_type()?.is_dir()
                || !FOLDERS.iter().any(|p| vault.join(p).starts_with(&path))
            {
                return Ok(());
            }
            pending.push(path);
        }
    }
    for relative in FOLDERS {
        directory(vault, relative)?;
    }
    Ok(())
}

pub(crate) fn publish(
    vault: &Path,
    data: &SessionNote<'_>,
    number: usize,
    date: &str,
    start: Option<f64>,
    live: bool,
) -> StorageResult<PathBuf> {
    let &SessionNote {
        campaign,
        folder,
        session,
        rows,
        ..
    } = data;
    check_root(vault)?;
    let date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| invalid("Invalid local session date."))?;
    if number == 0 {
        return Err(invalid("Select a session from the campaign."));
    }
    let mut components = Path::new(campaign).components();
    if !matches!(components.next(),Some(Component::Normal(c)) if c==campaign)
        || components.next().is_some()
        || campaign.starts_with('.')
    {
        return Err(invalid("Invalid vault campaign folder."));
    }
    let start = start
        .or_else(|| rows.first()?.get("sessionStart")?.as_f64())
        .ok_or_else(|| invalid("Missing session start."))?;
    let time = DateTime::<Utc>::from_timestamp((start + 978307200.) as i64, 0)
        .ok_or_else(|| invalid("Invalid session start."))?;
    let dir = directory(vault, "Player Notes/Sessions")?;
    let layout = layout(vault)?;
    let namespace = layout.namespace;
    let session_key = layout.session_key;
    let prefix = format!("---\n{session_key}: \"{session}\"\n");
    let transcripts = directory(vault, &format!("{}/Sessions", layout.folder))?;
    let title = session_title(
        &transcripts,
        format!("Session {number:03} - {date}"),
        &prefix,
    )?;
    let source = format!("{}/Sessions/{title}", layout.folder);
    let path = transcripts.join(format!("{title}.md"));
    let target = dir.join(format!("{title}.md"));
    let block = format!(
        "<!-- {namespace}:begin summary -->\n\n![[{source}#Session summary]]\n\n<!-- {namespace}:end summary -->"
    );
    let player = format!(
        "{prefix}campaign: {}\nstarted: {}\ntags: [{namespace}/player-notes]\n---\n\n# {title}\n\n{block}\n\n[[{source}#Transcript|Open full transcript]]\n\n---\n\n## Player notes\n\n",
        serde_json::to_string(campaign)?,time.to_rfc3339()
    );
    let mut body = note(&layout, (!live).then_some(vault), data, time)?;
    writeln!(
        body,
        "\n[[Player Notes/Sessions/{title}|Open player notes]]\n"
    )?;
    body.push_str(&footer(namespace, &body));
    let _guard = WRITER
        .lock()
        .map_err(|_| invalid("Unable to update vault."))?;
    if !archive::package(folder, session).is_dir()
        && !folder
            .join(format!("{}.jsonl", session.to_string().to_uppercase()))
            .is_file()
    {
        return Err(invalid("The session is no longer available to publish."));
    }
    let exists = target.try_exists()?;
    if target.is_symlink() || (exists && !target.is_file()) || path.is_symlink() {
        return Err(invalid("Choose a regular note destination."));
    }
    if exists && !path.try_exists()? {
        let current = fs::read_to_string(&target)?.replace("\r\n", "\n");
        if !current.contains(&block) || !current.contains(&format!("{session_key}: \"{session}\""))
        {
            return Err(invalid(format!(
                "The session note is unrelated or its summary embed changed. Left it untouched at {}",
                target.display()
            )));
        }
    }
    let old = if path.try_exists()? {
        if !path.is_file() {
            return Err(invalid("Expected a regular transcript file."));
        }
        let old = fs::read_to_string(&path)?;
        if !old.starts_with(&prefix)
            || !old
                .rsplit_once(&format!("<!-- {namespace}-generated "))
                .is_some_and(|(content, _)| old.ends_with(&footer(namespace, content)))
        {
            return Err(invalid(format!(
                "The generated transcript was edited. Move it aside before publishing again. {}",
                path.display()
            )));
        }
        Some(old)
    } else {
        None
    };
    if old.as_ref() != Some(&body) {
        let mut file = tempfile::NamedTempFile::new_in(&transcripts)?;
        file.write_all(body.as_bytes())?;
        file.as_file().sync_all()?;
        if let Some(old) = old {
            if path.is_symlink() || fs::read(&path)? != old.as_bytes() {
                return Err(invalid(
                    "The transcript changed while publishing. Try again.",
                ));
            }
            file.persist(&path)?;
        } else {
            file.persist_noclobber(&path)?;
        }
    }
    // Never write an existing player file, even if Obsidian has unsaved changes.
    if !exists {
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(player.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&target)?;
    }
    Ok(path)
}

// A merge or import can change the picker rank. Keep a published pair and
// its backlinks stable. Only inspect the generated page's fixed UUID header.
fn session_title(dir: &Path, title: String, prefix: &str) -> StorageResult<String> {
    use std::io::Read;
    let identifies = |path: &Path| -> StorageResult<bool> {
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(prefix.len() as u64)
            .read_to_end(&mut bytes)?;
        Ok(bytes == prefix.as_bytes())
    };
    let target = dir.join(format!("{title}.md"));
    if !target.is_symlink() && target.is_file() && identifies(&target)? {
        return Ok(title);
    }
    let pattern = regex::Regex::new(r"^Session [0-9]{3,} - [0-9]{4}-[0-9]{2}-[0-9]{2}\.md$")?;
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        let Some(name) = name.to_str() else { continue };
        if pattern.is_match(name) && item.file_type()?.is_file() && identifies(&item.path())? {
            return Ok(name.trim_end_matches(".md").to_owned());
        }
    }
    Ok(title)
}

#[test]
fn empty_vault_template_is_idempotent_and_skips_existing_notes() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join(".obsidian"))?;
    initialize(dir.path())?;
    for name in FOLDERS {
        assert!(dir.path().join(name).is_dir());
    }
    initialize(dir.path())?;
    let populated = tempfile::tempdir()?;
    fs::write(populated.path().join("Notes.md"), "original")?;
    initialize(populated.path())?;
    assert!(!populated.path().join(CURRENT.folder).exists());
    assert_eq!(
        fs::read_to_string(populated.path().join("Notes.md"))?,
        "original"
    );
    Ok(())
}
