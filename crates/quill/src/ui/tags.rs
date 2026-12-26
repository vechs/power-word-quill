//! Classification is independent of speaker panels and sticky note colour IDs.
use super::*;
use quill_core::classification::{TAGS, suggest};

// Keep the same six hit targets even on a short, selected passage. Reserve
// the outline and bottom corner up front so selection never resizes a row.
const CORNER_RADIUS: f32 = 8.;
const EXTENSION: f32 = 6.;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Metrics {
    pub large: bool,
}

impl Metrics {
    fn width(self) -> f32 {
        if self.large { 24. } else { 12. }
    }
    fn height(self) -> f32 {
        if self.large { 24. } else { 10. }
    }
    fn strip(self) -> f32 {
        self.height() * TAGS.len() as f32
    }
    pub fn row(self) -> f32 {
        self.strip() + 2. + CORNER_RADIUS
    }
    pub fn inset(self) -> f32 {
        self.width() + 10.
    }
}

// Keep the order in classification::TAGS. The presets are display palettes,
// checked for separation under simulated colour vision deficiencies in tests.
pub(super) const TABS: [[u32; 6]; vision::PROFILES.len()] = [
    [0xff666d, 0xffd458, 0x50d597, 0x62afff, 0xbb8aff, 0xffffff],
    [0xe4772e, 0xfdda37, 0x44d8d5, 0x4995ee, 0xa7486e, 0xffffff],
    [0xf74042, 0xfec45c, 0x44dfaf, 0x3288ae, 0xb577b6, 0xffffff],
    [0xff7b18, 0xf6fd43, 0x68d09e, 0x3969ce, 0xdc98ff, 0xffffff],
    [0x181818, 0xd0d0d0, 0x484848, 0xa0a0a0, 0x737373, 0xffffff],
];

pub(super) fn name(tag: &str) -> &'static str {
    match tag {
        "ic" => tr("In Character"),
        "ooc" => tr("Out of Character"),
        "narration" => tr("Narration"),
        "rules" => tr("Rules"),
        "table" => tr("Table Talk"),
        _ => tr("Unclassified"),
    }
}

// Small geometric marks stay aligned with the same six slots in every language.
fn symbol(index: usize, ink: gpui::Rgba) -> Div {
    let bar = |w, h| div().flex_none().w(px(w)).h(px(h)).bg(ink);
    let mark = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(2.));
    match index {
        0 => mark.child(bar(6., 6.).rounded_full()),
        1 => mark
            .child(bar(3., 3.).rounded_full())
            .child(bar(3., 3.).rounded_full()),
        2 => mark.child(bar(8., 2.)),
        3 => mark.child(bar(2., 6.)).child(bar(2., 6.)),
        4 => mark.child(bar(6., 2.)).child(bar(2., 6.).absolute()),
        _ => mark.child(div().size(px(6.)).border_1().border_color(ink)),
    }
}

pub(super) fn tab(index: usize, surface: gpui::Rgba) -> Div {
    let fill = rgb(TABS[vision_profile()][index]);
    vision::swatch(fill, surface).when(vision_profile() != 0, |tab| {
        tab.child(symbol(index, vision::on_fill(fill)))
    })
}

pub(super) fn status(tag: &str, surface: gpui::Rgba) -> Div {
    let index = TAGS.iter().position(|item| *item == tag).unwrap_or(5);
    let shade = rgb(vision::readable(
        TABS[vision_profile()][index],
        vision::raw(surface),
    ));
    div()
        .flex()
        .items_center()
        .gap_1()
        .flex_none()
        .when(vision_profile() != 0, |row| row.child(symbol(index, shade)))
        .child(
            label(name(tag))
                .text_color(shade)
                .font_weight(gpui::FontWeight::MEDIUM),
        )
}

