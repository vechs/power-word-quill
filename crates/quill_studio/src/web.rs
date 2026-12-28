//! The browser owns startup and fetching the snapshot. All controls live in GPUI.
use super::*;
#[cfg(feature = "portal")]
use crate::portal;
use std::borrow::Cow;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    fn studio_open(ok: bool);
    fn studio_frame(tab: &str, count: usize, neighbours: usize, editing: bool, theme: usize);
}

pub(super) fn frame(window: &Window, view: &Knowledge, editing: bool, theme: usize) {
    let tab = view.tab();
    let count = view.visible_count();
    let neighbours = if tab == quill_views::Tab::Graph {
        view.connections().len()
    } else {
        0
    };
    window.on_next_frame(move |_, _| studio_frame(tab.as_str(), count, neighbours, editing, theme));
}

/// Mount a fresh, disposable Knowledge workspace.
///
/// # Errors
/// Reject malformed snapshots before starting the platform runtime.
#[wasm_bindgen]
pub fn launch(snapshot: &str, read_only: bool) -> Result<(), JsError> {
    let mut model = Knowledge::from_json(snapshot).map_err(JsError::new)?;
    model.set_read_only(read_only);
    start(Some(model));
    Ok(())
}

#[cfg(feature = "portal")]
#[wasm_bindgen]
pub fn launch_portal() {
    // Start the Rust controller immediately. Login needs no graphics device.
    studio_open(true);
}

pub(crate) fn start(model: Option<Knowledge>) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web()
        .with_assets(quill_ui::Assets)
        .run(move |cx| {
            gpui_base::init(cx);
            if cx
                .text_system()
                .add_fonts(vec![
                    Cow::Borrowed(include_bytes!(
                        "../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"
                    )),
                    Cow::Borrowed(include_bytes!(
                        "../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf"
                    )),
                ])
                .is_err()
            {
                studio_open(false);
                return;
            }
            #[cfg(feature = "portal")]
            let portal_window = model.is_none();
            let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
                #[cfg(feature = "portal")]
                if model.is_none() {
                    let host = portal::mount(window, cx);
                    return cx.new(|cx| gpui_base::Root::new(host, window, cx));
                }
                let host =
                    cx.new(|cx| Studio::mount(model.expect("Standalone snapshot"), window, cx));
                cx.new(|cx| gpui_base::Root::new(host, window, cx))
            });
            cx.spawn(async move |_| {
                let opened = opening.await.is_ok();
                #[cfg(feature = "portal")]
                if portal_window && opened {
                    portal::activate();
                    return;
                }
                studio_open(opened);
            })
            .detach();
        });
}
