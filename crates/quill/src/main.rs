//! Power Word Quill desktop application.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod i18n;
mod identity;
mod installer;
#[cfg(target_os = "macos")]
mod mac_capture;
mod media;
mod merge;
mod platform;
mod reference_files;
mod server;
mod store;
mod sync_archive;
mod ui;
mod visual;
#[cfg(windows)]
mod windows_media;

use gpui::{
    App, Bounds, Focusable, KeyBinding, QuitMode, WindowBounds, WindowOptions, actions, prelude::*,
    px, size,
};

use tokio::runtime::Runtime;

actions!(
    call_notes,
    [
        /// Move keyboard focus to the next control.
        NextControl,
        /// Move keyboard focus to the previous control.
        PreviousControl,
    ]
);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--prepare-update")) {
        return Ok(installer::run()?);
    }
    // Package checks must exercise the native loader before UI or capture startup.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("Power Word Quill {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--media") {
        return windows_media::run();
    }
    #[cfg(target_os = "linux")]
    {
        if ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .iter()
            .all(|key| std::env::var_os(key).is_none_or(|value| value.is_empty()))
        {
            return Err(std::io::Error::other(
                "Open Power Word Quill inside a Wayland desktop session.",
            )
            .into());
        }
        if !wayland_sys::client::is_lib_available() {
            return Err(std::io::Error::other(
                "Could not load libwayland-client.so.0. Install the Wayland runtime. On NixOS use nix run ."
            ).into());
        }
    }
    #[cfg(pwq_frame_bench)]
    ui::frame_bench::validate_fixture()?;
    quill_design::initialise_themes(std::env::var("POWER_WORD_QUILL_BASE16").ok().as_deref());
    let runtime = Runtime::new()?;
    let handle = runtime.handle().clone();
    #[cfg(target_os = "linux")]
    let application = gpui_platform::linux(gpui::WindowingModes::WAYLAND);
    #[cfg(not(target_os = "linux"))]
    let application = gpui_platform::application();
    application
        .with_assets(icons())
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |app: &mut App| {
            gpui_base::init(app);
            ui::init_motion(app);
            app.bind_keys([
                KeyBinding::new("tab", NextControl, Some("PowerWordQuill")),
                KeyBinding::new("shift-tab", PreviousControl, Some("PowerWordQuill")),
            ]);
            let bounds = Bounds::centered(None, size(px(1360.), px(850.)), app);
            let options = WindowOptions {
                #[cfg(any(pwq_frame_bench, pwq_knowledge_capture))]
                show: false,
                #[cfg(any(pwq_frame_bench, pwq_knowledge_capture))]
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.), px(620.))),
                // Keep the Wayland app ID paired with its installed desktop file.
                app_id: Some(
                    if cfg!(target_os = "linux") {
                        "local.callnotes.discord"
                    } else {
                        "local.powerwordquill"
                    }
                    .into(),
                ),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Power Word Quill".into()),
                    appears_transparent: true,
                    traffic_light_position: cfg!(target_os = "macos")
                        .then(|| gpui::point(px(16.), px(ui::TRAFFIC_LIGHT_Y))),
                }),
                app_owns_titlebar_drag: cfg!(target_os = "macos"),
                #[cfg(target_os = "linux")]
                window_decorations: Some(gpui::WindowDecorations::Client),
                ..Default::default()
            };
            let opening = app.open_window(options, move |window, cx| {
                window.set_window_title("Power Word Quill");
                let desktop = cx.new(|cx| ui::Desktop::new(handle, window, cx));
                window.focus(&desktop.read(cx).focus_handle(cx), cx);
                let weak = desktop.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    weak.update(cx, |desktop, cx| desktop.request_close(window, cx))
                        .unwrap_or(true)
                });
                cx.new(|cx| gpui_base::Root::new(desktop, window, cx))
            });
            app.spawn(async move |cx| {
                if let Err(error) = opening.await {
                    eprintln!("Could not open Power Word Quill. {error}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            #[cfg(not(any(pwq_frame_bench, pwq_knowledge_capture)))]
            app.activate(true);
        });
    Ok(())
}

struct Icons(std::collections::HashMap<&'static str, &'static [u8]>);

impl gpui::AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(self.0.get(path).copied().map(std::borrow::Cow::Borrowed))
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(self
            .0
            .keys()
            .filter(|s| s.starts_with(path))
            .map(|s| (*s).into())
            .collect())
    }
}

fn icons() -> Icons {
    let mut assets = quill_design::icons();
    assets.insert("raven.png", include_bytes!("../assets/raven.png"));
    Icons(assets)
}
