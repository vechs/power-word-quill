//! Never import a server-supplied path, event, timestamp or line identity.
//! Only reviewed changes to local editable fields become journal corrections.
use super::*;
use std::collections::{BTreeSet, HashSet};

const FIELDS: [&str; 5] = ["speaker", "actor", "text", "tag", "notes"];

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Row {
    id: Uuid,
    full: String,
    fields: Vec<String>,
    // Older checkpoints contain only full and editable field fingerprints.
    #[serde(default)]
    structure: String,
    // An absent map denotes a legacy checkpoint with only whole-list hashes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<BTreeMap<Uuid, String>>,
}

pub(super) fn rows(values: &[Value]) -> StorageResult<Vec<Row>> {
    let mut seen = BTreeSet::new();
    values
        .iter()
        .map(|v| {
            let id = serde_json::from_value::<Uuid>(v["id"].clone())?;
            if !seen.insert(id) {
                return Err(invalid().into());
            }
            // Postgres jsonb may reorder object keys on read. Fingerprints
            // describe values only, including nested highlight fields.
            let mut canonical = v.clone();
            canonical.sort_all_objects();
            Ok(Row {
                id,
                full: stamp(&canonical)?,
                fields: FIELDS
                    .iter()
                    .map(|f| stamp(&canonical[f]))
                    .collect::<StorageResult<_>>()?,
                structure: structure(&canonical)?,
                notes: Some(
                    note_entries(&canonical)?
                        .into_iter()
                        .map(|(id, value)| Ok((id, stamp(value)?)))
                        .collect::<StorageResult<_>>()?,
                ),
            })
        })
        .collect()
}

fn note_entries(row: &Value) -> StorageResult<BTreeMap<Uuid, &Value>> {
    let mut marks = BTreeMap::new();
    if let Some(items) = row.get("notes") {
        for item in items.as_array().ok_or_else(invalid)? {
            let id = serde_json::from_value::<Uuid>(item["id"].clone())?;
            if marks.insert(id, item).is_some() {
                return Err(invalid().into());
            }
        }
    }
    Ok(marks)
}

fn structure(row: &Value) -> StorageResult<String> {
    // Never accept remote timing, identity, source or event changes as speech.
    stamp(
        &[
            "source",
            "time",
            "start_ms",
            "recording_offset_ms",
            "duration_ms",
            "foundry",
        ]
        .map(|field| &row[field]),
    )
}

pub(super) struct Snapshot {
    id: Uuid,
    revision: String,
    pub lines: Vec<Value>,
    original: HashMap<Uuid, store::Line>,
    name: String,
}

impl Snapshot {
    pub fn read(storage: &store::Library, id: Uuid, session: &Session) -> StorageResult<Self> {
        let revision = storage::session_revision(&storage.folder, id)?;
        if digest(revision.as_bytes()) != session.revision {
            return Err(invalid().into());
        }
        let data = storage.session_snapshot(id, &revision)?;
        let mut notes = HashMap::<_, Vec<_>>::new();
        for (session, h) in data.highlights {
            if session == id {
                notes.entry(h.line).or_default().push(h);
            }
        }
        let mut lines = Vec::new();
        let mut original = HashMap::new();
        for line in data.lines {
            if line.session != id || data.binned.contains(&line.id) {
                continue;
            }
            let make_note = |h: store::Highlight| {
                let range = h.bytes(&line);
                let excerpt = range.as_ref().map(|r| &line.text[r.clone()]);
                let text = h
                    .shared_note
                    .as_deref()
                    .filter(|n| !n.trim().is_empty())
                    .or(excerpt)?;
                let mut note = json!({"id":h.id,"text":text,"colour":h.colour.filter(|&c| c<10).map_or(0, |c| c+1)});
                if let Some(range) = range {
                    note["start"] = json!(line.text[..range.start].encode_utf16().count());
                    note["end"] = json!(line.text[..range.end].encode_utf16().count());
                }
                Some(note)
            };
            let highlights = notes
                .remove(&line.id)
                .into_iter()
                .flatten()
                .filter(|h| !h.local_only)
                .filter_map(make_note)
                .collect::<Vec<_>>();
            let start = ((line.time - line.session_start) * 1000.).round() as u64;
            let mut row = json!({
                "id":line.id,"time":store::clock(line.time),"speaker":line.speaker,
                "utc_ms":quill_core::assistant::archive_utc_ms(line.time),
                "actor":line.actor,"text":line.text,"tag":line.tag,"notes":highlights,
                "foundry":line.foundry.is_some(),"source":line.source,"start_ms":start,
            });
            if let Some(event) = line.foundry.as_ref().filter(|e| e.valid()) {
                row["event_details"] = super::recovery::publish_event(event)?;
            }
            if let Some(duration) = line.duration_ms {
                row["duration_ms"] = json!(duration);
            }
            if line.audio_session_id.is_none_or(|s| s == id) {
                row["recording_offset_ms"] = json!(
                    line.recording_offset
                        .map_or(start, |t| (t * 1000.).round() as u64)
                );
            }
            lines.push(row);
            original.insert(line.id, line);
        }
        let snapshot = Self {
            id,
            revision,
            lines,
            original,
            name: session.name.clone(),
        };
        snapshot.verify(storage)?;
        Ok(snapshot)
    }

