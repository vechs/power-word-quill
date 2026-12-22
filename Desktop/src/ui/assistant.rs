use super::*;

use call_notes_backend::assistant::{MAX_TOOL_LIMIT, PROVIDERS, request};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize, PartialEq, Clone)]
struct Suggestion {
    id: Uuid,
    line: Uuid,
    before: String,
    after: String,
    reason: String,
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

#[derive(Clone, Copy)]
enum Limit {
    Tools,
    Review,
    Monthly,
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
                request(json!({"action":"listen", "port":0}))?;
            }
            return Ok(());
        };
        let result = archive::directory(folder)
            .and_then(|_| request(json!({"action":"listen","folder":folder,"port":port})))
            .and_then(|value| Ok(serde_json::from_value(value)?));
        match result {
            Ok(listener) => {
                self.port = port;
                self.listener = Some(listener);
                Ok(())
            }
            Err(error) => {
                let _ = request(json!({"action":"listen","port":0}));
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
            let _ = request(json!({"action":"listen","port":0}));
        }
    }
}

impl Desktop {
    pub(super) fn sync_assistant(&mut self, cx: &mut Context<Self>) {
        let folder = self.library().map(|library| library.folder);
        let panel = &mut self.assistant;
        if panel.folder != folder {
            if panel.busy {
                let _ = request(json!({"action":"stop","folder":panel.folder}));
            }
            panel.progress = None;
            panel.folder = folder.clone();
            panel.result = None;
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
            self.error = Some(format!("MCP server unavailable. {error}"));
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
                self.error = Some("Select a campaign before starting the MCP server.".into());
                cx.notify();
                return;
            }
            let Ok(port) = mcp_port
                .read(cx)
                .as_str()
                .trim()
                .parse::<std::num::NonZeroU16>()
            else {
                self.error = Some("Choose a port between 1 and 65535 to start the server.".into());
                cx.notify();
                return;
            };
            settings.set_mcp_port(port.get());
        }
        settings.mcp_enabled = start;
        self.error = None;
        cx.notify();
        if let Err(error) = self.assistant.configure_listener(settings.listener_port()) {
            self.error = Some(format!("MCP server unavailable. {error}"));
            return;
        }
        // Start/stop is immediate. Save only these fields, leaving unrelated
        // edits in the open Settings draft until the user chooses Save changes.
        if let Err(error) = settings.save() {
            let _ = self.assistant.configure_listener(0);
            settings.mcp_enabled = false;
            self.error = Some(format!("Server off. Could not save MCP settings. {error}"));
        }
        if let Some(Dialog::Settings { draft, .. }) = &mut self.dialog {
            draft.mcp_enabled = settings.mcp_enabled;
            draft.mcp_port = settings.mcp_port;
        }
        self.settings = settings;
    }

    pub(super) fn poll_suggestions(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.assistant;
        if !panel.open || Instant::now() < panel.next_poll {
            return;
        }
        let Some(folder) = &panel.folder else {
            return;
        };
        panel.next_poll =
            Instant::now() + Duration::from_millis(if panel.busy { 400 } else { 3000 });
        if panel.busy {
            if let Ok(progress) = request(json!({"action":"progress","folder":folder}))
                .and_then(|data| Ok(serde_json::from_value::<Option<Progress>>(data)?))
            {
                if panel.progress != progress {
                    panel.progress = progress;
                    cx.notify();
                }
            }
        }
        let result = request(json!({"action":"suggestions","folder":folder}))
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

    fn resolve_suggestion(&mut self, id: Uuid, accept: bool, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let Some(item) = self.assistant.suggestions.iter().find(|item| item.id == id) else {
            return;
        };
        if accept {
            let valid = self
                .line(item.line)
                .filter(|line| line.text == item.before)
                .filter(|line| {
                    self.transcript
                        .as_ref()
                        .is_some_and(|t| !t.binned.contains(&line.id))
                });
            let Some(line) = valid else {
                self.error = Some(
                    "This entry changed or was deleted. Discard the outdated suggestion.".into(),
                );
                cx.notify();
                return;
            };
            let result =
                library.correct(line, json!({"text":item.after,"edit_source":"Assistant"}));
            if self.result(result, cx).is_none() {
                return;
            }
            self.reload(cx);
        }
        if self
            .result(
                request(json!({"action":"resolve","folder":library.folder,"id":id})),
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
            "references":self.settings.assistant_references,"reviewCents":self.settings.sol_review_cents,
            "monthlyCents":self.settings.sol_monthly_cents}),
        )
    }

    fn estimate_review(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.review_input(cx) else {
            return;
        };
        self.assistant.review_plan = Some((input.clone(), "Estimating locally…".into(), 0));
        cx.notify();
        let copy = input.clone();
        let work = self
            .runtime
            .spawn_blocking(move || request(copy).map_err(|e| e.to_string()));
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
                    Err(e) => (e, 0),
                };
                v.assistant.review_plan = Some((input, text, entries));
                cx.notify();
            });
        })
        .detach();
    }

    fn ask(&mut self, review: bool, cx: &mut Context<Self>) {
        if self.assistant.busy {
            return;
        }
        let Some(folder) = self.assistant.folder.clone() else {
            self.error = Some("Select a campaign first.".into());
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
             "toolLimit":self.settings.assistant_tool_limit,
             "provider":self.settings.assistant_provider,"model":self.settings.assistant_model,
             "review":false,"prompt":prompt,"references":self.settings.assistant_references,"history":self.settings.assistant_history})
        };
        self.assistant.busy = true;
        self.assistant.refresh();
        self.assistant.result = None;
        self.assistant.tools.clear();
        self.assistant.show_tools = false;
        cx.notify();
        let runtime = self.runtime.clone();
        let key = (self.settings.assistant_provider != "ollama").then(|| {
            cx.read_credentials(&format!(
                "call-notes://ai/{}",
                self.settings.assistant_provider
            ))
        });
        cx.spawn(async move |this, cx| {
            let result = async {
                if let Some(key) = key {
                    match key.await {
                        Ok(Some((_, secret))) => {
                            input["key"] = json!(String::from_utf8_lossy(&secret));
                        }
                        Ok(None) => {
                            return Err("Save an API key for this provider in Settings.".into());
                        }
                        Err(_) => return Err("Unlock your desktop keyring and try again.".into()),
                    }
                }
                runtime
                    .spawn_blocking(move || request(input).map_err(|e| e.to_string()))
                    .await
                    .map_err(|e| e.to_string())?
            }
            .await;
            let _ = this.update(cx, |view, cx| {
                view.assistant.busy = false;
                view.assistant.progress = None;
                if view.assistant.folder.as_ref() == Some(&folder) {
                    let text = match result {
                        Ok(value) => {
                            view.assistant.tools = value["tools"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect();
                            value["answer"]
                                .as_str()
                                .unwrap_or("No response.")
                                .to_owned()
                        }
                        Err(error) => error,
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
        if provider == "ollama" {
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
                self.error = Some("Copy a valid single-line API key before saving.".into());
                cx.notify();
                return;
            }
            key.to_owned()
        };
        self.error = None;
        self.assistant.key_status = Some("Waiting for the keyring…".into());
        cx.notify();
        let url = format!("call-notes://ai/{provider}");
        let job = if clear {
            cx.delete_credentials(&url)
        } else {
            cx.write_credentials(&url, &provider, key.as_bytes())
        };
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|_| String::from("Unlock your desktop keyring and try again."));
            let _ = this.update(cx, |v, cx| {
                if !matches!(&v.dialog,Some(Dialog::Settings {draft,..}) if draft.assistant_provider == provider) {
                    return;
                }
                v.assistant.key_status = None;
                match result {
                    Ok(_) if clear => v.inform(format!("{provider} key removed."), cx),
                    Ok(_) => v.inform(format!("{provider} key saved. Clear the key from your clipboard."), cx),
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
        cx: &Context<Self>,
    ) -> Div {
        let (_, provider, _) = PROVIDERS
            .iter()
            .find(|(id, _, _)| draft.assistant_provider == *id)
            .unwrap_or(&PROVIDERS[0]);
        let local = draft.assistant_provider == "ollama";
        let keyring = if cfg!(target_os = "macos") {
            "Keychain"
        } else if cfg!(windows) {
            "Credential Manager"
        } else {
            "the desktop keyring"
        };
        let provider_group = setting_group("Provider and model")
            .child(setting_row(
                "Provider",
                self.picker(Menu::Provider, picker_button("ai-provider", *provider).w_full().justify_between(), cx),
            ))
            .child(setting_row(
                "Model ID",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(input("custom-model", model, "Model ID").min_w_0().flex_1())
                    .child(self.picker(Menu::AssistantModel, picker_button("ai-model", "Models").flex_none(), cx)),
            ))
            .when(local, |g| {
                g.child(label("Start Ollama with this model installed. Local inference shares memory and GPU resources with Whisper.").whitespace_normal())
            })
            .when(!local, |g| {
                g.child(setting_row(
                    "API key",
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            button("ai-key-save", "Store key from clipboard")
                                .text_color(color(ACCENT))
                                .on_click(cx.listener(|v, _, _, cx| v.save_key(false, cx))),
                        )
                        .child(
                            button("ai-key-clear", "Forget key")
                                .text_color(color(DANGER))
                                .on_click(cx.listener(|v, _, _, cx| v.save_key(true, cx))),
                        ),
                ))
                .child(
                    label(
                        self.assistant
                            .key_status
                            .clone()
                            .unwrap_or_else(|| format!("Key changes take effect immediately in {keyring}.")),
                    )
                    .whitespace_normal(),
                )
            });
        let context = setting_group("Context and tools")
            .child(
                option_switch(
                    "ai-history",
                    "Include other sessions in this campaign",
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
                    "Include active references",
                    draft.assistant_references,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                        draft.assistant_references = !draft.assistant_references;
                        cx.notify();
                    }
                })),
            )
            .child(self.stepper(Limit::Tools, draft, cx))
            .child(
                label(if local {
                    "Set the limit to zero for one request."
                } else {
                    "Each follow-up can cost extra. Set the limit to zero for one request."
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

    pub(super) fn budget_settings(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        setting_group("GPT-6.2 Sol review budgets")
            .child(label("Set estimated spending limits for the Review Queue on this device. Ask and other models are excluded.").whitespace_normal())
            .child(self.stepper(Limit::Review, draft, cx))
            .child(self.stepper(Limit::Monthly, draft, cx))
            .child(label("Set a limit to zero for unlimited spending. Estimates can differ from your provider’s bill.").whitespace_normal())
    }

    fn stepper(&self, limit: Limit, draft: &Settings, cx: &Context<Self>) -> Div {
        let budget = |cents| {
            if cents == 0 {
                "Unlimited".into()
            } else {
                format!("US${:.2}", cents as f64 / 100.)
            }
        };
        let (title, value) = match limit {
            Limit::Tools => (
                "Tool calls per question",
                draft.assistant_tool_limit.to_string(),
            ),
            Limit::Review => ("Per review", budget(draft.sol_review_cents)),
            Limit::Monthly => (
                "Per campaign per UTC month",
                budget(draft.sol_monthly_cents),
            ),
        };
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
                                "Increase limit"
                            } else {
                                "Decrease limit"
                            },
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                match limit {
                                    Limit::Tools => {
                                        draft.assistant_tool_limit = draft
                                            .assistant_tool_limit
                                            .saturating_add_signed(delta)
                                            .min(MAX_TOOL_LIMIT)
                                    }
                                    Limit::Review => {
                                        draft.sol_review_cents = draft
                                            .sol_review_cents
                                            .saturating_add_signed(delta as i64 * 10)
                                            .min(100_000)
                                    }
                                    Limit::Monthly => {
                                        draft.sol_monthly_cents = draft
                                            .sol_monthly_cents
                                            .saturating_add_signed(delta as i64 * 100)
                                            .min(100_000)
                                    }
                                }
                                cx.notify();
                            }
                        }))
                    }),
            )
    }

    pub(super) fn mcp_settings(&self, port: &Field, cx: &Context<Self>) -> Div {
        let running = self.assistant.listener.is_some();
        let available = self.assistant.folder.is_some();
        setting_group("Local MCP server")
            .child(
                label("Streamable HTTP on this computer only. Clients with the bearer token can read this campaign and suggest edits. The built-in Assistant works with the server off.")
                    .whitespace_normal(),
            )
            .child(setting_row("Loopback port", input("mcp-port", port, "8080")))
            .child(div().flex().items_center().gap_2()
                .child(label(if running { "Running" } else { "Server off" }).flex_1())
                .child(button("mcp-toggle", if running { "Stop server" } else { "Start server" })
                    .bg(color(ACCENT)).text_color(color(BACKGROUND))
                    .when(!running && !available, |b| b.opacity(0.5).cursor_default())
                    .when(running || available, |b| b.on_click(cx.listener(|v, _, _, cx| v.toggle_mcp(cx))))))
            .child(label(if available {
                "Start and Stop apply immediately. Save changes to update the port. Port 0 disables the server."
            } else {
                "Choose a campaign to enable the server."
            }).whitespace_normal())
            .when_some(self.assistant.listener.as_ref(), |panel, listener| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(label(listener.url.clone()).text_color(color(ACCENT)))
                        .child(button("mcp-copy", "Copy bearer token").on_click(cx.listener(|v, _, _, cx| {
                            if let Some(listener) = &v.assistant.listener {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(listener.token.clone()));
                            }
                        }))),
                )
            })
    }

    fn assistant_activity(&self, id: &'static str, cx: &Context<Self>) -> Option<Div> {
        let Some(progress) = self.assistant.progress.as_ref() else {
            return self.assistant.busy.then(|| label("Working…"));
        };
        let (status, stop) = match progress.tool_limit {
            Some(limit) => (
                progress.tools.last().map_or_else(
                    || "Waiting for provider…".into(),
                    |name| format!("Tool {}/{limit} · {name}", progress.completed),
                ),
                "Stop after this request",
            ),
            None => (
                format!("Reviewed {} of {}", progress.completed, progress.total),
                "Stop after this batch",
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
                            "Stopping…"
                        } else {
                            stop
                        },
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        let _ = request(json!({"action":"stop","folder":v.assistant.folder}));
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
                "Review session"
            } else {
                "Review all sessions"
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
                ", matching history from other sessions"
            } else {
                ""
            };
            let references = if self.settings.assistant_references {
                ", matching active references"
            } else {
                ""
            };
            let plan = self.assistant.review_plan.as_ref().filter(|(value, _, _)| {
                value["prompt"] == prompt.read(cx).as_str().trim()
                    && value["reviewIds"]
                        .as_array()
                        .is_some_and(|ids| ids.len() == queue.findings.len())
            });
            let local = self.settings.assistant_provider == "ollama";
            let cost = if local {
                "This runs locally and may use significant resources."
            } else {
                "This can use multiple paid requests."
            };
            let disclosure = format!(
                "Send {} queued entries and campaign context{history}{references} to {} · {}? {cost} Review suggestions in the Assistant before applying them.",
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
                                        "✓ Rerun unchanged"
                                    } else {
                                        "Rerun unchanged"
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
                                    plan.map_or(
                                        "Recalculate after editing instructions.",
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
                                "Optional review instructions",
                            )))
                            .child(button("cancel-review", "Cancel").on_click(cx.listener(
                                |v, _, window, cx| {
                                    if let Some(q) = &mut v.review_queue {
                                        q.review_prompt = None;
                                    }
                                    window.focus(&v.focus, cx);
                                    cx.notify();
                                },
                            )))
                            .child(
                                button("review-estimate", "Estimate")
                                    .on_click(cx.listener(|v, _, _, cx| v.estimate_review(cx))),
                            )
                            .when(plan.is_some_and(|(_, _, count)| *count > 0), |row| {
                                row.child(
                                    button(
                                        "confirm-review",
                                        if local {
                                            "Confirm local review"
                                        } else {
                                            "Confirm paid review"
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
                    button("view-assistant", "View in Assistant").on_click(cx.listener(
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
            || self.review_queue.is_some()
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
            .map_or("Provider", |(_, title, _)| *title);
        let scope = match self.session {
            None => "all sessions",
            Some(_) if self.settings.assistant_history => {
                "this session and related campaign history"
            }
            Some(_) => "this session",
        };
        let refs = if self.settings.assistant_references {
            " and active references"
        } else {
            ""
        };
        let cost = if self.settings.assistant_provider == "ollama" {
            "Runs locally."
        } else {
            "API charges may apply."
        };
        let disclosure = format!(
            "Ask shares the roster, cast and excerpts from {scope}{refs} with {provider}. Up to {} tool calls. {cost}",
            self.settings.assistant_tool_limit
        );
        let can_ask = panel.folder.is_some()
            && !panel.busy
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
                    .child(gpui::img("raven.png").size(px(48.)).flex_none())
                    .child(heading("Assistant").ml_1().flex_1())
                    .child(
                        tool_button("ai-settings", "settings.svg", "Assistant settings").on_click(
                            cx.listener(|v, _, _, cx| v.settings_at(SettingsPage::Assistant, cx)),
                        ),
                    )
                    .child(
                        tool_button("hide-assistant", "close.svg", "Close assistant").on_click(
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
                                "⌘ Enter to ask"
                            } else {
                                "Ctrl+Enter to ask"
                            }))
                            .child(
                                control("ai-ask")
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .bg(color(ACCENT))
                                    .text_color(color(BACKGROUND))
                                    .child(glyph("send.svg", 14., BACKGROUND))
                                    .child("Ask")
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
            .when(
                panel.result.is_none() && !panel.busy && panel.suggestions.is_empty(),
                |body| {
                    body.child(
                    label(if panel.folder.is_some() {
                        "Ask about a character, a past decision or a passage in your references."
                    } else {
                        "Choose a campaign to ask a question."
                    })
                    .whitespace_normal(),
                )
                },
            )
            .when_some(panel.result.as_ref(), |body, answer| {
                body.child(
                    div()
                        .flex_none()
                        .text_size(px(14.))
                        .line_height(px(20.))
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
                        .child(format!("Tool calls · {}", tools.len()))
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
                        .child(format!("Suggested edits · {}", panel.suggestions.len())),
                )
                .children(panel.suggestions.iter().map(|item| {
                    let line = self.transcript.as_ref().and_then(|data| {
                        let index = *self.timeline.by_id.get(&item.line)?;
                        data.lines
                            .get(index)
                            .filter(|l| l.id == item.line && !data.binned.contains(&item.line))
                    });
                    self.suggestion_card(item, line, cx)
                }))
            });
        div()
            .w(px(348.))
            .flex_none()
            .bg(color(SIDEBAR))
            .p_4()
            .border_r_1()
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
        let valid = line.is_some_and(|line| line.text == item.before);
        card()
            .id(SharedString::from(id.to_string()))
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .when_some(line, |card, line| {
                let (session, line_id) = (line.session, line.id);
                card.child(
                    button(
                        "ai-jump",
                        format!("{} · {}", store::clock(line.time), line.speaker),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.page = Page::Transcript;
                        v.session = Some(session);
                        v.select_recording(cx);
                        v.jump_to_entry(line_id, cx);
                    })),
                )
            })
            .child(
                label(format!("Before · {}", item.before))
                    .whitespace_normal()
                    .text_color(color(DANGER)),
            )
            .child(
                label(format!("After · {}", item.after))
                    .whitespace_normal()
                    .text_color(color(ACCENT)),
            )
            .child(label(item.reason.clone()).whitespace_normal())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(valid, |row| {
                        row.child(button("ai-accept", "✓ Accept").on_click(
                            cx.listener(move |v, _, _, cx| v.resolve_suggestion(id, true, cx)),
                        ))
                    })
                    .when(!valid, |row| row.child(label("Out of date")))
                    .child(button("ai-reject", "✗ Reject").on_click(
                        cx.listener(move |v, _, _, cx| v.resolve_suggestion(id, false, cx)),
                    )),
            )
    }
}
