use super::palette::{Palette, resolve, themes};
use super::*;

// Tooltip and text field views render on this window's GPUI thread too.
thread_local! { static ACTIVE: Cell<Palette> = Cell::new(themes()[0].palette(false)); }

#[derive(Clone, Copy)]
pub(super) struct Tint(fn(Palette) -> u32);
pub(super) const BACKGROUND: Tint = Tint(|p| p.paper);
pub(super) const PANEL: Tint = Tint(|p| p.panel);
pub(super) const SIDEBAR: Tint = Tint(|p| p.sidebar);
pub(super) const TEXT: Tint = Tint(|p| p.text);
pub(super) const BORDER: Tint = Tint(|p| p.border);
pub(super) const MUTED: Tint = Tint(|p| p.muted);
pub(super) const ACCENT: Tint = Tint(|p| p.accent);
pub(super) const SECONDARY: Tint = Tint(|p| p.secondary);
pub(super) const DANGER: Tint = Tint(|p| p.danger);
pub(super) const SELECTED: Tint = Tint(|p| p.selected);
pub(super) const FOUNDRY: Tint = Tint(|p| p.foundry);
pub(super) const ENCOUNTER: Tint = Tint(|p| p.encounter);
pub(super) const HIGHLIGHT: Tint = Tint(|p| p.highlight);

pub(super) fn color(tint: Tint) -> gpui::Rgba {
    rgb(tint.0(ACTIVE.get()))
}

pub(super) fn sync(settings: &Settings, cx: &mut gpui::App) {
    let (choice, light) = resolve(&settings.colour_theme, settings.light_mode);
    let palette = choice.palette(light);
    let previous = ACTIVE.replace(palette);
    let appearance = if light {
        gpui_base::ThemeAppearance::Light
    } else {
        gpui_base::ThemeAppearance::Dark
    };
    let current = gpui_base::Theme::global(cx);
    if previous == palette
        && current.appearance == appearance
        && current.tokens.colors.background == color(BACKGROUND).into()
        && current.tokens.colors.primary == color(ACCENT).into()
    {
        return;
    }
    cx.set_window_appearance(Some(if light {
        gpui::WindowAppearance::Light
    } else {
        gpui::WindowAppearance::Dark
    }));
    let theme = gpui_base::Theme::global_mut(cx);
    theme.appearance = appearance;
    let colors = &mut theme.tokens.colors;
    colors.background = color(BACKGROUND).into();
    colors.foreground = color(TEXT).into();
    colors.surface = color(PANEL).into();
    colors.surface_foreground = colors.foreground;
    colors.primary = color(ACCENT).into();
    colors.primary_foreground = colors.background;
    colors.secondary = color(SECONDARY).into();
    colors.secondary_foreground = colors.background;
    colors.accent = color(SELECTED).into();
    colors.accent_foreground = colors.primary;
    colors.muted = color(SIDEBAR).into();
    colors.muted_foreground = color(MUTED).into();
    colors.destructive = color(DANGER).into();
    colors.destructive_foreground = colors.background;
    colors.border = color(BORDER).into();
    colors.input = colors.border;
    colors.ring = colors.primary;
    colors.selection = color(HIGHLIGHT).into();
}

fn mark(size: f32, p: Palette) -> Div {
    let layer = |name: &'static str, ink| {
        gpui::svg()
            .absolute()
            .inset_0()
            .size_full()
            .path(name)
            .text_color(rgb(ink))
    };
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(layer("die.svg", p.die))
        .child(layer("quill.svg", p.quill))
}

pub(super) fn brand_mark(size: f32) -> Div {
    mark(size, ACTIVE.get())
}

impl Desktop {
    pub(super) fn theme_settings(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        let (active, light) = resolve(&draft.colour_theme, draft.light_mode);
        let mut form = div().flex().flex_col().gap_2().child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Colour theme"),
                )
                .children(
                    [(false, "Dark", "moon.svg"), (true, "Light", "sun.svg")].map(
                        |(mode, title, icon)| {
                            let current = mode == light;
                            control(title)
                                .flex()
                                .items_center()
                                .gap_1()
                                .aria_selected(current)
                                .when(current, |b| {
                                    b.bg(color(ACCENT)).text_color(color(BACKGROUND))
                                })
                                .child(glyph(icon, 14., if current { BACKGROUND } else { TEXT }))
                                .child(title)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                        draft.colour_theme = active.name.into();
                                        draft.light_mode = mode;
                                        cx.notify();
                                    }
                                }))
                        },
                    ),
                ),
        );
        for row in themes().chunks(3) {
            let mut cards = div().flex().flex_none().gap_2();
            for theme in row {
                let p = theme.palette(light);
                let selected = active.name == theme.name;
                cards = cards.child(
                    div()
                        .id(theme.name)
                        .role(Role::Button)
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .rounded_md()
                        .px_2()
                        .text_size(px(13.))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(40.))
                        .border_1()
                        .border_color(rgb(p.border))
                        .bg(rgb(p.paper))
                        .text_color(rgb(p.text))
                        .aria_selected(selected)
                        .aria_label(theme.name)
                        .when(selected, |card| card.border_2().border_color(rgb(p.accent)))
                        .hover(|card| card.opacity(1.).border_color(rgb(p.secondary)))
                        .focus_visible(|card| card.border_2().border_color(rgb(p.secondary)))
                        .child(mark(27., p))
                        .child(div().flex_1().min_w_0().truncate().child(theme.name))
                        .when(selected, |card| {
                            card.child(
                                gpui::svg()
                                    .size(px(14.))
                                    .path("check.svg")
                                    .text_color(rgb(p.accent)),
                            )
                        })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                draft.colour_theme = theme.name.into();
                                draft.light_mode = light;
                                cx.notify();
                            }
                        })),
                );
            }
            for _ in row.len()..3 {
                cards = cards.child(div().flex_1());
            }
            form = form.child(cards);
        }
        form
    }
    pub(super) fn theme_toggle(&self, cx: &Context<Self>) -> Stateful<Div> {
        let (selected, light) = resolve(&self.settings.colour_theme, self.settings.light_mode);
        let target = if light {
            "Switch to dark mode"
        } else {
            "Switch to light mode"
        };
        div()
            .id("theme-switch")
            .role(Role::Button)
            .aria_label(target)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .ml_1()
            .w(px(40.))
            .p(px(2.))
            .flex()
            .when(light, |track| track.justify_end())
            .rounded_full()
            .bg(color(BORDER))
            .border_1()
            .border_color(color(MUTED))
            .hover(|style| style.border_color(color(ACCENT)))
            .focus_visible(|style| style.border_color(color(ACCENT)))
            .child(
                div()
                    .size(px(18.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(color(ACCENT))
                    .child(
                        gpui::svg()
                            .path(if light { "sun.svg" } else { "moon.svg" })
                            .size(px(13.))
                            .text_color(color(BACKGROUND)),
                    ),
            )
            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(target.into())).into())
            .on_click(cx.listener(move |view, _, _, cx| {
                view.settings.colour_theme = selected.name.into();
                view.settings.light_mode = !light;
                view.result(view.settings.save(), cx);
                cx.notify();
            }))
    }
}