    pub(super) fn start(&self) -> Option<f64> {
        self.lines
            .first()
            .and_then(|line| line["id"].as_str())
            .and_then(|id| Uuid::parse_str(id).ok())
            .and_then(|id| self.original.get(&id))
            .map(|line| line.session_start)
    }

    pub fn verify(&self, storage: &store::Library) -> StorageResult<()> {
        if self.revision != storage::session_revision(&storage.folder, self.id)? {
            return Err(invalid().into());
        }
        Ok(())
    }
}

pub(crate) struct Change {
    pub label: String,
    pub before: String,
    pub after: String,
    pub conflict: bool,
    pub use_server: Option<bool>,
    id: Uuid,
    field: &'static str,
    value: Value,
    // Ranges in an incoming highlight are offsets into this exact text.
    note_source: Option<Arc<str>>,
    mark: Option<Uuid>,
}

pub(crate) struct Review {
    pub changes: Vec<Change>,
    pub structural: bool,
    pub added: usize,
    pub removed: usize,
    pub changed_structure: usize,
    pub reordered: usize,
    pub differences: Vec<(String, String)>,
    pub difference: usize,
    pub keep_structure: bool,
    pub page: usize,
    pub key: Uuid,
    snapshot: Snapshot,
    baseline: Arc<Vec<Row>>,
    pub checking: bool,
    version: u64,
}

fn describe_entry(position: usize, row: &Value) -> String {
    let mut excerpt = row["text"].as_str().unwrap_or_default().chars();
    let mut sample = excerpt
        .by_ref()
        .take(120)
        .collect::<String>()
        .replace(['\r', '\n'], " ");
    if excerpt.next().is_some() {
        sample.push('…');
    }
    let [time, speaker, source] = ["time", "speaker", "source"].map(|key| {
        row[key]
            .as_str()
            .unwrap_or("—")
            .chars()
            .take(40)
            .collect::<String>()
    });
    let [start, duration, offset] = ["start_ms", "duration_ms", "recording_offset_ms"].map(|key| {
        row[key]
            .as_u64()
            .map_or_else(|| "—".into(), |n| n.to_string())
    });
    format!(
        "#{} · {time} · {speaker} · {source} · {start} / {duration} / {offset}\n{sample}",
        position + 1
    )
}

// Compare ranks among IDs on both sides. A split or removal should not
// count every entry that follows as reordered.
fn compare_positions(
    local: &[Value],
    remote: &[Value],
    changed: &HashSet<&Value>,
) -> (usize, Vec<(String, String)>) {
    let remote_ids = remote.iter().map(|v| &v["id"]).collect::<HashSet<_>>();
    let mut positions = HashMap::new();
    let mut differences = Vec::new();
    for (position, row) in local.iter().enumerate() {
        if remote_ids.contains(&row["id"]) {
            positions.insert(&row["id"], (position, positions.len()));
        } else {
            differences.push((describe_entry(position, row), "—".into()));
        }
    }
    let mut common = 0;
    let mut reordered = 0;
    for (position, row) in remote.iter().enumerate() {
        if let Some(&(index, rank)) = positions.get(&row["id"]) {
            let moved = rank != common;
            common += 1;
            reordered += usize::from(moved);
            if moved || changed.contains(&row["id"]) {
                differences.push((
                    describe_entry(index, &local[index]),
                    describe_entry(position, row),
                ));
            }
        } else {
            differences.push(("—".into(), describe_entry(position, row)));
        }
    }
    (reordered, differences)
}

