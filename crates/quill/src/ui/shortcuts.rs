//! The shortcut guide, settings draft and active key handler resolve the same
//! registry. Only overrides are persisted. Global registrations end with recording. No global bindings survive
//! a reset, and GPUI Kit retains its own editing and focus commands.
use super::*;
use crate::i18n::tr;
use gpui::{Keystroke, OperatingSystem};
mod blocks;
pub(super) mod global;
pub(super) use blocks::BlockKeys;

struct Binding {
    command: Command,
    id: &'static str,
    group: &'static str,
    title: &'static str,
    mac: &'static str,
    other: &'static str,
}

// Variant names are stable preference keys, independent of translated titles.
macro_rules! shortcuts {
    ($($group:literal { $($command:ident: $title:literal, $mac:literal, $other:literal;)* })*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Command { $($($command,)*)* }
        const COMMANDS: &[Binding] = &[
            $($(Binding {
                command: Command::$command,
                id: stringify!($command),
                group: $group,
                title: $title,
                mac: $mac,
                other: $other,
            },)*)*
        ];
    };
}

shortcuts! {
    "Workspace" {
        Help: "Keyboard shortcuts", "cmd-/ f1", "shift-/ ctrl-/ f1";
        Find: "Find in transcript", "cmd-f", "ctrl-f";
        Replace: "Find and Replace", "cmd-shift-f alt-cmd-f", "ctrl-shift-f ctrl-h";
        Next: "Next match", "cmd-g f3", "ctrl-g f3";
        Previous: "Previous match", "cmd-shift-g shift-f3", "ctrl-shift-g shift-f3";
        Settings: "Settings", "cmd-,", "ctrl-,";
        Review: "Review Queue", "cmd-shift-r", "ctrl-shift-r";
        Follow: "Toggle Follow live", "cmd-shift-l", "ctrl-shift-l";
        Speaker: "Change speaker", "s", "s";
        Actor: "Change actor", "a", "a";
        Classify: "Classify block (then 1–6)", "c", "c";
        Split: "Split at playhead (waveform editor)", "s", "s";
        EditClip: "Edit selected clip", "e", "e";
        Merge: "Merge", "m", "m";
        Jump: "Jump to playback position", "j cmd-shift-j", "j ctrl-shift-j";
        Assistant: "Toggle Assistant", "cmd-shift-a", "ctrl-shift-a";
        Highlight: "Highlight selection", "h", "h";
        PrivateHighlight: "Highlight privately", "shift-h", "shift-h";
        Select: "Start Multi-Select", "cmd-shift-m", "ctrl-shift-m";
        SessionsTab: "Sessions", "cmd-1", "ctrl-1";
        NotebookTab: "Notebook", "cmd-2", "ctrl-2";
        KnowledgeTab: "Knowledge", "cmd-3", "ctrl-3";
        FoundryTab: "Foundry", "cmd-4", "ctrl-4";
        WizardTab: "Campaign wizard", "cmd-5", "ctrl-5";
        CampaignSearch: "Search campaign", "cmd-k", "ctrl-k";
    }
    "Global while recording" {
        MarkScene: "Mark scene", "", "";
        MarkHighlight: "Highlight", "", "";
        MarkReview: "Review later", "", "";
        CycleActor: "Next GM actor", "", "";
        ClearActor: "Clear GM actor", "", "";
        PauseRecording: "Pause", "", "";
        ResumeRecording: "Resume", "", "";
    }
    "Navigation" {
        PreviousBlock: "Previous speaker block", "up", "up";
        NextBlock: "Next speaker block", "down", "down";
        PageUp: "Scroll up a page", "pageup", "pageup";
        PageDown: "Scroll down a page", "pagedown", "pagedown";
        First: "First entry", "home cmd-up cmd-home", "home ctrl-home";
        Last: "Last entry", "end cmd-down cmd-end", "end ctrl-end";
    }
    "Playback" {
        Play: "Play / pause", "space", "space";
        Backward: "Skip back", "left", "left";
        Forward: "Skip forward", "right", "right";
        StepBack: "Previous entry", "shift-left shift-up", "shift-left shift-up";
        StepForward: "Next entry", "shift-right shift-down", "shift-right shift-down";
        Slower: "Slow down", "[", "[";
        Faster: "Speed up", "]", "]";
        Normal: "Normal speed", "=", "=";
    }
}

impl Command {
    fn tab(self) -> Option<Workspace> {
        match self {
            Self::SessionsTab => Some(Workspace::Sessions),
            Self::NotebookTab => Some(Workspace::Notebook),
            Self::KnowledgeTab => Some(Workspace::Knowledge),
            Self::FoundryTab => Some(Workspace::Foundry),
            Self::WizardTab => Some(Workspace::Wizard),
            _ => None,
        }
    }

    // These bindings are mutually exclusive, including after reassignment.
    fn available(self, waveform: bool) -> bool {
        match self {
            Self::Split => waveform,
            Self::Speaker => !waveform,
            _ => true,
        }
    }

    fn overlaps(self, other: Self) -> bool {
        [false, true]
            .into_iter()
            .any(|wave| self.available(wave) && other.available(wave))
    }
}

