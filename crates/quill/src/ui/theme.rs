use super::palette::{CUSTOM, Palette, Theme, custom, parse_hex, resolve, themes};
use super::*;
use crate::store::CustomTheme;

// Tooltip and text field views render on this window's GPUI thread too.
thread_local! {
    static INTERFACE: Cell<u16> = const {Cell::new(100)};
    static VISION: Cell<usize> = const { Cell::new(0) };
    static ACTIVE: Cell<Palette> = Cell::new(themes()[0].palette(false));
    static BASE: Cell<Option<Palette>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
pub(super) struct Tint(fn(Palette) -> u32);
pub(super) const BACKGROUND: Tint = Tint(|p| p.paper);
pub(super) const PANEL: Tint = Tint(|p| p.panel);
pub(super) const SIDEBAR: Tint = Tint(|p| p.sidebar);
pub(super) const DIE: Tint = Tint(|p| p.die);
pub(super) const QUILL: Tint = Tint(|p| p.quill);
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

pub(super) fn active() -> Palette {
    ACTIVE.get()
}

pub(super) fn color(tint: Tint) -> gpui::Rgba {
    rgb(tint.0(active()))
}

// Scale text and its line box together. Do not change the operating
// system's coordinate system, native window decorations or audio geometry.
pub(super) fn ui_px(size: f32) -> gpui::Pixels {
    px(size * f32::from(INTERFACE.get()) / 100.)
}

pub(super) fn vision_profile() -> usize {
    VISION.get()
}

pub(super) fn sync(settings: &Settings, magic: &magic::Magic, cx: &mut gpui::App) {
    INTERFACE.set(settings.interface_percent());
    VISION.set(
        vision::PROFILES
            .iter()
            .position(|&s| s == settings.colour_vision)
            .unwrap_or_default(),
    );
    let (choice, light) = resolve(
        &settings.colour_theme,
        settings.light_mode,
        settings.custom_theme,
    );
    // Animate our accents without invalidating GPUI Kit or updating native
    // window appearance every frame.
    let palette = if settings.high_contrast {
        Palette::high_contrast(light)
    } else {
        choice.palette(light)
    };
    let previous = BASE.replace(Some(palette));
    ACTIVE.set(if settings.high_contrast {
        palette
    } else {
        magic.palette(palette, light)
    });
    let appearance = if light {
        gpui_base::ThemeAppearance::Light
    } else {
        gpui_base::ThemeAppearance::Dark
    };
    let current = gpui_base::Theme::global(cx);
    if previous == Some(palette)
        && current.appearance == appearance
        && current.tokens.colors.background == rgb(palette.paper).into()
        && current.tokens.colors.primary == rgb(palette.accent).into()
    {
        return;
    }
    if previous.is_none() || current.appearance != appearance {
        cx.set_window_appearance(Some(if light {
            gpui::WindowAppearance::Light
        } else {
            gpui::WindowAppearance::Dark
        }));
    }
    let theme = gpui_base::Theme::global_mut(cx);
    theme.appearance = appearance;
    let colors = &mut theme.tokens.colors;
    let color = |tint: Tint| rgb(tint.0(palette));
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

const LABELS: [&str; 4] = ["Background", "Text", "D20", "Quill"];

pub(super) struct ColourFields {
    fields: [[Field; 4]; 2],
    _subscriptions: Vec<Subscription>,
    pub(super) show_validation: bool,
}

impl ColourFields {
    pub(super) fn new(colours: CustomTheme, cx: &mut Context<Desktop>) -> Self {
        let mut subscriptions = Vec::new();
        let fields = [false, true].map(|light| {
            std::array::from_fn(|i| {
                let input = field(format!("#{:06X}", colours.colours(light)[i]), cx);
                subscriptions.push(cx.subscribe(
                    &input,
                    move |view, input, _: &TextChanged, cx| {
                        let Some(Dialog::Settings {
                            draft,
                            custom_fields,
                            ..
                        }) = &mut view.dialog
                        else {
                            return;
                        };
                        if let Some(rgb) = parse_hex(input.read(cx).as_str()) {
                            let colours = &mut draft.custom_theme;
                            let mode = if light {
                                &mut colours.light
                            } else {
                                &mut colours.dark
                            };
                            mode[i] = rgb;
                            if custom_fields.show_validation && custom_fields.invalid(cx).is_none()
                            {
                                custom_fields.show_validation = false;
                            }
                        }
                        cx.notify();
                    },
                ));
                input
            })
        });
        Self {
            fields,
            _subscriptions: subscriptions,
            show_validation: false,
        }
    }

    pub(super) fn invalid(&self, cx: &Context<Desktop>) -> Option<(bool, &'static str)> {
        for light in [false, true] {
            for (name, field) in LABELS.iter().zip(&self.fields[light as usize]) {
                if parse_hex(field.read(cx).as_str()).is_none() {
                    return Some((light, tr(name)));
                }
            }
        }
        None
    }

    pub(super) fn validation_banner(&self, cx: &Context<Desktop>) -> Option<Div> {
        if !self.show_validation {
            return None;
        }
        let (light, name) = self.invalid(cx)?;
        let mode = if light { tr("Light") } else { tr("Dark") };
        Some(Banner::render(
            "dismiss-hex",
            &crate::i18n::tr_format!(
                "{mode} mode · Enter a six-digit HEX colour for {name}, such as #91DFBA.",
                [mode, name]
            ),
            true,
            cx,
            |view| {
                if let Some(Dialog::Settings { custom_fields, .. }) = &mut view.dialog {
                    custom_fields.show_validation = false;
                }
            },
        ))
    }

    fn render(&self, light: bool, cx: &Context<Desktop>) -> Div {
        let row = &self.fields[light as usize];
        div()
            .grid()
            .grid_cols(4)
            .gap_2()
            .flex_none()
            .children(LABELS.into_iter().zip(row).map(|(name, field)| {
                let name = tr(name);
                let value = parse_hex(field.read(cx).as_str());
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .size(px(12.))
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(color(BORDER))
                                    .bg(value.map(rgb).unwrap_or_else(|| color(DANGER))),
                            )
                            .child(label(name).text_color(color(TEXT))),
                    )
                    .child(
                        input(("custom-colour", field.entity_id()), field, "#RRGGBB")
                            .aria_label(crate::i18n::tr_format!("{name} HEX colour", [name]))
                            .when(value.is_none(), |input| input.border_color(color(DANGER))),
                    )
            }))
    }
}

