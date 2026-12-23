mod knowledge;
use super::*;
use serde::Deserialize;
use serde_json::Value;

// ZIP imports may reuse a session ID in a different campaign.
type Scope = (PathBuf, Uuid);

#[derive(Default)]
pub(super) struct Chapters {
    snapshot: Option<(Scope, Snapshot)>,
    knowledge: Option<knowledge::Pane>,
    jobs: BTreeMap<Scope, Pending>,
}

struct Pending {
    message: &'static str,
    summarize_after: bool,
}

impl Chapters {
    pub(super) fn close_knowledge(&mut self) {
        self.knowledge = None;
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
    report: quill_core::intelligence::Report,
    stale: bool,
    model: Option<String>,
    provider: Option<String>,
    exported: Option<String>,
    #[serde(rename = "publicationWarning")]
    publication_warning: Option<String>,
}

impl Desktop {
    pub(super) fn load_chapters(&mut self, cx: &mut Context<Self>) {
        self.chapters.snapshot = None;
        if let Some(id) = self.session {
            self.chapter_request(id, json!({"action":"load"}), cx);
        }
    }

    pub(super) fn refresh_live_notes(&mut self, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else { return };
        let Some((start, due)) = live.vault_refresh else {
            return;
        };
        if Instant::now() < due || self.chapters.pending(&live.library, live.id) {
            return;
        }
        let id = live.id;
        live.vault_refresh = Some((start, Instant::now() + Duration::from_secs(60)));
        self.chapter_request(id, json!({"action":"live","start":start}), cx);
    }

    pub(super) fn summarize_on_stop(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let linked = self
            .active
            .is_some_and(|id| self.settings.whisper_vaults.contains_key(&id));
        if self.transcript.as_ref().is_some_and(|t| {
            (linked && t.sessions.iter().any(|item| item.id == id))
                || t.display_rows(Some(id))
                    .any(|line| !t.binned.contains(&line.id))
        }) {
            self.chapter_request(id, json!({"action":"generate"}), cx);
        }
    }

