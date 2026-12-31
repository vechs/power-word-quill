//! The two web renderers use the same Rust controller protocol.
use super::update;
use quill_portal::Controller;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = pwqPreviewInk)]
    fn preview_ink(id: u32, css: &str, colour: &str);
}

// Keep focused controls, scrolling and modal drafts intact during playback.
// The full GPUI host still paints its canvas on normal controller updates.
#[cfg(all(feature = "hybrid", not(feature = "portal")))]
fn patch_position(at: f64, elapsed: &str) -> Option<()> {
    let doc = web_sys::window()?.document()?;
    let seek = doc
        .query_selector(".audio-player .pwq-seek")
        .ok()??
        .dyn_into::<web_sys::HtmlInputElement>()
        .ok()?;
    if !seek.matches(":active").ok()? {
        seek.set_value_as_number(at);
    }
    if let Ok(Some(playhead)) = doc.query_selector(".audio-player .audio-playhead")
        && let Ok(total) = seek.max().parse::<f64>()
        && total > 0.
    {
        let left = 100. * (at / total).clamp(0., 1.);
        playhead
            .set_attribute("style", &format!("left:{left}%"))
            .ok()?;
    }
    doc.query_selector(".audio-player .audio-elapsed")
        .ok()??
        .set_text_content(Some(elapsed));
    Some(())
}

/// Dispatch a browser-native interaction through the current bindings.
///
/// # Errors
/// The portal window is no longer mounted.
#[wasm_bindgen]
pub fn portal_input(id: u32, event: &str, value: &str) -> Result<(), JsError> {
    update(|model| {
        #[cfg(all(feature = "hybrid", not(feature = "portal")))]
        let previous = model.playback_slider(id);
        let repaint = model.input(id, event, value);
        #[cfg(all(feature = "hybrid", not(feature = "portal")))]
        if repaint
            && event == "input"
            && let Some(old) = previous
            && let Some(now) = model.playback_slider(id)
            && (old == 0) == (now == 0)
            && let Some(doc) = web_sys::window().and_then(|w| w.document())
            && let Ok(Some(label)) = doc.query_selector(".audio-player .audio-volume-label")
        {
            if old != now {
                label.set_text_content(Some(&format!("{now}%")));
            }
            return false;
        }
        if !repaint
            && event == "input"
            && let Some((palette, ink)) = model.preview_ink(id)
        {
            preview_ink(id, &palette.css_variables(), &ink);
        }
        repaint
    })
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
            #[cfg(all(feature = "hybrid", not(feature = "portal")))]
            if action == "s:progress" {
                return model
                    .playback_motion(value)
                    .and_then(|(at, elapsed)| patch_position(at, &elapsed))
                    .is_none();
            }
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
pub fn portal_shortcut(key: &str, anchor: u32, now_ms: f64) -> Result<bool, JsError> {
    let mut handled = false;
    update(|model| {
        handled = model.shortcut_at(key, anchor, now_ms);
        handled
    })?;
    Ok(handled)
}