impl Desktop {
    fn theme_card(
        &self,
        theme: Theme,
        selected: bool,
        light: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = theme.palette(light);
        let name = theme.name;
        let system = theme.preferred_light.is_some();
        div()
            .id(name)
            .role(Role::Button)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .rounded_md()
            .px_2()
            .text_size(ui_px(13.))
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .h(px(if system { 24. } else { 38. }))
            .border_1()
            .border_color(rgb(p.border))
            .bg(rgb(p.paper))
            .text_color(rgb(p.text))
            .aria_selected(selected)
            .aria_label(tr(name))
            .when(selected, |card| card.border_2().border_color(rgb(p.accent)))
            .hover(|card| card.border_color(rgb(p.secondary)))
            .focus_visible(|card| card.border_2().border_color(rgb(p.secondary)))
            .child(mark(if system { 17. } else { 27. }, p))
            .child(
                div()
                    .when(!system, |d| d.flex_1())
                    .min_w_0()
                    .truncate()
                    .child(tr(name)),
            )
            .when(selected, |card| {
                card.child(
                    gpui::svg()
                        .size(px(14.))
                        .path("check.svg")
                        .text_color(rgb(p.accent)),
                )
            })
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(Dialog::Settings {
                    draft,
                    custom_fields,
                    ..
                }) = &mut v.dialog
                {
                    draft.colour_theme = name.into();
                    draft.light_mode = light;
                    custom_fields.show_validation = false;
                    cx.notify();
                }
            }))
    }

    pub(super) fn theme_settings(
        &self,
        draft: &Settings,
        editor: &ColourFields,
        cx: &Context<Self>,
    ) -> Div {
        let (active, light) = resolve(&draft.colour_theme, draft.light_mode, draft.custom_theme);
        let is_custom = active.name == CUSTOM;
        let system = themes().iter().find(|t| t.preferred_light.is_some());
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(if is_custom {
                        tr("Custom · #RRGGBB")
                    } else {
                        tr("Colour theme")
                    }),
            )
            .when(is_custom, |header| {
                let reset = if light {
                    tr("Reset light colours")
                } else {
                    tr("Reset dark colours")
                };
                header.child(
                    button("reset-colours", tr("Reset"))
                        .aria_label(reset)
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(reset.into())).into())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(Dialog::Settings { custom_fields, .. }) = &v.dialog {
                                let colours = CustomTheme::default().colours(light);
                                for (field, rgb) in
                                    custom_fields.fields[light as usize].iter().zip(colours)
                                {
                                    field.update(cx, |f, cx| f.emplace(&format!("#{rgb:06X}"), cx));
                                }
                            }
                        })),
                )
            })
            .when_some(system, |bar, theme| {
                bar.child(self.theme_card(*theme, active.name == theme.name, light, cx))
            })
            .children(
                [
                    (true, tr("Light"), "sun.svg"),
                    (false, tr("Dark"), "moon.svg"),
                ]
                .map(|(mode, title, icon)| {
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
                }),
            );
        // One three-column grid shares column boundaries across every row.
        // The optional Stylix control stays in the header on NixOS.
        let cards = div()
            .grid()
            .grid_cols(3)
            .flex_none()
            .gap_x_2()
            .gap_y(px(6.))
            .children(
                themes()
                    .iter()
                    .filter(|t| t.preferred_light.is_none())
                    .copied()
                    .chain(std::iter::once(custom(draft.custom_theme)))
                    .map(|theme| self.theme_card(theme, active.name == theme.name, light, cx)),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(header)
            .child(cards)
            .when(is_custom, |form| form.child(editor.render(light, cx)))
    }
    pub(super) fn theme_toggle(&self, cx: &Context<Self>) -> Stateful<Div> {
        let (selected, light) = resolve(
            &self.settings.colour_theme,
            self.settings.light_mode,
            self.settings.custom_theme,
        );
        let target = if light {
            tr("Switch to dark mode")
        } else {
            tr("Switch to light mode")
        };
        icon_switch(
            "theme-switch",
            target,
            !light,
            Some(if light { "sun.svg" } else { "moon.svg" }),
        )
        .ml_1()
        .on_click(cx.listener(move |view, _, _, cx| {
            view.settings.colour_theme = selected.name.into();
            view.settings.light_mode = !light;
            view.result(view.settings.save(), cx);
            cx.notify();
        }))
    }
}