    fn chapter_request(&mut self, id: Uuid, mut input: Value, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let scope = (library.folder, id);
        if matches!(
            input["action"].as_str(),
            Some("live" | "generate" | "export")
        ) && let Some(campaign) = self.current_campaign()
            && let Some(vault) = self.settings.whisper_vaults.get(&campaign.id)
        {
            let items = self
                .transcript
                .as_ref()
                .map_or(&[][..], |data| data.sessions.as_slice());
            if let Some((number, start)) =
                store::Session::vault_position(items, id, input["start"].as_f64())
            {
                input["vault"] = json!(vault);
                input["campaign"] = json!(campaign.name);
                input["number"] = json!(number);
                input["date"] = json!(store::day(start).to_string());
                input["start"] = json!(start);
            }
        }
        if input["action"] == "live" && input["vault"].is_null() {
            return;
        }
        let is_live = input["action"] == "live";
        let action = input["action"].as_str().unwrap_or_default();
        if let Some(job) = self.chapters.jobs.get_mut(&scope) {
            // Closing a recording can coincide with the final live marker save.
            if action == "generate" && input["model"].is_null() {
                job.summarize_after = true;
            } else if action != "load" {
                self.error =
                    Some(tr("Wait for this session’s chapter operation to finish.").into());
            }
            cx.notify();
            return;
        }
        let changed_markers = matches!(action, "save" | "remove");
        let message = match action {
            "load" => tr("Loading chapters…"),
            "generate" => tr("Preparing session notes…"),
            "export" | "live" => tr("Writing to Obsidian…"),
            _ => tr("Saving markers…"),
        };
        input["folder"] = json!(scope.0);
        input["session"] = json!(id);
        self.chapters.jobs.insert(
            scope.clone(),
            Pending {
                message,
                summarize_after: false,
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
                            if let Some(warning) = &snapshot.publication_warning {
                                view.error = Some(warning.clone());
                            }
                            if let Some(path) = snapshot.exported.as_ref().filter(|_| !is_live) {
                                view.inform(crate::i18n::tr_format!("Saved to {path}", [path]), cx);
                            }
                            if view.session == Some(id) {
                                view.chapters.snapshot = Some((scope, snapshot));
                            }
                        }
                        Err(error) => view.error = Some(error),
                    }
                    if pending.is_some_and(|p| p.summarize_after) {
                        view.summarize_on_stop(id, cx);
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
            .when(
                self.line(line).is_some_and(|l| l.foundry.is_none()),
                |form| {
                    form.child(
                        button("cite-in-knowledge", tr("Add to campaign knowledge"))
                            .on_click(cx.listener(move |v, _, _, cx| v.cite_entry(line, cx))),
                    )
                },
            )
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
            .line(id)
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
        if let Some(pane) = &self.chapters.knowledge
            && self
                .library()
                .is_some_and(|library| library.folder == pane.folder)
        {
            return pane.render(self, cx);
        }
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.section_title(tr("Chapters")))
            .when(self.library().is_some(), |panel| {
                panel.child(
                    button("open-knowledge", tr("Campaign knowledge"))
                        .text_color(color(ACCENT))
                        .on_click(cx.listener(|v, _, _, cx| v.open_knowledge(cx))),
                )
            });
        let (Some(session), Some(library), Some(campaign), Some(data)) = (
            self.session,
            self.library(),
            self.current_campaign(),
            &self.transcript,
        ) else {
            return panel.child(label(tr(
                "Choose one session to see its chapters and session notes.",
            )));
        };
        let scope = (library.folder, session);
        let busy = self.chapters.jobs.get(&scope);
        let panel = panel.when_some(busy, |p, job| p.child(label(job.message)));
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
            .lines
            .iter()
            .rev()
            .find(|row| row.session == session && !data.binned.contains(&row.id))
            .map(|row| row.id);
        let panel = panel
            .child(label(tr("Use the bookmark beside a transcript timestamp to start a chapter or scene there.")).whitespace_normal())
            .when_some(latest.filter(|_| busy.is_none()), |panel, id| {
                panel.child(
                    button("latest-marker", tr("Add at latest entry"))
                        .on_click(cx.listener(move |v, _, window, cx| v.edit_marker(id, None, window, cx)))
                )
            })
            .children(snapshot.markers.iter().map(|marker| self.marker_row(marker, session, busy.is_none(), cx)))
            .child(div().mt_3().text_lg().child(tr("Session notes")));
        if self.live.as_ref().is_some_and(|live| live.id == session) {
            return panel.child(label(
                if self.settings.whisper_vaults.contains_key(&campaign.id) {
                    tr("Open Player Notes/Sessions in Obsidian. Offline excerpts refresh every minute during recording.")
                } else {
                    tr("An offline summary will be prepared when recording ends.")
                },
            ));
        }
        let (provider, model) =
            if quill_core::assistant::is_local(&self.settings.assistant_provider) {
                (
                    self.settings.assistant_provider.clone(),
                    self.settings.assistant_model.clone(),
                )
            } else {
                ("ollama".to_string(), "qwen3:1.7b".to_string())
            };
        let local_port = self.settings.local_ports.get(&provider).copied();
        let provider_label = |id: &str| match id {
            "llama.cpp" => "llama.cpp",
            "vllm" => "vLLM",
            _ => "Ollama",
        };
        let name = provider_label(&provider);
        let campaign_id = campaign.id;
        let vault = self.settings.whisper_vaults.get(&campaign_id).cloned();
        let mut panel = panel
            .when(snapshot.stale, |p| {
                p.child(
                    label(tr(
                        "Generate up-to-date notes for this transcript before sharing them.",
                    ))
                    .text_color(color(DANGER))
                    .whitespace_normal(),
                )
            })
            .when(!snapshot.stale, |p| {
                p.child(label(match &snapshot.model {
                    Some(model) => {
                        let name = provider_label(snapshot.provider.as_deref().unwrap_or("ollama"));
                        crate::i18n::tr_format!("Generated with {name} · {model}", [name, model])
                    }
                    None => tr("Offline extracts · select a timestamp to check its source").into(),
                }))
            })
            .when(vault.is_none(), |p| {
                p.child(
                    button("choose-vault", tr("Choose vault in Campaign Settings")).on_click(
                        cx.listener(move |v, _, window, cx| {
                            v.campaign_dialog(Some(campaign_id), window, cx)
                        }),
                    ),
                )
            })
            .when(busy.is_none() && latest.is_some(), |p| {
                p.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button("offline-notes", tr("Generate offline")).on_click(
                            cx.listener(move |v, _, _, cx| {
                                v.chapter_request(session, json!({"action":"generate"}), cx)
                            }),
                        ))
                        .when(self.live.is_none(), |row| {
                            row.child(
                                button(
                                    "local-model-notes",
                                    crate::i18n::tr_format!(
                                        "Generate with {name} · {model}",
                                        [name,model]
                                    ),
                                )
                                .on_click(cx.listener(
                                    move |v, _, _, cx| {
                                        v.chapter_request(
                                            session,
                                            json!({"action":"generate","model":model,"provider":provider,"localPort":local_port}),
                                            cx,
                                        )
                                    },
                                )),
                            )
                        })
                        .when_some(vault.filter(|_| !snapshot.stale), |row, _| {
                            row.child(button("vault-notes", tr("Publish to Obsidian")).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.chapter_request(session, json!({"action":"export"}), cx)
                                }),
                            ))
                        }),
                )
            });
        if !snapshot.stale {
            let report = &snapshot.report;
            for (title, items) in [
                (tr("Summary"), &report.summary),
                (tr("NPCs"), &report.npcs),
                (tr("Locations"), &report.locations),
                (tr("Factions"), &report.factions),
                (tr("Items"), &report.items),
                (tr("Lore"), &report.lore),
                (tr("Quests"), &report.quests),
            ] {
                if items.is_empty() {
                    continue;
                }
                panel = panel.child(div().text_lg().child(title)).children(
                    items.iter().enumerate().map(|(index, item)| {
                        card()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_2()
                            .child(self.source_button(
                                format!("source-{title}-{index}"),
                                item.line_id,
                                cx,
                            ))
                            .child(div().flex_1().whitespace_normal().child(item.text.clone()))
                    }),
                );
            }
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_actions_round_trip_with_offline_sources() -> StorageResult<()> {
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
        request(json!({"action":"generate"}))?;
        let loaded = request(json!({"action":"load"}))?;
        assert_eq!(loaded.markers[0].title, "Rescue");
        assert_eq!(loaded.markers[0].line, line);
        assert_eq!(loaded.markers[0].kind, "scene");
        assert!(!loaded.stale);
        assert!(loaded.model.is_none());
        assert_eq!(loaded.report.summary[0].line_id, line);
        assert!(
            request(json!({"action":"remove","id":marker}))?
                .markers
                .is_empty()
        );
        Ok(())
    }
}
