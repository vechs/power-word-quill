//! Shared GPUI shortcut registry. Use the same chords for key dispatch and
//! the searchable guide, including platform aliases and current preferences.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Help,
    Find,
    Replace,
    Next,
    Previous,
    Settings,
    Review,
    Follow,
    Jump,
    Assistant,
    Select,
}

#[derive(gpui::Action, Clone, Debug, PartialEq)]
#[action(namespace = power_word_quill, no_json)]
pub(super) struct Invoke(Command);

const COMMANDS: &[(Command, &str, &str, &str)] = &[
    (Command::Help, "Keyboard shortcuts", "cmd-/ f1", "ctrl-/ f1"),
    (Command::Find, "Find in transcript", "cmd-f", "ctrl-f"),
    (
        Command::Replace,
        "Find and Replace",
        "cmd-shift-f cmd-alt-f",
        "ctrl-shift-f ctrl-h",
    ),
    (Command::Next, "Next match", "cmd-g f3", "ctrl-g f3"),
    (
        Command::Previous,
        "Previous match",
        "cmd-shift-g shift-f3",
        "ctrl-shift-g shift-f3",
    ),
    (Command::Settings, "Settings", "cmd-,", "ctrl-,"),
    (
        Command::Review,
        "Review Queue",
        "cmd-shift-r",
        "ctrl-shift-r",
    ),
    (
        Command::Follow,
        "Toggle Follow live",
        "cmd-shift-l",
        "ctrl-shift-l",
    ),
    (
        Command::Jump,
        "Jump to playback position",
        "cmd-shift-j",
        "ctrl-shift-j",
    ),
    (
        Command::Assistant,
        "Toggle Assistant",
        "cmd-shift-a",
        "ctrl-shift-a",
    ),
    (
        Command::Select,
        "Start Multi-Select",
        "cmd-shift-m",
        "ctrl-shift-m",
    ),
];

