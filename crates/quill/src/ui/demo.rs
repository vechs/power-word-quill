//! A demo visit has a separate desktop entity, private archive, and no saved account.
//! The local entity stays mounted only as the host. Its controls are never composed.
use super::*;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct Visit {
    pub(super) view: Entity<Desktop>,
    _folder: tempfile::TempDir,
}

fn period() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 1800
}

pub(super) fn seed(mut sample: Value) -> StorageResult<tempfile::TempDir> {
    let invalid = || io::Error::other("Invalid demo snapshot");
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let name = sample["campaign"].as_str().ok_or_else(invalid)?;
    let campaign = campaigns::create(root, name, "PWQ Demo")?;
    let library = Library {
        folder: root.join(&campaign.name).join(".callnotes"),
    };
    std::fs::create_dir_all(&library.folder)?;
    let speakers = sample["lines"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter_map(|line| line["speaker"].as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    campaigns::update_roster(
        root,
        campaign.id,
        &campaign.name,
        &campaign.server_name,
        speakers,
        None,
    )?;
    let mut documents = Vec::new();
    for source in sample["references"].as_array().ok_or_else(invalid)? {
        let title = source["name"].as_str().ok_or_else(invalid)?;
        let sections = source["articles"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(|heading| json!({"title":title,"heading":heading,"body":heading,"depth":1}))
            .collect::<Vec<_>>();
        documents.push(serde_json::from_value(
            json!({"id":Uuid::new_v4(),"title":title,"sections":sections}),
        )?);
    }
    ReferenceLibrary::save(&library.folder, &documents)?;
    crate::server::recovery::demo_session(&library, campaign.id, &mut sample)?;
    library::demo_book(&library.folder, &mut sample)?;
    Ok(folder)
}

impl Desktop {
    pub(super) fn start_demo(
        &mut self,
        base: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.demo.is_some()
            || self.settings.demo
            || self.installing_release()
            || !self.ready_for_demo()
            || !self.flush_material_draft(cx)
        {
            self.error = Some(tr("Finish active work before starting the demo.").into());
            cx.notify();
            return;
        }
        self.pause_playback();
        self.connected.cancel();
        self.server.demo_loading(true);
        cx.notify();
        let runtime = self.runtime.clone();
        let job = runtime.spawn_blocking(move || quill_sync::signin::demo_snapshot(base).ok());
        cx.spawn_in(window, async move |this, cx| {
            let sample = job.await.ok().flatten();
            let mut previous = None;
            loop {
                let slot = period();
                let data = sample.clone();
                let folder = runtime
                    .spawn_blocking(move || seed(data?).ok())
                    .await
                    .ok()
                    .flatten();
                let visit = this
                    .update_in(cx, |host, window, cx| {
                        if previous.is_none() {
                            if !host.server.finish_demo(base, cx)
                                || !host.showing_server()
                                || !host.ready_for_demo()
                            {
                                return None;
                            }
                        } else if host.demo.as_ref().map(|visit| visit.view.entity_id()) != previous
                        {
                            return None;
                        }
                        let Some(folder) = folder else {
                            host.demo = None;
                            host.error = Some(
                                tr("Could not load the demo. Check the server and try again.")
                                    .into(),
                            );
                            cx.notify();
                            return None;
                        };
                        let mut settings = Settings::default();
                        settings.demo = true;
                        settings.root = folder.path().to_owned();
                        settings.language = host.settings.language.clone();
                        settings.colour_theme = host.settings.colour_theme.clone();
                        settings.custom_theme = host.settings.custom_theme;
                        settings.light_mode = host.settings.light_mode;
                        settings.high_contrast = host.settings.high_contrast;
                        settings.reduce_motion = host.settings.reduce_motion;
                        settings.release_notices = false;
                        let parent = cx.weak_entity();
                        let view = cx.new(|ctx| {
                            let mut demo = Desktop::with_settings(
                                runtime.clone(),
                                window,
                                ctx,
                                settings,
                                None,
                            );
                            demo.demo_host = Some(parent);
                            demo
                        });
                        let id = view.entity_id();
                        window.focus(&view.read(cx).focus.clone(), cx);
                        if matches!(host.dialog, Some(Dialog::SignIn)) {
                            host.dismiss_dialog();
                        }
                        host.demo = Some(Visit {
                            view,
                            _folder: folder,
                        });
                        cx.notify();
                        Some(id)
                    })
                    .ok()
                    .flatten();
                let Some(id) = visit else {
                    return;
                };
                previous = Some(id);
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if !this
                        .read_with(cx, |host, _| {
                            host.demo.as_ref().is_some_and(|v| v.view.entity_id() == id)
                        })
                        .unwrap_or(false)
                    {
                        return;
                    }
                    if period() != slot {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    pub(super) fn demo_banner(&self, window: &Window) -> Option<Div> {
        let host = self.demo_host.clone()?;
        let fill = color(DIE);
        let tone = u32::from(fill) >> 8;
        let ink = gpui::rgb(
            if palette::contrast(tone, 0) > palette::contrast(tone, 0xffffff) {
                0
            } else {
                0xffffff
            },
        );
        Some(
            div()
                .relative()
                .flex_none()
                .w_full()
                .min_h(px(42.))
                .px(px(112.))
                .flex()
                .items_center()
                .justify_center()
                .bg(fill)
                .text_color(ink)
                .text_size(px(14.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(titlebar::drag_region(
                    div().w_full().py_2().text_center().child(tr(
                        "Connected to Demo. Local campaign temporarily disabled.",
                    )),
                    window,
                ))
                .child(
                    div()
                        .absolute()
                        .right_3()
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .child(
                            button("leave-demo", tr("Sign out"))
                                .text_color(ink)
                                .bg(fill)
                                .on_click(move |_, window, cx| {
                                    let _ = host.update(cx, |host, cx| {
                                        host.demo = None;
                                        window.focus(&host.focus, cx);
                                        cx.notify();
                                    });
                                }),
                        ),
                ),
        )
    }
}

#[cfg(any(test, pwq_knowledge_capture))]
pub(super) fn fixture() -> StorageResult<Value> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut data: Value = serde_json::from_str(include_str!(
        "../../../quill_server/web/demo/lantern-coast.json"
    ))?;
    for item in data["items"].as_array_mut().expect("items") {
        let image: &[u8] = match item["cover"].as_str() {
            Some("chart") => include_bytes!("../../../quill_server/web/demo/chart.png"),
            Some("beacon") => include_bytes!("../../../quill_server/web/demo/beacon.png"),
            _ => continue,
        };
        item["png"] = Value::String(STANDARD.encode(image));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_is_disposable_and_does_not_reuse_the_local_library() -> StorageResult<()> {
        let data = fixture()?;
        let session: Uuid = serde_json::from_value(data["id"].clone())?;
        let one = seed(data.clone())?;
        let two = seed(data)?;
        let root = one.path().to_owned();
        let first = &campaigns::load(&root)?[0];
        assert_ne!(first.id, campaigns::load(two.path())?[0].id);
        let library = root.join(&first.name).join(".callnotes");
        let book: Value = store::read(&library.join("Notebook.json"))?.expect("book");
        assert_eq!(book["items"].as_array().expect("items").len(), 13);
        assert!(
            book["items"]
                .as_array()
                .expect("items")
                .iter()
                .all(|v| v["visibility"] == "private")
        );
        assert!(
            book["discussions"]
                .as_object()
                .is_some_and(|v| !v.is_empty())
        );
        assert_eq!(
            book["items"]
                .as_array()
                .expect("items")
                .iter()
                .filter(|item| item["png"].is_string())
                .count(),
            2
        );
        assert_eq!(ReferenceLibrary::load(&library)?.documents.len(), 3);
        assert_eq!(quill_core::archive::load(&library)?.len(), 12);
        let package = Library { folder: library }.package(session)?;
        let notes: Vec<Value> = store::read(&package.join("highlights.json"))?.expect("highlights");
        assert_eq!(notes.len(), 4);
        drop(one);
        assert!(!root.exists());
        Ok(())
    }
}
