//! Resolve turn commands against this frame's controls only. Hosts supply
//! geometry and a monotonic clock, never transcript indices or row IDs.
use super::*;

#[derive(Default)]
pub(super) struct Turns {
    pub(super) rows: Vec<(u32, Option<usize>)>,
    pub(super) chord: Option<(u32, f64, Value)>,
    field: Option<&'static str>,
    edge: Option<bool>,
}

impl Turns {
    pub(super) fn reset(&mut self, context_changed: bool) {
        self.rows.clear();
        if context_changed {
            self.chord = None;
            self.edge = None;
        }
    }

    pub(super) fn bind(&mut self, n: &mut Node) {
        if n.has("turn")
            && let Some(row) = n.children.first()
        {
            let edit = row
                .children
                .first()
                .into_iter()
                .flat_map(|head| &head.children)
                .find(|child| child.has("line-edit") && !child.disabled && !child.readonly)
                .and_then(|b| b.action.strip_prefix("s:edit:")?.parse::<usize>().ok());
            self.rows.push((row.id, edit));
        }
        if n.kind == "textinput" && self.field == Some(n.key.as_str()) {
            self.field = None;
            n.focused = true;
        }
    }

    pub(super) fn edge_focus(&mut self) -> Option<u32> {
        if self.edge.take()? {
            self.rows.first()
        } else {
            self.rows.last()
        }
        .map(|x| x.0)
    }
}

impl Controller {
    pub(super) fn turn_shortcut(&mut self, command: &'static str, anchor: u32, now: f64) -> bool {
        let Some(at) = self.turns.rows.iter().position(|(id, _)| *id == anchor) else {
            return false;
        };
        if self.app.tab != "Transcript" {
            return false;
        }
        if matches!(command, "next" | "previous") {
            let next = command == "next";
            if let Some(&(target, _)) =
                self.turns
                    .rows
                    .get(if next { at + 1 } else { at.wrapping_sub(1) })
            {
                self.search_focus = Some(target);
                return true;
            }
            let prefix = if next { "s:later:" } else { "s:earlier:" };
            if let Some(action) = self
                .bindings
                .values()
                .find(|b| b.action.starts_with(prefix))
                .map(|b| b.action.clone())
            {
                self.app.sessions_action(&action, "keyboard");
                return true;
            }
            let page = self.app.sessions.page();
            let Some(dest) = (if next {
                page.checked_add(1)
            } else {
                page.checked_sub(1)
            }) else {
                return false;
            };
            let action = format!("s:page:{dest}");
            if self.bindings.values().any(|b| b.action == action) {
                self.app.sessions_action(&action, "");
                self.turns.edge = Some(next);
                return true;
            }
            return false;
        }
        let Some(index) = self.turns.rows[at].1 else {
            return false;
        };
        if command == "tag" {
            self.turns.chord = Some((anchor, now, self.app.transcript["version"].clone()));
            return true;
        }
        let prefix = if self.app.demo || self.app.campaign_paused() {
            "edit"
        } else {
            "cascade"
        };
        let action = format!("s:{prefix}:{index}");
        if !self.bindings.values().any(|b| b.action == action) {
            return false;
        }
        self.app.sessions_action(&action, "");
        if matches!(self.app.modal.as_str(), "s:edit" | "s:cascade") {
            self.app.set("key", command);
            self.turns.field = Some(command);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> Controller {
        let mut c = Controller::start(json!({"demo":true,"auto":true,"slot":42}));
        c.view();
        c
    }

    #[test]
    fn keyboard_turns_focus_the_requested_field_and_skip_events() {
        let mut c = demo();
        let first = c.turns.rows[0].0;
        let second = c.turns.rows[1].0;
        assert!(c.shortcut_at("ArrowDown", first, 0.));
        assert_eq!(c.view().focus, second);
        assert!(c.shortcut_at("ArrowUp", second, 1.));
        assert_eq!(c.view().focus, first);
        assert!(!c.shortcut_at("s", 0, 2.));
        for (key, name) in [("s", "speaker"), ("a", "actor")] {
            let mut c = demo();
            assert!(c.shortcut_at(key, c.turns.rows[0].0, 0.));
            let id = c.view().focus;
            assert_eq!(c.bindings[&id].key, name);
            assert!(!c.shortcut_at("c", first, 1.));
        }
    }

    #[test]
    fn classification_expires_and_never_retargets() {
        let mut c = demo();
        let first = c.turns.rows[0].0;
        let second = c.turns.rows[1].0;
        let old = c.app.transcript["lines"].clone();
        assert!(c.shortcut_at("c", first, 0.));
        c.view();
        assert!(c.shortcut_at("2", second, 900.));
        assert_eq!(old, c.app.transcript["lines"]);
        assert!(c.shortcut_at("c", first, 1000.));
        assert!(!c.shortcut_at("6", first, 2001.));
        assert_eq!(old, c.app.transcript["lines"]);
        assert!(c.shortcut_at("c", first, 3000.));
        c.view();
        assert!(c.shortcut_at("2", first, 4000.));
        assert_eq!(c.app.sessions.changes[0]["tag"], "ooc");
    }
}
