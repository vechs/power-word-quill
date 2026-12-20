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
    folder: Option<PathBuf>,
    result: Option<String>,
    key_status: Option<String>,
    confirm_review: Option<Option<Uuid>>,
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
            folder: None,
            result: None,
            key_status: None,
            confirm_review: None,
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
            panel.confirm_review = None;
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
            let result = library.correct(line, json!({"text":item.after}));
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

    fn ask(&mut self, review: bool, cx: &mut Context<Self>) {
        if self.assistant.busy {
            return;
        }
        let Some(folder) = self.assistant.folder.clone() else {
            self.error = Some("Select a campaign first.".into());
            cx.notify();
            return;
        };
        if review && self.assistant.confirm_review != Some(self.session) {
            self.assistant.confirm_review = Some(self.session);
            cx.notify();
            return;
        }
        self.assistant.confirm_review = None;
        let prompt = self.assistant.prompt.read(cx).as_str().trim();
        if !review && prompt.is_empty() {
            return;
        }
        let mut input = json!({"action":"ask","folder":folder,"session":self.session,
             "toolLimit":self.settings.assistant_tool_limit,
             "provider":self.settings.assistant_provider,"model":self.settings.assistant_model,
             "review":review,"prompt":prompt,"references":self.settings.assistant_references,"history":self.settings.assistant_history});
        self.assistant.busy = true;
        self.assistant.refresh();
        self.assistant.result = None;
        cx.notify();
        let runtime = self.runtime.clone();
        let key = cx.read_credentials(&format!(
            "call-notes://ai/{}",
            self.settings.assistant_provider
        ));
        cx.spawn(async move |this, cx| {
            let result = match key.await {
                Ok(Some((_, secret))) => {
                    input["key"] = json!(String::from_utf8_lossy(&secret));
                    runtime
                        .spawn_blocking(move || request(input).map_err(|e| e.to_string()))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                }
                Ok(None) => Err("Save an API key for this provider in Settings.".into()),
                Err(_) => Err("Unlock your desktop keyring and try again.".into()),
            };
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
        let disclosure = format!(
            "Ask shares campaign context and text from {scope}{history}{references}. \
                Up to {} tool calls per question. Review sends all selected entries in batches. API charges may apply.",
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
                "Question or review instructions",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button("ai-ask", "Ask")
                            .on_click(cx.listener(|v, _, _, cx| v.ask(false, cx))),
                    )
                    .child(
                        button(
                            "ai-review",
                            if panel.confirm_review == Some(self.session) {
                                "Confirm paid review"
                            } else if self.session.is_some() {
                                "Review session"
                            } else {
                                "Review all sessions"
                            },
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.ask(true, cx))),
                    )
                    .when(panel.confirm_review == Some(self.session), |bar| {
                        bar.child(button("cancel-review", "Cancel").on_click(cx.listener(
                            |v, _, _, cx| {
                                v.assistant.confirm_review = None;
                                cx.notify();
                            },
                        )))
                    }),
            );
        div()
            .w(px(320.))
            .flex_none()
            .bg(rgb(SIDEBAR))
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
                    .when(panel.busy && panel.progress.is_none(), |view| {
                        view.child(label("Working…"))
                    })
                    .when_some(panel.progress.as_ref(), |view, progress| {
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
                        view.child(label(status).whitespace_normal()).child(
                            button(
                                "stop-review",
                                if progress.stopped {
                                    "Stopping…"
                                } else {
                                    stop
                                },
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                let _ =
                                    request(json!({"action":"stop","folder":v.assistant.folder}));
                                v.assistant.refresh();
                                cx.notify();
                            })),
                        )
                    })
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
                    .text_color(rgb(DANGER)),
            )
            .child(
                label(format!("After · {}", item.after))
                    .whitespace_normal()
                    .text_color(rgb(GREEN)),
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
