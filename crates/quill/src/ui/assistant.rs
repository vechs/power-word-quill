use super::*;
mod saved;

use quill_core::assistant::{MAX_TOOL_LIMIT, PROVIDERS, Suggestion, is_local, request};
use serde::Deserialize;
use serde_json::Value;

// Stable keyring service identifier shared with earlier releases. Changing
// it would orphan saved keys. GPUI never opens this as a file or network URL.
pub(super) fn credential_id(provider: &str) -> String {
    format!("call-notes://ai/{provider}")
}

#[derive(Deserialize)]
struct Listener {
    url: String,
    token: String,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Progress {
    completed: usize,
    total: usize,
    stopped: bool,
    tool_limit: Option<usize>,
    tools: Vec<String>,
}

pub(super) struct Panel {
    pub open: bool,
    pub busy: bool,
    progress: Option<Progress>,
    pub prompt: Field,
    review_plan: Option<(Value, String, u64)>,
    force_review: bool,
    folder: Option<PathBuf>,
    result: Option<Field>,
    saved: saved::History,
    tools: Vec<String>,
    show_tools: bool,
    _prompt_changes: Subscription,
    pub(super) key_status: Option<String>,
    suggestions: Vec<Suggestion>,
    next_poll: Instant,
    port: u16,
    listener: Option<Listener>,
}

impl Panel {
    pub fn new(cx: &mut Context<Desktop>) -> Self {
        let prompt = field("", cx);
        let changes = cx.subscribe(&prompt, |_, _, _: &TextChanged, cx| cx.notify());
        Self {
            open: false,
            busy: false,
            progress: None,
            prompt,
            _prompt_changes: changes,
            tools: vec![],
            show_tools: false,
            review_plan: None,
            force_review: false,
            folder: None,
            result: None,
            saved: saved::History::default(),
            key_status: None,
            suggestions: vec![],
            next_poll: Instant::now(),
            port: 0,
            listener: None,
        }
    }
    fn configure_listener(&mut self, port: u16) -> StorageResult<()> {
        // The backend rotates the token in place on a campaign change, so a
        // same-port switch never races the previous socket shutting down.
        self.port = 0;
        let previous = self.listener.take();
        let Some(folder) = self.folder.as_ref().filter(|_| port != 0) else {
            if previous.is_some() {
                request(&json!({"action":"listen", "port":0}))?;
            }
            return Ok(());
        };
        let result = archive::directory(folder)
            .and_then(|_| request(&json!({"action":"listen","folder":folder,"port":port})))
            .and_then(|value| Ok(serde_json::from_value(value)?));
        match result {
            Ok(listener) => {
                self.port = port;
                self.listener = Some(listener);
                Ok(())
            }
            Err(error) => {
                let _ = request(&json!({"action":"listen","port":0}));
                Err(error)
            }
        }
    }

    pub fn refresh(&mut self) {
        self.next_poll = Instant::now();
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        if self.listener.is_some() {
            let _ = request(&json!({"action":"listen","port":0}));
        }
    }
}

impl Desktop {
    pub(super) fn sync_assistant(&mut self, cx: &mut Context<Self>) {
        let folder = self.library().map(|library| library.folder);
        let panel = &mut self.assistant;
        if panel.folder != folder {
            if panel.busy {
                let _ = request(&json!({"action":"stop","folder":panel.folder}));
            }
            panel.progress = None;
            panel.folder = folder;
            panel.result = None;
            panel.saved = saved::History::default();
            panel.tools.clear();
            panel.show_tools = false;
            panel.review_plan = None;
            panel.prompt.update(cx, |text, cx| text.emplace("", cx));
            panel.suggestions.clear();
            panel.refresh();
        } else if panel.port == self.settings.listener_port() {
            return;
        }
        if let Err(error) = panel.configure_listener(self.settings.listener_port()) {
            self.error = Some(crate::i18n::tr_format!(
                "MCP server unavailable. {error}",
                [error]
            ));
        }
    }

