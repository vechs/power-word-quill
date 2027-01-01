//! One window-level menu for every picker. Opening a list never reflows the transcript
//! or a dialog. Build choices only on open, not once per visible transcript entry.
use super::exports::CopyTarget;
use super::*;
use gpui::{
    Anchor, Bounds, Pixels, ScrollStrategy, UniformListScrollHandle, anchored, canvas, point,
    uniform_list,
};
use quill_core::assistant::PROVIDERS;
use store::exports::{
    Format,
    reviewed::{Audience, CopyFormat},
};

const ROW_HEIGHT: f32 = 26.;
const VISIBLE_ROWS: usize = 10;
use quill_design::transcript::{
    SWATCH_COLUMNS, SWATCH_ROWS, SWATCH_SIZE, Swatch, swatch_destination,
};
const PREFIX_TIMEOUT: Duration = Duration::from_millis(800);

type Callback = Box<dyn FnOnce(&mut Desktop, &mut Window, &mut Context<Desktop>)>;

enum Pick {
    Run(Callback),
    Submenu(&'static Menu),
    Export(Format),
}

enum Remove {
    Server(String),
    Session(Uuid),
    SavedSearch(Uuid),
}

pub(super) struct Choice {
    title: String,
    current: bool,
    separator: bool,
    remove: Option<Remove>,
    pick: Pick,
}

impl Choice {
    fn export(title: impl Into<String>, format: Format) -> Self {
        Self::action(title, Pick::Export(format))
    }

    fn submenu(title: &str, menu: &'static Menu) -> Self {
        Self::action(format!("{}   ›", tr(title)), Pick::Submenu(menu))
    }

    pub(super) fn new(
        title: impl Into<String>,
        pick: impl FnOnce(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
    ) -> Self {
        Self::action(title, Pick::Run(Box::new(pick)))
    }

    fn action(title: impl Into<String>, pick: Pick) -> Self {
        Self {
            title: title.into(),
            current: false,
            separator: false,
            remove: None,
            pick,
        }
    }

    pub(super) fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }
}

fn reviewed_choice(audience: Audience, target: CopyTarget) -> Choice {
    Choice {
        separator: audience == Audience::Players,
        ..Choice::new(audience.label(), move |app, _, cx| {
            app.review_copy(audience, target, cx)
        })
    }
}

fn export_choices(menu: &Menu) -> Vec<Choice> {
    match menu {
        Menu::Export => {
            let mut file = Choice::submenu("Export to File", &Menu::ExportFile);
            file.separator = true;
            vec![
                Choice::submenu("Open in Browser", &Menu::OpenBrowser),
                Choice::export(tr("Export to ZIP"), Format::Zip),
                file,
                Choice::submenu("Export to Subtitle", &Menu::ExportSubtitle),
                Choice::submenu("Export Audio", &Menu::ExportAudio),
            ]
        }
        Menu::OpenBrowser | Menu::ExportLan => {
            let mut choices = Vec::new();
            let lan = *menu == Menu::ExportLan;
            for (title, audio) in [("Transcript only", false), ("Transcript with audio", true)] {
                choices.push(Choice::new(tr(title), move |v, _, cx| {
                    v.share_web(lan, audio, cx)
                }));
            }
            for audience in [Audience::Players, Audience::Public] {
                choices.push(reviewed_choice(audience, CopyTarget::Browser { lan }));
            }
            if !lan {
                choices.push(Choice::submenu("Local network", &Menu::ExportLan));
            }
            choices
        }
        Menu::ExportFile => vec![
            Choice::export(tr("Markdown (.md)"), Format::Markdown),
            Choice::export(tr("Plain text (.txt)"), Format::Text),
            Choice::export(tr("CSV (.csv)"), Format::Csv),
            Choice::export(tr("PDF (.pdf)"), Format::Pdf),
            Choice::export(tr("HTML transcript"), Format::Html(false)),
            Choice::export(tr("HTML transcript with audio"), Format::Html(true)),
            reviewed_choice(Audience::Players, CopyTarget::File(CopyFormat::Text)),
            reviewed_choice(Audience::Public, CopyTarget::File(CopyFormat::Text)),
        ],
        Menu::ExportSubtitle => vec![
            Choice::export(tr("SRT (.srt)"), Format::Srt),
            Choice::export(tr("WebVTT (.vtt)"), Format::WebVtt),
            reviewed_choice(Audience::Players, CopyTarget::File(CopyFormat::Srt)),
            reviewed_choice(Audience::Public, CopyTarget::File(CopyFormat::Srt)),
        ],
        _ => unreachable!("not a static export menu"),
    }
}

#[derive(Default)]
struct Cursor {
    index: usize,
    bin: bool,
    prefix: String,
    typed: Option<Instant>,
    actor_filter: Option<ActorFilter>,
}

/// Actor searches stay active until edited or the menu closes. Keep callbacks
/// in the original list and translate only the visible row numbers.
struct ActorFilter {
    query: String,
    has_clear_row: bool,
    names: Vec<String>,
    rows: Vec<usize>,
}

impl ActorFilter {
    fn new(choices: &[Choice], has_clear_row: bool) -> Self {
        Self {
            query: String::new(),
            has_clear_row,
            names: choices.iter().map(|c| c.title.to_lowercase()).collect(),
            rows: (0..choices.len()).collect(),
        }
    }

    fn update(&mut self, text: Option<&str>) {
        if let Some(text) = text {
            self.query.push_str(text);
        } else {
            self.query.pop();
        }
        self.rows.clear();
        let query = self.query.to_lowercase();
        // The live GM picker has a separate clear button. Its first row is searchable.
        for (index, name) in self.names.iter().enumerate() {
            if index == 0 && self.has_clear_row && !query.is_empty() {
                continue;
            }
            if name.contains(&query) {
                self.rows.push(index);
            }
        }
        if !query.is_empty() {
            self.rows
                .sort_by_key(|&i| !self.names[i].starts_with(&query));
        }
    }
}

impl Cursor {
    fn count(&self, choices: &[Choice]) -> usize {
        self.actor_filter
            .as_ref()
            .map_or(choices.len(), |f| f.rows.len())
    }

    fn original(&self, index: usize) -> Option<usize> {
        match &self.actor_filter {
            Some(filter) => filter.rows.get(index).copied(),
            None => Some(index),
        }
    }

    fn filter_actors(&mut self, text: Option<&str>) {
        if let Some(filter) = &mut self.actor_filter {
            filter.update(text);
            self.index = 0;
        }
    }

    fn navigate(&mut self, key: &str, choices: &[Choice]) {
        let count = self.count(choices);
        if count == 0 {
            return;
        }
        self.prefix.clear();
        self.bin =
            key == "right" && self.actor_filter.is_none() && choices[self.index].remove.is_some();
        self.index = match key {
            "down" => (self.index + 1) % count,
            "up" => (self.index + count - 1) % count,
            "home" => 0,
            "end" => count - 1,
            "pageup" => self.index.saturating_sub(VISIBLE_ROWS),
            "pagedown" => (self.index + VISIBLE_ROWS).min(count - 1),
            _ => self.index,
        };
    }