fn display(value: &Value) -> String {
    if let (Some(text), Some(colour)) = (value["text"].as_str(), value["colour"].as_u64()) {
        return match (value["start"].as_u64(), value["end"].as_u64()) {
            (Some(start), Some(end)) => format!("{text} · #{colour} · {start}–{end}"),
            _ => format!("{text} · #{colour}"),
        };
    }
    value.as_str().unwrap_or("—").to_owned()
}

fn highlight_changes(
    local: &Value,
    remote: &Value,
    original: &store::Line,
    previous: Option<&Row>,
    current: &Row,
    structural: bool,
) -> StorageResult<Vec<Change>> {
    let local_marks = note_entries(local)?;
    let remote_marks = note_entries(remote)?;
    let prior = previous.and_then(|p| p.notes.as_ref());
    let snapshot = current.notes.as_ref().ok_or_else(invalid)?;
    let mut changes = Vec::new();
    let source = (local["text"] != remote["text"])
        .then(|| remote["text"].as_str().map(Arc::from))
        .flatten();
    for id in remote_marks.keys().chain(
        local_marks
            .keys()
            .filter(|id| !remote_marks.contains_key(id)),
    ) {
        let before = local_marks.get(id).copied().unwrap_or(&Value::Null);
        let after = remote_marks.get(id).copied().unwrap_or(&Value::Null);
        if before == after || prior.is_some_and(|p| p.get(id) == snapshot.get(id)) {
            continue;
        }
        let local_hash = if before.is_null() {
            None
        } else {
            let mut canonical = before.clone();
            canonical.sort_all_objects();
            Some(stamp(&canonical)?)
        };
        // Old checkpoints cannot prove whether a missing mark is a local
        // deletion or a server addition. Ask instead of restoring it silently.
        let conflict = structural
            || source.is_some()
            || prior.is_none_or(|p| p.get(id) != local_hash.as_ref());
        changes.push(Change {
            label: store::clock(original.time),
            before: display(before),
            after: display(after),
            conflict,
            use_server: (!conflict).then_some(true),
            id: current.id,
            field: "notes",
            value: after.clone(),
            note_source: source.as_ref().map(Arc::clone),
            mark: Some(*id),
        });
    }
    Ok(changes)
}

/// Revalidation runs off the GPUI writer. Only an authenticated reread of
/// the exact session and contents can produce a confirmation.
pub(crate) enum Verification {
    Current(Confirmation),
    Changed,
    Offline,
}

pub(crate) struct Confirmation {
    key: Uuid,
    login: Arc<AtomicBool>,
    workspace: Uuid,
    campaign: Uuid,
}

impl Review {
    pub fn name(&self) -> &str {
        &self.snapshot.name
    }
    pub fn session(&self) -> Uuid {
        self.snapshot.id
    }

