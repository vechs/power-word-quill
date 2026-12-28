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
                #[cfg(pwq_frame_bench)]
                show: false,
                #[cfg(pwq_frame_bench)]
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
            #[cfg(not(pwq_frame_bench))]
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
    macro_rules! outline {
        ($name:literal, $shapes:literal) => {
            (
                $name,
                concat!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"#,
                    $shapes,
                    "</svg>"
                ),
            )
        };
    }
    let mut assets: std::collections::HashMap<_,_> = [
        ("emoji-add.svg", include_str!("../../quill_server/web/emoji-add.svg")),
        ("home.svg", include_str!("../../quill_server/web/home.svg")),
        ("globe.svg", include_str!("../../quill_server/web/globe.svg")),
        ("eye.svg", include_str!("../../quill_server/web/eye.svg")),
        ("eye-closed.svg", include_str!("../../quill_server/web/eye-closed.svg")),
        outline!("copy.svg", r#"<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M15 5V4a1 1 0 0 0-1-1H5a2 2 0 0 0-2 2v9a1 1 0 0 0 1 1h1"/>"#),
        outline!("template.svg", r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18M10 9v12M13 13h5m-5 4h3"/>"#),
        outline!("type-heading.svg", r#"<path stroke-width="2.6" d="M5 4v16M19 4v16M5 12h14"/>"#),
        outline!("type-bold.svg", r#"<path stroke-width="3" d="M6 12h8a4 4 0 0 0 0-8H6v16h9a4 4 0 0 0 0-8Z"/>"#),
        outline!("type-italic.svg", r#"<path stroke-width="2.4" d="M11 4h9M4 20h9M15.5 4l-7 16"/>"#),
        outline!("type-list.svg", r#"<path d="M9 5h12M9 12h12M9 19h12"/><path stroke-width="3.5" d="M4 5h.1M4 12h.1M4 19h.1"/>"#),
        outline!("type-callout.svg", r#"<path d="M4 4v16M9 7h11M9 12h11M9 17h7"/>"#),
        outline!("preview.svg", r#"<path d="M2 12Q12-3 22 12Q12 27 2 12Z"/><circle cx="12" cy="12" r="3"/>"#),
        outline!("cloud.svg", r#"<path d="M6 19a5 5 0 1 1 0-10 6 6 0 0 1 12 1 4.5 4.5 0 0 1 0 9Z"/>"#),
        outline!("clock.svg", r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l5 3"/>"#),
        outline!("swap.svg", r#"<path d="M3 8h18l-4-4M21 16H3l4 4"/>"#),
        outline!("lock.svg", r#"<rect x="4" y="10" width="16" height="12" rx="2"/><path d="M7 10V7a5 5 0 0 1 10 0v3m-5 5v2"/>"#),
        outline!("group.svg", r#"<circle cx="9" cy="7" r="4"/><path d="M2 21v-3a6 5 0 0 1 6-5h2a6 5 0 0 1 6 5v3M16 3a4 4 0 0 1 0 8m1 3q5 1 5 7"/>"#),
        outline!("flag.svg", r#"<path d="M4 22V4c6-5 10 5 16 0v11c-6 5-10-5-16 0"/>"#),
        outline!("spark.svg", r#"<path d="m13 4 2 7 7 2-7 2-2 7-2-7-7-2 7-2ZM5 2v6M2 5h6"/>"#),
        outline!("board.svg", r#"<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M12 4v16"/>"#),
        outline!("sword.svg", r#"<path d="m7 13 10-10 5-1-1 5-10 10M5 11l8 8M9 15l-5 5M2 18l4 4"/>"#),
        outline!("audio-bars.svg", r#"<path d="M2 10v4M7 5v14M12 2v20M17 7v10M22 10v4"/>"#),
        outline!("book.svg",r#"<path d="M12 6c-2-2-6-3-10-2v15c4-1 8 0 10 2 2-2 6-3 10-2V4c-4-1-8 0-10 2Zm0 0v15"/>"#),
        outline!("knowledge.svg",r#"<circle cx="12" cy="5" r="3"/><circle cx="5" cy="18" r="3"/><circle cx="19" cy="18" r="3"/><path d="m10.5 8-4 7m7-7 4 7M8 18h8"/>"#),
        outline!("fort.svg",r#"<path d="M3 21V4h4v4h3V3h4v5h3V4h4v17H3Zm6 0v-5a3 3 0 0 1 6 0v5"/>"#),
        outline!("tools.svg",r#"<rect x="2" y="4" width="20" height="16" rx="3"/><path d="M15 4v16m3-11h1m-1 3h1m-1 3h1"/>"#),
        outline!("broadcast.svg", r#"<circle cx="12" cy="12" r="2.7" fill="black" stroke="none"/><path stroke-width="2.2" d="M7.5 7.5a6.4 6.4 0 0 0 0 9m9-9a6.4 6.4 0 0 1 0 9M4.4 4.4a10.8 10.8 0 0 0 0 15.2m15.2-15.2a10.8 10.8 0 0 1 0 15.2"/>"#),
        outline!("collapse-vertical.svg", r#"<path d="M4 12h16M12 2v7m-4-4 4 4 4-4M12 22v-7m-4 4 4-4 4 4"/>"#),
        outline!("expand-vertical.svg", r#"<path d="M4 12h16M12 9V2M8 6l4-4 4 4M12 15v7m-4-4 4 4 4-4"/>"#),
        outline!("arrow-down-short-wide.svg", r#"<path d="M5 4v16m-3-3 3 3 3-3M11 6h3m-3 6h6m-6 6h10"/>"#),
        outline!("arrow-down-wide-short.svg", r#"<path d="M5 4v16m-3-3 3 3 3-3M11 6h10m-10 6h6m-6 6h3"/>"#),
        outline!("chevron-down.svg", r#"<path d="m4 8 8 8 8-8"/>"#),
        outline!("chevron-right.svg", r#"<path d="m8 4 8 8-8 8"/>"#),
        outline!(
            "refresh.svg",
            r#"<path d="M20 4v6h-6M20 10a8.5 8.5 0 1 0-.5 5"/>"#
        ),
        outline!(
            "rewind.svg",
            r#"<path d="M4 4v6h6M4 10a8.5 8.5 0 1 1 .5 5"/>"#
        ),
        outline!("next.svg", r#"<path d="M19 4v16M5 4v16l11-8z"/>"#),
        outline!("previous.svg", r#"<path d="M5 4v16M19 4v16L8 12z"/>"#),
        outline!(
            "pause.svg",
            r#"<circle cx="12" cy="12" r="9"/><path stroke-width="2.6" d="M10 9v6m4-6v6"/>"#
        ),
        outline!(
            "volume.svg",
            r#"<path d="M3 9h4l5-5v16l-5-5H3zM16 8q4 4 0 8m3-11q6 7 0 14"/>"#
        ),
        outline!(
            "muted.svg",
            r#"<path d="M3 9h4l5-5v16l-5-5H3zM16 10l5 5m0-5-5 5"/>"#
        ),
        outline!(
            "mic.svg",
            r#"<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10a7 7 0 0 0 14 0m-7 7v4m-3 0h6"/>"#
        ),
        outline!(
            "headphones.svg",
            r#"<path d="M3 15v-3a9 9 0 1 1 18 0v3M3 13h4v7H6q-3 0-3-4zm18 0h-4v7h1q3 0 3-4z"/>"#
        ),
        outline!("export.svg", r#"<path d="M12 15V3m-5 5 5-5 5 5M3 13v6a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-6"/>"#),
        outline!(
            "ellipsis.svg",
            r#"<circle cx="12" cy="12" r="9"/><path stroke-width="2.5" d="M8 12h.1m3.9 0h.1m3.9 0h.1"/>"#
        ),
        outline!(
            "merge.svg",
            r#"<path d="M5 21v-3c0-6 7-4 7-10V3m0 0L8 7m4-4 4 4m3 14v-3c0-4-3-4-5-6"/>"#
        ),
        outline!(
            "settings.svg",
            r#"<circle cx="12" cy="12" r="3.4"/><path d="m10 2-.6 2.4-2 .9L5 4l-2 3.5L5 9l-.1 2.4-2.4 1 .9 4 2.5-.2 1.5 1.9-.6 2.2 3.9 1.4 1.3-2 2.3-.2 1.5 1.8 3.4-2.2-.9-2.3 1.1-2.3 2.3-.5v-4l-2.3-.5-1.1-2.2 1.1-2L16 3l-1.5 1.8-2.1-.5L12 2Z"/>"#
        ),
        outline!(
            "search.svg",
            r#"<circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/>"#
        ),
        outline!("window-min.svg", r#"<path d="M4 12h16"/>"#),
        outline!("window-max.svg", r#"<rect x="4.5" y="4.5" width="15" height="15" rx="1"/>"#),
        outline!("window-restore.svg", r#"<rect x="4" y="8" width="12" height="12" rx="1"/><path d="M8 8V4h12v12h-4"/>"#),
        outline!("window-close.svg", r#"<path d="M5 5l14 14m0-14L5 19"/>"#),
        outline!(
            "close.svg",
            r#"<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6m0-6-6 6"/>"#
        ),
        outline!(
            "folder.svg",
            r#"<path d="M2 19V5a1 1 0 0 1 1-1h6l2 3h10a1 1 0 0 1 1 1v3M2 19l3-9h17l-3 10H3a1 1 0 0 1-1-1Z"/>"#
        ),
        outline!(
            "link.svg",
            r#"<path d="M10 13a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2M14 11a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l2-2"/>"#
        ),
        outline!("send.svg", r#"<path d="m3 3 18 9-18 9 3-9-3-9Zm3 9h15"/>"#),
        outline!("scissors.svg", r#"<circle cx="5.5" cy="6" r="3.5"/><circle cx="5.5" cy="18" r="3.5"/><path d="m8 8 13 12M8 16 21 4"/>"#),
        outline!("pin.svg", r#"<path d="m14 3 7 7-2 1-4 4v4L5 9h4l4-4zM10 14l-7 7"/>"#),
        outline!("back.svg", r#"<path d="M21 12H3m8-8-8 8 8 8"/>"#),
        outline!(
            "record.svg",
            r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4" fill="black"/>"#
        ),
        outline!(
            "checklist.svg",
            r#"<path d="m2 7 2 2 4-5m-6 12 2 2 4-5m4-6h9m-9 9h9"/>"#
        ),
        outline!(
            "group-add.svg",
            r#"<path d="m2 7 10-5 10 5-10 5zM2 12l10 5 2-1M2 17l10 5 2-1m5-8v8m-4-4h8"/>"#
        ),
        outline!(
            "folder-add.svg",
            r#"<path d="M12 19H2V5h7l2 2h10v4M2 10h13m3 4v6m-3-3h6"/>"#
        ),
        outline!(
            "import.svg",
            r#"<path d="M12 3v12m-5-5 5 5 5-5M3 15v5h18v-5"/>"#
        ),
        outline!(
            "add.svg",
            r#"<circle cx="12" cy="12" r="9"/><path d="M8 12h8m-4-4v8"/>"#
        ),
        (
            "remove.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M8 12h8"/></svg>"#,
        ),
        (
            "play.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8"><circle cx="12" cy="12" r="9"/><path fill="black" stroke="none" d="M10 7.5v9l7-4.5Z"/></svg>"#,
        ),
        (
            "panel.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7"><rect x="2" y="4" width="20" height="16" rx="3"/><path d="M9 4v16M5 8h1m-1 3h1m-1 3h1"/></svg>"#,
        ),
        ("die.svg", include_str!("../assets/die.svg")),
        outline!("crack.svg", r#"<path stroke-width="1.3" d="M14 0 10 4l3 1-2 2M10 24l2-5-2-1 2-2"/>"#),
        ("shades.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><path d="M6 19 35 17 35 19 30 20Q29 26 23 26Q19 26 18 21L16 21Q15 26 10 25Q7 24 7 21L6 21Z"/></svg>"#),
        ("d20.svg", include_str!("../assets/d20.svg")),
        ("quill.svg", include_str!("../assets/quill.svg")),
        outline!("check.svg", r#"<path d="m4 12 5 5L20 6"/>"#),
        (
            "bookmark.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12v18l-6-4-6 4z"/></svg>"#,
        ),
        (
            "sun.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19M5 19l1.4-1.4M17.6 6.4L19 5"/></svg>"#,
        ),
        (
            "moon.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"><path d="M20 15a9 9 0 0 1-11-11 9 9 0 1 0 11 11Z"/></svg>"#,
        ),
        (
            "history.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M3 4v5h5M3 9a9 9 0 1 1 0 6m9-8v5l3 2"/></svg>"#,
        ),
        (
            "note.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="black" d="M5 2h14a3 3 0 0 1 3 3v8h-6a3 3 0 0 0-3 3v6H5a3 3 0 0 1-3-3V5a3 3 0 0 1 3-3Zm10 19.5V16a1 1 0 0 1 1-1h5.5Z"/></svg>"#,
        ),
        (
            "edit.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4H5v16h14v-7M8 16l4-1 8-8-3-3-8 8zM15 6l3 3"/></svg>"#,
        ),
        (
            "bin.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M9 6V3h6v3M6 6l1 14h10l1-14M10 10v6m4-6v6"/></svg>"#,
        ),
        (
            "ear.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 10V8a6 6 0 0 1 12 0c0 4-2.5 4.7-4 6.5C13 16.3 14 21 10 21c-1.5 0-2.5-1-2.5-2.5m2-8V8a3 3 0 0 1 6 0c0 1.8-1.3 2.7-2.5 3.5"/></svg>"#,
        ),
        (
            "jump.svg",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="6" height="6" rx="1"/><rect x="15" y="15" width="6" height="6" rx="1"/><path d="M6 9v5a4 4 0 0 0 4 4h5m-3-3 3 3-3 3"/></svg>"#,
        ),
    ].into_iter().map(|(path,svg)| (path,svg.as_bytes())).collect();
    assets.insert("raven.png", include_bytes!("../assets/raven.png"));
    Icons(assets)
}