    fn toggle_mcp(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Settings { mcp_port, .. }) = &self.dialog else {
            return;
        };
        let mut settings = self.settings.clone();
        let start = self.assistant.listener.is_none();
        if start {
            if self.assistant.folder.is_none() {
                self.error = Some(tr("Select a campaign before starting the MCP server.").into());
                cx.notify();
                return;
            }
            let Ok(port) = mcp_port
                .read(cx)
                .as_str()
                .trim()
                .parse::<std::num::NonZeroU16>()
            else {
                self.error =
                    Some(tr("Choose a port between 1 and 65535 to start the server.").into());
                cx.notify();
                return;
            };
            settings.set_mcp_port(port.get());
        }
        settings.mcp_enabled = start;
        self.error = None;
        cx.notify();
        if let Err(error) = self.assistant.configure_listener(settings.listener_port()) {
            self.error = Some(crate::i18n::tr_format!(
                "MCP server unavailable. {error}",
                [error]
            ));
            return;
        }
        // Start/stop is immediate. Save only these fields, leaving unrelated
        // edits in the open Settings draft until the user chooses Save changes.
        if let Err(error) = settings.save() {
            let _ = self.assistant.configure_listener(0);
            settings.mcp_enabled = false;
            self.error = Some(crate::i18n::tr_format!(
                "Server off. Could not save MCP settings. {error}",
                [error]
            ));
        }
        if let Some(Dialog::Settings { draft, .. }) = &mut self.dialog {
            draft.mcp_enabled = settings.mcp_enabled;
            draft.mcp_port = settings.mcp_port;
        }
        self.settings = settings;
    }

    pub(super) fn poll_suggestions(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.assistant;
        if (!panel.open && !panel.busy) || Instant::now() < panel.next_poll {
            return;
        }
        let Some(folder) = &panel.folder else {
            return;
        };
        panel.next_poll =
            Instant::now() + Duration::from_millis(if panel.busy { 400 } else { 3000 });
        if panel.busy
            && let Ok(progress) = request(&json!({"action":"progress","folder":folder}))
                .and_then(|data| Ok(serde_json::from_value::<Option<Progress>>(data)?))
            && panel.progress != progress
        {
            panel.progress = progress;
            cx.notify();
        }
        if !panel.open {
            return;
        }
        let result = request(&json!({"action":"suggestions","folder":folder}))
            .and_then(|data| Ok(serde_json::from_value::<Vec<Suggestion>>(data)?));
        match result {
            Ok(items) if panel.suggestions != items => {
                panel.suggestions = items;
                cx.notify();
            }
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
            _ => {}
        }
    }

    fn valid_suggestion(&self, item: &Suggestion, line: &Line) -> bool {
        line.id == item.line
            && line.session == item.session
            && line.foundry.is_none()
            && line.text == item.before
            && line.tag == item.before_tag
            && line.actor == item.before_actor
            && line.speaker == item.speaker
            && self
                .transcript
                .as_ref()
                .is_some_and(|data| !data.binned.contains(&line.id))
            && (item.actor == item.before_actor
                || self
                    .cast
                    .as_ref()
                    .zip(self.current_campaign())
                    .zip(item.actor.as_ref())
                    .is_some_and(|((cast, campaign), actor)| {
                        cast.picker_actors([line.session], campaign).contains(actor)
                    }))
    }

    fn resolve_suggestion(&mut self, id: Uuid, accept: bool, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        if self.assistant.folder.as_ref() != Some(&library.folder) {
            return;
        }
        let Some(item) = self.assistant.suggestions.iter().find(|item| item.id == id) else {
            return;
        };
        if accept {
            let valid = self
                .line(item.line)
                .filter(|line| self.valid_suggestion(item, line));
            let Some(line) = valid else {
                self.error = Some(
                    tr("This entry changed or was deleted. Discard the outdated suggestion.")
                        .into(),
                );
                cx.notify();
                return;
            };
            let session = line.session;
            let result = if let Some(mark) = &item.highlight {
                let range = mark.location..mark.location + mark.quote.encode_utf16().count();
                library
                    .add_coloured_highlight(&line, range, mark.colour, mark.note.as_deref())
                    .map(|()| None)
            } else {
                library.correct_entry(&line, item.patch())
            };
            let Some(revision) = self.result(result, cx) else {
                return;
            };
            if let Some(revision) = revision {
                self.record_revision(revision);
            }
            self.refresh_sessions([session], cx);
        }
        if self
            .result(
                request(&json!({"action":"resolve","folder":library.folder,"id":id})),
                cx,
            )
            .is_some()
        {
            self.assistant.suggestions.retain(|item| item.id != id);
            self.error = None;
        }
    }

    fn review_input(&self, cx: &Context<Self>) -> Option<Value> {
        let queue = self
            .review_queue
            .as_ref()
            .filter(|q| !q.loading && !q.findings.is_empty())?;
        let text = queue.review_prompt.as_ref()?.read(cx).as_str().trim();
        let ids: Vec<_> = queue.findings.iter().map(|item| item.id).collect();
        Some(
            json!({"action":"reviewPlan", "review":true, "folder":self.assistant.folder,
            "session":queue.session, "prompt":text, "reviewIds":ids,
            "forceReview":self.assistant.force_review, "provider":self.settings.assistant_provider,
            "model":self.settings.assistant_model,"history":self.settings.assistant_history,
            "references":self.settings.assistant_references,
            "localPort":self.settings.local_ports.get(&self.settings.assistant_provider)}),
        )
    }

