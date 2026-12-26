//! Transient session edit order. Only the ordinary append-only corrections
//! persist. No transcript copies or recording samples live in this stack.
use super::*;
use quill_core::revisions;

pub struct Revision {
    session: Uuid,
    anchor: Uuid,
    changes: BTreeMap<Uuid, Change>,
}

struct Change {
    before: u64,
    after: u64,
    expected: u64,
}

impl Change {
    fn new(before: u64, after: u64) -> Self {
        Self {
            before,
            after,
            expected: after,
        }
    }
}

impl Feed {
    fn latest_seq(&self, line: Uuid) -> StorageResult<u64> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.line_id == line)
            .and_then(|entry| entry.record["seq"].as_u64())
            .ok_or_else(|| changed().into())
    }

    pub(super) fn revision(&self, session: Uuid, line: Uuid) -> StorageResult<Revision> {
        let change = Change::new(self.latest_seq(line)?, self.entries.len() as u64 + 1);
        Ok(Revision {
            session,
            anchor: line,
            changes: BTreeMap::from([(line, change)]),
        })
    }

    // Find all preceding sequences in one pass. Legacy lines may have had
    // their original speech journalled immediately before their correction.
    pub(super) fn turn_revision(
        &self,
        session: Uuid,
        anchor: Uuid,
        start: usize,
    ) -> StorageResult<Revision> {
        let mut changes = BTreeMap::new();
        for entry in &self.entries[start..] {
            if entry.line.is_none() {
                let seq = entry.record["seq"].as_u64().ok_or_else(changed)?;
                changes.insert(entry.line_id, Change::new(0, seq));
            }
        }
        let mut remaining = changes.len();
        for entry in self.entries.iter().rev() {
            if let Some(change) = changes.get_mut(&entry.line_id)
                && change.before == 0
            {
                let seq = entry.record["seq"].as_u64().ok_or_else(changed)?;
                if seq < change.after {
                    change.before = seq;
                    remaining -= 1;
                    if remaining == 0 {
                        break;
                    }
                }
            }
        }
        if !changes.contains_key(&anchor) || remaining != 0 {
            return Err(changed().into());
        }
        Ok(Revision {
            session,
            anchor,
            changes,
        })
    }
}

fn changed() -> io::Error {
    io::Error::other(crate::i18n::tr("This entry changed. Reopen its history."))
}

impl Library {
    /// Validate and append a History restore under the same session edit guard.
    ///
    /// # Errors
    /// Rejects missing, stale, binned and read-only rows and unsafe split or merge restores.
    pub fn restore_entry(
        &self,
        line: &Line,
        target: u64,
        expected: u64,
        action: &str,
    ) -> StorageResult<Revision> {
        let mut feed = Feed::open(self, line.session)?;
        let (current, restored) =
            revisions::restore_pair(&self.folder, line.session, line.id, target, expected)?;
        let revision = feed.revision(line.session, line.id)?;
        feed.correct(
            line.id,
            restored.patch(&current, &format!("{action} #{target}")),
        )?;
        feed.publish_due(now())?;
        Ok(revision)
    }
}

