//! Preparation is read-only. Only Confirm can publish an assistant's work.
use super::publish::{commit, destination, hash, ordinary, Change, Ledger};
use super::*;
use crate::assistant::curate::{generate, Draft};

/// Supported Curate review sections, in display order.
pub const SECTIONS: [&str; 9] = [
    "Session",
    "Characters",
    "Monsters",
    "Lore",
    "Locations",
    "Factions",
    "Items",
    "Quests",
    "Timeline",
];

/// One proposed Knowledge entry or Markdown file. Display data cannot redirect writes.
#[derive(Clone)]
pub struct Proposal {
    /// Section for the review modal.
    pub section: String,
    /// Entry title or Markdown filename without extension.
    pub title: String,
    /// Vault-relative display path. Empty for private Knowledge entries.
    pub path: String,
    /// Whether there is already a page at this path.
    pub existing: bool,
    /// A page with external edits cannot be approved.
    pub conflict: bool,
    /// Editable Markdown belonging to this session.
    pub text: String,
    /// Read-only supporting passages with time and transcript entry IDs.
    pub citations: String,
    /// Plain time and attribution labels in the same order as the source IDs.
    pub source_labels: Vec<String>,
    /// Validated transcript entry IDs in citation order for local journal copies.
    pub sources: Vec<Uuid>,
    /// Only explicitly approved files are written.
    pub approved: bool,
    relative: String,
    previous: Option<String>,
    session: Uuid,
}
debug_summary!(Proposal, "existing" => existing, "approved" => approved);

/// An in-memory, campaign- and session-scoped review, without credentials.
#[derive(Clone)]
pub struct Review {
    /// Files available to edit, approve or reject.
    pub files: Vec<Proposal>,
    scope: Scope,
    fingerprint: String,
    title: String,
}
debug_summary!(Review, "count" => files.len());

#[derive(Deserialize, Clone)]
struct Scope {
    folder: PathBuf,
    vault: Option<PathBuf>,
    session: Uuid,
    campaign: String,
    number: usize,
    date: String,
    start: f64,
}

struct Snapshot {
    rows: Vec<Value>,
    markers: Vec<chapters::Marker>,
    label: String,
    fingerprint: String,
}

impl Scope {
    // A native review must never acquire a write destination later, even if
    // the user links a vault while a request is running.
    fn vault(&self) -> StorageResult<&Path> {
        self.vault
            .as_deref()
            .ok_or_else(|| invalid("Choose an Obsidian vault in Campaign Settings."))
    }

    fn time(&self) -> StorageResult<DateTime<Utc>> {
        DateTime::from_timestamp((self.start + 978307200.) as i64, 0)
            .ok_or_else(|| invalid("Invalid session start."))
    }

    fn title(&self, layout: &Layout) -> StorageResult<String> {
        crate::campaigns::validate_name(&self.campaign)?;
        if self.number == 0 {
            return Err(invalid("Missing session number."));
        }
        let sessions = destination(self.vault()?, &format!("{}/Sessions", layout.folder))?;
        session_title(
            &sessions,
            format!(
                "Session {:03} - {}",
                self.number,
                self.date.parse::<chrono::NaiveDate>()?
            ),
            &self.prefix(layout),
        )
    }

    fn prefix(&self, layout: &Layout) -> String {
        format!("---\n{}: \"{}\"\n", layout.session_key, self.session)
    }

    fn snapshot(&self) -> StorageResult<Snapshot> {
        let rows = chapters::visible(&self.folder, self.session)?;
        let package = archive::package(&self.folder, self.session);
        let mut notes = chapters::Notes::read(&package)?;
        notes.project(&rows);
        let label = archive::read_json(&package.join("session-name.json"))?;
        let merged = archive::read_json(&package.join("merged-session.json"))?;
        let fallback = format!(
            "{} · {}",
            self.campaign,
            self.time()?.format("%Y-%m-%d %H:%M UTC")
        );
        let label = label
            .as_str()
            .or_else(|| merged["name"].as_str())
            .unwrap_or(&fallback)
            .to_owned();
        let fingerprint = hash(&serde_json::to_vec(&(
            &rows,
            &notes.markers,
            &label,
            self.vault.as_deref().map(Path::canonicalize).transpose()?,
        ))?);
        Ok(Snapshot {
            rows,
            markers: notes.markers,
            label,
            fingerprint,
        })
    }

