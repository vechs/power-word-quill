//! Hidden-window desktop evidence. Only the bundled synthetic fixture is accepted.
use super::*;
use quill_design::navigation::KnowledgePage;

pub(super) fn desktop(runtime: Handle, window: &mut Window, cx: &mut Context<Desktop>) -> Desktop {
    let folder = demo::seed(demo::fixture().expect("bundled fixture")).expect("temporary demo");
    let settings = Settings {
        demo: true,
        root: folder.path().to_owned(),
        reduce_motion: true,
        release_notices: false,
        ..Settings::default()
    };
    let mut view = Desktop::with_settings(runtime, window, cx, settings, None);
    view.demo_host = Some(cx.weak_entity());
    cx.spawn_in(window, async move |weak, cx| {
        let _folder = folder;
        let start = Instant::now();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            assert!(
                start.elapsed() < Duration::from_secs(45),
                "Demo load timed out"
            );
            if weak
                .read_with(cx, |v, _| {
                    v.feeds_idle() && v.archive_load.is_none() && v.library().is_some()
                })
                .expect("desktop")
            {
                break;
            }
        }
        for (name, page) in std::iter::once(("Sessions", None))
            .chain(
                KnowledgePage::ALL
                    .into_iter()
                    .filter(|p| *p != KnowledgePage::Transfer)
                    .map(|p| (p.as_str(), Some(p))),
            )
            .chain([
                ("Prepare", None),
                ("Recap", None),
                ("Assets", None),
                ("Statistics", None),
                ("Atlas", None),
                ("Announcements", None),
                ("Calendar", None),
                ("Worlds", None),
                ("Public-link", None),
                ("Developer", None),
            ])
        {
            if let Some(tab) = page {
                weak.update(cx, |v, cx| v.capture_tab(tab, cx))
                    .expect("select Knowledge page");
            } else if matches!(name, "Calendar" | "Worlds") {
                weak.update(cx, |v, cx| v.capture_world(name, cx))
                    .expect("worlds");
            } else if name == "Developer" {
                weak.update(cx, |v, cx| v.capture_developer(cx))
                    .expect("developer portal");
            } else if name == "Public-link" {
                weak.update(cx, |v, cx| v.capture_link(cx))
                    .expect("public handout");
            } else if name != "Sessions" {
                weak.update(cx, |v, cx| v.capture_desk(name, cx))
                    .expect("prepare");
            }
            for _ in 0..4 {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                cx.update(|window, app| {
                    // Hidden windows can inherit the real pointer position and
                    // render a hovered card. Only move the test window's pointer.
                    window.dispatch_mouse_move(gpui::point(px(-1.), px(-1.)), app);
                    window.refresh();
                    window.draw(app).clear(app);
                })
                .expect("draw synthetic desktop");
            }
            cx.update(|window, _| capture(window, name).expect("capture synthetic desktop"))
                .expect("desktop window");
        }
        cx.update(|_, app| app.quit()).expect("close desktop");
    })
    .detach();
    view
}

fn capture(window: &Window, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    let image = window.render_to_image()?;
    let size = image.size();
    let mut bytes = image.into_bytes();
    for pixel in bytes.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let dir =
        PathBuf::from(std::env::var_os("PWQ_KNOWLEDGE_CAPTURES").ok_or("Missing output folder")?);
    let file =
        std::fs::File::create_new(dir.join(format!("desktop-{}.png", name.to_ascii_lowercase())))?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        u32::from(size.width),
        u32::from(size.height),
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&bytes)?;
    writer.finish()?;
    Ok(())
}