    fn typeahead(&mut self, text: &str, now: Instant, choices: &[Choice]) {
        if self.actor_filter.is_some() {
            self.filter_actors(Some(text));
            return;
        }
        if self
            .typed
            .is_none_or(|last| now.duration_since(last) >= PREFIX_TIMEOUT)
        {
            self.prefix.clear();
        }
        self.typed = Some(now);
        self.bin = false;
        self.prefix.push_str(&text.to_lowercase());
        // Unnamed sessions can start with a space-padded day. Compare only the
        // typed characters, without allocating a lowercase copy of every label.
        let length = self.prefix.chars().count();
        if let Some(index) = choices.iter().position(|choice| {
            choice
                .title
                .trim_start()
                .chars()
                .flat_map(char::to_lowercase)
                .take(length)
                .eq(self.prefix.chars())
        }) {
            self.index = index;
        }
    }
}

pub(super) struct Picker {
    menu: Menu,
    parents: Vec<(Menu, usize)>,
    anchor: Bounds<Pixels>,
    focus: FocusHandle,
    restore: FocusHandle,
    scroll: UniformListScrollHandle,
    choices: Vec<Choice>,
    cursor: Cursor,
}

// A click gives its row focus even with tab_stop(false). The row can disappear
// in a shorter submenu, so return focus to the persistent menu before replacing
// the rows. Otherwise GPUI loses the path for Escape, Backspace and arrows.
fn change_level(
    menu: &mut Menu,
    parents: &mut Vec<(Menu, usize)>,
    target: Option<(&Menu, usize)>,
    focus_menu: impl FnOnce(),
) -> Option<Cursor> {
    let index = if let Some((next, index)) = target {
        parents.push((std::mem::replace(menu, next.clone()), index));
        0
    } else {
        let (parent, index) = parents.pop()?;
        *menu = parent;
        index
    };
    focus_menu();
    Some(Cursor {
        index,
        ..Default::default()
    })
}

fn printable(event: &KeyDownEvent) -> Option<&str> {
    let stroke = &event.keystroke;
    if stroke.modifiers.control || stroke.modifiers.platform || stroke.modifiers.function {
        return None;
    }
    if stroke.key == "space" {
        return Some(" ");
    }
    let text = stroke.key_char.as_deref().unwrap_or(&stroke.key);
    (text.chars().count() == 1 && !text.chars().any(char::is_control)).then_some(text)
}

impl Desktop {
    pub(super) fn lock_session(&mut self, id: Uuid, locked: bool, cx: &mut Context<Self>) {
        self.menu = None;
        if self.session != Some(id)
            || self.live.is_some()
            || self.merging
            || self.importing_zip
            || !self.feeds_idle()
            || self.archive_load.is_some()
        {
            self.inform(tr("Wait for session changes to finish and try again."), cx);
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        if self
            .result(archive::set_session_locked(&library.folder, id, locked), cx)
            .is_some()
        {
            self.inform(
                if locked {
                    tr("Session locked. Playback, search and export remain available.")
                } else {
                    tr("Session unlocked.")
                },
                cx,
            );
        }
        self.refresh_sessions([id], cx);
    }

    pub(super) fn close_gm_picker(&mut self) {
        if self
            .menu
            .as_ref()
            .is_some_and(|picker| matches!(picker.menu, Menu::GmActor(_)))
        {
            self.menu = None;
        }
    }

    pub(super) fn picker(
        &self,
        menu: Menu,
        trigger: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        // GPUI's mouse ClickEvent supplies a pointer position, not the control's bounds.
        // Measure the control, so a keyboard activation has the exact same anchor.
        let bounds = Rc::new(Cell::new(Bounds::default()));
        self.block_keys.measure(&menu, &bounds);
        let measure = Rc::clone(&bounds);
        let key_bounds = Rc::clone(&bounds);
        let key_menu = menu.clone();
        trigger
            .key_context("PickerTrigger")
            .aria_expanded(self.menu.as_ref().is_some_and(|picker| {
                picker.menu == menu || picker.parents.iter().any(|(parent, _)| parent == &menu)
            }))
            .relative()
            .child(
                canvas(move |area, _, _| measure.set(area), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_key_down(cx.listener(move |v, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke.key;
                if !event.keystroke.modifiers.modified() && matches!(key.as_str(), "up" | "down") {
                    v.open_picker(key_menu.clone(), key_bounds.get(), window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                } else if key != "space" && printable(event).is_some() {
                    v.open_picker(key_menu.clone(), key_bounds.get(), window, cx);
                    v.picker_key(event, window, cx);
                }
            }))
            .on_click(cx.listener(move |v, _, window, cx| {
                v.open_picker(menu.clone(), bounds.get(), window, cx);
                cx.stop_propagation();
            }))
    }

    pub(super) fn open_picker(
        &mut self,
        menu: Menu,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = self.choices(&menu, cx);
        if matches!(menu, Menu::NoteColour(..) | Menu::SavedSearches) && choices.is_empty() {
            return;
        }
        let actor_filter = match menu {
            Menu::Actor(_) | Menu::EditActor | Menu::BatchActor => {
                Some(ActorFilter::new(&choices, true))
            }
            Menu::GmActor(_) | Menu::FoundryCast => Some(ActorFilter::new(&choices, false)),
            _ => None,
        };
        let index = choices
            .iter()
            .position(|choice| choice.current)
            .unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        if index != 0 {
            scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        let restore = window.focused(cx).unwrap_or_else(|| self.focus.clone());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.menu = Some(Picker {
            menu,
            parents: Vec::new(),
            anchor,
            focus,
            restore,
            scroll,
            choices,
            cursor: Cursor {
                index,
                actor_filter,
                ..Default::default()
            },
        });
        cx.notify();
    }

    fn switch_submenu(
        &mut self,
        target: Option<(&Menu, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut picker) = self.menu.take() else {
            return;
        };
        let Some(cursor) = change_level(&mut picker.menu, &mut picker.parents, target, || {
            window.focus(&picker.focus, cx);
        }) else {
            self.menu = Some(picker);
            return;
        };
        if picker.menu == Menu::ExportAudio {
            self.load_chapters(cx);
        }
        picker.choices = self.choices(&picker.menu, cx);
        picker.scroll = UniformListScrollHandle::new();
        picker.cursor = cursor;
        self.menu = Some(picker);
        cx.notify();
    }

    // Chapters are loaded on demand even if Curate has never been opened.
    pub(super) fn refresh_audio_picker(&mut self, cx: &mut Context<Self>) {
        if self
            .menu
            .as_ref()
            .is_some_and(|p| p.menu == Menu::ExportAudio)
        {
            let choices = self.choices(&Menu::ExportAudio, cx);
            if let Some(picker) = self.menu.as_mut() {
                picker.cursor.index = picker.cursor.index.min(choices.len().saturating_sub(1));
                picker.choices = choices;
            }
        }
    }

    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Picker> {
        let picker = self.menu.take()?;
        window.focus(&picker.restore, cx);
        cx.notify();
        Some(picker)
    }

    fn choose(&mut self, index: usize, bin: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.menu.as_mut() else {
            return;
        };
        let Some(index) = picker
            .cursor
            .original(index)
            .filter(|&i| i < picker.choices.len())
        else {
            return;
        };
        if let Pick::Submenu(next) = picker.choices[index].pick {
            self.switch_submenu(Some((next, index)), window, cx);
            return;
        }
        // A committed speaker or actor choice ends interaction with the button. Restore
        // passive focus so Space controls playback. Escape and Tab still use
        // the opener, and a modal keeps focus inside its own keyboard scope.
        match picker.menu {
            Menu::Speaker(_)
            | Menu::LineTag(_)
            | Menu::Actor(_)
            | Menu::BatchActor
            | Menu::GmActor(_)
            | Menu::FoundryCast
            | Menu::Word(_) => picker.restore = self.focus.clone(),
            Menu::EditActor | Menu::EditTag => picker.restore = self.dialog_scope.start.clone(),
            _ => {}
        }
        let Some(mut picker) = self.close_picker(window, cx) else {
            return;
        };
        let choice = picker.choices.swap_remove(index);
        if bin {
            match choice.remove {
                Some(Remove::Server(url)) => self.remove_destination(&url, cx),
                Some(Remove::Session(id)) => self.request_bin_session(id, cx),
                Some(Remove::SavedSearch(campaign)) => {
                    self.set_saved_search(campaign, &choice.title, false, cx)
                }
                None => {}
            }
        } else {
            match choice.pick {
                Pick::Run(callback) => callback(self, window, cx),
                Pick::Export(format) => self.export(format, cx),
                Pick::Submenu(_) => unreachable!("handled before closing the picker"),
            }
        }
    }

    pub(super) fn picker_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = &mut self.menu else {
            return false;
        };
        let key = &event.keystroke.key;
        let cursor = &mut picker.cursor;
        match key.as_str() {
            "escape" => {
                self.close_picker(window, cx);
            }
            "tab" => {
                self.close_picker(window, cx);
                self.move_focus(event.keystroke.modifiers.shift, window, cx);
            }
            "space" | "enter" if key == "enter" || matches!(picker.menu, Menu::NoteColour(..)) => {
                let (index, bin) = (cursor.index, cursor.bin);
                if !event.is_held {
                    self.choose(index, bin, window, cx);
                }
            }
            "left" | "backspace" if !picker.parents.is_empty() => {
                if !event.is_held {
                    self.switch_submenu(None, window, cx);
                }
            }
            "right"
                if picker
                    .choices
                    .get(cursor.index)
                    .is_some_and(|choice| matches!(choice.pick, Pick::Submenu(_))) =>
            {
                let index = cursor.index;
                if !event.is_held {
                    self.choose(index, false, window, cx);
                }
            }
            "backspace" if cursor.actor_filter.is_some() => {
                cursor.filter_actors(None);
                picker.scroll = UniformListScrollHandle::new();
                cx.notify();
            }
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "left" | "right" => {
                if matches!(picker.menu, Menu::NoteColour(..)) {
                    cursor.index = swatch_destination(cursor.index, key);
                    cursor.prefix.clear();
                } else {
                    cursor.navigate(key, &picker.choices);
                    picker
                        .scroll
                        .scroll_to_item(cursor.index, ScrollStrategy::Nearest);
                }
                cx.notify();
            }
            _ => {
                if let Some(text) = printable(event) {
                    cursor.typeahead(text, Instant::now(), &picker.choices);
                    if cursor.actor_filter.is_some() {
                        picker.scroll = UniformListScrollHandle::new();
                    } else {
                        picker
                            .scroll
                            .scroll_to_item(cursor.index, ScrollStrategy::Nearest);
                    }
                    cx.notify();
                }
            }
        }
        window.prevent_default();
        cx.stop_propagation();
        true
    }

    fn highlight_grid(picker: &Picker, cx: &Context<Self>) -> Div {
        let item = |index: usize| {
            let choice = &picker.choices[index];
            div()
                .id(("note-ink", index))
                .role(Role::MenuItem)
                .aria_label(choice.title.clone())
                .tooltip({
                    let title = choice.title.clone();
                    move |_, cx| cx.new(|_| ReferenceTooltip(title.clone())).into()
                })
                .aria_selected(choice.current)
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(gpui::transparent_black())
                .when(index == picker.cursor.index, |item| {
                    item.border_color(color(TEXT)).aria_active_descendant()
                })
                .hover(|style| style.border_color(color(ACCENT)))
                .on_click(cx.listener(move |v, _, window, cx| v.choose(index, false, window, cx)))
        };
        let mut grid = div().flex().flex_col();
        for row in SWATCH_ROWS {
            grid = grid.child(div().flex().children(row.into_iter().filter_map(|number| {
                let index = usize::from(number);
                let chip = Swatch::new(number, vision_profile(), vision::raw(color(PANEL)))?;
                Some(
                    item(index).size(px(SWATCH_SIZE)).child(
                        controls()
                            .swatch(chip, picker.choices[index].current)
                            .size(px(SWATCH_SIZE - 6.)),
                    ),
                )
            })));
        }
        grid.child(div().my_1().h(px(1.)).bg(color(BORDER))).child(
            item(0)
                .h(ui_px(ROW_HEIGHT))
                .gap_1()
                .text_size(ui_px(12.))
                .text_color(color(TEXT))
                .child(
                    glyph("note.svg", 15., SECONDARY)
                        .when(vision_profile() != 0, |icon| icon.text_color(color(TEXT))),
                )
                .child(tr("Reset"))
                .when(picker.choices[0].current, |reset| {
                    reset.child(glyph("check.svg", 14., TEXT))
                }),
        )
    }

    fn picker_row(&self, index: usize, cx: &Context<Self>) -> Option<Div> {
        let picker = self.menu.as_ref()?;
        let original = picker.cursor.original(index)?;
        let choice = picker.choices.get(original)?;
        let active = picker.cursor.index == index;
        let title = choice.title.clone();
        Some(
            div()
                .relative()
                .when(matches!(choice.remove, Some(Remove::Server(_))), |row| {
                    row.pr(ui_px(30.))
                })
                .h(ui_px(ROW_HEIGHT))
                .w_full()
                .flex()
                .items_center()
                .gap_1()
                .when(choice.separator, |row| {
                    row.border_t_1().border_color(color(BORDER))
                })
                .child(
                    menu_item(("choice", original), title.clone())
                        .role(Role::MenuItem)
                        .tab_stop(false)
                        .aria_selected(choice.current)
                        .aria_position_in_set(index + 1)
                        .aria_size_of_set(picker.cursor.count(&picker.choices))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(choice.current, |item| item.text_color(color(ACCENT)))
                        .when(active && !picker.cursor.bin, |item| {
                            item.bg(color(BORDER))
                                .border_l_2()
                                .border_color(color(ACCENT))
                                .aria_active_descendant()
                        })
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.clone())).into())
                        .on_click(
                            cx.listener(move |v, _, window, cx| v.choose(index, false, window, cx)),
                        ),
                )
                .when(choice.remove.is_some(), |row| {
                    row.child(
                        tool_button(
                            ("choice-bin", index),
                            "bin.svg",
                            if matches!(choice.remove, Some(Remove::Server(_))) {
                                tr("Remove saved server")
                            } else if matches!(choice.remove, Some(Remove::SavedSearch(_))) {
                                tr("Remove saved search")
                            } else {
                                tr("Bin session")
                            },
                        )
                        .tab_stop(false)
                        .when(matches!(choice.remove, Some(Remove::Server(_))), |b| {
                            b.absolute().right_0().top_0()
                        })
                        .when(active && picker.cursor.bin, |b| {
                            b.bg(color(BORDER)).aria_active_descendant()
                        })
                        .on_click(
                            cx.listener(move |v, _, window, cx| v.choose(index, true, window, cx)),
                        ),
                    )
                }),
        )
    }

