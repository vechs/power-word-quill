//! Presentation boundary for the web server and the disposable tour. Every
//! action targets an opaque control in the current authorised document.
mod appearance;
use appearance::{palette, vision_profile};
use gpui::{prelude::*, *};
use quill_design::Glyph;
use quill_portal::{Controller, Node};
use quill_ui::Controls;

mod controls;
mod fields;
mod ink;
mod kind;
mod render;
#[cfg(target_family = "wasm")]
mod semantics;
mod symbol;
use fields::Fields;

struct Countdown(String);

impl Render for Countdown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

#[derive(Default)]
pub(super) struct Portal {
    controller: Controller,
    images: std::collections::HashMap<u32, std::sync::Arc<Image>>,
    theme: usize,
    countdown: Option<Entity<Countdown>>,
    fields: Fields,
    scroll: ScrollHandle,
    leading_turn: std::rc::Rc<std::cell::Cell<u32>>,
    focus: Option<u32>,
    page: u32,
    root: std::rc::Rc<Node>,
}

impl Portal {
    fn ui(&self) -> Controls {
        Controls::new(palette(), appearance::scale())
    }
}

#[cfg(target_family = "wasm")]
fn dispatch(id: u32, action: &str, value: &str) {
    // GPUI is still borrowing its application while notifying controls.
    // Process the intent on the next microtask, entirely within Rust.
    let action = action.to_owned();
    let value = value.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        if wasm::update(|model| model.input(id, &action, &value)).is_err() {
            wasm::portal_failed();
        }
    });
}

#[cfg(not(target_family = "wasm"))]
fn dispatch(_: u32, _: &str, _: &str) {}

#[cfg(target_family = "wasm")]
#[path = "events.rs"]
mod events;
#[cfg(target_family = "wasm")]
use wasm::update;
#[cfg(target_family = "wasm")]
mod wasm {
    use super::*;
    use std::{
        cell::{Cell, OnceCell, RefCell},
        rc::Rc,
    };
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = pwqEffects)]
        fn effects(payload: &str);
        #[wasm_bindgen(js_name = pwqFailure)]
        pub(super) fn portal_failed();
        #[wasm_bindgen(js_name = pwqNow)]
        fn now() -> String;
    }
    thread_local! {
        // Until an authorised workspace arrives the same controller serves
        // native forms without creating a GPU, fonts or an IME mirror.
        static START: RefCell<Controller> = RefCell::new(Controller::default());
        static OPENING: Cell<bool> = const { Cell::new(false) };
        static SESSION: OnceCell<(AsyncWindowContext, Entity<Portal>)> = const { OnceCell::new() };
    }

    pub(in crate::portal) fn mount(window: &Window, cx: &mut App) -> Entity<Portal> {
        quill_ui::apply_theme(
            quill_design::original_gold(false),
            gpui_base::ThemeAppearance::Dark,
            cx,
        );
        let host = cx.new(|_| Portal {
            controller: START.with(RefCell::take),
            ..Portal::default()
        });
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
                    entity.update(cx, |host, _| host.controller.clock(label));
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

    pub(super) fn update(run: impl FnOnce(&mut Controller) -> bool) -> Result<(), JsError> {
        SESSION.with(|cell| {
            let Some((app, entity)) = cell.get() else {
                let (pending, open) =
                    START.with_borrow_mut(|controller| -> Result<_, JsError> {
                        controller.time(&now());
                        let repaint = run(controller);
                        let pending = controller.effects();
                        let mut open = false;
                        if repaint && !OPENING.get() {
                            appearance::sync(controller);
                            let root = controller.view();
                            if root.children.iter().any(|n| n.key == "library") {
                                OPENING.set(true);
                                open = true;
                            } else {
                                super::semantics::publish(&root)
                                    .map_err(|_| JsError::new("Could not display form"))?;
                            }
                        }
                        Ok((pending, open))
                    })?;
                if !pending.is_empty() {
                    effects(&serde_json::Value::Array(pending).to_string());
                }
                if open {
                    crate::web::start(None);
                }
                return Ok(());
            };
            let pending = app
                .clone()
                .update(|window, cx| {
                    entity.update(cx, |host, cx| {
                        host.controller.time(&now());
                        let repaint = run(&mut host.controller);
                        let pending = host.controller.effects();
                        if repaint {
                            if appearance::sync(&host.controller)
                                || host.theme != appearance::theme()
                            {
                                host.theme = appearance::theme();
                                quill_ui::apply_theme(
                                    palette(),
                                    if host.theme == 1 {
                                        gpui_base::ThemeAppearance::Light
                                    } else {
                                        gpui_base::ThemeAppearance::Dark
                                    },
                                    cx,
                                );
                            }
                            let root = host.controller.view();
                            host.focus = (root.focus != 0).then_some(root.focus);
                            if super::semantics::publish(&root).is_err() {
                                portal_failed();
                            }
                            if root.route == "preferences" {
                                host.fields = Fields::default();
                            } else {
                                host.sync_fields(&root, window, cx);
                            }
                            host.countdown = None;
                            host.images.clear();
                            host.root = Rc::new(root);
                            cx.notify();
                        }
                        pending
                    })
                })
                .map_err(|_| JsError::new("Window closed"))?;
            if !pending.is_empty() {
                effects(&serde_json::Value::Array(pending).to_string());
            }
            Ok(())
        })
    }

    /// The browser's IME mirror is active even with no focused GPUI field.
    /// Leave typing and keyboard interaction to the focused native control.
    ///
    /// # Errors
    /// The window closed while dispatching the action.
    #[wasm_bindgen]
    pub fn portal_canvas_shortcut(key: &str, now_ms: f64) -> Result<bool, JsError> {
        let visible = SESSION.with(|cell| {
            cell.get().and_then(|(app, entity)| {
                app.clone()
                    .update(|window, cx| {
                        window
                            .focused(cx)
                            .is_none()
                            .then(|| entity.read(cx).leading_turn.get())
                    })
                    .ok()
                    .flatten()
            })
        });
        if let Some(anchor) = visible {
            super::events::portal_shortcut(key, anchor, now_ms)
        } else {
            Ok(false)
        }
    }

    /// Invalidate layout when browser text wraps or the viewport changes.
    /// The chrome can resize without a controller event or a new view.
    #[wasm_bindgen]
    pub fn portal_resize_navigation() {
        SESSION.with(|cell| {
            if let Some((app, entity)) = cell.get() {
                drop(
                    app.clone()
                        .update(|_, cx| entity.update(cx, |_, cx| cx.notify())),
                );
            }
        });
    }
}

#[cfg(target_family = "wasm")]
pub(super) fn mount(window: &Window, cx: &mut App) -> Entity<Portal> {
    wasm::mount(window, cx)
}

#[cfg(target_family = "wasm")]
pub(super) fn activate() {
    if wasm::update(|_| true).is_err() {
        wasm::portal_failed();
    }
}