    fn player(&self, layout: &Layout, title: &str, changes: &mut Vec<Change>) -> StorageResult<()> {
        let path = destination(self.vault()?, &format!("Player Notes/Sessions/{title}.md"))?;
        if path.try_exists()? {
            if !path.is_file() || super::cleanup::owner(&path)? != Some(self.session) {
                return Err(invalid(
                    "A different player note already uses this filename.",
                ));
            }
            return Ok(());
        }
        let source = format!("{}/Sessions/{title}", layout.folder);
        let player = format!(
            "{}campaign: {}\nstarted: {}\ntags: [{}/player-notes]\n---\n\n# {title}\n\n![[{source}#Session summary]]\n\n---\n\n## Player notes\n\n",
            self.prefix(layout),
            serde_json::to_string(&self.campaign)?,
            self.time()?.to_rfc3339(),
            layout.namespace
        );
        changes.push(Change {
            path,
            old: None,
            new: player,
        });
        Ok(())
    }
}

impl Review {
    /// Revalidate the entire session and return only the passages cited by
    /// approved private Knowledge entries. Run this off the UI thread.
    ///
    /// # Errors
    /// Rejects vault exports, missing approvals, stale evidence and invalid edits.
    pub fn knowledge_sources(&self) -> StorageResult<HashMap<Uuid, Value>> {
        if self.scope.vault.is_some() {
            return Err(invalid(
                "Choose the Knowledge destination before reviewing.",
            ));
        }
        let mut ids = BTreeSet::new();
        for file in self.files.iter().filter(|p| p.approved) {
            if file.session != self.scope.session
                || file.sources.is_empty()
                || !SECTIONS.contains(&file.section.as_str())
                || file.title.trim().is_empty()
                || file.title.len() > 240
            {
                return Err(invalid(
                    "Invalid note, title or section in the assistant response.",
                ));
            }
            validate_text(&file.text)?;
            ids.extend(file.sources.iter().copied());
        }
        if ids.is_empty() {
            return Err(invalid(
                "Approve at least one suggestion before confirming.",
            ));
        }
        let snapshot = self.scope.snapshot()?;
        if self.fingerprint != snapshot.fingerprint {
            return Err(invalid(
                "The session changed. Review it again before exporting.",
            ));
        }
        let mut lines = HashMap::new();
        for row in snapshot.rows {
            if let Some(id) = archive::line_id(&row, "id").filter(|id| ids.remove(id)) {
                lines.insert(id, row);
            }
        }
        if !ids.is_empty() {
            return Err(invalid("A source line is no longer visible."));
        }
        Ok(lines)
    }
}

/// Review the current session with the selected Assistant provider.
/// Omit the vault for private Knowledge. That route never opens a vault,
/// looks up its ledger or resolves Markdown paths.
///
/// # Errors
/// Fails on missing or changed session data, invalid suggestions, unreadable
/// vault paths or model errors. Does not write to the vault.
pub fn review(input: &Value) -> StorageResult<Review> {
    prepare(input, generate)
}

/// Write only explicitly approved proposals and create any missing player
/// embed for an approved Session note.
///
/// # Errors
/// Refuses stale sessions or changed notes, unsafe paths and invalid content.
/// Reports failures to stage or persist the files.
pub fn confirm(review: &Review) -> StorageResult<usize> {
    publish_review(review)
}

fn legacy(layout: &Layout, body: &str) -> bool {
    let marker = format!("<!-- {}-generated ", layout.namespace);
    body.rsplit_once(&marker)
        .is_some_and(|(old, suffix)| suffix == format!("{} -->\n", hash(old.as_bytes())))
}

fn lock() -> StorageResult<std::sync::MutexGuard<'static, ()>> {
    WRITER
        .lock()
        .map_err(|_| invalid("Cannot lock Obsidian exports."))
}

