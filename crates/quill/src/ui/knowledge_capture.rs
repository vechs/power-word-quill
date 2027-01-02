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
        let wizard_only = std::env::var_os("PWQ_CAPTURE_WIZARD_ONLY").is_some();
        let tour = std::env::var_os("PWQ_CAPTURE_TOUR").is_some();
        for (name, page) in std::iter::once(("Sessions", None))
            .chain([
                ("References", None),
                ("Highlights", None),
                ("Classification", None),
                ("Highlight-sort", None),
                ("Edit", None),
                ("Timing", None),
                ("Storage", None),
                ("Room", None),
                ("Assistant", None),
                ("Sync", None),
                ("Actors", None),
                ("Curate", None),
                ("Review", None),
                ("Shortcuts", None),
                ("Licenses", None),
                ("Settings-General", None),
                ("Settings-Theme", None),
                ("Settings-Hotkeys", None),
                ("Settings-Audio", None),
                ("Settings-Discord", None),
                ("Settings-Assistant", None),
                ("Settings-Devices", None),
                ("Notebook-empty", None),
                ("Notebook", None),
            ])
            .chain(
                KnowledgePage::ALL
                    .into_iter()
                    .map(|p| (p.as_str(), Some(p))),
            )
            .chain([
                ("Graph-list", Some(KnowledgePage::Graph)),
                ("Prepare", None),
                ("Recap", None),
                ("Evidence", None),
                ("Assets", None),
                ("Statistics", None),
                ("Atlas", None),
                ("Announcements", None),
                ("Calendar", None),
                ("Worlds", None),
                ("Public-link", None),
                ("Developer", None),
                ("Usage", None),
                ("Plugin", None),
                ("JournalBook", None),
                ("Wizard", None),
                ("Monster", None),
                ("Encounter", None),
                ("Balance", None),
                ("Template", None),
                ("Bestiary", None),
                ("Campaign", None),
                ("Spellings", None),
                ("Identities", None),
                ("Device-library", None),
                ("Device-workspace", None),
                ("Device-modal", None),
            ])
        {
            if name.starts_with("Device-")
                != std::env::var_os("PWQ_CAPTURE_DEVICE_PLUGINS").is_some()
            {
                continue;
            }
            if wizard_only
                && !matches!(
                    name,
                    "Wizard" | "Monster" | "Encounter" | "Balance" | "Template" | "Bestiary"
                )
            {
                continue;
            }
            let detail = matches!(
                name,
                "Classification"
                    | "Highlight-sort"
                    | "Edit"
                    | "Timing"
                    | "Storage"
                    | "Assistant"
                    | "Room"
                    | "Sync"
            );
            if tour && name == "Actors" {
                break;
            }
            if !tour && detail {
                continue;
            }
            let mut list = None;
            if let Some(tab) = page {
                weak.update(cx, |v, cx| {
                    v.settings.graph_list = name == "Graph-list";
                    v.capture_tab(tab, cx);
                })
                .expect("select Knowledge page");
            } else if let Some(section) = name.strip_prefix("Settings-") {
                weak.update(cx, |v, cx| {
                    let page = match section {
                        "General" => SettingsPage::General,
                        "Theme" => SettingsPage::Theme,
                        "Hotkeys" => SettingsPage::Hotkeys,
                        "Audio" => SettingsPage::Audio,
                        "Discord" => SettingsPage::Discord,
                        "Assistant" => SettingsPage::Assistant,
                        "Devices" => SettingsPage::Devices,
                        _ => unreachable!(),
                    };
                    // Only the fixture-backed form, never device or account discovery.
                    v.open_settings_form(page, cx);
                })
                .expect("settings");
            } else if matches!(name, "References" | "Highlights" | "Actors" | "Curate") {
                weak.update(cx, |v, cx| {
                    if name == "References" {
                        let id = v
                            .transcript
                            .as_ref()
                            .and_then(|data| data.sessions.first())
                            .expect("demo session")
                            .id;
                        v.pick_session(Some(id), cx);
                    }
                    v.nav.tools = true;
                    v.inspector = match name {
                        "References" => Page::Reference,
                        "Highlights" => Page::Highlights,
                        "Actors" => Page::Actors,
                        _ => Page::Curate,
                    };
                    if name == "Curate" {
                        v.load_chapters(cx);
                    }
                    cx.notify();
                })
                .expect("session inspector");
            } else if detail {
                weak.update_in(cx, |v, window, cx| {
                    let line = v
                        .transcript
                        .as_ref()
                        .and_then(|d| {
                            d.lines
                                .iter()
                                .find(|l| l.speaker == "Alex" && l.foundry.is_none())
                        })
                        .expect("Mara’s question");
                    let (id, session) = (line.id, line.session);
                    v.menu = None;
                    v.dialog = None;
                    match name {
                        "Room" => v.open_room(cx),
                        "Sync" => {
                            v.toggle_assistant(window, cx);
                            v.capture_sync_status(cx);
                        }
                        "Edit" => v.open_edit(id, window, cx),
                        "Timing" => v.open_statistics(session, cx),
                        "Storage" => v.open_storage(cx),
                        "Assistant" => {
                            v.nav.tools = false;
                            v.toggle_assistant(window, cx);
                        }
                        _ => {
                            // Anchor in the fixed 1360 × 850 synthetic window. Moving the
                            // real cursor over a row would activate its insertion preview.
                            let (menu, x, y) = if name == "Highlight-sort" {
                                (Menu::HighlightSort, 1180., 190.)
                            } else {
                                (Menu::LineTag(id), 825., 510.)
                            };
                            v.open_picker(
                                menu,
                                gpui::Bounds::new(
                                    gpui::point(px(x), px(y)),
                                    gpui::size(px(90.), px(22.)),
                                ),
                                window,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                })
                .expect("demo detail");
            } else if name == "Notebook-empty" {
                weak.update(cx, |v, cx| {
                    v.dialog = None;
                    v.capture_empty_notebook(cx);
                })
                .expect("empty private notebook");
            } else if matches!(name, "Review" | "Shortcuts" | "Licenses" | "Notebook") {
                weak.update_in(cx, |v, window, cx| {
                    if name == "Shortcuts" {
                        v.pick_session(None, cx);
                    }
                    v.nav.tools = false;
                    v.dialog = None;
                    v.review_queue = None;
                    match name {
                        "Review" => v.open_review_queue(cx),
                        "Shortcuts" => v.show_shortcuts(window, cx),
                        "Licenses" => v.show_about(window, cx),
                        _ => {
                            v.materials = Default::default();
                            v.open_notebook(cx);
                        }
                    }
                })
                .expect("session review, help and notebook");
            } else if matches!(name, "Calendar" | "Worlds") {
                weak.update(cx, |v, cx| v.capture_world(name, cx))
                    .expect("worlds");
            } else if name == "JournalBook" {
                weak.update(cx, |v, cx| v.capture_journal_book(cx))
                    .expect("show authorised book");
            } else if matches!(
                name,
                "Wizard" | "Monster" | "Encounter" | "Balance" | "Template" | "Bestiary"
            ) {
                weak.update(cx, |v, cx| v.capture_wizard(name, cx))
                    .expect("campaign wizard");
            } else if name.starts_with("Device-") {
                weak.update(cx, |v, cx| {
                    v.capture_device_plugin(name, _folder.path(), cx)
                })
                .expect("local plugin");
            } else if name == "Plugin" {
                weak.update(cx, |v, cx| v.capture_plugin(cx))
                    .expect("account plugin");
            } else if name == "Usage" {
                weak.update(cx, |v, cx| v.capture_usage(cx))
                    .expect("managed account usage");
            } else if name == "Developer" {
                weak.update(cx, |v, cx| v.capture_developer(cx))
                    .expect("developer portal");
            } else if name == "Public-link" {
                weak.update(cx, |v, cx| v.capture_link(cx))
                    .expect("public handout");
            } else if name == "Campaign" {
                weak.update_in(cx, |v, window, cx| {
                    v.dialog = None;
                    v.campaign_dialog(v.active, window, cx);
                    let Some(Dialog::Campaign {
                        members, learning, ..
                    }) = &mut v.dialog
                    else {
                        panic!("missing campaign editor");
                    };

                    if members.is_empty() {
                        members.push(rename::Member {
                            speaker: field("Robin", cx),
                            actor: field("Finch", cx),
                            level: field("5", cx),
                            original: "Robin".into(),
                            existing: true,
                            aliases: Vec::new(),
                        });
                    }
                    members[0].aliases = vec![
                        "River Scout".into(),
                        "discord:123456789012345678".into(),
                        "987654321012345678".into(),
                    ];
                    *learning = Some(learning::Draft::sample(cx));
                    cx.notify();
                })
                .expect("campaign");
            } else if name == "Spellings" {
                weak.update(cx, |v, cx| {
                    v.campaign_section(campaign_settings::Section::Local);
                    if let Some(Dialog::Campaign {
                        learning: Some(draft),
                        ..
                    }) = &mut v.dialog
                    {
                        list = Some(draft.expand_for_capture());
                        cx.notify();
                    }
                })
                .expect("spellings");
            } else if name == "Identities" {
                weak.update_in(cx, |v, window, cx| v.edit_identities(0, window, cx))
                    .expect("aliases");
            } else if name != "Sessions" {
                weak.update(cx, |v, cx| v.capture_desk(name, cx))
                    .expect("prepare");
            }
            for frame in 0..4 {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                cx.update(|window, app| {
                    if matches!(name, "Campaign" | "Spellings") && frame == 1 {
                        let position = gpui::point(px(680.), px(205.));
                        window.dispatch_mouse_move(position, app);
                        window.dispatch_event(
                            gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                                position,
                                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-1200.))),
                                ..Default::default()
                            }),
                            app,
                        );
                    }
                    // Hidden windows can inherit the real pointer position and
                    // render a hovered card. Only move the test window's pointer.
                    window.dispatch_mouse_move(gpui::point(px(-1.), px(-1.)), app);
                    window.refresh();
                    window.draw(app).clear(app);
                })
                .expect("draw synthetic desktop");
            }
            if let Some(list) = list {
                // A wheel turn, including overscroll at the top, must not move
                // the surrounding campaign form. Leave the last few rows visible.
                let bounds = list.bounds();
                assert!(list.max_offset().y > px(0.));
                for delta in [-500., 500., 500., -500.] {
                    cx.update(|window, app| {
                        let position = bounds.center();
                        window.dispatch_mouse_move(position, app);
                        window.dispatch_event(
                            gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                                position,
                                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(delta))),
                                ..Default::default()
                            }),
                            app,
                        );
                        window.dispatch_mouse_move(gpui::point(px(-1.), px(-1.)), app);
                        window.refresh();
                        window.draw(app).clear(app);
                    })
                    .expect("scroll learned spellings");
                    assert_eq!(list.bounds(), bounds, "campaign moved with spelling list");
                    assert_eq!(list.offset().y < px(0.), delta < 0.);
                }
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
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&bytes)?;
    writer.finish()?;
    Ok(())
}