fn chords(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

impl Binding {
    fn defaults(&self) -> &'static str {
        chords(self.mac, self.other)
    }

    fn assigned<'a>(&self, settings: &'a Settings) -> &'a str {
        settings
            .hotkeys
            .get(self.id)
            .map(String::as_str)
            .unwrap_or_else(|| self.defaults())
    }

    // The existing preference contains space-separated chords. Keep empty
    // positions so clearing a primary shortcut never promotes its alternate.
    fn slot<'a>(&self, settings: &'a Settings, slot: usize) -> &'a str {
        self.assigned(settings)
            .split(' ')
            .nth(slot)
            .unwrap_or_default()
    }

    fn default_slot(&self, slot: usize) -> &'static str {
        self.defaults().split(' ').nth(slot).unwrap_or_default()
    }

    // Both views reserve a primary and an alternate, including cleared keys.
    fn slot_count(&self, settings: &Settings) -> usize {
        self.defaults()
            .split(' ')
            .count()
            .max(self.assigned(settings).split(' ').count())
            .max(2)
    }

    fn labels(&self, settings: &Settings) -> Vec<String> {
        (0..self.slot_count(settings))
            .map(|slot| slot_label(self.slot(settings, slot)))
            .collect()
    }

    fn set(&self, draft: &mut Settings, slot: usize, key: Option<&str>) -> Result<(), String> {
        let chord = key.unwrap_or_else(|| self.default_slot(slot));
        if self.command.global().is_some() && !chord.is_empty() && global::letter(chord).is_none() {
            return Err(tr(global::HINT).to_owned());
        }
        let mut keys: Vec<_> = self.assigned(draft).split(' ').collect();
        if !chord.is_empty()
            && let Some(used) = COMMANDS.iter().find(|b| {
                self.command.overlaps(b.command)
                    && b.assigned(draft)
                        .split(' ')
                        .enumerate()
                        .any(|(i, k)| (b.id != self.id || i != slot) && k == chord)
            })
        {
            return Err(format!(
                "{} · {} · {}",
                tr("Already assigned"),
                key_label(chord),
                tr(used.title)
            ));
        }
        if keys.len() <= slot {
            keys.resize(slot + 1, "");
        }
        keys[slot] = chord;
        while keys.last() == Some(&"") {
            keys.pop();
        }
        let proposed = keys.join(" ");
        if proposed == self.defaults() {
            draft.hotkeys.remove(self.id);
        } else {
            draft.hotkeys.insert(self.id.into(), proposed);
        }
        Ok(())
    }
}

fn slot_label(chord: &str) -> String {
    if chord.is_empty() {
        tr("Unassigned").to_owned()
    } else {
        key_label(chord)
    }
}

fn key_label(chord: &str) -> String {
    let mut parts = Vec::new();
    let mut key = chord;
    while let Some((modifier, rest)) = key.split_once('-') {
        if modifier.is_empty() {
            break;
        }
        parts.push(
            match modifier {
                "cmd" => "Cmd",
                "ctrl" => "Ctrl",
                "shift" => "Shift",
                "alt" => chords("Option", "Alt"),
                "win" => "Win",
                "super" => "Super",
                _ => "Fn",
            }
            .to_string(),
        );
        key = rest;
    }
    parts.push(match key {
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "space" => tr("Space").into(),
        "pageup" => tr("Page Up").into(),
        "pagedown" => tr("Page Down").into(),
        "home" => tr("Home").into(),
        "end" => tr("End").into(),
        _ => key.to_uppercase(),
    });
    parts.join("+")
}

const OS: OperatingSystem = if cfg!(target_os = "macos") {
    OperatingSystem::Mac
} else if cfg!(windows) {
    OperatingSystem::Windows
} else {
    OperatingSystem::Linux
};

fn normalize(key: &Keystroke) -> String {
    // Layouts may report Shift+/ as '?' with or without the Shift flag.
    if key.key == "?" && !key.modifiers.control && !key.modifiers.platform && !key.modifiers.alt {
        return "shift-/".into();
    }
    if key.modifiers.function && matches!(key.key.as_str(), "pageup" | "pagedown" | "home" | "end")
    {
        let mut key = key.clone();
        key.modifiers.function = false;
        return key.unparse(OS);
    }
    key.unparse(OS)
}

fn resolve(settings: &Settings, chord: &str, waveform: bool) -> Option<&'static Binding> {
    // An existing user binding takes precedence over defaults added by an update.
    COMMANDS
        .iter()
        .filter(|binding| {
            binding.command.available(waveform)
                && binding
                    .assigned(settings)
                    .split_whitespace()
                    .any(|s| s == chord)
        })
        .max_by_key(|binding| {
            settings.hotkeys.contains_key(binding.id)
                && !binding.defaults().split_whitespace().any(|s| s == chord)
        })
}

// Build hints only on hover. A removed primary may still have an alternate,
// and a shortcut saved before an upgrade can shadow a new default.
pub(super) fn workspace_hint(settings: &Settings, tab: Option<Workspace>, caption: &str) -> String {
    let key = COMMANDS
        .iter()
        .find(|b| match tab {
            Some(target) => b.command.tab() == Some(target),
            None => b.command == Command::CampaignSearch,
        })
        .and_then(|b| {
            b.assigned(settings).split_whitespace().find(|key| {
                resolve(settings, key, false).is_some_and(|actual| actual.command == b.command)
            })
        });
    match key {
        Some(key) => format!("{caption} · {}", key_label(key)),
        None => caption.into(),
    }
}

fn history_direction(chord: &str) -> Option<bool> {
    if chord == chords("cmd-z", "ctrl-z") {
        Some(false)
    } else if chord == chords("cmd-shift-z", "ctrl-shift-z")
        || (!cfg!(target_os = "macos") && chord == "ctrl-y")
    {
        Some(true)
    } else {
        None
    }
}

