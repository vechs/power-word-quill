//! Create-only player embeds and explicitly reviewed, sourced Obsidian exports.
use crate::{archive, chapters, invalid, StorageResult};
use chrono::{DateTime, Utc};
use ring::digest::{digest, SHA256};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};
use uuid::Uuid;

mod cleanup;
mod publish;
mod review;
pub(crate) use cleanup::with_note_cleanup;
pub use cleanup::NoteAction;
pub(crate) use review::bootstrap;
pub use review::{confirm, review, Proposal, Review, SECTIONS};

// Serialize paired publication and Bin cleanup, including note discovery.
static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());

// Old player pages embed the generated folder by its exact path. Keep using
// that layout in existing vaults without moving or rewriting anyone's notes.
#[derive(Clone, Copy)]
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

const FOLDERS: &[&str] = &[
    "Power Word Quill/Sessions",
    "Power Word Quill/Transcripts",
    "Power Word Quill/Highlights",
    "Power Word Quill/References",
    "Power Word Quill/Generated/Characters",
    "Power Word Quill/Generated/Monsters",
    "Power Word Quill/Generated/Items",
    "Power Word Quill/Generated/Timeline",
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
    if !dir.try_exists()? {
        return Ok(title);
    }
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
