//! The application toolbar doubles as the window caption. Keep interactive
//! controls out of the drag hitbox, including while a sheet is open.
use super::*;
use gpui::{Decorations, WindowButton, WindowButtonLayout, WindowControlArea};

// AppKit positions native controls from the top of the window. Reserve a
// separate drag strip even when full screen temporarily hides the buttons.
pub(super) const HEIGHT: f32 = 86.;
pub(super) const MAC_CAPTION_HEIGHT: f32 = 32.;
pub(crate) const TRAFFIC_LIGHT_Y: f32 = (MAC_CAPTION_HEIGHT - 14.) / 2.;
pub(super) const ROW_HEIGHT: f32 = if cfg!(target_os = "macos") {
    HEIGHT - MAC_CAPTION_HEIGHT
} else {
    HEIGHT
};
pub(super) const TOP_PADDING: f32 = if cfg!(target_os = "macos") { 0. } else { 20. };
pub(super) const MARK_SIZE: f32 = 41.;

const STANDARD: WindowButtonLayout = WindowButtonLayout {
    left: [None; 3],
    right: [
        Some(WindowButton::Minimize),
        Some(WindowButton::Maximize),
        Some(WindowButton::Close),
    ],
};

fn supported(mut layout: WindowButtonLayout, controls: gpui::WindowControls) -> WindowButtonLayout {
    for slot in layout.left.iter_mut().chain(&mut layout.right) {
        if matches!(slot, Some(WindowButton::Minimize)) && !controls.minimize
            || matches!(slot, Some(WindowButton::Maximize)) && !controls.maximize
        {
            *slot = None;
        }
    }
    layout
}

pub(super) fn buttons(window: &Window, cx: &gpui::App) -> WindowButtonLayout {
    if window.is_fullscreen()
        || cfg!(target_os = "macos")
        || (cfg!(target_os = "linux") && window.window_decorations() == Decorations::Server)
    {
        return WindowButtonLayout {
            left: [None; 3],
            right: [None; 3],
        };
    }
    supported(
        cx.button_layout().unwrap_or(STANDARD),
        window.window_controls(),
    )
}

pub(super) fn drag_region(region: Div, window: &Window) -> Div {
    if window.is_fullscreen() {
        return region;
    }
    if cfg!(target_os = "windows") {
        // HTCAPTION also gives Windows double-click and the system menu.
        return region.window_control_area(WindowControlArea::Drag);
    }
    region
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else if window.window_controls().maximize {
                    window.zoom_window();
                }
            } else {
                window.start_window_move();
            }
        })
        .when(
            cfg!(target_os = "linux") && window.window_controls().window_menu,
            |region| {
                region.on_mouse_down(MouseButton::Right, |event, window, _| {
                    window.show_window_menu(event.position);
                })
            },
        )
}

impl Desktop {
    pub(super) fn caption_controls(
        &self,
        buttons: [Option<WindowButton>; 3],
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        use WindowButton::{Close, Maximize, Minimize};
        if buttons.iter().all(Option::is_none) {
            return None;
        }
        let maximized = window.is_maximized();
        Some(
            div()
                .flex_none()
                .flex()
                .self_stretch()
                .children(buttons.into_iter().flatten().map(|button| {
                    let (area, description, icon) = match button {
                        Minimize => (WindowControlArea::Min, "Minimize", "window-min.svg"),
                        Maximize if maximized => {
                            (WindowControlArea::Max, "Restore", "window-restore.svg")
                        }
                        Maximize => (WindowControlArea::Max, "Maximize", "window-max.svg"),
                        Close => (WindowControlArea::Close, "Close window", "window-close.svg"),
                    };
                    div()
                        .id(button.id())
                        .group(icon)
                        .when(cfg!(target_os = "windows"), |control| {
                            control.window_control_area(area)
                        })
                        .role(Role::Button)
                        .aria_label(description)
                        .focusable()
                        .tab_stop(true)
                        .flex()
                        .items_center()
                        .justify_center()
                        .pt(px(TOP_PADDING))
                        .w(px(46.))
                        .hover(move |s| {
                            s.bg(color(if button == Close { DANGER } else { SELECTED }))
                        })
                        .focus_visible(|s| s.border_1().border_color(color(ACCENT)))
                        .child(glyph(icon, 16., TEXT).when(button == Close, |svg| {
                            svg.group_hover(icon, |s| s.text_color(color(BACKGROUND)))
                        }))
                        .on_click(cx.listener(move |view, event, window, cx| {
                            // GPUI owns Win32 mouse presses, including drag-off cancellation,
                            // WM_CLOSE and HTMAXBUTTON for Snap Layouts. Don't fire twice.
                            if cfg!(target_os = "windows") && matches!(event, ClickEvent::Mouse(_))
                            {
                                return;
                            }
                            match button {
                                Minimize => window.minimize_window(),
                                Maximize => window.zoom_window(),
                                Close => {
                                    if view.request_close(window, cx) {
                                        window.remove_window();
                                    }
                                }
                            }
                        }))
                })),
        )
    }
}

