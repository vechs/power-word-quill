use super::*;

impl Transcript {
    /// Replace one replayed session without sorting individual lines. Manual additions
    /// follow their anchor even when their timestamp would place them elsewhere.
    /// Return false to request a full replay for ambiguous cross-session ordering.
    pub(crate) fn replace_session(&mut self, id: Uuid, fresh: Self) -> bool {
        if self.pages.is_some() {
            return self.replace_directory(id, fresh);
        }
        if fresh.sessions.len() != 1
            || fresh.sessions[0].id != id
            || fresh.lines.iter().any(|line| line.session != id)
        {
            return false;
        }
        let first = self
            .lines
            .iter()
            .position(|line| line.session == id)
            .unwrap_or(self.lines.len());
        let end = self
            .lines
            .iter()
            .rposition(|line| line.session == id)
            .map_or(first, |i| i + 1);
        let old = &self.lines[first..end];
        let same_order = old
            .iter()
            .filter(|line| line.session == id)
            .map(|l| (l.id, l.time))
            .eq(fresh.lines.iter().map(|l| (l.id, l.time)));
        if !same_order {
            // Session merges and simultaneous recordings can interleave. Do not
            // splice through a different session or move rows across its boundary.
            if old.iter().any(|line| line.session != id)
                || fresh.lines.iter().any(|line| {
                    (first > 0 && self.lines[first - 1].time >= line.time)
                        || self
                            .lines
                            .get(end)
                            .is_some_and(|next| next.time <= line.time)
                })
            {
                return false;
            }
        }
        if fresh.sessions[0].merged_name.is_some()
            && fresh.lines.iter().any(|line| line.origin_line_id.is_none())
        {
            // Old merge packages infer copied IDs from the original sessions.
            return false;
        }
        for line in old.iter().filter(|line| line.session == id) {
            self.binned.remove(&line.id);
            for child in &line.absorbed_ids {
                self.binned.remove(child);
            }
        }
        if same_order {
            for (line, replacement) in self.lines[first..end]
                .iter_mut()
                .filter(|line| line.session == id)
                .zip(fresh.lines)
            {
                *line = replacement;
            }
        } else {
            self.lines.splice(first..end, fresh.lines);
        }
        self.replace_metadata(
            id,
            fresh.revisions,
            fresh.binned,
            fresh.highlights,
            fresh.sessions,
        );
        true
    }

    fn replace_directory(&mut self, id: Uuid, fresh: Self) -> bool {
        if fresh.sessions.len() != 1
            || fresh.sessions[0].id != id
            || fresh.pages.is_none()
            || fresh.directory().iter().any(|h| {
                h.session != id
                    || (fresh.sessions[0].merged_name.is_some() && h.origin_line_id.is_none())
            })
        {
            return false;
        }
        let dir = self.directory();
        let first = dir
            .iter()
            .position(|l| l.session == id)
            .unwrap_or(dir.len());
        let end = dir
            .iter()
            .rposition(|l| l.session == id)
            .map_or(first, |i| i + 1);
        let old = &dir[first..end];
        let incoming = fresh.directory();
        let same = old
            .iter()
            .filter(|l| l.session == id)
            .map(|l| (l.id, l.time))
            .eq(incoming.iter().map(|l| (l.id, l.time)));
        if !same
            && (old.iter().any(|l| l.session != id)
                || incoming.iter().any(|l| {
                    (first > 0 && dir[first - 1].time >= l.time)
                        || dir.get(end).is_some_and(|n| n.time <= l.time)
                }))
        {
            return false;
        }
        let pages = self.pages.as_mut().expect("paged timeline");
        pages.clear();
        let dir = std::sync::Arc::make_mut(&mut pages.directory);
        for h in dir[first..end].iter().filter(|h| h.session == id) {
            pages.speakers.remove(&h.id);
            self.binned.remove(&h.id);
            for child in &h.absorbed_ids {
                self.binned.remove(child);
            }
        }
        if same {
            for (slot, h) in dir[first..end]
                .iter_mut()
                .filter(|l| l.session == id)
                .zip(incoming)
            {
                slot.clone_from(h);
            }
        } else {
            dir.splice(first..end, incoming.iter().cloned());
        }
        if let Some(next) = fresh.pages {
            pages.speakers.extend(next.speakers);
            if dir.last().is_some_and(|l| l.session == id) {
                pages.tail = next.tail;
            }
        }
        self.lines.retain(|l| l.session != id);
        self.replace_metadata(
            id,
            fresh.revisions,
            fresh.binned,
            fresh.highlights,
            fresh.sessions,
        );
        true
    }

    fn replace_metadata(
        &mut self,
        id: Uuid,
        revisions: std::collections::HashMap<Uuid, String>,
        binned: BTreeSet<Uuid>,
        highlights: Vec<(Uuid, Highlight)>,
        sessions: Vec<Session>,
    ) {
        self.revisions.remove(&id);
        self.revisions.extend(revisions);
        self.binned.extend(binned);
        self.highlights.retain(|(session, _)| *session != id);
        self.highlights.extend(highlights);
        self.sessions.retain(|s| s.id != id);
        self.sessions.extend(sessions);
        self.sessions.sort_by_key(Session::sort_key);
    }
}