// Only the blank pair is created on Start. Never regenerate a player page,
// even when Obsidian has changed the embed since initial creation.
pub(crate) fn bootstrap(input: Value) -> StorageResult<PathBuf> {
    let scope: Scope = serde_json::from_value(input)?;
    let _guard = lock()?;
    let vault = scope.vault()?;
    let layout = layout(vault)?;
    let title = scope.title(&layout)?;
    scope.snapshot()?;
    let relative = note_path(&layout, "Session", &title);
    let path = destination(vault, &relative)?;
    let mut changes = Vec::new();
    scope.player(&layout, &title, &mut changes)?;
    if let Some(before) = ordinary(&path)? {
        if !before.starts_with(&scope.prefix(&layout)) {
            return Err(invalid("A different session already uses this note."));
        }
    } else {
        let content = format!(
            "{}campaign: {}\nstarted: {}\ntags: [{}/session]\n---\n\n# Session summary\n\n[[Player Notes/Sessions/{title}|Open player notes]]\n",
            scope.prefix(&layout),
            serde_json::to_string(&scope.campaign)?,
            scope.time()?.to_rfc3339(),
            layout.namespace
        );
        changes.push(Change {
            path: path.clone(),
            old: None,
            new: content.clone(),
        });
        let mut ledger = Ledger::load(&scope.folder, vault)?;
        ledger.record(&relative, &content);
        ledger.save(&mut changes)?;
    }
    directory(vault, &format!("{}/Sessions", layout.folder))?;
    directory(vault, "Player Notes/Sessions")?;
    commit(&changes)?;
    Ok(path)
}

fn note_path(layout: &Layout, section: &str, title: &str) -> String {
    if section == "Session" {
        format!("{}/Sessions/{title}.md", layout.folder)
    } else {
        format!("{}/Generated/{section}/{title}.md", layout.folder)
    }
}

fn validate_text(body: &str) -> StorageResult<()> {
    // Proposals are prose or bullets only. Prevent injected session headings,
    // Obsidian embeds, HTML, script blocks and transclusion of private pages.
    if body.trim().is_empty()
        || body.len() > 512 * 1024
        || body.contains("![")
        || body.contains("](")
        || body.contains(['<', '`'])
        || body.lines().any(|s| {
            s.trim_start().starts_with("# ")
                || s.trim_start().starts_with("## ")
                || s.trim_start().starts_with("~~~")
        })
    {
        return Err(invalid("Use plain paragraphs or bullets for a suggestion."));
    }
    Ok(())
}

