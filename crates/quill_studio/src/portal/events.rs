//! The two web renderers use the same Rust controller protocol.
use super::update;
use quill_portal::Controller;
use wasm_bindgen::prelude::*;

/// Dispatch a browser-native interaction through the current bindings.
///
/// # Errors
/// The portal window is no longer mounted.
#[wasm_bindgen]
pub fn portal_input(id: u32, event: &str, value: &str) -> Result<(), JsError> {
    update(|model| model.input(id, event, value))
}

/// Deliver browser capabilities at startup or complete a platform effect.
///
/// # Errors
/// The host has not opened, closed or supplied invalid startup data.
#[wasm_bindgen]
pub fn portal_event(action: &str, value: &str) -> Result<(), JsError> {
    if action == "boot" {
        let boot =
            serde_json::from_str(value).map_err(|_| JsError::new("Invalid configuration"))?;
        update(|model| {
            *model = Controller::start(boot);
            true
        })
    } else if let Some(id) = action.strip_prefix("file:").and_then(|n| n.parse().ok()) {
        update(|model| model.input(id, "change", value))
    } else {
        update(|model| {
            model.event(action, value);
            true
        })
    }
}

/// Resolve focus movement on the same 5×2 grid as the desktop picker.
#[wasm_bindgen]
pub fn portal_swatch_destination(index: usize, key: &str) -> usize {
    quill_design::transcript::swatch_destination(index, key)
}

/// Only consume keys mapped to an available action.
///
/// # Errors
/// The host could not redraw after the action.
#[wasm_bindgen]
pub fn portal_shortcut(key: &str) -> Result<bool, JsError> {
    let mut handled = false;
    update(|model| {
        handled = model.shortcut(key);
        handled
    })?;
    Ok(handled)
}
