//! Block commands follow the filtered virtual list, independently of playback.
//! The directory contains turn boundaries even for evicted pages.
use super::*;
use gpui::{Bounds, Pixels, point};
use quill_core::classification::TAGS;
use std::cell::RefCell;
use timeline::Row;

struct Anchor {
    menu: Menu,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(Default)]
pub(in crate::ui) struct BlockKeys {
    pub(super) prefix: Option<Prefix>,
    aligned: Option<Uuid>,
    // Keep only this frame's anchors. The picker itself measures its trigger.
    anchors: RefCell<Vec<Anchor>>,
}

impl BlockKeys {
    pub(in crate::ui) fn begin_frame(&mut self) {
        self.anchors.get_mut().clear();
    }

    pub(in crate::ui) fn cancel_prefix(&mut self) {
        self.prefix = None;
    }

    pub(in crate::ui) fn measure(&self, menu: &Menu, bounds: &Rc<Cell<Bounds<Pixels>>>) {
        if matches!(menu, Menu::Speaker(_) | Menu::Actor(_)) {
            self.anchors.borrow_mut().push(Anchor {
                menu: menu.clone(),
                bounds: Rc::clone(bounds),
            });
        }
    }

    fn anchor(&self, menu: &Menu, viewport: Bounds<Pixels>) -> Bounds<Pixels> {
        if let Some(bounds) = self
            .anchors
            .borrow()
            .iter()
            .rev()
            .filter(|a| a.menu == *menu)
            .map(|a| a.bounds.get())
            .find(|r| r.bottom() > viewport.top() && r.top() < viewport.bottom())
        {
            return bounds;
        }
        // The viewport can start deep inside a turn with its header offscreen.
        // Keep that block's picker at the corresponding edge of the viewport.
        let x = if matches!(menu, Menu::Actor(_)) {
            (viewport.right() - px(250.)).max(viewport.left())
        } else {
            viewport.left() + px(28.)
        };
        Bounds::new(point(x, viewport.top()), Default::default())
    }
}

pub(super) struct Prefix {
    pub(super) id: Uuid,
    started: Instant,
}

impl Prefix {
    pub(super) fn finish(
        &self,
        key: &Keystroke,
        now: Instant,
        current: Option<Uuid>,
    ) -> Option<&'static str> {
        let m = key.modifiers;
        if current != Some(self.id)
            || now.duration_since(self.started) > Duration::from_secs(1)
            || m.control
            || m.alt
            || m.platform
            || m.function
        {
            return None;
        }
        // GPUI normally reports keypad digits as ordinary characters. Accept
        // named keypad keys too when a backend provides no printable text.
        let key = key.key_char.as_deref().unwrap_or(&key.key);
        let digit = key
            .strip_prefix("kp_")
            .or_else(|| key.strip_prefix("numpad"))
            .unwrap_or(key);
        match digit.as_bytes() {
            [n @ b'1'..=b'6'] => Some(TAGS[usize::from(*n - b'1')]),
            _ => None,
        }
    }
}

fn block_start(rows: &[Row], top: usize) -> Option<usize> {
    rows.get(..=top)?.iter().rposition(|row| row.first)
}

fn neighbour(
    rows: &[Row],
    top: usize,
    forward: bool,
    speech: impl Fn(&Row) -> bool,
) -> Option<usize> {
    let start = block_start(rows, top)?;
    let eligible = |row: &Row| row.first && speech(row);
    if forward {
        rows[top + 1..]
            .iter()
            .position(eligible)
            .map(|n| n + top + 1)
    } else {
        rows[..start].iter().rposition(eligible)
    }
}

impl Desktop {
    fn is_speech_row(&self, row: &Row) -> bool {
        self.transcript
            .as_ref()
            .and_then(|data| data.header(row.index))
            .is_some_and(|h| h.id == row.id && !h.foundry)
    }

    pub(super) fn top_block(&self) -> Option<Uuid> {
        let rows = &self.timeline.rows;
        let top = self.transcript_scroll.logical_scroll_top().item_ix;
        let mut index = block_start(rows, top)?;
        if !self.is_speech_row(&rows[index]) {
            index = neighbour(rows, top, true, |row| self.is_speech_row(row))?;
            if self.transcript_scroll.item_is_below_viewport(index) != Some(false) {
                return None;
            }
        }
        Some(rows[index].id)
    }

    fn hold_position(&mut self) {
        self.follow_live = false;
        self.jump_target = None;
        self.timeline.follow_pending = false;
    }

