//! Shared Power Word Quill GPUI controls. Hosts supply labels, glyphs, values
//! and action handlers. No application state or storage is accessed here.

mod knowledge;
pub mod neighbourhood;
#[cfg(feature = "kit")]
pub mod plugins;
mod swatch;
pub use neighbourhood::neighbourhood;
#[cfg(feature = "kit")]
mod select;
use gpui::{Div, ElementId, Role, SharedString, Stateful, div, prelude::*, px, rgb};
use quill_design::{Glyph, Palette, metrics};
use std::{borrow::Cow, collections::HashMap, sync::OnceLock};

/// Embedded PWQ glyphs for an application without additional host assets.
#[derive(Debug)]
pub struct Assets;

fn icons() -> &'static HashMap<&'static str, &'static [u8]> {
    static ICONS: OnceLock<HashMap<&'static str, &'static [u8]>> = OnceLock::new();
    ICONS.get_or_init(|| {
        let mut icons = quill_design::icons();
        icons.insert(
            "power-word-quill.svg",
            include_bytes!("../../quill/assets/power-word-quill.svg"),
        );
        icons
    })
}

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(icons().get(path).copied().map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(icons()
            .keys()
            .filter(|s| s.starts_with(path))
            .map(|s| (*s).into())
            .collect())
    }
}

/// Current window palette and text scale. Recreate when either changes.
#[derive(Debug, Clone, Copy)]
pub struct Controls {
    palette: Palette,
    scale: f32,
}

impl Default for Controls {
    fn default() -> Self {
        Self::new(quill_design::original_gold(false), 1.)
    }
}

impl Controls {
    /// A scale of 1 is the native text size.
    pub fn new(palette: Palette, scale: f32) -> Self {
        Self { palette, scale }
    }

    /// Render any registered outline icon in the supplied foreground ink.
    pub fn glyph(self, path: &'static str, size: f32, tint: u32) -> gpui::Svg {
        gpui::svg()
            .path(path)
            .flex_none()
            .size(px(size * self.scale))
            .text_color(rgb(tint))
    }

    /// Draw each action symbol at the same height.
    pub fn action_pips(self, cost: quill_design::pf2e_editor::ActionPips) -> gpui::Svg {
        let (glyph, width, _) = cost.display();
        self.glyph(glyph.path(), 16., self.palette.accent)
            .w(px(f32::from(width) * self.scale))
    }

    /// Base for controls with custom contents, including split buttons.
    pub fn control(self, id: impl Into<ElementId>) -> Stateful<Div> {
        div()
            .id(id)
            .role(Role::Button)
            .focusable()
            .tab_stop(true)
            .rounded_md()
            .px_2()
            .py(px(3.))
            .text_size(px(13. * self.scale))
            .line_height(px(18. * self.scale))
            .cursor_pointer()
            .bg(rgb(self.palette.panel))
            .hover(|style| style.opacity(0.8))
            .focus_visible(|style| style.border_1().border_color(rgb(self.palette.accent)))
    }

    /// Profile button shared by compact and desktop headers. The host
    /// attaches the account menu and can enlarge the touch target.
    pub fn avatar(self, name: Option<&str>, label: impl Into<SharedString>) -> Stateful<Div> {
        let ink = rgb(self.palette.accent);
        self.control("account-avatar")
            .size(px(31.))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .p_0()
            .border_1()
            .border_color(ink)
            .bg(ink.alpha(0.16))
            .text_color(ink)
            .text_size(px(12. * self.scale))
            .font_weight(gpui::FontWeight::BOLD)
            .aria_label(label)
            .child(quill_design::navigation::avatar(name))
    }

    /// Secondary text button.
    pub fn button(self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
        self.control(id).child(label.into())
    }

    /// Primary action with a replaceable leading glyph.
    pub fn action(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: &'static str,
    ) -> Stateful<Div> {
        self.control(id)
            .flex()
            .items_center()
            .gap_1()
            .bg(rgb(self.palette.accent))
            .text_color(rgb(self.palette.paper))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(self.glyph(glyph, metrics::ICON, self.palette.paper))
            .child(label.into())
    }

    /// Toggle, with an optional glyph. Active state has a border as well as a tint.
    pub fn choice(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: Option<&'static str>,
        selected: bool,
    ) -> Stateful<Div> {
        let p = self.palette;
        let ink = if selected { p.accent } else { p.muted };
        self.control(id)
            .aria_toggled(selected.into())
            .flex()
            .items_center()
            .gap_1()
            .text_color(rgb(ink))
            .bg(if selected {
                rgb(p.selected)
            } else {
                gpui::transparent_black().into()
            })
            .border_1()
            .border_color(if selected {
                rgb(p.accent)
            } else {
                gpui::transparent_black().into()
            })
            .focus_visible(|style| style.border_color(rgb(p.text)))
            .when_some(glyph, |item, path| {
                item.child(self.glyph(path, metrics::ICON, ink))
            })
            .child(label.into())
    }