    pub(super) fn render_picker(&self, cx: &Context<Self>) -> Option<Div> {
        let picker = self.menu.as_ref()?;
        let count = picker.cursor.count(&picker.choices);
        let swatches = matches!(picker.menu, Menu::NoteColour(..));
        let width = match picker.menu {
            Menu::NoteColour(..) => SWATCH_SIZE * SWATCH_COLUMNS as f32 + 10.,
            Menu::Sessions | Menu::SavedSearches => 350.,
            Menu::HighlightSort => 150.,
            Menu::Campaigns
            | Menu::EditCampaign
            | Menu::Export
            | Menu::ExportAudio
            | Menu::OpenBrowser
            | Menu::ExportFile
            | Menu::ExportSubtitle
            | Menu::ExportLan
            | Menu::TranscriptActions
            | Menu::RoomInput
            | Menu::InputDevice
            | Menu::OutputDevice => 310.,
            _ => 232.,
        };
        let list = card()
            .id("picker-options")
            .role(Role::Menu)
            .track_focus(&picker.focus)
            .w(px(width).max(picker.anchor.size.width))
            .shadow_lg()
            .p_1()
            .occlude()
            .on_action(cx.listener(|v, _: &crate::NextControl, window, cx| {
                v.close_picker(window, cx);
                v.move_focus(false, window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|v, _: &crate::PreviousControl, window, cx| {
                v.close_picker(window, cx);
                v.move_focus(true, window, cx);
                cx.stop_propagation();
            }))
            .when_some(picker.cursor.actor_filter.as_ref(), |list, filter| {
                let text = if filter.query.is_empty() {
                    tr("Type to filter actors…").to_owned()
                } else {
                    crate::i18n::tr_format!("Filter · {}", [], filter.query)
                };
                list.child(label(text).px_2().py_1().truncate())
            })
            .when(count == 0, |list| {
                let message = if picker.cursor.actor_filter.is_some() {
                    tr("No matching actors")
                } else {
                    tr("Add speakers in Campaign Settings.")
                };
                list.child(label(message).p_2().whitespace_normal())
            })
            .when(swatches && count > 0, |list| {
                list.child(Self::highlight_grid(picker, cx))
            })
            .when(!swatches && count > 0, |list| {
                // An actor catalogue or a campaign's session list can span hundreds of entries.
                list.child(
                    uniform_list(
                        "picker-rows",
                        count,
                        cx.processor(|view, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|index| view.picker_row(index, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&picker.scroll)
                    .w_full()
                    .h(ui_px(ROW_HEIGHT * count.min(VISIBLE_ROWS) as f32)),
                )
            })
            .when(picker.menu == Menu::SavedSearches && !picker.choices.iter().any(|item| item.remove.is_some()), |list| {
                list.child(label(tr("Try an example or type a query, then save it here.")).px_2().py_1().whitespace_normal())
            })
            .when(matches!(picker.menu, Menu::ExportAudio | Menu::ExportFile), |list| {
                list.child(label(tr("Audio can include speech from hidden entries.")).px_2().py_1().whitespace_normal())
            })
            .when(picker.menu == Menu::OpenBrowser, |list| {
                list.child(label(tr("Opens on this computer. Audio can include hidden dialogue.")).px_2().py_1().whitespace_normal())
            })
            .when(picker.menu == Menu::ExportLan, |list| {
                list.child(label(tr("Anyone on the local network with the link can read this session over unencrypted HTTP. Audio can include hidden dialogue.")).px_2().py_1().whitespace_normal())
            })
            .when(picker.menu == Menu::Export, |list| {
                list.child(
                    label(exports::backup_warning())
                    .px_2()
                    .py_1()
                    .whitespace_normal(),
                )
            });
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().absolute().inset_0().occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, window, cx| {
                        window.prevent_default();
                        v.close_picker(window, cx);
                        cx.stop_propagation();
                    }),
                ))
                .child(
                    anchored()
                        .attach(picker.anchor, Anchor::BottomLeft)
                        .offset(point(px(0.), px(3.)))
                        .snap_to_window_with_margin(px(6.))
                        .child(list),
                ),
        )
    }