fn chords(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

pub(crate) fn bind_shortcuts(app: &mut gpui::App) {
    for &(command, _, mac, other) in COMMANDS {
        app.bind_keys(
            chords(mac, other)
                .split_whitespace()
                .map(|key| gpui::KeyBinding::new(key, Invoke(command), Some("PowerWordQuill"))),
        );
    }
}

fn key_label(chord: &str) -> String {
    chord
        .split('-')
        .map(|piece| match piece {
            "cmd" => "Cmd".into(),
            "ctrl" => "Ctrl".into(),
            "shift" => "Shift".into(),
            "alt" => "Option".into(),
            other => other.to_uppercase(),
        })
        .collect::<Vec<String>>()
        .join("+")
}

pub(super) struct Guide {
    pub parent: Option<Box<Dialog>>,
    previous: Option<FocusHandle>,
    filter: Field,
    _changes: Subscription,
}

impl Desktop {
    pub(super) fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let previous = match &self.dialog {
            Some(Dialog::Shortcuts(guide)) => guide.previous.clone(),
            None => return,
            _ => None,
        };
        self.dismiss_dialog();
        let target = if self.dialog.is_some() {
            &self.dialog_scope.start
        } else if self.review_queue.is_some() {
            &self.review_scope.start
        } else {
            &self.focus
        };
        window.focus(previous.as_ref().unwrap_or(target), cx);
        cx.notify();
    }

    pub(super) fn show_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.dialog, Some(Dialog::Shortcuts(_))) {
            self.close_dialog(window, cx);
        } else {
            let previous = window.focused(cx);
            let filter = field("", cx);
            let changes = cx.subscribe(&filter, |_, _, _: &TextChanged, cx| cx.notify());
            window.focus(&filter.focus_handle(cx), cx);
            self.dialog = Some(Dialog::Shortcuts(Guide {
                parent: self.dialog.take().map(Box::new),
                previous,
                filter,
                _changes: changes,
            }));
        }
        cx.notify();
    }

    pub(super) fn shortcut_guide(&self, guide: &Guide, cx: &Context<Self>) -> Div {
        let query = guide
            .filter
            .read(cx)
            .as_str()
            .trim()
            .to_lowercase()
            .replace("command", "cmd")
            .replace("control", "ctrl");
        let panel = div().flex().flex_col().gap_1().child(input(
            "shortcut-query",
            &guide.filter,
            "Search commands or keys…",
        ));
        let mut rows = Vec::new();
        let mut add = |group: &'static str, title: &str, keys: &str| {
            if format!("{group} {title} {keys}")
                .to_lowercase()
                .contains(&query)
            {
                rows.push((group, title.to_owned(), keys.to_owned()));
            }
        };
        for &(command, title, mac, other) in COMMANDS {
            let mut keys = chords(mac, other)
                .split_whitespace()
                .map(key_label)
                .collect::<Vec<_>>()
                .join("   /   ");
            if !cfg!(target_os = "macos") && command == Command::Help {
                keys.insert_str(0, "Shift+/   /   ");
            }
            add("Workspace", title, &keys);
        }
        add(
            "Navigation",
            "Scroll a page",
            chords("Page Up / Down   ·   Fn+↑ / ↓", "Page Up / Page Down"),
        );
        add(
            "Navigation",
            "First / last entry",
            chords(
                "Home / End   ·   Cmd+↑ / ↓",
                "Home / End   ·   Ctrl+Home / End",
            ),
        );
        add("Navigation", "Next / previous control", "Tab / Shift+Tab");
        add("Navigation", "Close, cancel or clear search", "Esc");
        add("Navigation", "Back from a reference", "Backspace");
        add("Playback", "Play / pause", "Space");
        add(
            "Playback",
            &format!(
                "Back {}s / forward {}s",
                self.settings.playback_backward, self.settings.playback_forward
            ),
            "← / →",
        );
        add("Playback", "Previous / next entry", "Shift+← / →");
        add(
            "Editing",
            "Save transcript edit",
            if self.settings.shift_submits {
                "Shift+Enter"
            } else {
                "Enter"
            },
        );
        add(
            "Editing",
            "Insert a line break",
            if self.settings.shift_submits {
                "Enter"
            } else {
                "Shift+Enter"
            },
        );
        add(
            "Editing",
            "Next / previous match in Find",
            "Enter / Shift+Enter",
        );
        add("Editing", "Extend Multi-Select range", "Shift+Arrow");
        add(
            "Editing",
            "Send Assistant question",
            chords("Cmd+Enter", "Ctrl+Enter"),
        );
        add("Editing", "Select all text", chords("Cmd+A", "Ctrl+A"));
        add(
            "Editing",
            "Cut / copy / paste",
            chords("Cmd+X / C / V", "Ctrl+X / C / V"),
        );
        add("Editing", "Undo typing", chords("Cmd+Z", "Ctrl+Z"));
        add("Dropdowns", "Open / choose", "Enter");
        add(
            "Dropdowns",
            "Filter actors / shorten filter",
            "Type / Backspace",
        );
        add(
            "Dropdowns",
            "Navigate",
            "↑ / ↓   ·   Home / End   ·   Page Up / Down",
        );
        add("Dropdowns", "Session / move to Bin", "← / → then Enter");
        if rows.is_empty() {
            return panel.child(label("No matching shortcuts."));
        }
        let mut section = "";
        let mut list = div()
            .id(SharedString::from(format!("shortcut-list-{query}")))
            .h(px(322.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        for (group, title, keys) in rows {
            if section != group {
                section = group;
                list = list.child(label(group).text_color(color(ACCENT)).mt_2().flex_none());
            }
            list = list.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(title))
                    .child(
                        div()
                            .bg(color(BACKGROUND))
                            .text_size(px(12.))
                            .rounded_md()
                            .px_2()
                            .py(px(3.))
                            .child(keys),
                    ),
            );
        }
        panel.child(list)
    }

    pub(super) fn toggle_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant.open = !self.assistant.open;
        if self.assistant.open {
            window.focus(&self.assistant.prompt.focus_handle(cx), cx);
            self.assistant.refresh();
            self.poll_suggestions(cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        self.follow_live = !self.follow_live;
        self.timeline.follow_pending = self.follow_live;
        cx.notify();
    }

    pub(super) fn invoke(&mut self, action: &Invoke, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            return;
        }
        match action.0 {
            Command::Help => self.show_shortcuts(window, cx),
            Command::Next | Command::Previous
                if matches!(self.dialog, Some(Dialog::Replace(_))) =>
            {
                self.step_replacement(action.0 == Command::Previous, cx)
            }
            _ if self.dialog.is_some() || self.review_queue.is_some() => return,
            Command::Find => {
                self.page = Page::Transcript;
                self.search
                    .update(cx, |field, cx| field.focus_search(window, cx));
            }
            Command::Settings => self.open_settings(cx),
            Command::Assistant => self.toggle_assistant(window, cx),
            _ if self.page != Page::Transcript => return,
            Command::Next | Command::Previous => self.step_find(action.0 == Command::Previous, cx),
            Command::Replace => self.open_replace(window, cx),
            Command::Jump => self.jump_to_playback(cx),
            Command::Follow => self.toggle_follow(cx),
            Command::Review => self.open_review_queue(cx),
            Command::Select => self.start_selection(None, window, cx),
        }
        cx.notify();
    }

    pub(super) fn step_find(&mut self, previous: bool, cx: &mut Context<Self>) {
        if self.search.read(cx).as_str().trim().is_empty() {
            return;
        }
        self.sync_timeline(cx);
        let rows = &self.timeline.rows;
        if rows.is_empty() {
            return;
        }
        let current = self
            .find_result
            .and_then(|id| rows.iter().position(|r| r.id == id));
        let index = match (current, previous) {
            (None, false) => 0,
            (None, true) => rows.len() - 1,
            (Some(i), true) => (i + rows.len() - 1) % rows.len(),
            (Some(i), false) => (i + 1) % rows.len(),
        };
        self.follow_live = false;
        self.find_result = Some(rows[index].id);
        self.jump_target = self.find_result;
        cx.notify();
    }

    pub(super) fn navigate_list(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if m.alt || self.menu.is_some() {
            return false;
        }
        let question = !cfg!(target_os = "macos")
            && !m.control
            && !m.platform
            && ((m.shift && key == "/") || key == "?");
        if !question && !matches!(key, "home" | "end" | "pageup" | "pagedown" | "up" | "down") {
            return false;
        }
        if window.context_stack().iter().any(|k| k.contains("Input")) {
            return false;
        }
        if question {
            if !event.is_held {
                self.show_shortcuts(window, cx);
            }
            return true;
        }
        if self.dialog.is_some() || m.shift || self.page != Page::Transcript {
            return false;
        }
        let primary = if cfg!(target_os = "macos") {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        let unmodified = !m.platform && !m.control;
        let list = if self.review_queue.is_some() {
            &self.review_scroll
        } else {
            &self.transcript_scroll
        };
        match key {
            "home" if unmodified || primary => list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            }),
            "end" if unmodified || primary => list.scroll_to_end(),
            "up" if cfg!(target_os = "macos") && primary => list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            }),
            "down" if cfg!(target_os = "macos") && primary => list.scroll_to_end(),
            "pageup" | "pagedown" if unmodified => {
                let step = (list.viewport_bounds().size.height - px(32.)).max(px(1.));
                list.scroll_by(if key == "pageup" { -step } else { step });
            }
            _ => return false,
        }
        if self.review_queue.is_none() {
            self.follow_live = false;
            self.jump_target = None;
            self.timeline.follow_pending = false;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_chords_parse_and_do_not_collide() {
        for mac in [true, false] {
            let mut seen = BTreeSet::new();
            for &(_, _, a, b) in COMMANDS {
                for chord in (if mac { a } else { b }).split_whitespace() {
                    assert!(seen.insert(chord));
                    gpui::Keystroke::parse(chord).unwrap();
                }
            }
        }
    }
}