    pub(super) fn step_block(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let top = self.transcript_scroll.logical_scroll_top().item_ix;
        let Some(index) = neighbour(&self.timeline.rows, top, forward, |row| {
            self.is_speech_row(row)
        }) else {
            return;
        };
        self.hold_position();
        self.block_keys.aligned = Some(self.timeline.rows[index].id);
        self.transcript_scroll.scroll_to(gpui::ListOffset {
            item_ix: index,
            offset_in_item: px(0.),
        });
        window.focus(&self.focus, cx);
    }

    // GPUI backfills short lists from above. Give only an explicit block jump
    // enough room to align the last few speakers with the top of the viewport.
    pub(in crate::ui) fn block_padding(&self) -> Pixels {
        let top = self.transcript_scroll.logical_scroll_top().item_ix;
        if !self.follow_live
            && self
                .block_keys
                .aligned
                .is_some_and(|id| self.timeline.rows.get(top).is_some_and(|row| row.id == id))
        {
            (self.transcript_scroll.viewport_bounds().size.height - px(self.timeline.targets.row()))
                .max(px(0.))
        } else {
            px(0.)
        }
    }

    pub(super) fn edit_block(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.top_block() else { return };
        self.hold_position();
        let menu = match command {
            Command::Classify => {
                self.block_keys.prefix = Some(Prefix {
                    id,
                    started: Instant::now(),
                });
                return;
            }
            Command::Speaker => Menu::Speaker(id),
            Command::Actor => Menu::Actor(id),
            _ => unreachable!(),
        };
        let anchor = self
            .block_keys
            .anchor(&menu, self.transcript_scroll.viewport_bounds());
        self.open_picker(menu, anchor, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_follow_visible_pickers_and_clip_to_the_viewport_when_headers_scroll_away() {
        let mut keys = BlockKeys::default();
        let id = Uuid::new_v4();
        let bounds = Bounds::new(point(px(650.), px(164.)), gpui::size(px(90.), px(22.)));
        let viewport = Bounds::new(point(px(80.), px(100.)), gpui::size(px(800.), px(400.)));
        let trigger = Rc::new(Cell::new(bounds));
        keys.measure(&Menu::Actor(id), &trigger);
        assert_eq!(keys.anchor(&Menu::Actor(id), viewport), bounds);
        let left = keys.anchor(&Menu::Speaker(id), viewport);
        assert_eq!(left.top(), viewport.top());
        trigger.set(Bounds::default());
        let right = keys.anchor(&Menu::Actor(id), viewport);
        assert_eq!(right.top(), viewport.top());
        assert!(right.left() > left.left());
        keys.begin_frame();
        trigger.set(bounds);
        assert_eq!(keys.anchor(&Menu::Actor(id), viewport), right);
    }

    #[test]
    fn jump_uses_filtered_turns_and_skips_events_even_from_partial_blocks() {
        let rows = [true, false, true, true, false, true]
            .into_iter()
            .enumerate()
            .map(|(index, first)| Row {
                first,
                index,
                id: Uuid::new_v4(),
                last: false,
                date: false,
            })
            .collect::<Vec<_>>();
        let speech = |row: &Row| row.index != 2;
        assert_eq!(block_start(&rows, 4), Some(3));
        assert_eq!(neighbour(&rows, 1, true, speech), Some(3));
        assert_eq!(neighbour(&rows, 4, false, speech), Some(0));
        assert_eq!(neighbour(&rows, 3, true, speech), Some(5));
        assert_eq!(neighbour(&rows, 5, true, speech), None);
        assert_eq!(neighbour(&rows, 0, false, speech), None);
        assert_eq!(neighbour(&[], 0, true, speech), None);
    }

    #[test]
    fn classification_accepts_printable_and_keypad_digits_only_for_the_original_block() {
        let now = Instant::now();
        let id = Uuid::new_v4();
        let prefix = Prefix { id, started: now };
        for (i, tag) in TAGS.iter().enumerate() {
            for label in ["", "numpad", "kp_"] {
                let key = Keystroke {
                    key: format!("{label}{}", i + 1),
                    ..Default::default()
                };
                assert_eq!(prefix.finish(&key, now, Some(id)), Some(*tag));
            }
        }
        let digit = Keystroke {
            key: "keypad".into(),
            key_char: Some("4".into()),
            ..Default::default()
        };
        assert_eq!(
            prefix.finish(&digit, now + Duration::from_millis(999), Some(id)),
            Some("rules")
        );
        assert_eq!(
            prefix.finish(&digit, now + Duration::from_millis(1001), Some(id)),
            None
        );
        assert_eq!(prefix.finish(&digit, now, Some(Uuid::new_v4())), None);
        assert_eq!(prefix.finish(&digit, now, None), None);
        for key in ["0", "7", "ctrl-4", "tab", "f1"] {
            assert_eq!(
                prefix.finish(&Keystroke::parse(key).expect("key"), now, Some(id)),
                None
            );
        }
    }
}
