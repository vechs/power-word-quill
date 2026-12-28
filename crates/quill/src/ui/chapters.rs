mod export;
mod intelligence;
use super::*;
pub(super) use export::Popup;
use serde::Deserialize;
use serde_json::Value;

// ZIP imports may reuse a session ID in a different campaign.
type Scope = (PathBuf, Uuid);

#[derive(Default)]
pub(super) struct Chapters {
    snapshot: Option<(Scope, Snapshot)>,
    drafts: BTreeMap<Scope, export::Stage>,
    to_obsidian: bool,
    intelligence: Option<intelligence::Panel>,
    jobs: BTreeMap<Scope, Pending>,
}

struct Pending {
    message: &'static str,
    reviewing: bool,
    finish_after: bool,
}

impl Chapters {
    pub(super) fn audio_chapters(
        &self,
        session: Option<Uuid>,
    ) -> impl Iterator<Item = (Uuid, &str)> {
        self.snapshot
            .iter()
            .filter(move |((_, id), _)| Some(*id) == session)
            .flat_map(|(_, snapshot)| &snapshot.markers)
            .filter(|m| m.kind == "chapter")
            .map(|m| (m.id, m.title.as_str()))
    }

    pub(super) fn marker_names<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a str> {
        self.snapshot
            .iter()
            .flat_map(|(_, snapshot)| &snapshot.markers)
            .filter(move |m| m.kind == kind)
            .map(|m| m.title.as_str())
    }

    pub(super) fn close_intelligence(&mut self) {
        self.intelligence = None;
    }

    pub(super) fn clear_snapshot(&mut self) {
        // Drafts are scoped by library path and session. Keep unconfirmed work.
        self.snapshot = None;
        self.intelligence = None;
    }

    pub(super) fn drop_review(&mut self, library: &Library, id: Uuid) {
        self.drafts.remove(&(library.folder.clone(), id));
    }

    pub(super) fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    pub(super) fn pending(&self, library: &Library, session: Uuid) -> bool {
        self.jobs.contains_key(&(library.folder.clone(), session))
    }
}

#[derive(Deserialize)]
struct Marker {
    id: Uuid,
    #[serde(rename = "lineID")]
    line: Uuid,
    kind: String,
    title: String,
}

#[derive(Deserialize)]
struct Snapshot {
    markers: Vec<Marker>,
}

impl Desktop {
    pub(super) fn load_chapters(&mut self, cx: &mut Context<Self>) {
        if self
            .chapters
            .snapshot
            .as_ref()
            .is_some_and(|((_, id), _)| Some(*id) != self.session)
        {
            self.chapters.snapshot = None;
        }
        if let Some(id) = self.session {
            self.chapter_request(id, json!({"action":"load"}), cx);
        }
    }

    pub(super) fn create_session_notes(&mut self, id: Uuid, start: f64, cx: &mut Context<Self>) {
        if let Some((_, mut input)) = self.curate_input(id, Some(start)) {
            input["action"] = json!("live");
            self.chapter_request(id, input, cx);
        }
    }

    pub(super) fn finish_chapters(&mut self, id: Uuid, cx: &mut Context<Self>) {
        // Preserve local Foundry correction checks, without generating notes.
        self.chapter_request(id, json!({"action":"finish"}), cx);
    }

    fn curate_input(&self, id: Uuid, starting: Option<f64>) -> Option<(Option<PathBuf>, Value)> {
        let campaign = self.current_campaign()?;
        let vault = if starting.is_some() || self.chapters.to_obsidian {
            Some(self.settings.whisper_vaults.get(&campaign.id)?)
        } else {
            None
        };
        let items = self
            .transcript
            .as_ref()
            .map_or(&[][..], |data| data.sessions.as_slice());
        let (number, start) = store::Session::vault_position(items, id, starting)?;
        Some((
            vault.cloned(),
            json!({
                "vault":vault, "campaign":campaign.name, "number":number,
                "date":store::day(start).to_string(), "start":start
            }),
        ))
    }