pub(super) fn icon_switch(
    id: &'static str,
    title: &'static str,
    enabled: bool,
    icon: Option<&'static str>,
) -> Stateful<Div> {
    let title = tr(title);
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(title)
        .aria_toggled(enabled.into())
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .flex_none()
        .w(px(40.))
        .p(px(2.))
        .flex()
        .when(enabled, |track| track.justify_end())
        .rounded_full()
        .bg(color(BORDER))
        .border_1()
        .border_color(color(MUTED))
        .hover(|s| s.border_color(color(ACCENT)))
        .focus_visible(|s| s.border_color(color(ACCENT)))
        .child(
            div()
                .size(px(18.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color(if icon.is_some() { ACCENT } else { MUTED }))
                .when_some(icon, |knob, icon| knob.child(glyph(icon, 14., BACKGROUND))),
        )
        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.into())).into())
}

#[cfg(test)]
mod size_tests {
    use super::*;
    #[test]
    fn zoom_scales_menu_rows_and_type_together() {
        let prior = INTERFACE.get();
        for level in (100..=130).step_by(5) {
            INTERFACE.set(level);
            assert!(ui_px(26.) >= ui_px(18.) + px(6.));
            assert!(ui_px(18.) > ui_px(13.));
            assert_eq!(ui_px(100.), px(f32::from(level)));
        }
        INTERFACE.set(prior);
    }
}