// A Wayland client drawing its own decorations also owns the resize grips.
// Use narrow hitboxes so cursor updates need no global mouse-move listener.
pub(super) fn resize_grips(window: &Window) -> Option<Div> {
    use gpui::{CursorStyle as Cursor, ResizeEdge::*};
    if !cfg!(target_os = "linux")
        || window.is_fullscreen()
        || window.is_maximized()
        || !window.is_resizable()
    {
        return None;
    }
    let Decorations::Client { tiling: t } = window.window_decorations() else {
        return None;
    };
    let edge = px(5.);
    let corner = px(9.);
    let grip = |area: Div, direction, cursor| {
        area.occlude()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(direction);
            })
    };
    let strip = || div().absolute();
    let square = || strip().size(corner);
    Some(
        div()
            .absolute()
            .inset_0()
            .when(!t.left, |d| {
                d.child(grip(
                    strip().left_0().w(edge).h_full(),
                    Left,
                    Cursor::ResizeLeftRight,
                ))
            })
            .when(!t.right, |d| {
                d.child(grip(
                    strip().right_0().w(edge).h_full(),
                    Right,
                    Cursor::ResizeLeftRight,
                ))
            })
            .when(!t.top, |d| {
                d.child(grip(
                    strip().top_0().h(edge).w_full(),
                    Top,
                    Cursor::ResizeUpDown,
                ))
            })
            .when(!t.bottom, |d| {
                d.child(grip(
                    strip().bottom_0().h(edge).w_full(),
                    Bottom,
                    Cursor::ResizeUpDown,
                ))
            })
            .when(!t.left && !t.top, |d| {
                d.child(grip(
                    square().left_0().top_0(),
                    TopLeft,
                    Cursor::ResizeUpLeftDownRight,
                ))
            })
            .when(!t.right && !t.top, |d| {
                d.child(grip(
                    square().right_0().top_0(),
                    TopRight,
                    Cursor::ResizeUpRightDownLeft,
                ))
            })
            .when(!t.left && !t.bottom, |d| {
                d.child(grip(
                    square().left_0().bottom_0(),
                    BottomLeft,
                    Cursor::ResizeUpRightDownLeft,
                ))
            })
            .when(!t.right && !t.bottom, |d| {
                d.child(grip(
                    square().right_0().bottom_0(),
                    BottomRight,
                    Cursor::ResizeUpLeftDownRight,
                ))
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn native_controls_fit_above_the_mark_without_growing_the_header() {
        let native_bottom = TRAFFIC_LIGHT_Y + 14.;
        let mark_top = MAC_CAPTION_HEIGHT + (ROW_HEIGHT - MARK_SIZE) / 2.;
        assert!(native_bottom <= MAC_CAPTION_HEIGHT);
        assert!(mark_top - native_bottom >= 12.);
        assert_eq!(MAC_CAPTION_HEIGHT + ROW_HEIGHT, HEIGHT);
    }

    #[test]
    fn keep_desktop_order_and_skip_unavailable_commands() {
        use WindowButton::*;
        let left = WindowButtonLayout {
            left: [Some(Close), Some(Maximize), None],
            right: [Some(Minimize), None, None],
        };
        let close_only = supported(
            left,
            gpui::WindowControls {
                minimize: false,
                maximize: false,
                ..Default::default()
            },
        );
        assert_eq!(close_only.left, [Some(Close), None, None]);
        assert_eq!(close_only.right, [None; 3]);
        assert_eq!(supported(left, Default::default()), left);
        assert_eq!(supported(STANDARD, Default::default()), STANDARD);
    }
}
