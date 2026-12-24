//! Transient session edit order. Only the ordinary append-only corrections
//! persist. No transcript copies or recording samples live in this stack.
use super::*;
use quill_core::revisions;

pub struct Revision {
    session: Uuid,
    line: Uuid,
    before: u64,
    after: u64,
    expected: u64,
}

impl Feed {
    pub(super) fn revision(&self, session: Uuid, line: Uuid) -> StorageResult<Revision> {
        let before = self
            .entries
            .iter()
            .rev()
            .find(|entry| entry.line_id == line)
            .and_then(|entry| entry.record["seq"].as_u64())
            .ok_or_else(changed)?;
        let after = self.entries.len() as u64 + 1;
        Ok(Revision {
            session,
            line,
            before,
            after,
            expected: after,
        })
    }
}

fn changed() -> io::Error {
    io::Error::other(crate::i18n::tr("This entry changed. Reopen its history."))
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
        // Interleaving sessions retains global edit order in All Sessions.
        // Branching in one session must leave the others' redo choices intact.
        self.undone.retain(|prev| prev.session != edit.session);
        let same = |prev: &Revision| prev.session == edit.session && prev.line == edit.line;
        if self
            .applied
            .iter()
            .rev()
            .find(|prev| same(prev))
            .is_some_and(|prev| prev.expected != edit.before)
        {
            // An untracked edit intervened. Do not roll back across it.
            self.applied.retain(|prev| !same(prev));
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
        let (session, id) = (edit.session, edit.line);
        let target = if redo { edit.after } else { edit.before };
        let rows = visible.selected_rows(Some(session), &BTreeSet::from([id]))?;
        let line = rows
            .first()
            .filter(|line| line.foundry.is_none())
            .ok_or_else(changed)?;
        let (current, restored) =
            revisions::restore_pair(&library.folder, session, id, target, edit.expected)?;
        if current.text != line.text
            || current.actor != line.actor
            || current.speaker != line.speaker
            || current.tag != line.tag
            || current.timing.2 != line.duration_ms
            || current.timing.1 != line.recording_offset.map(|s| (s * 1000.).round() as u64)
        {
            return Err(changed().into());
        }
        let action = if redo { "Redo" } else { "Undo" };
        let patch = restored.patch(&current, &format!("{action} #{target}"));
        let mut feed = Feed::open(library, session)?;
        let next = feed.revision(session, id)?;
        if next.before != edit.expected {
            return Err(changed().into());
        }
        feed.cursor = Some(feed.read_cursor()?);
        feed.correct(id, patch)?;
        feed.publish_due(now())?;
        // Each reversal has a new sequence. It becomes the freshness guard
        // for both directions on this entry, regardless of intervening rows.
        let mut moved = from.remove(index);
        moved.expected = next.after;
        if let Some(previous) = from
            .iter_mut()
            .rev()
            .find(|e| e.session == session && e.line == id)
        {
            previous.expected = next.after;
        }
        to.push(moved);
        Ok(Some((session, id)))
    }
}
