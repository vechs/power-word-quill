//! GPU-independent browser host. The authorised controller stays here even
//! when a specialist surface loads or loses its graphics device.
use quill_portal::Controller;
use std::cell::{Cell, RefCell};
use wasm_bindgen::prelude::*;

#[path = "symbol.rs"]
mod controls;
mod events;
#[path = "kind.rs"]
mod fields;
mod ink;
mod semantics;

#[wasm_bindgen]
extern "C" {
    fn studio_open(ok: bool);
    #[wasm_bindgen(js_name=pwqEffects)]
    fn effects(payload: &str);
    #[wasm_bindgen(js_name=pwqNow)]
    fn now() -> String;
}

thread_local! {
    static MODEL: RefCell<Controller> = RefCell::new(Controller::default());
    static THEME: Cell<usize> = const { Cell::new(0) };
}

fn theme() -> usize {
    THEME.get()
}

#[wasm_bindgen]
pub fn launch_portal() {
    studio_open(true);
}

// The host shares its import list with the canvas build. The DOM resizes itself.
#[wasm_bindgen]
pub fn portal_resize_navigation() {}

#[wasm_bindgen]
pub fn portal_tick(label: &str) {
    MODEL.with_borrow_mut(|c| c.clock(label));
}

/// Change the browser theme with the same three modes as the GPUI portal.
///
/// # Errors
/// The browser was unable to replace the document.
#[wasm_bindgen]
pub fn portal_theme() -> Result<(), JsError> {
    THEME.set((theme() + 1) % 3);
    update(|_| true)
}

fn update(run: impl FnOnce(&mut Controller) -> bool) -> Result<(), JsError> {
    MODEL.with_borrow_mut(|controller| {
        controller.time(&now());
        let render = run(controller);
        let pending = controller.effects();
        if render {
            semantics::publish(&controller.view())
                .map_err(|_| JsError::new("Unable to display this view"))?;
        }
        if !pending.is_empty() {
            effects(&serde_json::Value::Array(pending).to_string());
        }
        Ok(())
    })
}
