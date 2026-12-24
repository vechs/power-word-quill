use super::*;

impl Transcript {
    /// Replace one replayed session without sorting individual lines. Manual additions
    /// follow their anchor even when their timestamp would place them elsewhere.
    /// Return false to request a full replay for ambiguous cross-session ordering.
    pub(crate) fn replace_session(&mut self, id: Uuid, fresh: Self) -> bool {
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
        self.revisions.remove(&id);
        self.revisions.extend(fresh.revisions);
        self.binned.extend(fresh.binned);
        self.highlights.retain(|(session, _)| *session != id);
        self.highlights.extend(fresh.highlights);
        self.sessions.retain(|s| s.id != id);
        self.sessions.extend(fresh.sessions);
        self.sessions.sort_by_key(Session::sort_key);
        true
    }
}