    /// A tab for use inside a tab list.
    pub fn tab(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: &'static str,
        selected: bool,
    ) -> Stateful<Div> {
        self.choice(id, label, Some(glyph), selected)
            .role(Role::Tab)
            .aria_selected(selected)
    }

    /// Compact toolbar action. Accessible text is independent of the icon.
    pub fn icon_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: &'static str,
    ) -> Stateful<Div> {
        self.tinted_icon_button(id, label, glyph, self.palette.muted)
    }

    /// Toolbar action with a custom glyph colour.
    pub fn tinted_icon_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: &'static str,
        tint: u32,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .focusable()
            .tab_stop(true)
            .rounded_md()
            .flex_none()
            .p(px(4.))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(self.palette.border)))
            .focus_visible(|style| style.border_1().border_color(rgb(self.palette.accent)))
            .child(self.glyph(glyph, 15., tint))
    }

    /// Compact dropdown trigger for hosts that own their own overlay.
    pub fn picker_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        self.control(id)
            .flex()
            .items_center()
            .gap_1()
            .child(div().min_w_0().truncate().child(label.into()))
            .child(self.glyph(Glyph::ChevronDown.path(), 11., self.palette.muted))
    }

    /// Checkbox with an accessible name independent of the checkmark.
    pub fn checkbox(
        self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        selected: bool,
    ) -> Stateful<Div> {
        self.control(id)
            .role(Role::CheckBox)
            .aria_toggled(selected.into())
            .aria_label(name)
            .size(px(18.))
            .p_0()
            .child(self.checkbox_face(selected))
    }

    // A labelled row and a standalone box must each expose just one checkbox.
    fn checkbox_face(self, selected: bool) -> Div {
        let p = self.palette;
        div()
            .flex_none()
            .size(px(18.))
            .p_0()
            .rounded_sm()
            .flex()
            .justify_center()
            .items_center()
            .border_1()
            .border_color(rgb(if selected { p.accent } else { p.muted }))
            .bg(rgb(if selected { p.accent } else { p.paper }))
            .when(selected, |b| {
                b.child(
                    gpui::svg()
                        .path(Glyph::Check.path())
                        .size(px(14.))
                        .text_color(rgb(p.paper)),
                )
            })
    }

    /// Menu row with full-width pointer and focus feedback.
    pub fn menu_item(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .role(Role::Button)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .w_full()
            .rounded_sm()
            .px_2()
            .py(px(3.))
            .text_size(px(13. * self.scale))
            .line_height(px(18. * self.scale))
            .hover(|style| style.bg(rgb(self.palette.border)))
            .focus_visible(|style| style.bg(rgb(self.palette.border)))
            .child(label.into())
    }

    /// Section heading typography.
    pub fn heading_style(self) -> Div {
        div()
            .font_family(heading_family())
            .text_size(px(19. * self.scale))
            .line_height(px(23. * self.scale))
            .font_weight(gpui::FontWeight::SEMIBOLD)
    }

    /// Section heading.
    pub fn heading(self, label: impl Into<SharedString>) -> Div {
        self.heading_style().child(label.into())
    }

    /// Muted secondary label.
    pub fn caption(self, label: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(metrics::CAPTION * self.scale))
            .line_height(px(16. * self.scale))
            .text_color(rgb(self.palette.muted))
            .child(label.into())
    }
}

/// Apply PWQ's semantic colours to Kit-owned inputs and focus indicators.
/// Call on appearance changes only. Hosts retain native window management.
#[cfg(feature = "kit")]
pub fn apply_theme(palette: Palette, appearance: gpui_base::ThemeAppearance, cx: &mut gpui::App) {
    let theme = gpui_base::Theme::global_mut(cx);
    theme.appearance = appearance;
    let colors = &mut theme.tokens.colors;
    colors.background = rgb(palette.paper).into();
    colors.foreground = rgb(palette.text).into();
    colors.surface = rgb(palette.panel).into();
    colors.surface_foreground = colors.foreground;
    colors.primary = rgb(palette.accent).into();
    colors.primary_foreground = colors.background;
    colors.secondary = rgb(palette.secondary).into();
    colors.secondary_foreground = colors.background;
    colors.accent = rgb(palette.selected).into();
    colors.accent_foreground = colors.primary;
    colors.muted = rgb(palette.sidebar).into();
    colors.muted_foreground = rgb(palette.muted).into();
    colors.destructive = rgb(palette.danger).into();
    colors.destructive_foreground = colors.background;
    colors.border = rgb(palette.border).into();
    colors.input = colors.border;
    colors.ring = colors.primary;
    colors.selection = rgb(palette.highlight).into();
}

/// Use the installed desktop heading face, with a bundled fallback for the web.
pub const fn heading_family() -> &'static str {
    if cfg!(target_os = "linux") {
        "DejaVu Serif"
    } else if cfg!(target_family = "wasm") {
        "IBM Plex Sans"
    } else {
        "Georgia"
    }
}
