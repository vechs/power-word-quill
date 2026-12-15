mod codex;
mod media;
mod merge;
mod store;
mod ui;
mod visual;

use gpui::{
    App, Bounds, KeyBinding, QuitMode, WindowBounds, WindowOptions, actions, prelude::*, px, size,
};
use gpui_ce_elements::editable_text::actions::{DEFAULT_INPUT_CONTEXT, default_bindings};
use tokio::runtime::Runtime;

actions!(
    call_notes,
    [
        NextControl,
        PreviousControl,
        EditorEnter,
        EditorShiftEnter,
        OpenSettings
    ]
);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    {
        if ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .iter()
            .all(|key| std::env::var_os(key).is_none_or(|value| value.is_empty()))
        {
            return Err(
                std::io::Error::other("Open Call Notes inside a Wayland desktop session.").into(),
            );
        }
        if !wayland_sys::client::is_lib_available() {
            return Err(std::io::Error::other(
                "Could not load libwayland-client.so.0. Keep the lib directory beside call-notes-desktop. On NixOS use ./run-nixos.sh."
            ).into());
        }
    }
    let runtime = Runtime::new()?;
    let handle = runtime.handle().clone();
    #[cfg(target_os = "linux")]
    let application =
        gpui::Application::with_platform(gpui_linux::linux_platform(gpui::WindowingModes::WAYLAND));
    #[cfg(target_os = "macos")]
    let application = gpui_platform::application();
    application
        .with_assets(icons())
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |app: &mut App| {
            app.bind_keys(default_bindings().as_keybindings(Some(DEFAULT_INPUT_CONTEXT)));
            app.bind_keys(default_bindings().as_keybindings(Some("TranscriptEdit")));
            app.bind_keys([
                KeyBinding::new("ctrl-,", OpenSettings, Some("CallNotes")),
                KeyBinding::new("tab", NextControl, Some("CallNotes")),
                KeyBinding::new("shift-tab", PreviousControl, Some("CallNotes")),
                KeyBinding::new("enter", EditorEnter, Some("TranscriptEdit")),
                KeyBinding::new("shift-enter", EditorShiftEnter, Some("TranscriptEdit")),
            ]);
            let bounds = Bounds::centered(None, size(px(1120.), px(760.)), app);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(560.))),
                app_id: Some("local.callnotes.discord".into()),
                ..Default::default()
            };
            if let Err(error) = app.open_window(options, |window, cx| {
                window.set_window_title("Call Notes");
                let desktop = cx.new(|cx| ui::Desktop::new(handle, cx));
                let weak = desktop.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    weak.update(cx, |desktop, cx| desktop.request_close(window, cx))
                        .unwrap_or(true)
                });
                desktop
            }) {
                eprintln!("Could not open Call Notes. {error}");
                app.quit();
                return;
            }
            app.activate(true);
        });
    Ok(())
}

fn icons() -> gpui::AssetRegistry {
    use std::borrow::Cow;
    let mut registry = gpui::AssetRegistry::default();
    for (path, svg) in [
        (
            "edit.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4H5v16h14v-7M8 16l4-1 8-8-3-3-8 8zM15 6l3 3"/></svg>"#,
        ),
        (
            "bin.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M9 6V3h6v3M6 6l1 14h10l1-14M10 10v6m4-6v6"/></svg>"#,
        ),
    ] {
        let _ = registry.extend([(
            gpui::SharedString::from(path),
            gpui::AssetEntry::from(Cow::Borrowed(svg.as_bytes())),
        )]);
    }
    registry
}