fn reserved(key: &Keystroke, chord: &str) -> bool {
    matches!(
        key.key.as_str(),
        "" | "tab" | "enter" | "escape" | "backspace" | "delete"
    ) || key.key.contains(char::is_whitespace)
        || matches!(
            chord,
            "cmd-q"
                | "cmd-w"
                | "alt-f4"
                | "cmd-a"
                | "cmd-c"
                | "cmd-x"
                | "cmd-v"
                | "cmd-z"
                | "cmd-shift-z"
                | "ctrl-a"
                | "ctrl-c"
                | "ctrl-x"
                | "ctrl-v"
                | "ctrl-z"
                | "ctrl-shift-z"
                | "ctrl-y"
        )
}

#[derive(Default)]
pub(super) struct Recorder {
    active: Option<(usize, usize)>,
    error: Option<(usize, String)>,
}

impl Recorder {
    fn apply(
        &mut self,
        (index, slot): (usize, usize),
        draft: &mut Settings,
        result: Result<Option<&str>, String>,
    ) {
        self.active = None;
        self.error = result
            .and_then(|key| COMMANDS[index].set(draft, slot, key))
            .err()
            .map(|error| (index, error));
    }
}

fn hotkey_row() -> Div {
    div().flex().flex_none().items_center().gap_2()
}

fn hotkey_column() -> Div {
    div().min_w_0().flex_1().whitespace_normal()
}

const RESET_WIDTH: f32 = 23.;

fn hotkey_group(title: &'static str, editable: bool) -> Div {
    let heading = |title| {
        hotkey_column()
            .flex()
            .gap_1()
            .child(label(title).flex_1().text_center().whitespace_normal())
            .when(editable, |cell| {
                cell.child(div().flex_none().w(px(RESET_WIDTH)))
            })
    };
    setting_group(
        hotkey_row()
            .child(hotkey_column().child(title))
            .child(heading(tr("Primary Hotkey")))
            .child(heading(tr("Alternate Hotkey"))),
    )
}

fn guide_matches(query: &str, heading: &str, title: &str, keys: &[String]) -> bool {
    if query.is_empty() {
        return true;
    }
    let row = format!("{heading} {title} {}", keys.join(" ")).to_lowercase();
    // Match literal command names before interpreting "control" as Ctrl.
    row.contains(query)
        || (query.contains("command") || query.contains("control"))
            && row.contains(&query.replace("command", "cmd").replace("control", "ctrl"))
}