    pub(super) fn new(snapshot: Snapshot, remote: &Remote, base: &[Row]) -> StorageResult<Self> {
        let baseline = rows(&remote.lines)?;
        let old = base.iter().map(|r| (r.id, r)).collect::<HashMap<_, _>>();
        let locals = snapshot
            .lines
            .iter()
            .map(|v| (&v["id"], v))
            .collect::<HashMap<_, _>>();
        let mut changes = Vec::new();
        let remote_ids = baseline.iter().map(|r| r.id).collect::<BTreeSet<_>>();
        let local_ids = snapshot.original.keys().copied().collect::<BTreeSet<_>>();
        let added = remote_ids.difference(&local_ids).count();
        let removed = local_ids.difference(&remote_ids).count();
        let mut changed_structure = HashSet::new();
        // Even when all editable fields agree, flag changes to the server's
        // arrangement since the last acknowledgement. Desktop-only insertions
        // need no prompt when the server still matches that baseline.
        let mut structural = if base.is_empty() {
            !snapshot
                .lines
                .iter()
                .map(|v| &v["id"])
                .eq(remote.lines.iter().map(|v| &v["id"]))
        } else {
            !base.iter().map(|r| r.id).eq(baseline.iter().map(|r| r.id))
        };
        for (line, row) in remote.lines.iter().zip(&baseline) {
            let previous = old.get(&row.id);
            if previous.is_some_and(|r| r.full == row.full) {
                continue;
            }
            let Some(original) = snapshot.original.get(&row.id) else {
                structural = true;
                continue;
            };
            let local = *locals.get(&line["id"]).ok_or_else(invalid)?;
            if original.foundry.is_some() || line["foundry"] != local["foundry"] {
                if line != local {
                    structural = true;
                    changed_structure.insert(&line["id"]);
                }
                continue;
            }
            let different_structure = row.structure != structure(local)?;
            if different_structure {
                changed_structure.insert(&line["id"]);
                if previous.is_none_or(|p| p.structure != row.structure) {
                    structural = true;
                }
            }
            for (i, field) in FIELDS.iter().enumerate() {
                let prior = previous.and_then(|r| r.fields.get(i));
                if line[field] == local[field] || prior == Some(&row.fields[i]) {
                    continue;
                }
                if *field == "notes" {
                    changes.extend(highlight_changes(
                        local,
                        line,
                        original,
                        previous.copied(),
                        row,
                        different_structure,
                    )?);
                    continue;
                }
                let mut canonical = local[field].clone();
                canonical.sort_all_objects();
                // Merged and split passages can retain a line ID. A change to
                // its timing makes even an independent edit worth checking.
                let conflict = different_structure || prior != Some(&stamp(&canonical)?);
                changes.push(Change {
                    label: store::clock(original.time),
                    before: display(&local[field]),
                    after: display(&line[field]),
                    conflict,
                    use_server: (!conflict).then_some(true),
                    id: row.id,
                    field,
                    value: line[field].clone(),
                    note_source: None,
                    mark: None,
                });
            }
        }
        let (reordered, differences) = if structural {
            compare_positions(&snapshot.lines, &remote.lines, &changed_structure)
        } else {
            (0, Vec::new())
        };
        Ok(Self {
            changes,
            structural: !differences.is_empty(),
            added,
            removed,
            reordered,
            differences,
            difference: 0,
            changed_structure: changed_structure.len(),
            keep_structure: false,
            page: 0,
            key: Uuid::new_v4(),
            snapshot,
            baseline: Arc::new(baseline),
            checking: false,
            version: remote.version,
        })
    }

    pub fn ready(&self) -> bool {
        (!self.structural || self.keep_structure)
            && self.changes.iter().all(|c| c.use_server.is_some())
    }

    pub fn select(&mut self, index: usize, server: bool) {
        if let Some(change) = self.changes.get_mut(index) {
            change.use_server = Some(server);
        }
    }