fn prepare(
    input: &Value,
    generate: impl FnOnce(&Value) -> StorageResult<Vec<Draft>>,
) -> StorageResult<Review> {
    let scope = Scope::deserialize(input)?;
    let snapshot = scope.snapshot()?;
    let target = if let Some(vault) = scope.vault.as_deref() {
        check_root(vault)?;
        let layout = layout(vault)?;
        Some((vault, layout, scope.title(&layout)?))
    } else {
        None
    };
    let title = target
        .as_ref()
        .map_or_else(|| snapshot.label.clone(), |(_, _, title)| title.clone());
    let drafts = generate(input)?;
    let _guard = lock()?;
    if scope.snapshot()?.fingerprint != snapshot.fingerprint {
        return Err(invalid(
            "The session changed. Review it again before exporting.",
        ));
    }
    let destination_info = target
        .map(|(vault, layout, _)| {
            Ledger::load(&scope.folder, vault).map(|ledger| (vault, layout, ledger))
        })
        .transpose()?;
    let mut files = Vec::new();
    let mut paths = BTreeSet::new();
    let lines: HashMap<_, _> = snapshot
        .rows
        .iter()
        .filter_map(|r| Some((archive::line_id(r, "id")?, r)))
        .collect();
    for draft in drafts {
        let section = draft.section;
        if !SECTIONS.contains(&section.as_str()) || draft.sources.is_empty() {
            return Err(invalid("Invalid section or missing citations."));
        }
        let is_session = section == "Session";
        let name = if is_session {
            title.clone()
        } else {
            draft.title
        };
        if !paths.insert((section.clone(), name.to_lowercase())) {
            return Err(invalid("Duplicate note in the assistant response."));
        }
        let (relative, before, conflict) = if let Some((vault, layout, ledger)) = &destination_info
        {
            crate::campaigns::validate_name(&name)?;
            if name.contains(['[', ']', '#', '^']) || name.to_lowercase().ends_with(".md") {
                return Err(invalid(
                    "Use a plain note title without links or file extensions.",
                ));
            }
            let relative = note_path(layout, &section, &name);
            let path = destination(vault, &relative)?;
            let before = ordinary(&path)?;
            let conflict = before.as_ref().is_some_and(|old| {
                (is_session && !old.starts_with(&scope.prefix(layout)))
                    || !(ledger.owns(&relative, old) || is_session && legacy(layout, old))
            });
            (relative, before, conflict)
        } else {
            if name.trim().is_empty() || name.len() > 240 {
                return Err(invalid(
                    "Invalid note, title or section in the assistant response.",
                ));
            }
            (String::new(), None, false)
        };
        validate_text(&draft.markdown)?;
        let mut citations = String::new();
        let mut source_labels = Vec::with_capacity(draft.sources.len());
        for &id in &draft.sources {
            let row = lines
                .get(&id)
                .ok_or_else(|| invalid("A source line is no longer visible."))?;
            let speaker = row["speaker"].as_str().unwrap_or_default();
            let time = timestamp(row);
            let mut label = format!("{time} · {speaker}");
            if let Some(name) = row["actor"].as_str().filter(|s| !s.trim().is_empty()) {
                label.push_str(" · ");
                label.push_str(name);
            }
            source_labels.push(label.replace(char::is_control, " "));
            let speaker = literal(speaker);
            let actor = row["actor"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map_or(String::new(), |a| format!(" · {}", literal(a)));
            writeln!(citations, "- {time} · {speaker}{actor} · `{id}`")?;
        }
        files.push(Proposal {
            section,
            title: name,
            path: relative.clone(),
            existing: before.is_some(),
            conflict,
            text: draft.markdown,
            citations,
            source_labels,
            sources: draft.sources,
            approved: false,
            relative,
            previous: before.map(|s| hash(s.as_bytes())),
            session: scope.session,
        });
    }
    Ok(Review {
        files,
        scope,
        fingerprint: snapshot.fingerprint,
        title,
    })
}

fn session_content(
    scope: &Scope,
    layout: &Layout,
    snapshot: &Snapshot,
    file: &Proposal,
    old: Option<&str>,
) -> StorageResult<String> {
    let values = |key: &str| {
        snapshot
            .rows
            .iter()
            .filter_map(|r| r[key].as_str().filter(|v| !v.trim().is_empty()))
            .collect::<BTreeSet<_>>()
    };
    let actors = values("actor");
    let speakers = values("speaker");
    let mut content = format!(
        "{}campaign: {}\naliases: {}\nstarted: {}\nactors: {}\nspeakers: {}\ntags: [{}/session]\n---\n\n# Session summary\n\n**{}**\n\n{}\n\n",
        scope.prefix(layout),
        serde_json::to_string(&scope.campaign)?,
        serde_json::to_string(&[&snapshot.label])?,
        scope.time()?.to_rfc3339(),
        serde_json::to_string(&actors)?,
        serde_json::to_string(&speakers)?,
        layout.namespace,
        literal(&snapshot.label),
        file.text.trim()
    );
    if !actors.is_empty() {
        writeln!(
            content,
            "**Cast**  {}\n",
            actors.into_iter().map(link).collect::<Vec<_>>().join(", ")
        )?;
    }
    let links = related(scope.vault()?, &snapshot.rows)?;
    if !links.is_empty() {
        writeln!(
            content,
            "**Related vault notes**  {}\n",
            links.into_iter().collect::<Vec<_>>().join(", ")
        )?;
    }
    if !snapshot.markers.is_empty() {
        content.push_str("## Chapters and scenes\n\n");
        for m in &snapshot.markers {
            if let Some(row) = snapshot
                .rows
                .iter()
                .find(|row| archive::line_id(row, "id") == Some(m.line))
            {
                writeln!(
                    content,
                    "- {} · {} · {}",
                    timestamp(row),
                    m.kind,
                    literal(&m.title)
                )?;
            }
        }
        content.push('\n');
    }
    // Old player pages link to #Transcript and other notes may link to
    // individual line anchors. Retain that existing appendix byte-for-byte
    // across migrations and subsequent reviews, without dumping new speech.
    let appendix = old
        .and_then(|previous| previous.split_once("\n# Transcript\n"))
        .and_then(|(_, tail)| tail.rsplit_once("\n[[Player Notes/Sessions/"))
        .map(|(transcript, _)| transcript)
        .filter(|s| !s.trim().is_empty());
    writeln!(content, "# Sources\n\n{}", file.citations)?;
    if let Some(transcript) = appendix {
        writeln!(
            content,
            "# Transcript\n{transcript}\n[[Player Notes/Sessions/{}|Open player notes]]",
            file.title
        )?;
    } else {
        writeln!(
            content,
            "[[Player Notes/Sessions/{}|Open player notes]]",
            file.title
        )?;
    }
    Ok(content)
}

fn entity_content(review: &Review, file: &Proposal, old: Option<&str>, layout: &Layout) -> String {
    let mut body = old.map_or_else(|| format!("# {}\n\n", literal(&file.title)), str::to_owned);
    let heading = format!(
        "## [[{}/Sessions/{}|{}]]\n",
        layout.folder, review.title, review.title
    );
    let identity = format!("\nSession `{}`\n", review.scope.session);
    let contribution = format!(
        "{heading}{identity}\n{}\n\n### Sources\n\n{}\n",
        file.text.trim(),
        file.citations
    );
    // A session may have a new picker rank if only its entity page was
    // exported. Use the stable UUID beneath a heading, never its display text.
    let previous = body.match_indices("\n## ").find_map(|(start, _)| {
        let (_, tail) = body[start + 1..].split_once('\n')?;
        tail.starts_with(&identity).then_some(start + 1)
    });
    if let Some(i) = previous {
        let end = body[i..].find("\n## ").map_or(body.len(), |n| i + n + 1);
        body.replace_range(i..end, &contribution);
    } else {
        body.push_str(&contribution);
    }
    body
}

fn publish_review(review: &Review) -> StorageResult<usize> {
    let scope = &review.scope;
    let _guard = lock()?;
    let vault = scope.vault()?;
    let layout = layout(vault)?;
    let snapshot = scope.snapshot()?;
    if scope.title(&layout)? != review.title || snapshot.fingerprint != review.fingerprint {
        return Err(invalid(
            "The session changed. Review it again before exporting.",
        ));
    }
    let mut ledger = Ledger::load(&scope.folder, vault)?;
    let mut changes = Vec::new();
    let mut dirs = BTreeSet::new();
    let mut count = 0;
    for file in review.files.iter().filter(|p| p.approved) {
        validate_text(&file.text)?;
        let relative = &file.relative;
        let path = destination(vault, relative)?;
        let old = ordinary(&path)?;
        let is_session = file.section == "Session";
        if file.conflict
            || file.session != scope.session
            || file.path != *relative
            || !SECTIONS.contains(&file.section.as_str())
            || (is_session && file.title != review.title)
            || *relative != note_path(&layout, &file.section, &file.title)
            || old.as_ref().map(|s| hash(s.as_bytes())) != file.previous
            || old
                .as_ref()
                .is_some_and(|s| !(ledger.owns(relative, s) || is_session && legacy(&layout, s)))
        {
            return Err(invalid(
                "A generated note changed. Review it again before exporting.",
            ));
        }
        let parent = relative
            .rsplit_once('/')
            .ok_or_else(|| invalid("Missing output folder."))?
            .0;
        dirs.insert(parent);
        let new = if is_session {
            scope.player(&layout, &review.title, &mut changes)?;
            dirs.insert("Player Notes/Sessions");
            session_content(scope, &layout, &snapshot, file, old.as_deref())?
        } else {
            entity_content(review, file, old.as_deref(), &layout)
        };
        if old.as_ref() != Some(&new) {
            ledger.record(relative, &new);
            changes.push(Change { path, old, new });
        }
        count += 1;
    }
    if count == 0 {
        return Err(invalid(
            "Approve at least one suggestion before confirming.",
        ));
    }
    if !changes.is_empty() {
        for dir in dirs {
            directory(vault, dir)?;
        }
        ledger.save(&mut changes)?;
        commit(&changes)?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests;
