//! Classification is independent of speaker panels and sticky note colour IDs.
use super::*;
use quill_core::classification::{TAGS, suggest};

pub(super) const PROFILES: [&str; 4] = ["", "deuteranopia", "tritanopia", "protanopia"];

pub(super) fn profile_name(id: &str) -> &'static str {
    match id {
        "deuteranopia" => tr("Deuteranopia"),
        "tritanopia" => tr("Tritanopia"),
        "protanopia" => tr("Protanopia"),
        _ => tr("Standard"),
    }
}

// Preserve the category order. Hue, lightness, labels, and the projecting
// active tab carry the same information when two hues look similar.
const TABS: [[u32; 6]; 4] = [
    [0xff666d, 0xffd458, 0x50d597, 0x62afff, 0xbb8aff, 0xffffff],
    [0xe4772e, 0xffe256, 0x54cbb4, 0x5098eb, 0xce8cce, 0xffffff],
    [0xf54e57, 0xffcf73, 0x44dfaf, 0x3288ae, 0xed92c0, 0xffffff],
    [0xff9852, 0xffeb70, 0x44cbbc, 0x497cdb, 0xdba5f8, 0xffffff],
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

fn ink(tag: &str) -> gpui::Rgba {
    let index = TAGS.iter().position(|item| *item == tag).unwrap_or(5);
    rgb(TABS[vision_profile()][index])
}

pub(super) fn status(tag: &str) -> Div {
    let base = u32::from(ink(tag)) >> 8;
    let surface = u32::from(color(PANEL)) >> 8;
    let text = u32::from(color(TEXT)) >> 8;
    let shade = (0..=20)
        .map(|step| palette::mix(base, text, step * 5))
        .find(|&shade| palette::contrast(shade, surface) >= 4.5)
        .unwrap_or(text);
    label(name(tag))
        .text_color(rgb(shade))
        .font_weight(gpui::FontWeight::MEDIUM)
        .flex_none()
}

impl Desktop {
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

    pub(super) fn tag_strip(&self, line: &Line, cx: &Context<Self>) -> Div {
        let id = line.id;
        let enabled = !self.selection.active();
        div()
            .absolute()
            .top(px(3.))
            .bottom(px(3.))
            .right(px(-5.))
            .w(px(18.))
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(TAGS.into_iter().map(|tag| {
                let active = line.tag == tag;
                let title = name(tag);
                div()
                    .id(SharedString::from(format!("tag-{id}-{tag}")))
                    .role(Role::Button)
                    .aria_label(title)
                    .aria_selected(active)
                    .aria_disabled(!enabled)
                    .flex_1()
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(2.))
                            .bg(ink(tag))
                            .when(!active, |swatch| {
                                if enabled && self.tag_hover == Some((id, tag)) {
                                    swatch.left(px(2.)).right(px(3.))
                                } else {
                                    swatch.left(px(4.)).right(px(6.)).opacity(0.72)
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
