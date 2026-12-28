//! Presentation boundary for the web server and the disposable tour. Every
//! action targets an opaque control in the current authorised document.
use super::palette;
use gpui::{prelude::*, *};
use quill_design::Glyph;
use quill_ui::Controls;
mod model;
use model::Node;

mod controls;
mod fields;
mod render;
use fields::Fields;

struct Countdown(String);

impl Render for Countdown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

#[derive(Default)]
pub(super) struct Portal {
    theme: usize,
    countdown: Option<Entity<Countdown>>,
    fields: Fields,
    scroll: ScrollHandle,
    focus: Option<u32>,
    page: u32,
    root: std::rc::Rc<Node>,
}

impl Portal {
    fn ui(&self) -> Controls {
        Controls::new(palette(self.theme), 1.)
    }
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = pwqPortalAction)]
    fn dispatch(id: u32, action: &str, value: &str);
}

#[cfg(not(target_family = "wasm"))]
fn dispatch(_: u32, _: &str, _: &str) {}

#[cfg(target_family = "wasm")]
mod wasm {
    use super::*;
    use std::{cell::OnceCell, rc::Rc};
    use wasm_bindgen::prelude::*;

    thread_local! {
        static SESSION: OnceCell<(AsyncWindowContext, Entity<Portal>)> = const { OnceCell::new() };
    }

    pub(in crate::portal) fn mount(window: &Window, cx: &mut App) -> Entity<Portal> {
        quill_ui::apply_theme(palette(0), gpui_base::ThemeAppearance::Dark, cx);
        let host = cx.new(|_| Portal::default());
        SESSION.with(|cell| {
            cell.get_or_init(|| (window.to_async(cx), host.clone()));
        });
        host
    }

    // The controller owns expiry and reset. Only the label changes here.
    #[wasm_bindgen]
    pub fn portal_tick(label: &str) {
        SESSION.with(|cell| {
            if let Some((app, entity)) = cell.get() {
                // A tick arriving as the window closes is obsolete.
                drop(app.clone().update(|_, cx| {
                    if let Some(clock) = entity.read(cx).countdown.clone() {
                        clock.update(cx, |clock, cx| {
                            label.clone_into(&mut clock.0);
                            cx.notify();
                        });
                    }
                }));
            }
        });
    }

    /// Replace the current presentation without restarting GPUI.
    ///
    /// # Errors
    /// The host has not opened yet, closed, or supplied an invalid presentation.
    #[wasm_bindgen]
    pub fn portal_update(snapshot: &str) -> Result<(), JsError> {
        let root: Node =
            serde_json::from_str(snapshot).map_err(|_| JsError::new("Invalid view"))?;
        SESSION.with(|cell| {
            let (app, entity) = cell.get().ok_or_else(|| JsError::new("Not ready"))?;
            app.clone()
                .update(|window, cx| {
                    entity.update(cx, |host, cx| {
                        host.countdown = None;
                        host.focus = (root.focus != 0).then_some(root.focus);
                        host.sync_fields(&root, window, cx);
                        host.root = Rc::new(root);
                        cx.notify();
                    });
                })
                .map_err(|_| JsError::new("Window closed"))
        })
    }
}

#[cfg(target_family = "wasm")]
pub(super) fn mount(window: &Window, cx: &mut App) -> Entity<Portal> {
    wasm::mount(window, cx)
}