    /// A reviewer can leave the comparison open indefinitely. Recheck copy
    /// permission, version and all ordered rows, including on a database
    /// restore where a previously seen version number might be reused.
    pub fn recheck(&self, engine: &Engine) -> impl FnOnce() -> Verification + use<> {
        let api = engine.api.clone();
        let id = self.session();
        let version = self.version;
        let baseline = Arc::clone(&self.baseline);
        let confirmation = Confirmation {
            key: self.key,
            login: Arc::clone(&api.stop),
            workspace: engine.profile.workspace.id,
            campaign: engine.profile.campaign,
        };
        move || {
            let path = format!(
                "workspaces/{}/sessions/{}/{id}",
                confirmation.workspace, confirmation.campaign
            );
            match api.get::<Remote>(&path) {
                Ok(remote)
                    if remote.id == id
                        && remote.campaign_id == confirmation.campaign
                        && remote.version == version
                        && rows(&remote.lines).is_ok_and(|fresh| fresh == *baseline)
                        && !api.stop.load(Ordering::Acquire) =>
                {
                    Verification::Current(confirmation)
                }
                Ok(_) => Verification::Changed,
                Err(error)
                    if matches!(
                        error.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::StatusCode(401 | 403 | 404 | 410))
                    ) =>
                {
                    Verification::Changed
                }
                Err(_) => Verification::Offline,
            }
        }
    }

    pub fn apply(
        &mut self,
        confirmation: Confirmation,
        engine: &mut Engine,
        library: &store::Library,
    ) -> StorageResult<()> {
        let Confirmation {
            key,
            login,
            workspace,
            campaign,
        } = confirmation;
        if key != self.key
            || !Arc::ptr_eq(&login, &engine.api.stop)
            || login.load(Ordering::Acquire)
            || workspace != engine.profile.workspace.id
            || campaign != engine.profile.campaign
            || engine.profile.scope.paused
            || !engine.profile.scope.includes(self.session())
        {
            return Err(invalid().into());
        }
        self.resolve(engine, library)
    }

    /// Local state is checked again on the serialized writer path. The next
    /// push uses the reviewed server revision as its compare-and-set base.
    pub(super) fn resolve(
        &mut self,
        engine: &mut Engine,
        library: &store::Library,
    ) -> StorageResult<()> {
        let _edit = self
            .changes
            .iter()
            .any(|change| change.use_server == Some(true))
            .then(|| archive::session_edit(&library.folder, self.snapshot.id))
            .transpose()?;
        self.snapshot.verify(library)?;
        if !self.ready() {
            return Err(invalid().into());
        }
        let mut patches = BTreeMap::<Uuid, Value>::new();
        let mut annotations = BTreeMap::new();
        for change in self.changes.iter().filter(|c| c.use_server == Some(true)) {
            if change.field == "notes" {
                annotations
                    .entry(change.id)
                    .or_insert_with(Vec::new)
                    .push(change);
                continue;
            }
            let valid = match change.field {
                "tag" => change
                    .value
                    .as_str()
                    .is_some_and(|s| quill_core::classification::TAGS.contains(&s)),
                "actor" if change.value.is_null() => true,
                _ => change.value.as_str().is_some_and(|s| !s.trim().is_empty()),
            };
            if !valid {
                return Err(invalid().into());
            }
            patches
                .entry(change.id)
                .or_insert_with(|| json!({"edit_source":"PWQ Server"}))[change.field] =
                change.value.clone();
        }
        let file = archive::package(&library.folder, self.snapshot.id).join("highlights.json");
        let highlights = if annotations.is_empty() {
            None
        } else {
            let mut values: Vec<store::Highlight> = store::read(&file)?.unwrap_or_default();
            let mut quotes = QuoteBudget::default();
            for (id, changes) in annotations {
                let selected = changes
                    .iter()
                    .filter_map(|c| c.mark)
                    .collect::<BTreeSet<_>>();
                let text = patches
                    .get(&id)
                    .and_then(|p| p["text"].as_str())
                    .unwrap_or(&self.snapshot.original[&id].text);
                // Resolve server offsets against the quoted server text. The
                // existing highlight reader relocates a unique quote or
                // leaves a missing/ambiguous quote unattached.
                patch_notes(
                    &mut values,
                    id,
                    changes.iter().map(|c| &c.value).filter(|v| !v.is_null()),
                    changes[0].note_source.as_deref().unwrap_or(text),
                    Some(&selected),
                    &mut quotes,
                )?;
            }
            // Include retained quotes so successive reviews cannot grow the
            // same file past the limit, even when each change fits on its own.
            let mut retained = QuoteBudget::default();
            for quote in values.iter().filter_map(|mark| mark.quote.as_deref()) {
                retained.charge(quote.len())?;
            }
            Some(values)
        };
        if !patches.is_empty() {
            let mut feed = Feed::open(library, self.snapshot.id)?;
            for (id, patch) in patches {
                if !feed.contains(id) {
                    feed.speech(&self.snapshot.original[&id], store::now())?;
                }
                feed.correct(id, patch)?;
            }
            feed.publish_due(store::now())?;
        }
        if let Some(highlights) = highlights {
            store::write(&file, &highlights)?;
        }
        engine.acknowledge(
            self.snapshot.id,
            self.version,
            Arc::unwrap_or_clone(std::mem::take(&mut self.baseline)),
        )
    }
}

impl Change {
    pub fn field_label(&self) -> &'static str {
        match self.field {
            "speaker" => "Speaker",
            "actor" => "Actor",
            "text" => "Transcript",
            "tag" => "Classification",
            _ => "Highlights",
        }
    }
}

/// Limits the UTF-8 quote bytes reconstructed from one server session.
pub(super) struct QuoteBudget(usize);

impl Default for QuoteBudget {
    fn default() -> Self {
        // Match the JSON response limit. A compact response can refer to
        // the same passage in many notes, so the wire limit alone is not enough.
        Self(64 * 1024 * 1024)
    }
}

impl QuoteBudget {
    fn charge(&mut self, bytes: usize) -> StorageResult<()> {
        self.0 = self.0.checked_sub(bytes).ok_or_else(invalid)?;
        Ok(())
    }
}

