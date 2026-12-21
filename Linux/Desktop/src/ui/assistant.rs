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

pub(super) struct Panel {
    pub open: bool,
    pub busy: bool,
    progress: Option<Progress>,
    pub prompt: Field,
    review_plan: Option<(Value, String, u64)>,
    force_review: bool,
    folder: Option<PathBuf>,
    result: Option<String>,
    key_status: Option<String>,
    suggestions: Vec<Suggestion>,
    next_poll: Instant,
    port: u16,
    listener: Option<Listener>,
}

impl Panel {
    pub fn new(cx: &mut Context<Desktop>) -> Self {
        Self {
            open: false,
            busy: false,
            progress: None,
            prompt: field("", cx),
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
    pub fn refresh(&mut self) {
        self.next_poll = Instant::now();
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
            panel.review_plan = None;
            panel.prompt.update(cx, |text, cx| text.emplace("", cx));
            panel.suggestions.clear();
            panel.refresh();
        } else if panel.port == self.settings.mcp_port {
            return;
        }
        // Rebind the scope on the existing port without racing socket shutdown.
        let previous = panel.listener.take();
        if previous.is_some() && (folder.is_none() || self.settings.mcp_port == 0) {
            let _ = request(json!({"action":"listen","port":0}));
        }
        panel.port = 0;
        if let Some(folder) = folder.filter(|_| self.settings.mcp_port > 0) {
            let port = self.settings.mcp_port;
            let result = archive::directory(&folder)
                .and_then(|_| request(json!({"action":"listen","folder":folder,"port":port})))
                .and_then(|value| Ok(serde_json::from_value(value)?));
            match result {
                Ok(listener) => {
                    panel.port = port;
                    panel.listener = Some(listener);
                }
                Err(error) => {
                    let _ = request(json!({"action":"listen","port":0}));
                    self.error = Some(format!("MCP server unavailable. {error}"))
                }
            }
        }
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
                    view.assistant.result = Some(match result {
                        Ok(value) => {
                            let mut answer = value["answer"]
                                .as_str()
                                .unwrap_or("No response.")
                                .to_owned();
                            if let Some(calls) = value["tools"].as_array().filter(|v| !v.is_empty())
                            {
                                let names =
                                    calls.iter().filter_map(Value::as_str).collect::<Vec<_>>();
                                answer.push_str(&format!(
                                    "\n\nTool calls · {}\n{}",
                                    names.len(),
                                    names.join(" → ")
                                ));
                            }
                            answer
                        }
                        Err(error) => error,
                    });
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
                self.assistant.key_status =
                    Some("Copy a valid single-line API key before saving.".into());
                cx.notify();
                return;
            }
            key.to_owned()
        };
        self.assistant.key_status = Some("Waiting for the keyring…".into());
        cx.notify();
        let url = format!("call-notes://ai/{provider}");
        let job = if clear {
            cx.delete_credentials(&url)
        } else {
            cx.write_credentials(&url, &provider, key.as_bytes())
        };
        cx.spawn(async move |this, cx| {
            let result = job
                .await
                .map_err(|_| String::from("Unlock your desktop keyring and try again."));
            let _ = this.update(cx, |v, cx| {
                v.assistant.key_status = Some(match result {
                    Ok(_) if clear => format!("{provider} key removed."),
                    Ok(_) => format!("{provider} key saved. Clear the key from your clipboard."),
                    Err(e) => e,
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn assistant_settings(
        &self,
        draft: &Settings,
        model: &Field,
        port: &Field,
        cx: &Context<Self>,
    ) -> Div {
        let (_, name, models) = PROVIDERS
            .iter()
            .find(|(id, _, _)| draft.assistant_provider == *id)
            .unwrap_or(&PROVIDERS[0]);
        let key_help = "API keys are saved immediately to your desktop keyring.";
        let mcp_help = concat!(
            "Local MCP port for external clients (0 disables). The built-in Assistant works without it. Authenticated clients can read ",
            "the active campaign and propose edits."
        );
        let provider = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_lg().child("Assistant"))
            .child(
                button("ai-provider", format!("{name}  ⌄"))
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_menu(Menu::Provider, cx))),
            )
            .when(self.menu == Some(Menu::Provider), |form| {
                form.child(
                    card().children(PROVIDERS.iter().map(|&(id, title, models)| {
                        menu_item(id, title).on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(Dialog::Settings {
                                draft,
                                assistant_model,
                                ..
                            }) = &mut v.dialog
                            {
                                draft.assistant_provider = id.into();
                                assistant_model.update(cx, |text, cx| text.emplace(models[0], cx));
                            }
                            v.menu = None;
                            cx.notify();
                        }))
                    })),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("ai-model", "Model  ⌄").on_click(
                        cx.listener(|v, _, _, cx| v.toggle_menu(Menu::AssistantModel, cx)),
                    ))
                    .child(input("custom-model", model, "Model ID")),
            )
            .when(self.menu == Some(Menu::AssistantModel), |form| {
                form.child(card().children(models.iter().map(|&name| {
                    menu_item(name, name).on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::Settings {
                            assistant_model, ..
                        }) = &v.dialog
                        {
                            assistant_model.update(cx, |text, cx| text.emplace(name, cx));
                        }
                        v.menu = None;
                        cx.notify();
                    }))
                })))
            });
        let credentials = div()
            .flex()
            .flex_col()
            .gap_2()
            .when(draft.assistant_provider == "ollama", |form| {
                form.child(label("Start Ollama with the selected model installed. No key required. Running local inference during a call can compete with Whisper for memory and GPU time.").whitespace_normal())
            })
            .when(draft.assistant_provider != "ollama", |form| {
                form
                    .child(label(key_help).whitespace_normal())
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                button("ai-key-save", "Store key from clipboard")
                                    .on_click(cx.listener(|v, _, _, cx| v.save_key(false, cx))),
                            )
                            .child(
                                button("ai-key-clear", "Forget key")
                                    .on_click(cx.listener(|v, _, _, cx| v.save_key(true, cx))),
                            ),
                    )
                    .when_some(self.assistant.key_status.clone(), |form, status| {
                        form.child(label(status).whitespace_normal())
                    })
            })
            .child(
                button(
                    "ai-history",
                    if draft.assistant_history {
                        "✓ Include other sessions"
                    } else {
                        "Include other sessions"
                    },
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                        draft.assistant_history = !draft.assistant_history;
                    }
                    cx.notify();
                })),
            )
            .child(
                button(
                    "ai-refs",
                    if draft.assistant_references {
                        "✓ Include active references"
                    } else {
                        "Include active references"
                    },
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                        draft.assistant_references = !draft.assistant_references;
                    }
                    cx.notify();
                })),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(provider)
            .child(credentials)
            .child(div().flex().items_center().gap_2()
                .child(label(format!("Tool calls per question · {}", draft.assistant_tool_limit)))
                .children([("ai-limit-down","−",-1),("ai-limit-up","+",1)].into_iter().map(|(id,title,delta)| {
                    button(id,title).on_click(cx.listener(move |v,_,_,cx| {
                        if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                            draft.assistant_tool_limit = draft.assistant_tool_limit.saturating_add_signed(delta).min(MAX_TOOL_LIMIT);
                        }
                        cx.notify();
                    }))
                })))
            .child(label("Ask can retrieve more text and queue suggested edits. Each follow-up can cost extra. Set 0 for a single request.").whitespace_normal())
            .child(label("Sol review budgets · 0 is unlimited. Estimates apply to Standard reviews here, excluding Ask and other models.").whitespace_normal())
            .children([(false,draft.sol_review_cents),(true,draft.sol_monthly_cents)].into_iter().map(|(monthly,cents)|{
                let scope=if monthly {"Per campaign per UTC month"} else {"Per review"};
                let amount=if cents==0{"Unlimited".into()}else{format!("US${:.2}", cents as f64/100.)};
                div().flex().items_center().gap_2().child(label(format!("{scope} · {amount}")))
                    .children([("−",-1),("+",1)].into_iter().map(move |(title,delta)|{
                        button(SharedString::from(format!("sol-budget-{monthly}-{title}")),title).on_click(cx.listener(move|v,_,_,cx|{
                            if let Some(Dialog::Settings{draft,..})=&mut v.dialog{
                                let (target,step)=if monthly {(&mut draft.sol_monthly_cents,100)}else{(&mut draft.sol_review_cents,10)};
                                *target=target.saturating_add_signed(delta*step).min(100_000);
                            }
                            cx.notify();
                        }))
                    }))
            }))
            .child(label(mcp_help).whitespace_normal())
            .child(input("mcp-port", port, "0"))
            .when_some(self.assistant.listener.as_ref(), |form, listener| {
                form.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(label(listener.url.clone()))
                        .child(
                            button("mcp-copy", "Copy bearer token").on_click(cx.listener(
                                |v, _, _, cx| {
                                    if let Some(listener) = &v.assistant.listener {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            listener.token.clone(),
                                        ));
                                    }
                                },
                            )),
                        ),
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
                    label(self.assistant.result.clone()?)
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

    pub(super) fn assistant_panel(&self, cx: &Context<Self>) -> Div {
        let panel = &self.assistant;
        let provider = PROVIDERS
            .iter()
            .find(|(id, _, _)| *id == self.settings.assistant_provider)
            .map_or("Provider", |(_, title, _)| *title);
        let scope = if self.session.is_some() {
            "selected session"
        } else {
            "all sessions"
        };
        let history = if self.settings.assistant_history && self.session.is_some() {
            ", other sessions"
        } else {
            ""
        };
        let references = if self.settings.assistant_references {
            ", active references"
        } else {
            ""
        };
        let rows: BTreeMap<_, _> = self
            .transcript
            .iter()
            .filter(|_| !panel.suggestions.is_empty())
            .flat_map(|data| {
                data.lines
                    .iter()
                    .filter(|line| !data.binned.contains(&line.id))
            })
            .map(|line| (line.id, line))
            .collect();
        let cost = if self.settings.assistant_provider == "ollama" {
            "Runs on this computer."
        } else {
            "API charges may apply."
        };
        let disclosure = format!(
            "Ask shares campaign context and text from {scope}{history}{references}. \
                Up to {} tool calls per question. {cost}",
            self.settings.assistant_tool_limit
        );
        let header = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_lg().child("Assistant"))
                    .child(button("hide-assistant", "Close").on_click(cx.listener(
                        |v, _, window, cx| {
                            v.assistant.open = false;
                            window.focus(&v.focus, cx);
                            cx.notify();
                        },
                    ))),
            )
            .child(
                label(format!("{provider} · {}", self.settings.assistant_model))
                    .whitespace_normal(),
            )
            .child(label(disclosure).whitespace_normal())
            .child(input(
                "ai-prompt",
                &panel.prompt,
                "Ask about this campaign…",
            ))
            .child(button("ai-ask", "Ask").on_click(cx.listener(|v, _, _, cx| v.ask(false, cx))));
        div()
            .w(px(320.))
            .flex_none()
            .bg(color(SIDEBAR))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(header)
            .child(
                div()
                    .id("ai-results")
                    .overflow_y_scroll()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.assistant_activity("stop-assistant", cx))
                    .when_some(panel.result.clone(), |view, answer| {
                        view.child(div().flex_none().whitespace_normal().child(answer))
                    })
                    .child(label(format!(
                        "Suggested edits · {}",
                        panel.suggestions.len()
                    )))
                    .children(
                        panel.suggestions.iter().map(|item| {
                            self.suggestion_card(item, rows.get(&item.line).copied(), cx)
                        }),
                    ),
            )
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
                    .text_color(color(GREEN)),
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