    fn chapter_request(&mut self, id: Uuid, mut input: Value, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let scope = (library.folder, id);
        let action = input["action"].as_str().unwrap_or_default();
        if let Some(job) = self.chapters.jobs.get_mut(&scope) {
            // Closing a recording can coincide with the final live marker save.
            if action == "finish" {
                job.finish_after = true;
            } else if action != "load" {
                self.error =
                    Some(tr("Wait for this session’s chapter operation to finish.").into());
            }
            cx.notify();
            return;
        }
        let changed_markers = matches!(action, "save" | "remove");
        let message = match action {
            "load" | "finish" => tr("Loading chapters…"),
            "live" => tr("Writing to Obsidian…"),
            _ => tr("Saving markers…"),
        };
        input["folder"] = json!(scope.0);
        input["session"] = json!(id);
        self.chapters.jobs.insert(
            scope.clone(),
            Pending {
                message,
                reviewing: false,
                finish_after: false,
            },
        );
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            let data = quill_core::chapters::request(input).map_err(|e| e.to_string())?;
            serde_json::from_value::<Snapshot>(data).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                let pending = view.chapters.jobs.remove(&scope);
                if view
                    .library()
                    .is_some_and(|library| library.folder == scope.0)
                {
                    match result {
                        Ok(snapshot) => {
                            if changed_markers {
                                view.timeline.invalidate();
                            }
                            if view.session == Some(id) {
                                view.chapters.snapshot = Some((scope, snapshot));
                                view.refresh_audio_picker(cx);
                            }
                        }
                        Err(error) => view.error = Some(i18n::diagnostic(&error)),
                    }
                    if pending.is_some_and(|p| p.finish_after) {
                        view.finish_chapters(id, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn edit_marker(
        &mut self,
        line: Uuid,
        marker: Option<Uuid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.line(line) else { return };
        let session = row.session;
        let existing = self
            .chapters
            .snapshot
            .as_ref()
            .and_then(|(_, data)| data.markers.iter().find(|m| Some(m.id) == marker));
        let title = field(existing.map_or("", |m| m.title.as_str()), cx);
        window.focus(&title.read(cx).focus_handle(cx), cx);
        self.dialog = Some(Dialog::Marker {
            session,
            line,
            marker,
            title,
            scene: existing.is_some_and(|m| m.kind == "scene"),
        });
        self.menu = None;
        cx.notify();
    }

    pub(super) fn marker_form(
        &self,
        line: Uuid,
        title: &Field,
        scene: bool,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(self.line(line), |form, row| {
                form.child(label(format!(
                    "{} · {}",
                    store::clock(row.time),
                    row.speaker
                )))
                .child(div().whitespace_normal().child(row.text.clone()))
            })
            .child(
                div().flex().gap_2().children(
                    [(tr("Chapter"), false), (tr("Scene"), true)]
                        .into_iter()
                        .map(|(name, value)| {
                            button(name, name)
                                .when(value == scene, |b| {
                                    b.bg(color(BORDER)).text_color(color(ACCENT))
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(Dialog::Marker { scene, .. }) = &mut v.dialog {
                                        *scene = value;
                                    }
                                    cx.notify();
                                }))
                        }),
                ),
            )
            .child(input("marker-title", title, tr("Title")))
    }

    pub(super) fn save_marker(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Marker {
            session,
            line,
            marker,
            title,
            scene,
        }) = &self.dialog
        else {
            return;
        };
        let session = *session;
        let title = title.read(cx).as_str().trim();
        if title.is_empty() || title.chars().count() > 160 || title.chars().any(char::is_control) {
            self.error = Some(tr("Enter a title of up to 160 characters on one line.").into());
            cx.notify();
            return;
        }
        if self
            .library()
            .is_some_and(|library| self.chapters.pending(&library, session))
        {
            self.error = Some(tr("Wait for session notes to finish loading and try again.").into());
            cx.notify();
            return;
        }
        let mut input = json!({"action":"save","title":title,"kind":if *scene {"scene"} else {"chapter"},"lineID":line});
        if let Some(id) = marker {
            input["id"] = json!(id);
        }
        self.error = None;
        self.dialog = None;
        self.chapter_request(session, input, cx);
    }

    fn source_button(&self, key: String, id: Uuid, cx: &Context<Self>) -> Stateful<Div> {
        let time = self
            .transcript
            .as_ref()
            .and_then(|data| data.header(*self.timeline.by_id.get(&id)?))
            .map(|row| store::clock(row.time))
            .unwrap_or_else(|| tr("Unavailable").into());
        button(SharedString::from(key), time)
            .text_color(color(ACCENT))
            .aria_label(tr("Jump to transcript entry"))
            .on_click(cx.listener(move |view, _, _, cx| {
                if view
                    .transcript
                    .as_ref()
                    .is_some_and(|t| !t.binned.contains(&id))
                    && view.line(id).is_some()
                {
                    view.page = Page::Transcript;
                    view.jump_to_entry(id, cx);
                }
            }))
    }

    fn marker_row(
        &self,
        marker: &Marker,
        session: Uuid,
        editable: bool,
        cx: &Context<Self>,
    ) -> Div {
        let id = marker.id;
        let line = marker.line;
        let scene = marker.kind == "scene";
        card()
            .flex_none()
            .p_2()
            .flex()
            .gap_2()
            .items_center()
            .when(scene, |row| row.ml_5())
            .child(self.source_button(format!("jump-marker-{id}"), line, cx))
            .child(label(if scene { tr("Scene") } else { tr("Chapter") }))
            .child(
                div()
                    .flex_1()
                    .whitespace_normal()
                    .child(marker.title.clone()),
            )
            .when(
                editable && self.live.is_none() && self.rewhispering.is_none(),
                |row| {
                    row.child(
                        tool_button(
                            SharedString::from(format!("rewhisper-marker-{id}")),
                            "ear.svg",
                            tr("Rewhisper section"),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let Some(((folder, key), snapshot)) = &v.chapters.snapshot else {
                                return;
                            };
                            if *key != session
                                || v.library().is_none_or(|lib| lib.folder != *folder)
                            {
                                return;
                            }
                            let Some(index) =
                                snapshot.markers.iter().position(|item| item.id == id)
                            else {
                                return;
                            };
                            let next = snapshot.markers[index + 1..]
                                .iter()
                                .find(|item| item.line != line && (scene || item.kind != "scene"))
                                .map(|item| item.line);
                            v.rewhisper_chapter(session, line, next, cx);
                        })),
                    )
                },
            )
            .when(editable, |row| {
                row.child(
                    icon_button(
                        SharedString::from(format!("edit-marker-{id}")),
                        "edit.svg",
                        tr("Edit marker"),
                    )
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.edit_marker(line, Some(id), window, cx)
                    })),
                )
                .child(
                    icon_button(
                        SharedString::from(format!("remove-marker-{id}")),
                        "bin.svg",
                        tr("Remove marker"),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.chapter_request(session, json!({"action":"remove","id":id}), cx)
                    })),
                )
            })
    }

    pub(super) fn chapters_page(&self, cx: &Context<Self>) -> Div {
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.section_title(tr("Destination")));
        let (Some(session), Some(library), Some(campaign), Some(data)) = (
            self.session,
            self.library(),
            self.current_campaign(),
            &self.transcript,
        ) else {
            return panel
                .child(
                    label(tr("Choose one session to review its notes and chapters."))
                        .whitespace_normal(),
                )
                .child(self.section_title(tr("Chapters")));
        };
        let scope = (library.folder, session);
        let busy = self.chapters.jobs.get(&scope);
        let panel = panel
            .child(self.curate_review(&scope, campaign.id, cx))
            .children(self.server_intelligence(cx))
            .when_some(busy, |p, job| {
                p.child(label(job.message)).when(job.reviewing, |p| {
                    p.children(self.assistant_activity("stop-obsidian-review", cx))
                })
            })
            .child(self.section_title(tr("Chapters")));
        let Some((_, snapshot)) = self
            .chapters
            .snapshot
            .as_ref()
            .filter(|(key, _)| *key == scope)
        else {
            return panel.when(busy.is_none(), |p| {
                p.child(
                    button("reload-chapters", tr("Load chapters"))
                        .on_click(cx.listener(|v, _, _, cx| v.load_chapters(cx))),
                )
            });
        };
        let latest = data
            .headers()
            .rev()
            .find(|row| row.session == session && !data.binned.contains(&row.id))
            .map(|row| row.id);
        panel
            .child(label(tr("Use the bookmark beside a transcript timestamp to start a chapter or scene there.")).whitespace_normal())
            .when_some(latest.filter(|_| busy.is_none()), |panel, id| {
                panel.child(
                    button("latest-marker", tr("Add at latest entry"))
                        .on_click(cx.listener(move |v, _, window, cx| v.edit_marker(id, None, window, cx)))
                )
            })
            .children(snapshot.markers.iter().map(|marker| self.marker_row(marker, session, busy.is_none(), cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_markers_round_trip_without_generating_notes() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        archive::directory(&folder)?;
        let session = Uuid::new_v4();
        let line = Uuid::new_v4();
        archive::append_line(
            &folder,
            session,
            &json!({
                "id":line,"session":session,"sessionStart":100.,"time":104.,
                "speaker":"You","source":"microphone",
                "text":"We must rescue the mayor before sunset from the guard tower."
            }),
        )?;
        let request = |mut input: Value| -> StorageResult<Snapshot> {
            input["folder"] = json!(folder);
            input["session"] = json!(session);
            Ok(serde_json::from_value(quill_core::chapters::request(
                input,
            )?)?)
        };
        let created =
            request(json!({"action":"save","kind":"chapter","lineID":line,"title":"Docks"}))?;
        let marker = created.markers[0].id;
        request(
            json!({"action":"save","id":marker,"kind":"scene","lineID":line,"title":"Rescue"}),
        )?;
        request(json!({"action":"finish"}))?;
        let loaded = request(json!({"action":"load"}))?;
        assert_eq!(loaded.markers[0].title, "Rescue");
        assert_eq!(loaded.markers[0].line, line);
        assert_eq!(loaded.markers[0].kind, "scene");
        assert!(
            request(json!({"action":"remove","id":marker}))?
                .markers
                .is_empty()
        );
        Ok(())
    }
}