fn guide_slot(key: String) -> Div {
    let empty = key == tr("Unassigned");
    div()
        .rounded_md()
        .text_size(ui_px(12.))
        .text_center()
        .whitespace_normal()
        .px_2()
        .py(px(3.))
        .bg(color(PANEL))
        .when(empty, |slot| slot.text_color(color(MUTED)))
        .child(key)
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
            Some(Dialog::About(about)) => about.previous.clone(),
            None => return,
            _ => None,
        };
        self.dismiss_dialog();
        let target = if self.dialog.is_some() {
            &self.dialog_scope.start
        } else if self.review_visible() {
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
        let query = guide.filter.read(cx).as_str().trim().to_lowercase();
        let panel = div().flex().flex_col().gap_1().child(input(
            "shortcut-query",
            &guide.filter,
            tr("Search commands or keys…"),
        ));
        let mut groups: Vec<(&str, Vec<Div>)> = Vec::new();
        let mut add_keys = |group: &'static str, title: String, keys: Vec<String>| {
            let heading = tr(group);
            if !guide_matches(&query, heading, &title, &keys) {
                return;
            }
            let mut slots = keys.into_iter().map(guide_slot);
            let row = hotkey_row()
                .child(hotkey_column().child(title))
                .child(hotkey_column().children(slots.next()))
                .child(hotkey_column().flex().flex_col().gap_1().children(slots));
            if let Some((_, rows)) = groups.iter_mut().find(|(name, _)| *name == group) {
                rows.push(row);
            } else {
                groups.push((group, vec![row]));
            }
        };
        for binding in COMMANDS {
            let duration = match binding.command {
                Command::Backward => Some(self.settings.playback_backward),
                Command::Forward => Some(self.settings.playback_forward),
                _ => None,
            };
            let mut title = tr(binding.title).to_owned();
            if let Some(seconds) = duration {
                title.push_str(&format!(" · {seconds}s"));
            }
            if binding.command == Command::Classify {
                for (i, tag) in quill_core::classification::TAGS.iter().enumerate() {
                    title.push_str(&format!(" · {} {}", i + 1, tags::name(tag)));
                }
            }
            add_keys(binding.group, title, binding.labels(&self.settings));
        }
        // Fixed controls have no editable slots. Keep distinct actions on their
        // own rows so, for example, Shift+Tab is never an alias for Tab.
        let mut add = |group, title: &str, keys: &[&str]| {
            add_keys(
                group,
                tr(title).to_owned(),
                keys.iter().map(|key| (*key).to_owned()).collect(),
            );
        };
        add("Navigation", "Next control", &["Tab"]);
        add("Navigation", "Previous control", &["Shift+Tab"]);
        add("Navigation", "Close, cancel or clear search", &["Esc"]);
        add("Navigation", "Back from a reference", &["Backspace"]);
        let (submit, newline) = if self.settings.shift_submits {
            ("Shift+Enter", "Enter")
        } else {
            ("Enter", "Shift+Enter")
        };
        add("Editing", "Save transcript edit", &[submit]);
        add("Editing", "Insert a line break", &[newline]);
        add("Editing", "Next match in Find", &["Enter"]);
        add("Editing", "Previous match in Find", &["Shift+Enter"]);
        add("Editing", "Extend Multi-Select range", &["Shift+Arrow"]);
        add(
            "Editing",
            "Send Assistant question",
            &[chords("Cmd+Enter", "Ctrl+Enter")],
        );
        add("Editing", "Select all text", &[chords("Cmd+A", "Ctrl+A")]);
        add("Editing", "Cut", &[chords("Cmd+X", "Ctrl+X")]);
        add("Editing", "Copy", &[chords("Cmd+C", "Ctrl+C")]);
        add("Editing", "Paste", &[chords("Cmd+V", "Ctrl+V")]);
        for group in ["Editing", "In-person table"] {
            add(group, "Undo", &[chords("Cmd+Z", "Ctrl+Z")]);
            add(
                group,
                "Redo",
                if cfg!(target_os = "macos") {
                    &["Cmd+Shift+Z"]
                } else {
                    &["Ctrl+Shift+Z", "Ctrl+Y"]
                },
            );
        }
        add("Editing", "Undo typing", &[chords("Cmd+Z", "Ctrl+Z")]);
        add("Dropdowns", "Open / choose", &["Enter"]);
        add("Dropdowns", "Filter actors", &[tr("Type")]);
        add("Dropdowns", "Shorten filter", &["Backspace"]);
        add("Dropdowns", "Previous option", &["↑"]);
        add("Dropdowns", "Next option", &["↓"]);
        add("Dropdowns", "First option", &[tr("Home")]);
        add("Dropdowns", "Last option", &[tr("End")]);
        add("Dropdowns", "Scroll up a page", &[tr("Page Up")]);
        add("Dropdowns", "Scroll down a page", &[tr("Page Down")]);
        add("Dropdowns", "Select session", &[tr("← then Enter")]);
        add("Dropdowns", "Move to Bin", &[tr("→ then Enter")]);
        if groups.is_empty() {
            return panel.child(label(tr("No matching shortcuts.")));
        }
        let list = div()
            .id(SharedString::from(format!("shortcut-list-{query}")))
            .h(px(352.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .children(
                groups
                    .into_iter()
                    .map(|(name, rows)| hotkey_group(tr(name), false).children(rows)),
            );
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

    pub(super) fn cancel_recording_key(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Settings { recorder, .. }) = &mut self.dialog {
            *recorder = Recorder::default();
            cx.notify();
        }
    }

    pub(super) fn record_hotkey(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(Dialog::Settings {
            page: SettingsPage::Hotkeys,
            recorder,
            draft,
            ..
        }) = &mut self.dialog
        else {
            return false;
        };
        let Some(target) = recorder.active else {
            return false;
        };
        let key = &event.keystroke;
        if event.is_held || key.is_modifier_key() {
            return true;
        }
        if key.key == "escape" {
            *recorder = Recorder::default();
        } else {
            let chord = normalize(key);
            let result = if matches!(chord.as_str(), "delete" | "backspace") {
                Ok(Some(""))
            } else if reserved(key, &chord) {
                Err(tr("Reserved shortcut").to_owned())
            } else {
                Ok(Some(chord.as_str()))
            };
            recorder.apply(target, draft, result);
        }
        cx.notify();
        true
    }

    fn hotkey_cell(
        &self,
        index: usize,
        slot: usize,
        draft: &Settings,
        recorder: &Recorder,
        cx: &Context<Self>,
    ) -> Div {
        let binding = &COMMANDS[index];
        let target = (index, slot);
        let id = slot * COMMANDS.len() + index;
        let recording = recorder.active == Some(target);
        let chord = binding.slot(draft, slot);
        let caption = if recording {
            tr("Press a key…").to_owned()
        } else {
            slot_label(chord)
        };
        let column = if slot == 0 {
            tr("Primary Hotkey")
        } else {
            tr("Alternate Hotkey")
        };
        let mut name = format!("{} · {column}", tr(binding.title));
        if slot > 1 {
            name.push_str(&format!(" {slot}"));
        }
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                control(("hotkey", id))
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .aria_label(format!("{name} · {caption}"))
                    .aria_toggled(recording.into())
                    .when(chord.is_empty(), |b| b.text_color(color(MUTED)))
                    .when(recording, |b| {
                        b.text_color(color(ACCENT)).bg(color(SELECTED))
                    })
                    .child(div().whitespace_normal().child(caption))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::Settings { recorder, .. }) = &mut v.dialog {
                            recorder.active = (!recording).then_some(target);
                            recorder.error = None;
                            cx.notify();
                        }
                    })),
            )
            .child(div().flex_none().w(px(RESET_WIDTH)).when(
                chord != binding.default_slot(slot),
                |cell| {
                    cell.child(
                        tool_button(("reset-hotkey", id), "refresh.svg", tr("Reset"))
                            .aria_label(format!("{} · {name}", tr("Reset")))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(Dialog::Settings {
                                    draft, recorder, ..
                                }) = &mut v.dialog
                                {
                                    recorder.apply(target, draft, Ok(None));
                                    cx.notify();
                                }
                            })),
                    )
                },
            ))
    }

    pub(super) fn hotkey_settings(
        &self,
        draft: &Settings,
        recorder: &Recorder,
        cx: &Context<Self>,
    ) -> Div {
        let mut form = div().flex().flex_col().gap_2().child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(
                    label(tr(
                        "Choose a shortcut and press the new keys. Backspace clears it. Esc cancels. Save to apply.",
                    ))
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal(),
                )
                .child(
                    button("hotkeys-reset", tr("Reset all"))
                        .flex_none()
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::Settings {
                                draft, recorder, ..
                            }) = &mut v.dialog
                            {
                                draft.hotkeys.clear();
                                *recorder = Recorder::default();
                                cx.notify();
                            }
                        })),
                ),
        );
        let mut groups = COMMANDS.iter().enumerate().peekable();
        while let Some(&(_, first)) = groups.peek() {
            let mut group = hotkey_group(tr(first.group), true);
            if first.group == global::GROUP {
                group = group.child(label(tr(global::HINT)).whitespace_normal());
            }
            while let Some((index, binding)) = groups.next_if(|(_, b)| b.group == first.group) {
                let slots = binding.slot_count(draft);
                let cell = |slot| self.hotkey_cell(index, slot, draft, recorder, cx);
                let row = hotkey_row()
                    .child(hotkey_column().child(tr(binding.title)))
                    .child(hotkey_column().child(cell(0)))
                    .child(
                        hotkey_column()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children((1..slots).map(cell)),
                    );
                group = group.child(row);
                if let Some((i, error)) = &recorder.error
                    && index == *i
                {
                    group = group.child(
                        label(error.clone())
                            .id("shortcut-warning")
                            .role(Role::Alert)
                            .text_color(color(DANGER))
                            .whitespace_normal(),
                    );
                }
            }
            form = form.child(group);
        }
        form
    }

    // Campaign search owns its text field and intercepts keys before the
    // timeline. Only allow explicit navigation commands through that layer.
    pub(super) fn workspace_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dialog.is_some() || self.menu.is_some() || self.highlight_menu.is_some() {
            return false;
        }
        let key = &event.keystroke;
        if !key.modifiers.control
            && !key.modifiers.platform
            && window.context_stack().iter().any(|c| c.contains("Input"))
        {
            return false;
        }
        let Some(binding) = resolve(&self.settings, &normalize(key), false) else {
            return false;
        };
        if self.wizard_navigation_guarded() {
            return false;
        }
        if let Some(tab) = binding.command.tab() {
            if tab == Workspace::Wizard && !self.wizard_available() {
                return false;
            }
            if tab == Workspace::Foundry
                && self.workspace != tab
                && !self.world_available()
                && self.wizard_browser().is_none()
            {
                return false;
            }
            if !event.is_held {
                window.focus(&self.focus, cx);
                self.go_to(tab, cx);
            }
        } else if binding.command == Command::CampaignSearch && self.active.is_some() {
            if !event.is_held {
                self.block_keys.cancel_prefix();
                self.toggle_campaign_search(window, cx);
            }
        } else {
            return false;
        }
        true
    }

    pub(super) fn handle_shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let prefix = self.block_keys.prefix.take();
        if self.menu.is_some() {
            return false;
        }
        let k = &event.keystroke;
        let chord = normalize(k);
        let contexts = window.context_stack();
        let in_input = contexts.iter().any(|c| c.contains("Input"));
        if self.workspace != Workspace::Sessions
            && self.dialog.is_none()
            && !resolve(&self.settings, &chord, false).is_some_and(|b| {
                matches!(
                    b.command,
                    Command::Settings | Command::Help | Command::Assistant
                )
            })
        {
            return false;
        }
        if !in_input && let Some(redo) = history_direction(&chord) {
            if let Some(Dialog::Room(e)) = &mut self.dialog
                && e.can_edit_plan()
            {
                e.history(redo);
                self.error = None;
                cx.notify();
                return true;
            }
            if self.dialog.is_none()
                && self.workspace == Workspace::Sessions
                && self.page == Page::Transcript
            {
                if !event.is_held {
                    self.step_revision(redo, cx);
                    cx.notify();
                }
                return true;
            }
        }
        // Selection range commands are deliberately independent of playback
        // preferences, and take priority whenever Multi-Select is active.
        if !in_input
            && self.dialog.is_none()
            && self.review_queue.is_none()
            && self.selection.active()
        {
            match chord.as_str() {
                "shift-left" | "shift-up" => {
                    self.extend_selection(-1, cx);
                    return true;
                }
                "shift-right" | "shift-down" => {
                    self.extend_selection(1, cx);
                    return true;
                }
                _ => {}
            }
        }
        let block_scope = !in_input
            && !contexts.iter().any(|c| c.contains("PickerTrigger"))
            && self.dialog.is_none()
            && self.review_queue.is_none()
            && self.highlight_menu.is_none()
            && self.page == Page::Transcript;
        if block_scope
            && !self.selection.active()
            && !event.is_held
            && let Some(prefix) = prefix
            && let Some(tag) = prefix.finish(k, Instant::now(), self.top_block())
        {
            self.change_turn(prefix.id, TurnEdit::Tag(tag), cx);
            return true;
        }
        let waveform = self
            .playback
            .as_ref()
            .is_some_and(|p| p.wave.editing() && p.duration.is_finite() && p.duration > 0.);
        let Some(binding) = resolve(&self.settings, &chord, waveform) else {
            return false;
        };
        let command = binding.command;
        if matches!(command, Command::Highlight | Command::PrivateHighlight) {
            return !event.is_held
                && self.highlight_selected(command == Command::PrivateHighlight, window, cx);
        }
        let m = k.modifiers;
        if in_input
            && (binding.group != "Workspace"
                || matches!(
                    command,
                    Command::Merge | Command::Split | Command::EditClip | Command::Jump
                )
                || (!m.control && !m.platform && !matches!(k.key.as_str(), "f1" | "f3")))
        {
            return false;
        }
        if chord == "space"
            && !self.focus.is_focused(window)
            && !self.review_scope.start.is_focused(window)
            && window.focused(cx).is_some()
            && !contexts.iter().any(|c| c.contains("PlaybackSlider"))
        {
            return false;
        }
        if !m.modified()
            && matches!(
                k.key.as_str(),
                "left" | "right" | "up" | "down" | "home" | "end"
            )
            && self.gain_focus.iter().any(|h| h.is_focused(window))
        {
            return false;
        }
        if event.is_held && (binding.group == "Workspace" || command == Command::Play) {
            return true;
        }
        if command == Command::Help {
            self.show_shortcuts(window, cx);
            return true;
        }
        if matches!(command, Command::Next | Command::Previous)
            && matches!(self.dialog, Some(Dialog::Replace(_)))
        {
            self.step_replacement(command == Command::Previous, cx);
            return true;
        }
        if self.dialog.is_some()
            || (binding.group == "Workspace" && command != Command::Jump && self.review_visible())
        {
            return false;
        }
        match command {
            // Registered shortcuts arrive via the OS, never dispatch twice.
            Command::MarkScene
            | Command::MarkHighlight
            | Command::MarkReview
            | Command::CycleActor
            | Command::ClearActor
            | Command::PauseRecording
            | Command::ResumeRecording => return false,
            Command::Help | Command::Highlight | Command::PrivateHighlight => unreachable!(),
            // Routed before the campaign search field and transcript.
            Command::SessionsTab
            | Command::NotebookTab
            | Command::KnowledgeTab
            | Command::FoundryTab
            | Command::WizardTab
            | Command::CampaignSearch => return false,
            Command::Find => {
                self.page = Page::Transcript;
                self.search
                    .update(cx, |field, cx| field.focus_search(window, cx));
            }
            Command::Settings => self.open_settings(cx),
            Command::Assistant => self.toggle_assistant(window, cx),
            _ if self.page != Page::Transcript => return false,
            Command::Next | Command::Previous => self.step_find(command == Command::Previous, cx),
            Command::Replace => self.open_replace(window, cx),
            Command::PreviousBlock | Command::NextBlock if block_scope => {
                self.step_block(command == Command::NextBlock, window, cx);
            }
            Command::Speaker | Command::Actor | Command::Classify
                if block_scope && !self.selection.active() =>
            {
                self.edit_block(command, window, cx);
            }
            Command::PreviousBlock
            | Command::NextBlock
            | Command::Speaker
            | Command::Actor
            | Command::Classify => return false,
            Command::Split if block_scope => self.split_wave(cx),
            Command::EditClip if self.playback.is_some() => self.edit_wave_entry(window, cx),
            Command::Split | Command::EditClip => return false,
            Command::Merge => self.merge_highlighted(cx),
            Command::Jump => self.jump_to_playback(cx),
            Command::Follow => self.toggle_follow(cx),
            Command::Review => self.open_review_queue(cx),
            Command::Select => self.start_selection(None, window, cx),
            Command::PageUp | Command::PageDown | Command::First | Command::Last => {
                let list = if self.review_queue.is_some() {
                    &self.review_scroll
                } else {
                    &self.transcript_scroll
                };
                match command {
                    Command::First => list.scroll_to(gpui::ListOffset {
                        item_ix: 0,
                        offset_in_item: px(0.),
                    }),
                    Command::Last => list.scroll_to_end(),
                    _ => {
                        let step = (list.viewport_bounds().size.height - px(32.)).max(px(1.));
                        list.scroll_by(if command == Command::PageUp {
                            -step
                        } else {
                            step
                        });
                    }
                }
                if self.review_queue.is_none() {
                    self.follow_live = false;
                    self.jump_target = None;
                    self.timeline.follow_pending = false;
                }
            }
            _ if self.playback.is_none() && self.review_queue.is_none() => return false,
            Command::Play => self.toggle_transport(cx),
            Command::Backward | Command::Forward => {
                if let Some(audio) = &self.playback {
                    let delta = if command == Command::Backward {
                        -(self.settings.playback_backward as f64)
                    } else {
                        self.settings.playback_forward as f64
                    };
                    self.seek_playback_at(audio.waypoint() + delta, cx);
                }
            }
            Command::StepBack => self.step_playback(-1, cx),
            Command::StepForward => self.step_playback(1, cx),
            Command::Slower => self.change_speed(-1, cx),
            Command::Faster => self.change_speed(1, cx),
            Command::Normal => self.change_speed(0, cx),
        }
        cx.notify();
        true
    }
    pub(super) fn step_find(&mut self, previous: bool, cx: &mut Context<Self>) {
        if matches!(self.search.read(cx).as_str().trim(), "" | "?") {
            return;
        }
        self.apply_find(cx);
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
}
#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(settings: &Settings, chord: &str) -> Option<&'static Binding> {
        super::resolve(settings, chord, false)
    }

    #[test]
    fn speaker_and_split_share_only_mutually_exclusive_bindings() {
        let mut settings = Settings::default();
        let speaker = super::resolve(&settings, "s", false).expect("speaker");
        let split = super::resolve(&settings, "s", true).expect("split");
        assert_eq!(speaker.command, Command::Speaker);
        assert_eq!(split.command, Command::Split);
        speaker
            .set(&mut settings, 1, Some("f8"))
            .expect("alternate");
        split.set(&mut settings, 1, Some("f8")).expect("disjoint");
        assert_eq!(
            super::resolve(&settings, "f8", true).map(|b| b.command),
            Some(Command::Split)
        );
        assert_eq!(
            super::resolve(&settings, "f8", false).map(|b| b.command),
            Some(Command::Speaker)
        );
        let actor = resolve(&settings, "a").expect("actor");
        assert!(actor.set(&mut settings, 1, Some("f8")).is_err());
        for (chord, command) in [
            ("up", Command::PreviousBlock),
            ("down", Command::NextBlock),
            ("a", Command::Actor),
            ("c", Command::Classify),
        ] {
            let binding = resolve(&settings, chord).expect("block binding");
            assert_eq!(binding.command, command);
            binding.set(&mut settings, 0, Some("f9")).expect("remap");
            assert!(resolve(&settings, chord).is_none());
            assert_eq!(resolve(&settings, "f9").map(|b| b.command), Some(command));
            binding.set(&mut settings, 0, None).expect("reset");
        }
    }

    #[test]
    fn workspace_navigation_respects_overrides_and_cleared_slots() {
        let mut settings = Settings::default();
        for (index, target) in [
            Workspace::Sessions,
            Workspace::Notebook,
            Workspace::Knowledge,
            Workspace::Foundry,
            Workspace::Wizard,
        ]
        .into_iter()
        .enumerate()
        {
            let chord = format!("{}-{}", chords("cmd", "ctrl"), index + 1);
            let binding = resolve(&settings, &chord).expect("workspace");
            assert_eq!(binding.command.tab(), Some(target));
            binding.set(&mut settings, 0, Some("")).expect("clear");
            assert!(resolve(&settings, &chord).is_none());
            binding
                .set(&mut settings, 1, Some(&chord))
                .expect("alternate");
            assert_eq!(
                resolve(&settings, &chord).map(|b| b.command),
                Some(binding.command)
            );
        }
        let chord = chords("cmd-k", "ctrl-k");
        assert_eq!(
            resolve(&settings, chord).map(|b| b.command),
            Some(Command::CampaignSearch)
        );
        assert!(workspace_hint(&settings, None, "Search").ends_with(&key_label(chord)));
        settings.hotkeys.insert("Find".into(), chord.into());
        assert_eq!(workspace_hint(&settings, None, "Search"), "Search");
        assert_eq!(
            resolve(&settings, chord).map(|b| b.command),
            Some(Command::Find)
        );
    }

    #[test]
    fn guide_finds_action_names_and_alternate_keys() {
        assert!(guide_matches(
            "next control",
            "Navigation",
            "Next control",
            &["Tab".into()]
        ));
        let keys = ["Cmd+G".into(), "F3".into()];
        for query in ["workspace", "next match", "command+g", "f3"] {
            assert!(guide_matches(query, "Workspace", "Next match", &keys));
        }
        assert!(guide_matches(
            "control+h",
            "Workspace",
            "Find and Replace",
            &["Ctrl+Shift+F".into(), "Ctrl+H".into()]
        ));
        assert!(!guide_matches("f4", "Workspace", "Next match", &keys));
    }

    #[test]
    fn private_highlight_has_an_independent_binding_and_respects_prior_assignments() {
        let mut settings = Settings::default();
        let private = resolve(&settings, "shift-h").expect("private highlight");
        assert_eq!(private.command, Command::PrivateHighlight);
        assert_eq!(
            resolve(&settings, "h").expect("highlight").command,
            Command::Highlight
        );
        assert!(private.set(&mut settings, 0, Some("h")).is_err());
        private
            .set(&mut settings, 1, Some("f8"))
            .expect("alternate");
        assert_eq!(
            resolve(&settings, "f8").expect("alternate").command,
            Command::PrivateHighlight
        );
        settings.hotkeys.insert("Faster".into(), "shift-h".into());
        assert_eq!(
            resolve(&settings, "shift-h").expect("custom").command,
            Command::Faster
        );
    }

    #[test]
    fn editing_shortcuts_keep_jump_aliases_and_existing_assignments() {
        let mut settings = Settings::default();
        for key in ["j", chords("cmd-shift-j", "ctrl-shift-j")] {
            assert_eq!(
                resolve(&settings, key).expect("jump").command,
                Command::Jump
            );
        }
        assert_eq!(
            resolve(&settings, "m").expect("merge").command,
            Command::Merge
        );
        settings.hotkeys.insert("Faster".into(), "m".into());
        assert_eq!(
            resolve(&settings, "m").expect("user shortcut").command,
            Command::Faster
        );
        assert_eq!(history_direction(chords("cmd-z", "ctrl-z")), Some(false));
        assert_eq!(
            history_direction(chords("cmd-shift-z", "ctrl-shift-z")),
            Some(true)
        );
        assert_eq!(
            history_direction("ctrl-y"),
            (!cfg!(target_os = "macos")).then_some(true)
        );
        assert_eq!(history_direction("z"), None);
    }

    #[test]
    fn desktop_chords_parse_and_do_not_collide() {
        for os in [
            OperatingSystem::Mac,
            OperatingSystem::Linux,
            OperatingSystem::Windows,
        ] {
            let mut seen = [BTreeSet::new(), BTreeSet::new()];
            for b in COMMANDS {
                for chord in (if os == OperatingSystem::Mac {
                    b.mac
                } else {
                    b.other
                })
                .split_whitespace()
                {
                    let key = gpui::Keystroke::parse(chord).expect("valid shortcut");
                    assert_eq!(key.unparse(os), chord);
                    assert!(!reserved(&key, chord));
                    for (keys, wave) in seen.iter_mut().zip([false, true]) {
                        if b.command.available(wave) {
                            assert!(keys.insert(chord), "duplicate shortcut {chord}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn slots_are_independent_and_survive_round_trip() {
        let active = Settings::default();
        let mut draft = active.clone();
        let binding = resolve(&draft, "f3").expect("next match");
        let primary = binding.default_slot(0);
        binding.set(&mut draft, 1, Some("f8")).expect("alternate");
        assert_eq!(
            resolve(&draft, primary).expect("primary").command,
            Command::Next
        );
        assert!(resolve(&draft, "f3").is_none());
        assert!(resolve(&active, "f8").is_none());
        binding.set(&mut draft, 0, Some("f9")).expect("primary");
        assert_eq!(binding.labels(&draft), ["F9", "F8"]);
        assert!(binding.set(&mut draft, 1, Some("f9")).is_err());
        binding.set(&mut draft, 0, Some("")).expect("clear primary");
        let mut saved: Settings =
            serde_json::from_value(serde_json::to_value(&draft).expect("serializable settings"))
                .expect("serializable settings");
        assert_eq!(binding.labels(&saved), [tr("Unassigned"), "F8"]);
        assert_eq!(binding.slot(&saved, 0), "");
        assert_eq!(binding.slot(&saved, 1), "f8");
        assert_eq!(
            resolve(&saved, "f8").expect("alternate").command,
            Command::Next
        );
        binding.set(&mut saved, 0, None).expect("reset primary");
        assert_eq!(binding.slot(&saved, 1), "f8");
        binding.set(&mut saved, 1, None).expect("reset alternate");
        assert!(saved.hotkeys.is_empty());
    }

    #[test]
    fn preserves_legacy_overrides_and_adds_an_optional_alternate() {
        let mut draft: Settings =
            serde_json::from_str(r#"{"hotkeys":{"Help":"f8"}}"#).expect("legacy");
        let help = resolve(&draft, "f8").expect("saved help");
        assert_eq!(help.command, Command::Help);
        assert_eq!(help.slot(&draft, 1), "");
        assert_eq!(&help.labels(&draft)[..2], ["F8", tr("Unassigned")]);
        assert!(resolve(&draft, "f1").is_none());
        let play = resolve(&draft, "space").expect("playback");
        play.set(&mut draft, 1, Some("f7")).expect("add alternate");
        assert_eq!(
            resolve(&draft, "f7").expect("alternate").command,
            Command::Play
        );
        assert!(help.set(&mut draft, 0, Some("f7")).is_err());
        play.set(&mut draft, 1, None).expect("remove alternate");
        assert!(!draft.hotkeys.contains_key(play.id));
        assert_eq!(play.slot(&draft, 0), "space");
    }

    #[test]
    fn a_second_platform_alternate_remains_editable() {
        let mut draft = Settings::default();
        let binding = resolve(&draft, chords("home", "f1")).expect("three default keys");
        let third = binding.default_slot(2);
        binding
            .set(&mut draft, 1, Some(""))
            .expect("clear first alternate");
        assert_eq!(binding.slot(&draft, 2), third);
        binding
            .set(&mut draft, 2, Some("f8"))
            .expect("replace second alternate");
        let labels = binding.labels(&draft);
        assert_eq!(labels.len(), 3);
        assert_eq!(labels[0], key_label(binding.default_slot(0)));
        assert_eq!(labels[1], tr("Unassigned"));
        assert_eq!(labels[2], "F8");
        assert!(resolve(&draft, third).is_none());
        assert_eq!(
            resolve(&draft, "f8").expect("new key").command,
            binding.command
        );
    }

    #[test]
    fn duplicate_bindings_and_conflicting_resets_keep_previous_keys() {
        let mut draft = Settings::default();
        let slow = resolve(&draft, "[").expect("registered shortcut");
        let fast = resolve(&draft, "]").expect("registered shortcut");
        assert!(slow.set(&mut draft, 0, Some("f1")).is_err());
        assert!(draft.hotkeys.is_empty());
        slow.set(&mut draft, 0, Some("f6"))
            .expect("available shortcut");
        fast.set(&mut draft, 0, Some("["))
            .expect("available shortcut");
        assert!(slow.set(&mut draft, 0, None).is_err());
        assert_eq!(
            resolve(&draft, "f6").expect("registered shortcut").command,
            Command::Slower
        );
        assert_eq!(
            resolve(&draft, "[").expect("registered shortcut").command,
            Command::Faster
        );
        assert_eq!(
            resolve(&draft, "=").expect("registered shortcut").command,
            Command::Normal
        );
    }

    #[test]
    fn preserves_text_and_navigation_controls() {
        for key in [
            "tab",
            "shift-tab",
            "enter",
            "shift-enter",
            "escape",
            "ctrl-v",
            "ctrl-c",
            "backspace",
            "alt-f4",
        ] {
            let parsed = Keystroke::parse(key).expect("valid shortcut");
            assert!(reserved(&parsed, &normalize(&parsed)), "{key}");
        }
        // GPUI translates the platform modifier to Super or Win off macOS.
        // Check native paste across all hosts, even when CI runs on just one.
        for (os, paste) in [
            (OperatingSystem::Mac, "cmd-v"),
            (OperatingSystem::Linux, "ctrl-v"),
            (OperatingSystem::Windows, "ctrl-v"),
        ] {
            let parsed = Keystroke::parse(paste).expect("valid paste shortcut");
            assert!(reserved(&parsed, &parsed.unparse(os)), "{paste}");
        }
        assert_eq!(
            normalize(&Keystroke::parse("?").expect("valid shortcut")),
            "shift-/"
        );
        assert_eq!(
            normalize(&Keystroke::parse("fn-pageup").expect("valid shortcut")),
            "pageup"
        );
        assert_eq!(key_label("ctrl--"), "Ctrl+-");
    }
}