pub(super) fn merge_notes(
    values: &mut Vec<store::Highlight>,
    line: Uuid,
    notes: &Value,
    text: &str,
    quotes: &mut QuoteBudget,
) -> StorageResult<()> {
    patch_notes(
        values,
        line,
        notes.as_array().ok_or_else(invalid)?,
        text,
        None,
        quotes,
    )
}

fn patch_notes<'a>(
    values: &mut Vec<store::Highlight>,
    line: Uuid,
    notes: impl IntoIterator<Item = &'a Value>,
    text: &str,
    selected: Option<&BTreeSet<Uuid>>,
    quotes: &mut QuoteBudget,
) -> StorageResult<()> {
    let mut incoming = Vec::new();
    let units = text.encode_utf16().collect::<Vec<_>>();
    for item in notes {
        let data: quill_sync::Note = serde_json::from_value(item.clone())?;
        let id = Uuid::parse_str(&data.id)?;
        if data.colour > 10
            || values
                .iter()
                .any(|v| v.id == id && (v.line != line || v.local_only))
            || incoming.iter().any(|v: &store::Highlight| v.id == id)
        {
            return Err(invalid().into());
        }
        if item.get("start").is_some() != item.get("end").is_some()
            || item.get("start").is_some() && (!item["start"].is_u64() || !item["end"].is_u64())
        {
            return Err(invalid().into());
        }
        let (location, length, quote) =
            if let (Some(start), Some(end)) = (item["start"].as_u64(), item["end"].as_u64()) {
                let range = usize::try_from(start)?..usize::try_from(end)?;
                let slice = units.get(range.clone()).ok_or_else(invalid)?;
                let bytes = char::decode_utf16(slice.iter().copied())
                    .try_fold(0, |bytes, c| c.map(|c| bytes + c.len_utf8()))?;
                quotes.charge(bytes)?;
                let quote = String::from_utf16(slice)?;
                if quote.trim().is_empty() {
                    return Err(invalid().into());
                }
                (range.start, range.len(), Some(quote))
            } else if let Some(old) = values.iter().find(|v| v.id == id && v.line == line) {
                quotes.charge(old.quote.as_ref().map_or(0, String::len))?;
                (old.location, old.length, old.quote.clone())
            } else {
                if units.is_empty() {
                    return Err(invalid().into());
                }
                quotes.charge(text.len())?;
                (0, units.len(), Some(text.to_owned()))
            };
        let note = (quote.as_deref() != Some(&data.text)).then_some(data.text);
        incoming.push(store::Highlight {
            id,
            line,
            location,
            length,
            quote,
            note: values
                .iter()
                .find(|old| old.id == id)
                .and_then(|old| old.note.clone()),
            shared_note: note,
            local_only: false,
            colour: data.colour.checked_sub(1),
        });
    }
    // A remote deletion may remove the shared mark but never a private
    // annotation. Retain a detached copy without republishing the deletion.
    values.retain_mut(|old| {
        if old.local_only || old.line != line || selected.is_some_and(|ids| !ids.contains(&old.id))
        {
            return true;
        }
        if let Some(index) = incoming.iter().position(|h| h.id == old.id) {
            *old = incoming.remove(index);
            return true;
        }
        if old.note.is_none() {
            return false;
        }
        old.shared_note = None;
        old.local_only = true;
        true
    });
    values.extend(incoming);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_budget_counts_utf8_bytes_across_rows() -> StorageResult<()> {
        let mut quotes = QuoteBudget(7);
        let mut marks = Vec::new();
        merge_notes(
            &mut marks,
            Uuid::new_v4(),
            &json!([{"id": Uuid::new_v4(), "text": "Note", "colour": 0, "start": 1, "end": 3}]),
            "a🌱b",
            &mut quotes,
        )?;
        assert_eq!(marks[0].quote.as_deref(), Some("🌱"));
        assert_eq!((marks[0].location, marks[0].length), (1, 2));

        let line = Uuid::new_v4();
        let notes = json!([{"id": Uuid::new_v4(), "text": "Note", "colour": 0}]);
        assert!(merge_notes(&mut marks, line, &notes, "éé", &mut quotes).is_err());
        assert_eq!(marks.len(), 1);
        merge_notes(&mut marks, line, &notes, "éa", &mut quotes)?;
        assert_eq!(marks[1].quote.as_deref(), Some("éa"));
        assert_eq!((marks[1].location, marks[1].length), (0, 2));
        assert_eq!(marks[1].shared_note.as_deref(), Some("Note"));
        Ok(())
    }
}