    fn estimate_review(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.review_input(cx) else {
            return;
        };
        self.assistant.review_plan = Some((input.clone(), tr("Estimating locally…").into(), 0));
        cx.notify();
        let copy = input.clone();
        let work = self
            .runtime
            .spawn_blocking(move || request(&copy).map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                if v.review_input(cx).as_ref() != Some(&input) {
                    return;
                }
                let (text, entries) = match result {
                    Ok(plan) => (
                        plan["answer"].as_str().unwrap_or_default().to_owned(),
                        plan["entries"].as_u64().unwrap_or(0),
                    ),
                    Err(e) => (i18n::diagnostic(&e), 0),
                };
                v.assistant.review_plan = Some((input, text, entries));
                cx.notify();
            });
        })
        .detach();
    }

    fn ask(&mut self, review: bool, cx: &mut Context<Self>) {
        if self.assistant.busy || self.assistant.saved.checking.is_some() {
            return;
        }
        let Some(folder) = self.assistant.folder.clone() else {
            self.error = Some(tr("Select a campaign first.").into());
            cx.notify();
            return;
        };
        let mut input = if review {
            let Some(mut input) = self.review_input(cx) else {
                return;
            };
            let Some((_, _, count)) = self
                .assistant
                .review_plan
                .as_ref()
                .filter(|(request, _, count)| *count > 0 && *request == input)
            else {
                self.estimate_review(cx);
                return;
            };
            input["confirmedEntries"] = (*count).into();
            if let Some(queue) = &mut self.review_queue {
                queue.review_prompt = None;
                queue.submitted = true;
            }
            self.assistant.review_plan = None;
            self.assistant.open = true;
            input["action"] = "ask".into();
            input
        } else {
            let prompt = self.assistant.prompt.read(cx).as_str().trim();
            if prompt.is_empty() {
                return;
            }
            json!({"action":"ask","folder":folder,"session":self.session,
             "localPort":self.settings.local_ports.get(&self.settings.assistant_provider),
             "toolLimit":self.settings.assistant_tool_limit,
             "provider":self.settings.assistant_provider,"model":self.settings.assistant_model,
             "review":false,"prompt":prompt,"references":self.settings.assistant_references,"history":self.settings.assistant_history})
        };
        if !review {
            input["bookmarkable"] = true.into();
            if self.assistant.saved.follow {
                input["previous"] = json!(self.assistant.saved.current);
            }
        }
        self.assistant.saved.clear_sources();
        self.assistant.saved.current = None;
        self.assistant.saved.open = false;
        self.assistant.saved.follow = false;
        self.assistant.busy = true;
        self.assistant.refresh();
        self.assistant.result = None;
        self.assistant.tools.clear();
        self.assistant.show_tools = false;
        cx.notify();
        let runtime = self.runtime.clone();
        let key = (!is_local(&self.settings.assistant_provider))
            .then(|| cx.read_credentials(&credential_id(&self.settings.assistant_provider)));
        cx.spawn(async move |this, cx| {
            let result = async {
                if let Some(key) = key {
                    match key.await {
                        Ok(Some((_, secret))) => {
                            input["key"] = json!(String::from_utf8_lossy(&secret));
                        }
                        Ok(None) => {
                            return Err(tr("Save an API key for this provider in Settings.").into());
                        }
                        Err(_) => {
                            return Err(tr("Unlock your desktop keyring and try again.").into());
                        }
                    }
                }
                runtime
                    .spawn_blocking(move || request(&input).map_err(|e| e.to_string()))
                    .await
                    .map_err(|e| e.to_string())?
            }
            .await;
            let _ = this.update(cx, |view, cx| {
                view.finish_activity();
                if view.assistant.folder.as_ref() == Some(&folder) {
                    let text = match result {
                        Ok(value) => {
                            view.assistant.saved.current =
                                serde_json::from_value(value["bookmark"].clone()).ok();
                            view.assistant.tools = value["tools"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect();
                            value["answer"]
                                .as_str()
                                .unwrap_or_else(|| tr("No response."))
                                .to_owned()
                        }
                        Err(error) => i18n::diagnostic(&error),
                    };
                    view.assistant.result = Some(field(text, cx));
                    view.assistant.refresh();
                    view.poll_suggestions(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_key(&mut self, clear: bool, cx: &mut Context<Self>) {
        let Some(Dialog::Settings { draft, .. }) = &self.dialog else {
            return;
        };
        let provider = draft.assistant_provider.clone();
        if is_local(&provider) {
            return;
        }
        let key = if clear {
            String::new()
        } else {
            let key = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap_or_default();
            let key = key.trim();
            if key.is_empty() || key.contains(char::is_whitespace) || key.len() > 4096 {
                self.error = Some(tr("Copy a valid single-line API key before saving.").into());
                cx.notify();
                return;
            }
            key.to_owned()
        };
        self.error = None;
        self.assistant.key_status = Some(tr("Waiting for the keyring…").into());
        cx.notify();
        let url = credential_id(&provider);
        let job = if clear {
            cx.delete_credentials(&url)
        } else {
            cx.write_credentials(&url, &provider, key.as_bytes())
        };
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|_| String::from(tr("Unlock your desktop keyring and try again.")));
            let _ = this.update(cx, |v, cx| {
                if !matches!(&v.dialog,Some(Dialog::Settings {draft,..}) if draft.assistant_provider == provider) {
                    return;
                }
                v.assistant.key_status = None;
                match result {
                    Ok(_) if clear => v.inform(crate::i18n::tr_format!("{provider} key removed.", [provider]), cx),
                    Ok(_) => v.inform(crate::i18n::tr_format!("{provider} key saved. Clear the key from your clipboard.", [provider]), cx),
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn assistant_settings(
        &self,
        draft: &Settings,
        model: &Field,
        local_ports: &BTreeMap<String, Field>,
        mcp_port: &Field,
        cx: &Context<Self>,
    ) -> Div {
        let (_, provider, _) = PROVIDERS
            .iter()
            .find(|(id, _, _)| draft.assistant_provider == *id)
            .unwrap_or(&PROVIDERS[0]);
        let local = is_local(&draft.assistant_provider);
        let keyring = if cfg!(target_os = "macos") {
            tr("Keychain")
        } else if cfg!(windows) {
            tr("Credential Manager")
        } else {
            tr("the desktop keyring")
        };
        let provider_group = setting_group(tr("Provider and model"))
            .child(setting_row(
                tr("Provider"),
                self.picker(Menu::Provider, picker_button("ai-provider", tr(provider)).w_full().justify_between(), cx),
            ))
            .child(setting_row(
                tr("Model ID"),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(input("custom-model", model, tr("Model ID")).min_w_0().flex_1())
                    .child(self.picker(Menu::AssistantModel, picker_button("ai-model", tr("Models")).flex_none(), cx)),
            ))
            .when_some(local_ports.get(&draft.assistant_provider), |g, port| {
                let number = |field: &Field| field.read(cx).as_str().trim().parse::<std::num::NonZeroU16>().ok();
                let conflict = draft.mcp_enabled && number(port).is_some_and(|p| Some(p) == number(mcp_port));
                g.child(setting_row(tr("Local model port"), input("local-model-port", port, tr("Local model port"))))
                    .child(label(tr("Use a local server on 127.0.0.1 and enter its exact model ID.")).whitespace_normal())
                    .when(conflict, |g| g.child(label(tr("The local model and MCP need different ports.")).text_color(color(DANGER)).whitespace_normal()))
            })
            .when(draft.assistant_provider == "ollama", |g| {
                g.child(label(tr("Start Ollama with this model installed. Local inference shares memory and GPU resources with Whisper.")).whitespace_normal())
            })
            .when(!local, |g| {
                g.child(setting_row(
                    tr("API key"),
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            button("ai-key-save", tr("Store key from clipboard"))
                                .text_color(color(ACCENT))
                                .on_click(cx.listener(|v, _, _, cx| v.save_key(false, cx))),
                        )
                        .child(
                            button("ai-key-clear", tr("Forget key"))
                                .text_color(color(DANGER))
                                .on_click(cx.listener(|v, _, _, cx| v.save_key(true, cx))),
                        ),
                ))
                .child(
                    label(
                        self.assistant
                            .key_status
                            .clone()
                            .unwrap_or_else(|| crate::i18n::tr_format!("Key changes take effect immediately in {keyring}.", [keyring])),
                    )
                    .whitespace_normal(),
                )
            });
        let context = setting_group(tr("Context and tools"))
            .child(
                option_switch(
                    "ai-history",
                    tr("Include other sessions in this campaign"),
                    draft.assistant_history,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                        draft.assistant_history = !draft.assistant_history;
                        cx.notify();
                    }
                })),
            )
            .child(
                option_switch(
                    "ai-refs",
                    tr("Include active references"),
                    draft.assistant_references,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                        draft.assistant_references = !draft.assistant_references;
                        cx.notify();
                    }
                })),
            )
            .child(self.tool_limit(draft, cx))
            .child(
                label(if local {
                    tr("Set the limit to zero for one request.")
                } else {
                    tr("Each follow-up can cost extra. Set the limit to zero for one request.")
                })
                .whitespace_normal(),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(provider_group)
            .child(context)
    }

    fn tool_limit(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        let title = tr("Tool calls per question");
        let value = draft.assistant_tool_limit.to_string();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().child(title))
            .child(label(value))
            .children(
                [("remove.svg", -1), ("add.svg", 1)]
                    .into_iter()
                    .map(move |(icon, delta)| {
                        tool_button(
                            SharedString::from(format!("{title}-{delta}")),
                            icon,
                            if delta > 0 {
                                tr("Increase limit")
                            } else {
                                tr("Decrease limit")
                            },
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                draft.assistant_tool_limit = draft
                                    .assistant_tool_limit
                                    .saturating_add_signed(delta)
                                    .min(MAX_TOOL_LIMIT);
                                cx.notify();
                            }
                        }))
                    }),
            )
    }

    pub(super) fn mcp_settings(&self, port: &Field, cx: &Context<Self>) -> Div {
        let running = self.assistant.listener.is_some();
        let available = self.assistant.folder.is_some();
        setting_group(tr("Local MCP server"))
            .child(
                label(tr("Streamable HTTP on this computer only. Clients with the bearer token can read this campaign and suggest edits. The built-in Assistant works with the server off."))
                    .whitespace_normal(),
            )
            .child(setting_row(tr("Loopback port"), input("mcp-port", port, tr("Loopback port"))))
            .child(div().flex().items_center().gap_2()
                .child(label(if running { tr("Running") } else { tr("Server off") }).flex_1())
                .child(button("mcp-toggle", if running { tr("Stop server") } else { tr("Start server") })
                    .bg(color(ACCENT)).text_color(color(BACKGROUND))
                    .when(!running && !available, |b| b.opacity(0.5).cursor_default())
                    .when(running || available, |b| b.on_click(cx.listener(|v, _, _, cx| v.toggle_mcp(cx))))))
            .child(label(if available {
                tr("Start and Stop apply immediately. Save changes to update the port. Port 0 disables the server.")
            } else {
                tr("Choose a campaign to enable the server.")
            }).whitespace_normal())
            .when_some(self.assistant.listener.as_ref(), |panel, listener| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(label(listener.url.clone()).text_color(color(ACCENT)))
                        .child(button("mcp-copy", tr("Copy bearer token")).on_click(cx.listener(|v, _, _, cx| {
                            if let Some(listener) = &v.assistant.listener {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(listener.token.clone()));
                            }
                        }))),
                )
            })
    }

    pub(super) fn finish_activity(&mut self) {
        self.assistant.busy = false;
        self.assistant.progress = None;
    }

    pub(super) fn assistant_activity(&self, id: &'static str, cx: &Context<Self>) -> Option<Div> {
        let Some(progress) = self.assistant.progress.as_ref() else {
            return self.assistant.busy.then(|| label(tr("Working…")));
        };
        let (status, stop) = match progress.tool_limit {
            Some(limit) => (
                progress.tools.last().map_or_else(
                    || tr("Waiting for provider…").into(),
                    |name| {
                        crate::i18n::tr_format!(
                            "Tool {}/{limit} · {name}",
                            [limit, name],
                            progress.completed
                        )
                    },
                ),
                tr("Stop after this request"),
            ),
            None => (
                crate::i18n::tr_format!(
                    "Reviewed {} of {}",
                    [],
                    progress.completed,
                    progress.total
                ),
                tr("Stop after this batch"),
            ),
        };
        Some(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .child(label(status).whitespace_normal())
                .child(
                    button(
                        id,
                        if progress.stopped {
                            tr("Stopping…")
                        } else {
                            stop
                        },
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        let _ = request(&json!({"action":"stop","folder":v.assistant.folder}));
                        v.assistant.refresh();
                        cx.notify();
                    })),
                ),
        )
    }

    pub(super) fn queue_review_button(
        &self,
        queue: &ReviewQueue,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let enabled = !queue.loading
            && !queue.findings.is_empty()
            && !self.assistant.busy
            && queue.review_prompt.is_none();
        button(
            "ai-review",
            if queue.session.is_some() {
                tr("Review session")
            } else {
                tr("Review all sessions")
            },
        )
        .when(!enabled, |button| {
            button.opacity(0.45).cursor_default().tab_stop(false)
        })
        .when(enabled, |button| {
            button.on_click(cx.listener(|v, _, _, cx| {
                if let Some(queue) = &mut v.review_queue {
                    queue.review_prompt = Some(field("", cx));
                    v.assistant.force_review = false;
                    v.estimate_review(cx);
                }
            }))
        })
    }

    pub(super) fn queue_review_status(
        &self,
        queue: &ReviewQueue,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if let Some(prompt) = &queue.review_prompt {
            let history = if queue.session.is_some() && self.settings.assistant_history {
                tr(", matching history from other sessions")
            } else {
                ""
            };
            let references = if self.settings.assistant_references {
                tr(", matching active references")
            } else {
                ""
            };
            let plan = self.assistant.review_plan.as_ref().filter(|(value, _, _)| {
                value["prompt"] == prompt.read(cx).as_str().trim()
                    && value["reviewIds"]
                        .as_array()
                        .is_some_and(|ids| ids.len() == queue.findings.len())
            });
            let local = is_local(&self.settings.assistant_provider);
            let cost = if local {
                tr("This runs locally and may use significant resources.")
            } else {
                tr("This can use multiple paid requests.")
            };
            let disclosure = crate::i18n::tr_format!(
                "Send {} queued entries and campaign context{history}{references} to {} · {}? {cost} Review suggestions in the Assistant before applying them.",
                [history, references, cost],
                queue.findings.len(),
                self.settings.assistant_provider,
                self.settings.assistant_model
            );
            return Some(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(label(disclosure).whitespace_normal())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                button(
                                    "review-force",
                                    if self.assistant.force_review {
                                        tr("✓ Rerun unchanged")
                                    } else {
                                        tr("Rerun unchanged")
                                    },
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.assistant.force_review = !v.assistant.force_review;
                                        v.estimate_review(cx);
                                    },
                                )),
                            )
                            .child(
                                label(
                                    plan.map_or_else(
                                        || tr("Recalculate after editing instructions."),
                                        |(_, text, _)| text.as_str(),
                                    )
                                    .to_owned(),
                                )
                                .flex_1()
                                .whitespace_normal(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().child(input(
                                "review-instructions",
                                prompt,
                                tr("Optional review instructions"),
                            )))
                            .child(button("cancel-review", tr("Cancel")).on_click(cx.listener(
                                |v, _, window, cx| {
                                    if let Some(q) = &mut v.review_queue {
                                        q.review_prompt = None;
                                    }
                                    window.focus(&v.focus, cx);
                                    cx.notify();
                                },
                            )))
                            .child(
                                button("review-estimate", tr("Estimate"))
                                    .on_click(cx.listener(|v, _, _, cx| v.estimate_review(cx))),
                            )
                            .when(plan.is_some_and(|(_, _, count)| *count > 0), |row| {
                                row.child(
                                    button(
                                        "confirm-review",
                                        if local {
                                            tr("Confirm local review")
                                        } else {
                                            tr("Confirm paid review")
                                        },
                                    )
                                    .on_click(cx.listener(
                                        |v, _, window, cx| {
                                            window.focus(&v.focus, cx);
                                            v.ask(true, cx);
                                        },
                                    )),
                                )
                            }),
                    ),
            );
        }
        if self.assistant.busy {
            return self.assistant_activity("stop-queue-review", cx);
        }
        if !queue.submitted {
            return None;
        }
        Some(
            div()
                .flex_none()
                .flex()
                .gap_2()
                .items_center()
                .child(
                    label(self.assistant.result.as_ref()?.read(cx).as_str().to_owned())
                        .flex_1()
                        .whitespace_normal(),
                )
                .child(
                    button("view-assistant", tr("View in Assistant")).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.assistant.open = true;
                            v.close_review(cx);
                        },
                    )),
                ),
        )
    }

    pub(super) fn submit_question(
        &mut self,
        event: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &event.keystroke;
        let modifier = if cfg!(target_os = "macos") {
            k.modifiers.platform
        } else {
            k.modifiers.control
        };
        if k.key != "enter"
            || !modifier
            || k.modifiers.alt
            || k.modifiers.shift
            || self.dialog.is_some()
            || self.review_visible()
            || !self.assistant.open
            || !self.assistant.prompt.focus_handle(cx).is_focused(window)
        {
            return false;
        }
        if !event.is_held {
            self.ask(false, cx);
        }
        true
    }

    pub(super) fn assistant_panel(&self, cx: &Context<Self>) -> Div {
        let panel = &self.assistant;
        let provider = PROVIDERS
            .iter()
            .find(|(id, _, _)| *id == self.settings.assistant_provider)
            .map_or_else(|| tr("Provider"), |(_, title, _)| tr(title));
        let scope = match self.session {
            None => tr("all sessions"),
            Some(_) if self.settings.assistant_history => {
                tr("this session and related campaign history")
            }
            Some(_) => tr("this session"),
        };
        let refs = if self.settings.assistant_references {
            tr(" and active references")
        } else {
            ""
        };
        let cost = if is_local(&self.settings.assistant_provider) {
            tr("Runs locally.")
        } else {
            tr("API charges may apply.")
        };
        let disclosure = crate::i18n::tr_format!(
            "Ask shares the roster, cast and excerpts from {scope}{refs} with {provider}. Up to {} tool calls. {cost}",
            [scope, refs, provider, cost],
            self.settings.assistant_tool_limit
        );
        let can_ask = panel.folder.is_some()
            && !panel.busy
            && panel.saved.checking.is_none()
            && !panel.prompt.read(cx).as_str().trim().is_empty();
        let composer = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.magic.raven())
                    .child(self.section_title(tr("Assistant")).ml_1().flex_1())
                    .child(self.saved_button(cx))
                    .child(
                        tool_button("ai-settings", "settings.svg", tr("Assistant settings"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.settings_at(SettingsPage::Assistant, cx)
                            })),
                    )
                    .child(
                        tool_button("hide-assistant", "close.svg", tr("Close assistant")).on_click(
                            cx.listener(|v, _, window, cx| {
                                v.assistant.open = false;
                                window.focus(&v.focus, cx);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                label(format!("{provider} · {}", self.settings.assistant_model))
                    .whitespace_normal(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(color(BORDER))
                    .bg(color(BACKGROUND))
                    .child(fields::assistant_prompt(&panel.prompt))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(label(if cfg!(target_os = "macos") {
                                tr("⌘ Enter to ask")
                            } else {
                                tr("Ctrl+Enter to ask")
                            }))
                            .child(
                                control("ai-ask")
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .bg(color(ACCENT))
                                    .text_color(color(BACKGROUND))
                                    .child(glyph("send.svg", 14., BACKGROUND))
                                    .child(tr("Ask"))
                                    .when(!can_ask, |b| {
                                        b.opacity(0.45).cursor_default().tab_stop(false)
                                    })
                                    .when(can_ask, |b| {
                                        b.on_click(cx.listener(|v, _, _, cx| v.ask(false, cx)))
                                    }),
                            ),
                    ),
            )
            .child(label(disclosure).whitespace_normal())
            .when(
                (self.session.is_none() || self.settings.assistant_history)
                    && self.settings.assistant_tool_limit > 0
                    && panel.folder.is_some(),
                |body| {
                    body.child(
                        control("assistant-access")
                            .flex()
                            .items_center()
                            .gap_2()
                            .p_1()
                            .child(glyph("spark.svg", 14., ACCENT))
                            .child(
                                label(tr(
                                    "Tools can read approved notes and claims. Review access",
                                ))
                                .flex_1()
                                .whitespace_normal(),
                            )
                            .on_click(cx.listener(|app, _, _, cx| app.review_tool_access(cx))),
                    )
                },
            )
            .when(panel.saved.follow, |body| {
                body.child(
                    label(tr("Ask will include the previous question and answer."))
                        .text_color(color(ACCENT))
                        .whitespace_normal(),
                )
            })
            .children(self.assistant_activity("stop-assistant", cx));
        let tools = &panel.tools;
        let body = div()
            .id("ai-results")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .children(self.saved_view(cx))
            .when(
                !panel.saved.open && panel.result.is_none() && !panel.busy && panel.suggestions.is_empty(),
                |body| {
                    body.child(
                    label(if panel.folder.is_some() {
                        tr("Ask about a character, a past decision or a passage in your references.")
                    } else {
                        tr("Choose a campaign to ask a question.")
                    })
                    .whitespace_normal(),
                )
                },
            )
            .when_some(panel.result.as_ref().filter(|_| !panel.saved.open), |body, answer| {
                body.child(
                    div()
                        .flex_none()
                        .text_size(ui_px(14.))
                        .line_height(ui_px(20.))
                        .child(field_view(answer, "", true, true)),
                )
            })
            .when(!tools.is_empty(), |body| {
                body.child(
                    control("tool-history")
                        .flex_none()
                        .flex()
                        .gap_1()
                        .items_center()
                        .child(glyph(
                            if panel.show_tools {
                                "chevron-down.svg"
                            } else {
                                "chevron-right.svg"
                            },
                            12.,
                            ACCENT,
                        ))
                        .child(crate::i18n::tr_format!("Tool calls · {}", [], tools.len()))
                        .aria_expanded(panel.show_tools)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.assistant.show_tools = !v.assistant.show_tools;
                            cx.notify();
                        })),
                )
                .when(panel.show_tools, |b| {
                    b.child(label(tools.join("\n")).flex_none().whitespace_normal())
                })
            })
            .when(!panel.suggestions.is_empty(), |body| {
                body.child(
                    div()
                        .flex_none()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(crate::i18n::tr_format!("Suggested edits · {}", [], panel.suggestions.len())),
                )
                .children(panel.suggestions.iter().map(|item| {
                    let line = self.transcript.as_ref().and_then(|data| {
                        self.line(item.line)
                            .filter(|l| l.id == item.line && !data.binned.contains(&item.line))
                    });
                    self.suggestion_card(item, line.as_deref(), cx)
                }))
            });
        div()
            .w(px(348.))
            .flex_none()
            .bg(color(SIDEBAR))
            .p_4()
            .border_l_1()
            .border_color(color(BORDER))
            .flex()
            .flex_col()
            .gap_3()
            .child(composer)
            .child(div().h(px(1.)).flex_none().bg(color(BORDER)))
            .child(body)
    }

    fn suggestion_card(
        &self,
        item: &Suggestion,
        line: Option<&Line>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        let valid = line.is_some_and(|line| self.valid_suggestion(item, line));
        card()
            .id(SharedString::from(id.to_string()))
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .when_some(line, |card, line| {
                let line_id = line.id;
                card.child(
                    button(
                        "ai-jump",
                        format!("{} · {}", store::clock(line.time), line.speaker),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.jump_to_entry(line_id, cx);
                    })),
                )
            })
            .when(item.before == item.after, |card| {
                card.child(label(item.before.clone()).whitespace_normal())
            })
            .when(item.before != item.after, |card| {
                card.child(
                    label(crate::i18n::tr_format!("Before · {}", [], item.before))
                        .whitespace_normal()
                        .text_color(color(DANGER)),
                )
                .child(
                    label(crate::i18n::tr_format!("After · {}", [], item.after))
                        .whitespace_normal()
                        .text_color(color(ACCENT)),
                )
            })
            .when(item.before_tag != item.tag, |card| {
                card.child(
                    label(format!(
                        "{} · {} → {}",
                        tr("Classification"),
                        tags::name(&item.before_tag),
                        tags::name(&item.tag)
                    ))
                    .whitespace_normal()
                    .text_color(color(ACCENT)),
                )
            })
            .when(item.before_actor != item.actor, |card| {
                card.child(
                    label(format!(
                        "{} · {} → {}",
                        tr("Actor"),
                        item.before_actor
                            .as_deref()
                            .unwrap_or_else(|| tr("No actor")),
                        item.actor.as_deref().unwrap_or_else(|| tr("No actor"))
                    ))
                    .whitespace_normal()
                    .text_color(color(ACCENT)),
                )
            })
            .when_some(item.highlight.as_ref(), |card, mark| {
                let index = mark.colour.map_or(0, |i| usize::from(i) + 1);
                card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when_some(mark.colour, |row, i| {
                            row.child(
                                highlights::sample(usize::from(i), color(PANEL)).size(px(20.)),
                            )
                        })
                        .child(
                            label(format!(
                                "{} · {}",
                                tr("Highlight colour"),
                                highlights::colours()[index]
                            ))
                            .whitespace_normal(),
                        ),
                )
                .child(
                    label(format!("“{}”", mark.quote))
                        .whitespace_normal()
                        .text_color(color(ACCENT)),
                )
                .when_some(mark.note.as_ref(), |card, note| {
                    card.child(
                        label(format!("{} · {note}", tr("Highlight note"))).whitespace_normal(),
                    )
                })
            })
            .child(label(item.reason.clone()).whitespace_normal())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(valid, |row| {
                        row.child(button("ai-accept", tr("✓ Accept")).on_click(
                            cx.listener(move |v, _, _, cx| v.resolve_suggestion(id, true, cx)),
                        ))
                    })
                    .when(!valid, |row| row.child(label(tr("Out of date"))))
                    .child(button("ai-reject", tr("✗ Reject")).on_click(
                        cx.listener(move |v, _, _, cx| v.resolve_suggestion(id, false, cx)),
                    )),
            )
    }
}