    fn actor_options(&self, menu: &Menu) -> Vec<String> {
        let (Some(cast), Some(campaign)) = (&self.cast, self.current_campaign()) else {
            return Vec::new();
        };
        if *menu == Menu::BatchActor {
            let Some(data) = &self.transcript else {
                return Vec::new();
            };
            let sessions = data
                .headers()
                .filter(|line| {
                    self.session.is_none_or(|id| id == line.session)
                        && self.selection.contains(line.id)
                        && !data.binned.contains(&line.id)
                })
                .map(|line| line.session)
                .collect::<BTreeSet<_>>();
            return cast.picker_actors(sessions, campaign);
        }
        let id = match (menu, &self.dialog) {
            (Menu::Actor(id), _) | (Menu::EditActor, Some(Dialog::Edit { id, .. })) => *id,
            _ => return Vec::new(),
        };
        cast.picker_actors(self.line(id).map(|line| line.session), campaign)
    }

    fn set_saved_search(
        &mut self,
        campaign: Uuid,
        query: &str,
        save: bool,
        cx: &mut Context<Self>,
    ) {
        if self.active == Some(campaign)
            && let Some(library) = self.library()
            && self
                .result(
                    quill_core::search::set_saved(&library.folder, query, save),
                    cx,
                )
                .is_some()
        {
            self.inform(
                if save {
                    tr("Search saved")
                } else {
                    tr("Search removed")
                },
                cx,
            );
        }
    }

    fn search_choices(&mut self, cx: &mut Context<Self>) -> Vec<Choice> {
        let (Some(campaign), Some(library)) = (self.active, self.library()) else {
            return Vec::new();
        };
        let Some(saved) = self.result(quill_core::search::saved(&library.folder), cx) else {
            return Vec::new();
        };
        let current = self
            .highlight_view
            .categories
            .resolve(self.search.read(cx).as_str().trim());
        let current = current.as_str();
        let mut choices = Vec::new();
        if !current.is_empty()
            && !saved.iter().any(|s| s == current)
            && quill_core::search::Query::parse(current).is_some()
        {
            let expression = current.to_owned();
            choices.push(Choice::new(tr("Save current search"), move |v, _, cx| {
                v.set_saved_search(campaign, &expression, true, cx)
            }));
        }
        let examples = saved.is_empty();
        let searches = if examples {
            vec![
                "tag:ic OR tag:narration".to_owned(),
                if vision_profile() == 0 {
                    "has:highlight colour:yellow"
                } else {
                    "has:highlight colour:1"
                }
                .to_owned(),
                "is:unreviewed confidence:<0.65".to_owned(),
                "-speaker:@speakers".to_owned(),
            ]
        } else {
            saved
        };
        for (i, expression) in searches.into_iter().enumerate() {
            let selected = current == expression;
            let mut item = Choice::new(expression.clone(), move |v, window, cx| {
                if v.active == Some(campaign) {
                    v.set_search(&expression, cx);
                    v.follow_live = false;
                    window.focus(&v.search.read(cx).focus_handle(cx), cx);
                    cx.notify();
                }
            })
            .current(selected && !examples);
            item.separator = i == 0 && !choices.is_empty();
            if !examples {
                item.remove = Some(Remove::SavedSearch(campaign));
            }
            choices.push(item);
        }
        choices
    }

    // A turn or edit can be opened while viewing All Sessions. Use the
    // actual row owner. Batch operations require one explicitly chosen session.
    fn guest_target(&self, menu: &Menu) -> Option<(Uuid, Uuid, Option<Uuid>)> {
        let anchor = match (menu, &self.dialog) {
            (Menu::Speaker(id), _) | (Menu::EditSpeaker, Some(Dialog::Edit { id, .. })) => *id,
            (Menu::BatchSpeaker, _) => return Some((self.active?, self.session?, None)),
            _ => return None,
        };
        Some((self.active?, self.line(anchor)?.session, Some(anchor)))
    }

    fn set_speaker(&mut self, menu: &Menu, speaker: String, cx: &mut Context<Self>) {
        match menu {
            Menu::Speaker(id) => self.change_turn(*id, TurnEdit::Speaker(&speaker), cx),
            Menu::BatchSpeaker => self.apply_selection(Some(menu), Some(&speaker), cx),
            Menu::EditSpeaker => {
                if let Some(Dialog::Edit { speaker: field, .. }) = &mut self.dialog {
                    *field = speaker;
                }
            }
            _ => {}
        }
    }