impl Revision {
    fn patches(&self, feed: &Feed, rows: &[Line], redo: bool) -> StorageResult<Vec<Value>> {
        if rows.len() != self.changes.len() || rows.iter().any(|line| line.foundry.is_some()) {
            return Err(changed().into());
        }
        if let [line] = rows {
            let edit = &self.changes[&line.id];
            let target = if redo { edit.after } else { edit.before };
            let (current, restored) = revisions::restore_pair(
                &feed.library.folder,
                self.session,
                line.id,
                target,
                edit.expected,
            )?;
            if current.text != line.text
                || current.actor != line.actor
                || current.speaker != line.speaker
                || current.tag != line.tag
                || current.timing.2 != line.duration_ms
                || current.timing.1 != line.recording_offset.map(|s| (s * 1000.).round() as u64)
                || feed.latest_seq(line.id)? != edit.expected
            {
                return Err(changed().into());
            }
            let action = if redo { "Redo" } else { "Undo" };
            return Ok(vec![
                restored.patch(&current, &format!("{action} #{target}")),
            ]);
        }

        // Cascades and grouped History restores change exactly one field. Reconstruct its original values
        // together instead of replaying the whole journal once per entry.
        let first = feed
            .entries
            .get(self.changes[&self.anchor].after as usize - 1)
            .filter(|entry| entry.line_id == self.anchor && entry.edit_group.is_some())
            .ok_or_else(changed)?;
        let field = ["tag", "actor", "speaker", "text"]
            .into_iter()
            .find(|field| first.record.get(*field).is_some())
            .ok_or_else(changed)?;
        let binned = read::<BTreeSet<Uuid>>(
            &feed
                .library
                .package(self.session)?
                .join("binned-entries.json"),
        )?
        .unwrap_or_default();
        let mut latest = BTreeMap::new();
        let mut prior = BTreeMap::new();
        for entry in &feed.entries {
            let id = entry.line_id;
            if let Some(change) = self.changes.get(&id) {
                let seq = entry.record["seq"].as_u64().ok_or_else(changed)?;
                latest.insert(id, seq);
                if seq <= change.before
                    && let Some(value) = entry.record.get(field)
                {
                    prior.insert(id, value);
                }
            }
        }
        let default_tag = json!("unclassified");
        let source = if redo { "Redo group" } else { "Undo group" };
        rows.iter()
            .map(|line| {
                let id = line.id;
                let change = &self.changes[&id];
                if binned.contains(&id) || latest.get(&id) != Some(&change.expected) {
                    return Err(changed().into());
                }
                let before = prior
                    .get(&id)
                    .copied()
                    .or_else(|| (field == "tag").then_some(&default_tag))
                    .ok_or_else(changed)?;
                let after = feed
                    .entries
                    .get(change.after as usize - 1)
                    .filter(|entry| entry.line_id == id && entry.edit_group == first.edit_group)
                    .and_then(|entry| entry.record.get(field))
                    .ok_or_else(changed)?;
                let (expected, target) = if redo {
                    (before, after)
                } else {
                    (after, before)
                };
                let visible = match field {
                    "actor" => line.actor.as_deref(),
                    "speaker" => Some(line.speaker.as_str()),
                    "text" => Some(line.text.as_str()),
                    _ => Some(line.tag.as_str()),
                };
                if visible != expected.as_str() {
                    return Err(changed().into());
                }
                Ok(json!({(field):target,"edit_source":source}))
            })
            .collect()
    }
}

#[derive(Default)]
pub struct RevisionStack {
    campaign: Option<Uuid>,
    applied: Vec<Revision>,
    undone: Vec<Revision>,
}

impl RevisionStack {
    pub fn record(&mut self, campaign: Uuid, edit: Revision) {
        if self.campaign != Some(campaign) {
            *self = Self {
                campaign: Some(campaign),
                ..Default::default()
            };
        }
        self.undone.retain(|prev| prev.session != edit.session);
        // Never undo across an untracked edit, or keep part of a stale group.
        let stale: BTreeSet<_> = edit
            .changes
            .iter()
            .filter_map(|(&id, change)| {
                self.applied
                    .iter()
                    .rev()
                    .filter(|prev| prev.session == edit.session)
                    .find_map(|prev| prev.changes.get(&id))
                    .filter(|prev| prev.expected != change.before)
                    .map(|_| id)
            })
            .collect();
        if !stale.is_empty() {
            self.applied.retain(|prev| {
                prev.session != edit.session || !prev.changes.keys().any(|id| stale.contains(id))
            });
        }
        self.applied.push(edit);
    }

    pub fn step(
        &mut self,
        campaign: Uuid,
        session: Option<Uuid>,
        library: &Library,
        visible: &Transcript,
        redo: bool,
    ) -> StorageResult<Option<(Uuid, Uuid)>> {
        if self.campaign != Some(campaign) {
            return Ok(None);
        }
        let (from, to) = if redo {
            (&mut self.undone, &mut self.applied)
        } else {
            (&mut self.applied, &mut self.undone)
        };
        let Some(index) = from
            .iter()
            .rposition(|edit| session.is_none_or(|id| id == edit.session))
        else {
            return Ok(None);
        };
        let edit = &from[index];
        let (session, anchor) = (edit.session, edit.anchor);
        let rows = visible.selected_rows(Some(session), &edit.changes.keys().copied().collect())?;
        let mut feed = Feed::open(library, session)?;
        let patches = edit.patches(&feed, &rows, redo)?;
        feed.cursor = Some(feed.read_cursor()?);
        let group = (rows.len() > 1).then(Uuid::new_v4);
        let first = feed.entries.len() as u64 + 1;
        for (line, patch) in rows.iter().zip(patches) {
            feed.correct_group(line.id, patch, group)?;
        }
        feed.publish_due(now())?;
        // Each reversal advances the guard for the nearest overlapping action
        // on each entry, including partial overlaps between two cascades.
        let mut moved = from.remove(index);
        for (line, seq) in rows.iter().zip(first..) {
            moved
                .changes
                .get_mut(&line.id)
                .expect("selected entry")
                .expected = seq;
            if let Some(previous) = from
                .iter_mut()
                .rev()
                .filter(|e| e.session == session)
                .find_map(|e| e.changes.get_mut(&line.id))
            {
                previous.expected = seq;
            }
        }
        to.push(moved);
        Ok(Some((session, anchor)))
    }
}