impl Desktop {
    pub(super) fn classification_picker(
        &self,
        line: &Line,
        surface: gpui::Rgba,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let help = tr("Change from here to the end of this speaker block");
        self.picker(
            Menu::LineTag(line.id),
            control(SharedString::from(format!("tag-menu-{}", line.id)))
                .aria_label(format!("{} · {help}", name(&line.tag)))
                .flex()
                .items_center()
                .gap_1()
                .py_0()
                .px_1()
                .bg(surface)
                .child(status(&line.tag, surface))
                .child(glyph("chevron-down.svg", 11., MUTED))
                .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.into())).into()),
            cx,
        )
    }

    pub(super) fn suggest_tag(&mut self, cx: &mut Context<Self>) {
        let gm = self.current_campaign().and_then(|c| c.gm.clone());
        if let Some(Dialog::Edit {
            text,
            actor,
            speaker,
            tag,
            ..
        }) = &mut self.dialog
        {
            *tag = suggest(
                text.read(cx).as_str(),
                actor.as_deref(),
                gm.as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(speaker)),
            )
            .into();
            cx.notify();
        }
    }

    pub(super) fn tag_strip(
        &self,
        line: &Line,
        surface: gpui::Rgba,
        rounded_top: bool,
        inset: gpui::Point<f32>,
        cx: &Context<Self>,
    ) -> Div {
        let id = line.id;
        let enabled = !self.selection.active();
        let targets = self.timeline.targets;
        div()
            .absolute()
            .top(px(inset.y))
            // Include the extension in the hit area so the pointer stays on
            // the same button when following a tab into the right gutter.
            .right(px(-EXTENSION))
            .w(px(targets.width() + inset.x + EXTENSION))
            .h(px(targets.strip()))
            .flex()
            .flex_col()
            .children(TAGS.into_iter().enumerate().map(|(index, tag)| {
                let active = line.tag == tag;
                let hovered = enabled && self.tag_hover == Some((id, tag));
                let title = name(tag);
                div()
                    .id(SharedString::from(format!("tag-{id}-{tag}")))
                    .role(Role::Button)
                    .aria_label(title)
                    .aria_selected(active)
                    .aria_disabled(!enabled)
                    .flex_none()
                    .h(px(targets.height()))
                    .relative()
                    .child(
                        tab(index, surface)
                            .absolute()
                            .inset_0()
                            .when(active || hovered, |s| s.rounded_r(px(2.)))
                            .when(index == 0 && rounded_top, |s| {
                                s.rounded_tr(px(CORNER_RADIUS - inset.x))
                            })
                            .when(!active, |swatch| {
                                if hovered {
                                    swatch.right(px(EXTENSION / 2.))
                                } else {
                                    swatch.right(px(EXTENSION + inset.x))
                                }
                            }),
                    )
                    .when(!enabled, |t| {
                        t.block_mouse_except_scroll().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |v, event, window, cx| {
                                v.selection_press(id, event, window, cx)
                            }),
                        )
                    })
                    .when(enabled, |t| {
                        t.cursor_pointer()
                            .focusable()
                            .tab_stop(active)
                            .focus_visible(|s| s.border_1().border_color(color(TEXT)))
                            .on_hover(cx.listener(move |v, hover: &bool, _, cx| {
                                if *hover || v.tag_hover == Some((id, tag)) {
                                    v.tag_hover = hover.then_some((id, tag));
                                    cx.notify();
                                }
                            }))
                            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.into())).into())
                            .on_click(cx.listener(move |v, event: &ClickEvent, window, cx| {
                                if event.is_keyboard() {
                                    v.open_edit(id, window, cx);
                                    return;
                                }
                                window.focus(&v.focus, cx);
                                v.change_turn(id, TurnEdit::Tag(tag), cx);
                            }))
                    })
            }))
    }

    // The list reserves a left gutter for the whole circular control. Only
    // its hit area accepts insertion, leaving the rest of the rule inert.
    pub(super) fn insert_control(&self, id: Uuid, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!("insert-{id}")))
            .role(Role::Button)
            .aria_label(tr("Add Manual Entry"))
            .focusable()
            .tab_stop(true)
            .absolute()
            .left(px(-16.))
            .top(px(-8.))
            .w(px(38.))
            .h(px(26.))
            .cursor_pointer()
            .opacity(0.)
            .hover(|s| s.opacity(1.))
            .focus_visible(|s| s.opacity(1.))
            .on_hover(cx.listener(move |v, hover: &bool, _, cx| {
                if *hover || v.insert_hover == Some(id) {
                    v.insert_hover = hover.then_some(id);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .absolute()
                    .left(px(3.))
                    .top(px(1.))
                    .size(px(24.))
                    .rounded_full()
                    .bg(rgb(0x268651))
                    .border_1()
                    .border_color(rgb(0x6ee7a2))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().w(px(12.)).h(px(2.)).bg(rgb(0xffffff)))
                    .child(div().absolute().w(px(2.)).h(px(12.)).bg(rgb(0xffffff))),
            )
            .on_click(cx.listener(move |v, _, window, cx| {
                window.focus(&v.focus, cx);
                v.add_manual_entry(id, None, cx);
            }))
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    #[test]
    fn equal_targets_fit_inside_rows_without_covering_controls() {
        let compact = Metrics::default();
        assert_eq!((compact.row(), compact.inset()), (70., 22.));
        let large = Metrics { large: true };
        assert!(large.width() >= 24. && large.height() >= 24.);
        for style in [compact, large] {
            assert!(style.inset() > style.width() + 3.);
            assert_eq!(style.row() - 2. - CORNER_RADIUS, style.height() * 6.);
        }
    }
}