    fn choices(&mut self, menu: &Menu, cx: &mut Context<Self>) -> Vec<Choice> {
        let mut choices = Vec::new();
        match menu {
            Menu::SavedSearches => return self.search_choices(cx),
            Menu::ReviewFilter => {
                if let Some(q) = &self.review_queue {
                    for filter in review_scan::FILTERS {
                        choices.push(
                            Choice::new(review_scan::filter_name(filter), move |v, _, cx| {
                                if let Some(q) = &mut v.review_queue {
                                    q.filter = filter;
                                    v.arrange_queue(cx);
                                }
                            })
                            .current(q.filter == filter),
                        );
                    }
                }
            }
            Menu::ReviewOrder => {
                use review_scan::Order;
                if let Some(q) = &self.review_queue {
                    for order in [Order::Time, Order::Lowest, Order::Highest] {
                        choices.push(
                            Choice::new(order.name(), move |v, _, cx| {
                                if let Some(q) = &mut v.review_queue {
                                    q.order = order;
                                    v.arrange_queue(cx);
                                }
                            })
                            .current(q.order == order),
                        );
                    }
                }
            }
            Menu::Word(target) => {
                for alternative in self.word_choices(target) {
                    let chosen = target.clone();
                    choices.push(Choice::new(alternative.clone(), move |v, _, cx| {
                        v.choose_word(&chosen, &alternative, cx)
                    }));
                }
                let edit = target.clone();
                choices.push(Choice::new(tr("Edit manually…"), move |v, window, cx| {
                    v.edit_word(&edit, window, cx)
                }));
            }
            Menu::VisionProfile => {
                if let Some(Dialog::Settings { draft, .. }) = &self.dialog {
                    for profile in vision::PROFILES {
                        choices.push(
                            Choice::new(vision::profile_name(profile), move |v, _, cx| {
                                if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                    draft.colour_vision = profile.into();
                                    cx.notify();
                                }
                            })
                            .current(draft.colour_vision == profile),
                        );
                    }
                }
            }
            Menu::LineTag(id) => {
                let id = *id;
                if let Some(line) = self.line(id) {
                    for tag in quill_core::classification::TAGS {
                        choices.push(
                            Choice::new(tags::name(tag), move |v, _, cx| {
                                v.change_turn(id, TurnEdit::Tag(tag), cx)
                            })
                            .current(line.tag == tag),
                        );
                    }
                    choices.push(Choice::new(tr("Edit this line"), move |v, w, cx| {
                        v.open_edit(id, w, cx)
                    }));
                }
            }
            Menu::EditTag => {
                if let Some(Dialog::Edit { tag, .. }) = &self.dialog {
                    for code in quill_core::classification::TAGS {
                        choices.push(
                            Choice::new(tags::name(code), move |v, _, cx| {
                                if let Some(Dialog::Edit { tag, .. }) = &mut v.dialog {
                                    *tag = code.into();
                                    cx.notify();
                                }
                            })
                            .current(tag == code),
                        );
                    }
                }
            }
            Menu::EditCampaign => {
                for campaign in &self.campaigns {
                    let id = campaign.id;
                    choices.push(
                        Choice::new(campaign.name.clone(), move |v, window, cx| {
                            v.campaign_dialog(Some(id), window, cx)
                        })
                        .current(self.active == Some(id)),
                    );
                }
            }
            Menu::WhisperModel(target) => {
                let target = *target;
                let Some(Dialog::Settings {
                    model,
                    review_model,
                    ..
                }) = &self.dialog
                else {
                    return choices;
                };
                let selected = if target == PathTarget::ReviewModel {
                    choices.push(
                        Choice::new(tr("Use primary model"), move |v, _, cx| {
                            v.select_model(target, None, cx)
                        })
                        .current(review_model.preset.is_none()),
                    );
                    review_model.preset
                } else {
                    model.preset
                };
                for preset in quill_core::models::presets() {
                    let title = if store::installed_model(preset).is_some() {
                        preset.name.clone()
                    } else {
                        crate::i18n::tr_format!(
                            "{} · Download {} MB",
                            [],
                            preset.name,
                            preset.bytes.div_ceil(1_000_000)
                        )
                    };
                    choices.push(
                        Choice::new(title, move |v, _, cx| {
                            v.select_model(target, Some(preset), cx)
                        })
                        .current(selected == Some(preset)),
                    );
                }
            }
            Menu::Codec | Menu::Acceleration | Menu::SubmitKey => {
                let Some(Dialog::Settings { draft, .. }) = &self.dialog else {
                    return choices;
                };
                let options = match menu {
                    Menu::Codec => media::CODECS,
                    Menu::Acceleration => media::ACCELERATORS,
                    _ => &["Enter", "Shift+Enter"],
                };
                for &value in options {
                    let menu = menu.clone();
                    let selected = match menu {
                        Menu::Codec => draft.codec == value,
                        Menu::Acceleration => draft.acceleration == value,
                        _ => draft.shift_submits == (value == "Shift+Enter"),
                    };
                    let label = if menu == Menu::Codec {
                        value.to_uppercase()
                    } else {
                        tr(value).to_owned()
                    };
                    choices.push(
                        Choice::new(label, move |v, _, cx| {
                            if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                match menu {
                                    Menu::Codec => draft.codec = value.into(),
                                    Menu::Acceleration => draft.acceleration = value.into(),
                                    _ => draft.shift_submits = value == "Shift+Enter",
                                }
                                cx.notify();
                            }
                        })
                        .current(selected),
                    );
                }
            }
            Menu::Campaigns => {
                for campaign in &self.campaigns {
                    let id = campaign.id;
                    choices.push(
                        Choice::new(
                            if campaign.server_name.trim().is_empty() {
                                campaign.name.clone()
                            } else {
                                format!("{} · {}", campaign.name, campaign.server_name)
                            },
                            move |v, _, cx| v.select_campaign(id, cx),
                        )
                        .current(self.active == Some(id)),
                    );
                }
                let mut new = Choice::new(tr("New Campaign"), |v, window, cx| {
                    v.campaign_dialog(None, window, cx)
                });
                new.separator = true;
                choices.push(new);
            }
            Menu::Sessions => {
                choices.push(
                    Choice::new(tr("All sessions"), |v, _, cx| v.pick_session(None, cx))
                        .current(self.session.is_none()),
                );
                for session in self.transcript.iter().flat_map(|data| &data.sessions) {
                    let id = session.id;
                    let label = if session.read_only {
                        format!("{} · {}", session.label(), tr("Locked"))
                    } else {
                        session.label()
                    };
                    let mut choice =
                        Choice::new(label, move |v, _, cx| v.pick_session(Some(id), cx))
                            .current(self.session == Some(id));
                    if !session.read_only
                        && self.workspace == Workspace::Sessions
                        && self.live.as_ref().is_none_or(|live| live.id != id)
                    {
                        choice.remove = Some(Remove::Session(id));
                    }
                    choices.push(choice);
                }
            }
            Menu::HighlightSort => {
                for mode in highlights::Sort::ALL {
                    choices.push(
                        Choice::new(mode.label(), move |v, _, cx| {
                            v.highlight_view.sort = mode;
                            cx.notify();
                        })
                        .current(self.highlight_view.sort == mode),
                    );
                }
            }
            Menu::NoteColour(session, id) => {
                let (session, id) = (*session, *id);
                let Some((_, note)) = self.transcript.as_ref().and_then(|t| {
                    t.highlights
                        .iter()
                        .find(|(s, h)| *s == session && h.id == id)
                }) else {
                    return choices;
                };
                for (index, title) in highlights::colours().into_iter().enumerate() {
                    let title = self.highlight_view.categories.label(index, title);
                    let colour = index.checked_sub(1).map(|i| i as u8);
                    choices.push(
                        Choice::new(title, move |v, _, cx| {
                            if let Some(library) = v.library() {
                                v.result(library.colour_highlight(session, id, colour), cx);
                                v.refresh_sessions([session], cx);
                            }
                        })
                        .current(colour == note.colour),
                    );
                }
            }
            Menu::RoomInput => {
                if let (Some(Dialog::Room(e)), Some(devices)) = (&self.dialog, &self.devices) {
                    for (key, name) in &devices.inputs {
                        let current = e.layout.device == *key;
                        let device = key.clone();
                        choices.push(
                            Choice::new(name, move |v, _, cx| {
                                if let Some(Dialog::Room(e)) = &mut v.dialog {
                                    e.choose_input(device);
                                    v.error = None;
                                    cx.notify();
                                }
                            })
                            .current(current),
                        );
                    }
                }
                if choices.is_empty() {
                    choices.push(Choice::new(tr("Unavailable"), |_, _, _| {}));
                }
            }
            Menu::Seat(i) => {
                let Some(Dialog::Room(editor)) = &self.dialog else {
                    return choices;
                };
                if let Some(seat) = editor.layout.seats.get(*i) {
                    let i = *i;
                    for name in self
                        .current_campaign()
                        .into_iter()
                        .flat_map(|c| &c.channel_members)
                    {
                        let speaker = name.clone();
                        choices.push(
                            Choice::new(name, move |v, _, cx| {
                                if let Some(Dialog::Room(editor)) = &mut v.dialog {
                                    editor.assign(i, speaker);
                                    cx.notify();
                                }
                            })
                            .current(seat.speaker == *name),
                        );
                    }
                }
            }
            Menu::Quick(id) => return self.quick_choices(*id),
            Menu::Sources => {
                if self.live.is_none()
                    && matches!(self.capture, CaptureState::Ready | CaptureState::Sharing(_))
                {
                    choices.push(Choice::new(tr("Sound Check"), |v, _, cx| {
                        v.show_sound_check(cx)
                    }));
                    if self.active.is_some() {
                        let title = self.template.as_ref().map_or_else(
                            || tr("Session templates").to_owned(),
                            |t| format!("{} · {}", tr("Session templates"), t.name),
                        );
                        choices.push(Choice::new(title, |v, _, cx| v.open_templates(cx)));
                    }
                }
                if self.live.is_none() && matches!(self.capture, CaptureState::Ready) {
                    choices.push(Choice::new(tr("In-person table…"), |v, _, cx| {
                        v.open_room(cx)
                    }));
                    // The primary Capture button already starts the first source.
                    for &source in self.sources.iter().skip(1) {
                        choices.push(Choice::new(tr(source.label()), move |v, _, cx| {
                            v.share(source, cx)
                        }));
                    }
                }
                if matches!(self.capture, CaptureState::Sharing(_)) {
                    choices.push(Choice::new(tr("Stop sharing"), |v, _, _| {
                        if let Some(stop) = v.stop_capture.take() {
                            v.capture = CaptureState::Stopping;
                            let _ = stop.send(());
                        }
                    }));
                }
                #[cfg(not(target_os = "macos"))]
                choices.push(Choice::new(tr("Refresh sharing sources"), |v, _, cx| {
                    v.refresh_sources(cx)
                }));
                if self.live.is_none()
                    && !matches!(
                        self.capture,
                        CaptureState::Choosing | CaptureState::Stopping
                    )
                {
                    choices.push(Choice::new(tr("Transcribe microphone only"), |v, _, cx| {
                        v.start_recording(true, cx)
                    }));
                }
            }
            Menu::Export
            | Menu::ExportFile
            | Menu::ExportSubtitle
            | Menu::OpenBrowser
            | Menu::ExportLan => return export_choices(menu),
            Menu::Listen => choices.extend(self.listen_choices()),
            Menu::ExportSpeakerTrack => choices.extend(self.speaker_file_choices()),
            Menu::ExportAudio => {
                choices.push(Choice::export(tr("Full recording"), Format::Recording));
                choices.push(Choice::export(tr("Selected clips"), Format::Clips));
                choices.push(Choice::new(tr("Mute range in copy"), |app, _, cx| {
                    app.preview_mute(cx);
                }));
                if self.exportable_speakers().is_some() {
                    choices.push(Choice::submenu(
                        "Speaker track (.wav)",
                        &Menu::ExportSpeakerTrack,
                    ));
                }
                for (index, (id, title)) in self.chapters.audio_chapters(self.session).enumerate() {
                    let mut chapter =
                        Choice::export(format!("{} · {title}", tr("Chapter")), Format::Chapter(id));
                    chapter.separator = index == 0;
                    choices.push(chapter);
                }
            }
            Menu::TranscriptActions => {
                if self.live.is_none()
                    && !self.merging
                    && self.rewhispering.is_none()
                    && !self.importing_zip
                    && self.active.is_some()
                {
                    choices.push(Choice::new(
                        tr("Resume Deferred transcription"),
                        |v, _, cx| v.resume_deferred(cx),
                    ));
                    choices.push(Choice::new(
                        tr("Restore Rewhisper suggestions"),
                        |v, _, cx| v.restore_proposals(cx),
                    ));
                }
                choices.push(Choice::new(tr("Keyboard shortcuts…"), |v, window, cx| {
                    v.show_shortcuts(window, cx)
                }));
                if self.page == Page::Transcript {
                    choices.push(
                        Choice::new(tr("Show confidence"), |v, _, cx| {
                            let mut settings = v.settings.clone();
                            settings.show_confidence = !settings.show_confidence;
                            if v.result(settings.save(), cx).is_some() {
                                let before = v.settings.presentation();
                                v.settings.show_confidence = settings.show_confidence;
                                v.sync_appearance(&before, cx);
                                v.confidence = Default::default();
                                cx.notify();
                            }
                        })
                        .current(self.settings.show_confidence),
                    );
                }
                if self.page == Page::Transcript && self.active.is_some() {
                    choices.push(Choice::new(tr("Find and Replace…"), |v, window, cx| {
                        v.open_replace(window, cx)
                    }));
                }
                if self.page == Page::Transcript && !self.selection.active() {
                    choices.push(Choice::new(tr("Multi-Select"), |v, window, cx| {
                        v.start_selection(None, window, cx)
                    }));
                }
                if let Some(id) = self.session {
                    let locked = self.transcript.as_ref().is_some_and(|data| {
                        data.sessions.iter().any(|s| s.id == id && s.read_only)
                    });
                    if self.live.is_none() {
                        let label = if locked {
                            tr("Unlock session")
                        } else {
                            tr("Lock session")
                        };
                        choices.push(Choice::new(label, move |app, _, cx| {
                            app.lock_session(id, !locked, cx)
                        }));
                    }
                    if self.page == Page::Transcript
                        && self.copy_ready()
                        && self.exportable_speakers().is_some()
                    {
                        choices.push(Choice::new(
                            tr("Transcribe speaker tracks…"),
                            move |v, _, cx| {
                                v.inspect_recording(recording_import::Source::Stored(id), cx)
                            },
                        ));
                    }
                    if !locked
                        && self.page == Page::Transcript
                        && self.live.is_none()
                        && self.rewhispering.is_none()
                    {
                        choices.push(Choice::new(tr("Rewhisper session"), move |v, _, cx| {
                            v.rewhisper_session(id, cx)
                        }));
                        if let Some(p) = self.exportable_speakers()
                            && let Some(track) = &p.speakers.selected
                            && let Some(label) = p.speakers.label()
                        {
                            let track = Arc::clone(track);
                            choices.push(Choice::new(
                                format!("{} · {label}", tr("Rewhisper")),
                                move |v, _, cx| v.rewhisper_solo(id, track, cx),
                            ));
                        }
                    }
                    choices.push(Choice::new(tr("Session statistics"), move |v, _, cx| {
                        v.open_statistics(id, cx)
                    }));
                    choices.push(Choice::new(tr("Quick markers"), move |v, _, cx| {
                        v.open_quick(id, cx)
                    }));
                    choices.push(Choice::new(tr("Recording health…"), move |v, _, cx| {
                        v.open_health(id, cx)
                    }));
                    choices.push(Choice::new(tr("Copy JSONL path"), move |v, _, cx| {
                        if let Some(library) = v.library() {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                library.feed_path(id).to_string_lossy().into_owned(),
                            ));
                            v.inform(tr("JSONL path copied"), cx);
                        }
                    }));
                }
                if self.active.is_some() {
                    choices.push(Choice::new(tr("Review correction files"), |v, _, cx| {
                        v.import_proposals(cx)
                    }));
                    choices.push(Choice::new(tr("Storage Manager"), |v, _, cx| {
                        v.open_storage(cx)
                    }));
                }
                choices.push(Choice::new(tr("Import from ZIP…"), |v, _, cx| {
                    v.import_zip(cx)
                }));
                choices.push(Choice::new(tr("Import recording…"), |v, _, cx| {
                    v.inspect_recording(recording_import::Source::Files, cx)
                }));
                choices.push(Choice::new(tr("Import Craig ZIP…"), |v, _, cx| {
                    v.inspect_recording(recording_import::Source::Craig, cx)
                }));
            }
            Menu::ImportTrack(index) => choices.extend(self.track_choices(*index)),
            Menu::FoundryCast => choices.extend(self.foundry_actor_choices()),
            Menu::ActorGroup(actor) => {
                if let Some(cast) = &self.cast {
                    let current = cast
                        .groups
                        .iter()
                        .find(|(_, members)| members.contains(actor))
                        .map(|(group, _)| group);
                    for group in std::iter::once(None).chain(cast.groups.keys().map(Some)) {
                        let actor = actor.clone();
                        let title = group.cloned().unwrap_or_default();
                        choices.push(
                            Choice::new(
                                group.map_or_else(|| tr("Ungrouped"), String::as_str),
                                move |v, _, cx| v.actor_action("assign", &actor, &title, cx),
                            )
                            .current(current == group),
                        );
                    }
                }
            }
            Menu::Speaker(_) | Menu::EditSpeaker | Menu::BatchSpeaker => {
                let current;
                let selected = match (menu, &self.dialog) {
                    (Menu::Speaker(id), _) => {
                        current = self.line(*id);
                        current.as_ref().map(|line| &line.speaker)
                    }
                    (Menu::EditSpeaker, Some(Dialog::Edit { speaker, .. })) => Some(speaker),
                    _ => None,
                };
                for name in self
                    .current_campaign()
                    .into_iter()
                    .flat_map(|campaign| &campaign.channel_members)
                {
                    let menu = menu.clone();
                    let speaker = name.clone();
                    choices.push(
                        Choice::new(name, move |v, _, cx| v.set_speaker(&menu, speaker, cx))
                            .current(Some(name) == selected),
                    );
                }
                if let Some(target) = self.guest_target(menu) {
                    for guest in self.eligible_guests(target.1) {
                        let menu = menu.clone();
                        let current = Some(&guest) == selected;
                        let title = format!("{} · {}", guest, tr("Session guest"));
                        choices.push(Choice::new(title, move |v, _, cx| {
                            if v.guest_target(&menu) == Some(target)
                                && v.eligible_guests(target.1).contains(&guest)
                            {
                                v.set_speaker(&menu, guest, cx);
                            } else {
                                v.inform(tr("The campaign or session changed. Choose the session again."), cx);
                            }
                        }).current(current));
                    }
                }
            }
            Menu::GmActor(session) => {
                let session = *session;
                let selected = self
                    .live
                    .as_ref()
                    .filter(|live| live.id == session)
                    .and_then(|live| live.gm_actor.as_ref()?.current());
                for name in self.gm_options(session) {
                    let current = Some(name.as_str()) == selected;
                    choices.push(
                        Choice::new(name.clone(), move |v, _, _| {
                            v.set_gm_actor(session, Some(name));
                        })
                        .current(current),
                    );
                }
            }
            Menu::Actor(_) | Menu::EditActor | Menu::BatchActor => {
                let selected = match (menu, &self.dialog) {
                    (Menu::Actor(id), _) => self
                        .line(*id)
                        .and_then(|line| line.actor.as_deref().map(str::to_lowercase)),
                    (Menu::EditActor, Some(Dialog::Edit { actor, .. })) => {
                        actor.as_deref().map(str::to_lowercase)
                    }
                    _ => None,
                };
                for actor in
                    std::iter::once(None).chain(self.actor_options(menu).into_iter().map(Some))
                {
                    let menu = menu.clone();
                    let current = actor.as_deref().map(str::to_lowercase) == selected;
                    let title = actor.clone().unwrap_or_else(|| tr("No actor").into());
                    choices.push(
                        Choice::new(title, move |v, _, cx| match menu {
                            Menu::Actor(id) => {
                                v.change_turn(id, TurnEdit::Actor(actor.as_deref()), cx)
                            }
                            Menu::BatchActor => {
                                v.apply_selection(Some(&menu), actor.as_deref(), cx)
                            }
                            _ => {
                                if let Some(Dialog::Edit { actor: field, .. }) = &mut v.dialog {
                                    *field = actor;
                                }
                            }
                        })
                        .current(current),
                    );
                }
            }
            Menu::KnowledgeStatus => return self.journal_status_choices(),
            Menu::KnowledgeGroup => return self.board_choices(),
            Menu::KnowledgeOrder => return self.order_choices(),
            Menu::KnowledgeProvider(source) => return self.transfer_choices(*source),
            Menu::Account => {
                if let Some(host) = self.demo_host.clone() {
                    choices.push(Choice::new(tr("Sign out"), move |_, window, cx| {
                        let _ = host.update(cx, |host, cx| {
                            host.demo = None;
                            window.focus(&host.focus, cx);
                            cx.notify();
                        });
                    }));
                } else if self.server.account_name().is_none() {
                    choices.push(Choice::new(tr("Sign in"), |v, _, cx| v.open_sign_in(cx)));
                } else if self.server.can_manage() {
                    choices.push(Choice::new(tr("Profile"), |v, _, cx| {
                        v.load_personal(Some(server::AccountPage::Profile), cx)
                    }));
                    choices.push(Choice::new(tr("Preferences"), |v, _, cx| {
                        v.load_personal(Some(server::AccountPage::Preferences), cx)
                    }));
                    choices.push(Choice::new(tr("Security"), |v, _, cx| {
                        v.security_settings(cx)
                    }));
                    choices.push(Choice::new(
                        format!(
                            "{} · {}",
                            tr(quill_design::navigation::Page::Handoffs.title()),
                            tr("Browser")
                        ),
                        |v, _, cx| v.open_transfers(cx),
                    ));
                    choices.push(Choice::new(tr("Sign out"), |v, _, cx| {
                        v.confirm_sign_out(cx)
                    }));
                } else {
                    choices.push(Choice::new(tr("Connected Devices"), |v, _, cx| {
                        v.settings_at(SettingsPage::Devices, cx)
                    }));
                }
            }
            Menu::NewNoteAudience => {
                for (a, selected) in self.note_audiences() {
                    choices.push(
                        Choice::new(tr(a.label_key()), move |v, _, cx| {
                            v.select_note_audience(a, cx)
                        })
                        .current(selected),
                    );
                }
            }
            Menu::ServerDestination => {
                for entry in quill_sync::signin::locations() {
                    choices.push(
                        Choice::new(&entry.name, move |v, _, cx| {
                            v.server.destination(Some(entry.clone()), cx)
                        })
                        .current(self.server.location.as_ref() == Some(entry)),
                    );
                }
                choices.push(
                    Choice::new(tr("Self-hosted"), |v, _, cx| v.server.destination(None, cx))
                        .current(self.server.location.is_none()),
                );
                for (index, saved) in self.saved_servers.custom().enumerate() {
                    let location = saved.location();
                    let current = self.server.location.as_ref() == Some(&location);
                    let mut item = Choice::new(location.name.clone(), move |v, _, cx| {
                        v.server.destination(Some(location), cx)
                    })
                    .current(current);
                    item.separator = index == 0;
                    item.remove = Some(Remove::Server(saved.url.clone()));
                    choices.push(item);
                }
            }
            Menu::Language => {
                let Some(Dialog::Settings { draft, .. }) = &self.dialog else {
                    return choices;
                };
                for &(code, name, _) in i18n::LANGUAGES {
                    choices.push(
                        Choice::new(name, move |v, _, cx| {
                            if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                draft.language = code.into();
                                cx.notify();
                            }
                        })
                        .current(i18n::name(&draft.language) == name),
                    );
                }
            }
            Menu::Provider | Menu::AssistantModel | Menu::InputDevice | Menu::OutputDevice => {
                let Some(Dialog::Settings {
                    draft,
                    assistant_model,
                    ..
                }) = &self.dialog
                else {
                    return choices;
                };
                if *menu == Menu::Provider {
                    for &(id, label, models) in PROVIDERS {
                        choices.push(
                            Choice::new(tr(label), move |v, _, cx| {
                                if let Some(Dialog::Settings {
                                    draft,
                                    assistant_model,
                                    ..
                                }) = &mut v.dialog
                                {
                                    v.assistant.key_status = None;
                                    draft.assistant_provider = id.into();
                                    assistant_model
                                        .update(cx, |text, cx| text.emplace(models[0], cx));
                                }
                            })
                            .current(draft.assistant_provider == id),
                        );
                    }
                } else if *menu == Menu::AssistantModel {
                    let (_, _, models) = PROVIDERS
                        .iter()
                        .find(|(id, _, _)| draft.assistant_provider == *id)
                        .unwrap_or(&PROVIDERS[0]);
                    for &name in *models {
                        choices.push(
                            Choice::new(name, move |v, _, cx| {
                                if let Some(Dialog::Settings {
                                    assistant_model, ..
                                }) = &v.dialog
                                {
                                    assistant_model.update(cx, |text, cx| text.emplace(name, cx));
                                }
                            })
                            .current(name == assistant_model.read(cx).as_str()),
                        );
                    }
                } else {
                    let input = *menu == Menu::InputDevice;
                    let (selected, devices) = if input {
                        (
                            &draft.input_device,
                            self.devices.as_ref().map(|d| &d.inputs),
                        )
                    } else {
                        (
                            &draft.output_device,
                            self.devices.as_ref().map(|d| &d.outputs),
                        )
                    };
                    let options = std::iter::once((None, tr("System default"))).chain(
                        devices
                            .into_iter()
                            .flatten()
                            .map(|(id, title)| (Some(id.clone()), title.as_str())),
                    );
                    for (target, title) in options {
                        let current = *selected == target;
                        choices.push(
                            Choice::new(title, move |v, _, _| {
                                if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                    if input {
                                        draft.input_device = target;
                                    } else {
                                        draft.output_device = target;
                                    }
                                }
                            })
                            .current(current),
                        );
                    }
                }
            }
        }
        choices
    }

    pub(super) fn pick_session(&mut self, id: Option<Uuid>, cx: &mut Context<Self>) {
        self.nav.forget_source();
        self.resume_session = None;
        if let Some(campaign) = self.active
            && self.settings.remember_session(campaign, id)
        {
            self.result(self.settings.save(), cx);
        }
        self.session = id;
        self.select_recording(cx);
        self.page = Page::Transcript;
        if self.inspector == Page::Curate || self.knowledge_tool(Page::Curate) {
            self.load_chapters(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_pins_browser_and_zip_before_the_three_export_groups() {
        let choices = export_choices(&Menu::Export);
        assert_eq!(choices.len(), 5);
        assert!(matches!(choices[0].pick, Pick::Submenu(Menu::OpenBrowser)));
        assert!(matches!(choices[1].pick, Pick::Export(Format::Zip)));
        assert!(matches!(choices[2].pick, Pick::Submenu(Menu::ExportFile)));
        assert!(matches!(
            choices[3].pick,
            Pick::Submenu(Menu::ExportSubtitle)
        ));
        assert!(matches!(choices[4].pick, Pick::Submenu(Menu::ExportAudio)));
        for (index, choice) in choices.iter().enumerate() {
            assert_eq!(choice.separator, index == 2);
        }
    }

    #[test]
    fn export_groups_keep_both_html_audio_choices_and_both_subtitle_formats() {
        for (menu, formats) in [
            (
                Menu::ExportFile,
                &[
                    Format::Markdown,
                    Format::Text,
                    Format::Csv,
                    Format::Pdf,
                    Format::Html(false),
                    Format::Html(true),
                ][..],
            ),
            (Menu::ExportSubtitle, &[Format::Srt, Format::WebVtt][..]),
        ] {
            let choices = export_choices(&menu);
            assert_eq!(choices.len(), formats.len() + 2);
            assert!(choices[formats.len()].separator);
            assert!(
                choices[formats.len()..]
                    .iter()
                    .all(|c| matches!(c.pick, Pick::Run(_)))
            );
            for (choice, expected) in choices.iter().zip(formats) {
                assert!(matches!(choice.pick, Pick::Export(format) if format == *expected));
            }
        }
    }

    #[test]
    fn clicking_a_submenu_keeps_keyboard_focus_when_the_clicked_row_disappears() {
        let mut checked_disappearing_row = false;
        for mut menu in [Menu::Export, Menu::OpenBrowser] {
            let parent = menu.clone();
            let mut parents = Vec::new();
            let root = export_choices(&menu);
            for (index, choice) in root.iter().enumerate() {
                let Pick::Submenu(child) = choice.pick else {
                    continue;
                };
                // Local network opens a shorter submenu. Its trigger row disappears.
                let mut focused_row = Some(index);
                let cursor = change_level(&mut menu, &mut parents, Some((child, index)), || {
                    focused_row = None;
                })
                .expect("enter submenu");
                assert_eq!(focused_row, None);
                assert_eq!(cursor.index, 0);
                assert!(&menu == child);
                if menu == Menu::ExportLan {
                    assert!(index >= export_choices(&menu).len());
                    checked_disappearing_row = true;
                }
                let cursor = change_level(&mut menu, &mut parents, None, || {}).expect("go back");
                assert!(menu == parent);
                assert_eq!(cursor.index, index);
                assert!(parents.is_empty());
            }
        }
        assert!(checked_disappearing_row);
    }

    #[test]
    fn local_network_submenu_restores_each_parent_in_order() {
        let browser = export_choices(&Menu::OpenBrowser);
        let lan = export_choices(&Menu::ExportLan);
        assert_eq!(browser.len(), 5);
        assert_eq!(lan.len(), 4);
        for menu in [&browser, &lan] {
            assert!(menu[2].separator);
            assert!(menu[2..4].iter().all(|c| matches!(c.pick, Pick::Run(_))));
        }
        assert!(matches!(browser[4].pick, Pick::Submenu(Menu::ExportLan)));
        let mut menu = Menu::Export;
        let mut parents = Vec::new();
        let mut focused = 0;
        for (target, expected, index) in [
            (Some((&Menu::OpenBrowser, 0)), Menu::OpenBrowser, 0),
            (Some((&Menu::ExportLan, 4)), Menu::ExportLan, 0),
            (None, Menu::OpenBrowser, 4),
            (None, Menu::Export, 0),
        ] {
            let cursor = change_level(&mut menu, &mut parents, target, || focused += 1)
                .expect("change menu level");
            assert!(menu == expected);
            assert_eq!(cursor.index, index);
        }
        assert_eq!(focused, 4);
    }

    #[test]
    fn highlight_arrows_follow_two_rows_of_five_and_a_theme_reset() {
        assert_eq!(highlights::colours().len(), 1 + 2 * SWATCH_COLUMNS);
        for column in 1..=SWATCH_COLUMNS {
            let below = swatch_destination(column, "down");
            assert_eq!(below, column + SWATCH_COLUMNS);
            assert_eq!(swatch_destination(below, "up"), column);
            assert_eq!(swatch_destination(below, "down"), 0);
        }
        assert_eq!(swatch_destination(0, "right"), 1);
        assert_eq!(swatch_destination(0, "left"), 10);
        assert_eq!(swatch_destination(5, "right"), 6);
        assert_eq!(swatch_destination(6, "left"), 5);
        assert_eq!(swatch_destination(0, "home"), 1);
        assert_eq!(swatch_destination(10, "end"), 0);
    }

    fn options() -> Vec<Choice> {
        ["No actor", "Cassandra", "Cyril", "Cyrene", "Émile"]
            .into_iter()
            .map(|name| Choice::new(name, |_, _, _| {}))
            .collect()
    }

    #[test]
    fn gm_filter_includes_the_pinned_first_actor() {
        let choices = ["GM", "Briar", "Mara"].map(|name| Choice::new(name, |_, _, _| {}));
        let mut filter = ActorFilter::new(&choices, false);
        filter.update(Some("gm"));
        assert_eq!(filter.rows, [0]);
        filter.update(None);
        filter.update(None);
        filter.update(Some("ar"));
        assert_eq!(filter.rows, [1, 2]);
    }

    #[test]
    fn actor_filter_persists_through_pauses_arrows_and_unmatched_queries() {
        let choices = options();
        let mut cursor = Cursor {
            actor_filter: Some(ActorFilter::new(&choices, true)),
            ..Default::default()
        };
        let now = Instant::now();
        cursor.typeahead("Y", now, &choices);
        cursor.typeahead("r", now + Duration::from_secs(4), &choices);
        assert_eq!(cursor.count(&choices), 2);
        assert_eq!(cursor.original(cursor.index), Some(2));
        cursor.navigate("down", &choices);
        assert_eq!(cursor.original(cursor.index), Some(3));
        cursor.typeahead("x", now + Duration::from_secs(5), &choices);
        cursor.navigate("end", &choices);
        assert_eq!(cursor.original(cursor.index), None);
        cursor.filter_actors(None);
        assert_eq!(cursor.original(cursor.index), Some(2));
        cursor.filter_actors(None);
        cursor.filter_actors(None);
        assert_eq!(cursor.count(&choices), choices.len());
        assert_eq!(cursor.original(cursor.index), Some(0));
        cursor.typeahead("É", now, &choices);
        assert_eq!(cursor.original(cursor.index), Some(4));
    }

    #[test]
    fn actor_prefixes_rank_first_even_after_scrolling_past_the_first_page() {
        let mut choices = options();
        choices.extend((0..150).map(|i| Choice::new(format!("Alias {i}"), |_, _, _| {})));
        choices.push(Choice::new("Lia", |_, _, _| {}));
        let mut cursor = Cursor {
            actor_filter: Some(ActorFilter::new(&choices, true)),
            ..Default::default()
        };
        cursor.navigate("end", &choices);
        cursor.typeahead("lia", Instant::now(), &choices);
        assert_eq!(cursor.count(&choices), 151);
        assert_eq!(cursor.original(cursor.index), Some(155));
        cursor.navigate("pagedown", &choices);
        assert_eq!(cursor.original(cursor.index), Some(14));
        cursor.typeahead("s 143", Instant::now(), &choices);
        assert_eq!(cursor.count(&choices), 1);
        assert_eq!(cursor.original(cursor.index), Some(148));
    }

    #[test]
    fn quick_prefix_keeps_first_match_and_expires_between_names() {
        let choices = options();
        let mut cursor = Cursor::default();
        let now = Instant::now();
        cursor.typeahead("c", now, &choices);
        assert_eq!(cursor.index, 1);
        cursor.typeahead("Y", now + Duration::from_millis(110), &choices);
        assert_eq!(cursor.index, 2);
        cursor.typeahead("é", now + Duration::from_secs(2), &choices);
        assert_eq!(cursor.index, 4);
        cursor.typeahead("x", now + Duration::from_millis(2100), &choices);
        assert_eq!(cursor.index, 4);
    }

    #[test]
    fn date_prefix_skips_day_padding_and_can_include_spaces() {
        let choices =
            ["All sessions", " 3 Jan", " 3 May"].map(|name| Choice::new(name, |_, _, _| {}));
        let mut cursor = Cursor::default();
        let now = Instant::now();
        for key in ["3", " ", "m"] {
            cursor.typeahead(key, now, &choices);
        }
        assert_eq!(cursor.index, 2);
    }

    #[test]
    fn arrow_navigation_wraps_restarts_typing_and_handles_an_empty_roster() {
        let choices = options();
        let mut cursor = Cursor::default();
        cursor.navigate("up", &[]);
        cursor.navigate("up", &choices);
        assert_eq!(cursor.index, 4);
        cursor.navigate("down", &choices);
        assert_eq!(cursor.index, 0);
        let now = Instant::now();
        cursor.typeahead("c", now, &choices);
        cursor.navigate("end", &choices);
        cursor.typeahead("c", now, &choices);
        assert_eq!(cursor.index, 1);
        cursor.navigate("pagedown", &choices);
        assert_eq!(cursor.index, 4);
        cursor.navigate("pageup", &choices);
        assert_eq!(cursor.index, 0);
    }

    #[test]
    fn bin_focus_never_transfers_to_another_session() {
        let mut choices = options();
        choices[1].remove = Some(Remove::Session(Uuid::new_v4()));
        let mut cursor = Cursor::default();
        cursor.navigate("right", &choices);
        assert!(!cursor.bin);
        cursor.navigate("down", &choices);
        cursor.navigate("right", &choices);
        assert!(cursor.bin);
        cursor.navigate("down", &choices);
        assert!(!cursor.bin);
    }
}
