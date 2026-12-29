//! Preview the server's exact fixed message. No private plan text crosses the boundary.
use super::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct State {
    context: Option<remote::Target>,
    pending: Option<Uuid>,
    data: Option<Value>,
    approval: Option<Value>,
}

enum Request {
    Load,
    Queue(Value),
    Cancel(Uuid),
}
impl Desktop {
    pub(super) fn load_announcements(&mut self, cx: &mut Context<Self>) {
        self.announce(Request::Load, cx);
    }
    fn announce(&mut self, op: Request, cx: &mut Context<Self>) {
        let Some(target) = remote::Target::open(self) else {
            return;
        };
        if !self.materials.server().is_some_and(Snapshot::gm) {
            return;
        }
        let Some(api) = self.server.client_for(&target.url, &target.stop) else {
            return;
        };
        let alerts = &mut self.materials.explore.desk.alerts;
        if alerts.pending.is_some()
            || (!matches!(op, Request::Load)
                && !alerts.context.as_ref().is_some_and(|c| c.same(&target)))
        {
            return;
        }
        let token = Uuid::new_v4();
        *alerts = State {
            pending: Some(token),
            context: Some(target.clone()),
            ..Default::default()
        };
        let path = target.path();
        let root = format!("{}/extensions", path.trim_end_matches("/materials"));
        let job = self.runtime.spawn_blocking(move || -> Option<Value> {
            match op {
                Request::Load => {}
                Request::Queue(body) => {
                    api.post_json::<Value>(&root, &body).ok()?;
                }
                Request::Cancel(id) => api.remove_material(&format!("{root}/{id}")).ok()?,
            }
            api.get(&root).ok()
        });
        cx.spawn(async move |weak, cx| {
            let data = job.await.ok().flatten();
            let _ = weak.update(cx, |v, cx| {
                if !remote::Target::open(v).is_some_and(|c| c.same(&target))
                    || !v.materials.server().is_some_and(Snapshot::gm)
                {
                    return;
                }
                let state = &mut v.materials.explore.desk.alerts;
                if state.pending == Some(token) {
                    state.pending = None;
                    state.data = data;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn announcements(&self, cx: &Context<Self>) -> Div {
        let d = &self.materials.explore.desk;
        let state = &d.alerts;
        let mut body = stack().child(
            row()
                .child(heading(tr("Announcements")))
                .child(div().flex_1())
                .child(
                    button("reload-events", tr("Refresh"))
                        .on_click(cx.listener(|v, _, _, cx| v.load_announcements(cx))),
                ),
        );
        #[cfg(not(pwq_knowledge_capture))]
        if !self.materials.server().is_some_and(Snapshot::gm)
            || !state
                .context
                .as_ref()
                .is_some_and(|c| remote::Target::open(self).is_some_and(|t| c.same(&t)))
        {
            return body;
        }
        let Some(data) = state.data.as_ref() else {
            return body.child(label(if state.pending.is_some() {
                tr("Loading…")
            } else {
                tr("Unavailable")
            }));
        };
        let plans = &self.materials.book.items;
        let now = jiff::Timestamp::now().as_second();
        let next = plans
            .iter()
            .filter(|m| plan(m))
            .filter_map(|m| Some((planning::upcoming(&m.text, now)?, m)))
            .min_by_key(|(t, _)| *t);
        if let Some(approval) = &state.approval {
            let payload = approval["request"].clone();
            return body.child(
                card()
                    .child(heading(
                        approval["label"].as_str().unwrap_or_default().to_owned(),
                    ))
                    .child(summary(
                        approval["message"].as_str().unwrap_or_default().to_owned(),
                    ))
                    .child(label(
                        approval["timing"].as_str().unwrap_or_default().to_owned(),
                    ))
                    .child(
                        row()
                            .child(button("cancel-event", tr("Cancel")).on_click(cx.listener(
                                |v, _, _, cx| {
                                    v.materials.explore.desk.alerts.approval = None;
                                    cx.notify();
                                },
                            )))
                            .child(button("approve-event", tr("Confirm")).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    if v.materials
                                        .explore
                                        .desk
                                        .alerts
                                        .approval
                                        .as_ref()
                                        .is_some_and(|a| a["request"] == payload)
                                    {
                                        v.announce(Request::Queue(payload.clone()), cx);
                                    }
                                },
                            ))),
                    ),
            );
        }
        if data["destinations"].as_array().is_none_or(Vec::is_empty) {
            body = body.child(label(tr("No results")));
        }
        for (i, dest) in data["destinations"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let title = dest["label"].as_str().unwrap_or_default();
            let mut block = card().child(heading(title.to_owned()));
            for (j, event) in [
                "session_start",
                "session_cancelled",
                "recap_ready",
                "session_reminder",
            ]
            .into_iter()
            .enumerate()
            {
                let (at, timing) = if event == "session_reminder" {
                    let Some((due, note)) = next else {
                        continue;
                    };
                    (
                        Some(due),
                        format!(
                            "{} · {}",
                            note.title,
                            jiff::Timestamp::from_second(due).expect("valid future timestamp")
                        ),
                    )
                } else {
                    (None, tr("Now").to_string())
                };
                let preview = &dest["events"][event];
                let Some(message) = preview["content"]
                    .as_str()
                    .or_else(|| preview["message"].as_str())
                else {
                    continue;
                };
                let proposal = json!({"request":{"destination":dest["id"],"event":event,"at":at,"confirm":true},"message":message,"timing":timing,"label":title});
                block = block.child(
                    choice(
                        ("announce", 4 * i + j),
                        format!("{message}  ·  {timing}"),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let mut reviewed = proposal.clone();
                        reviewed["request"]["id"] = json!(Uuid::new_v4());
                        v.materials.explore.desk.alerts.approval = Some(reviewed);
                        cx.notify()
                    })),
                );
            }
            body = body.child(block);
        }
        for (i, item) in data["deliveries"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mut r = row().child(label(format!(
                "{} · {}",
                item["event"].as_str().unwrap_or_default(),
                item["status"].as_str().unwrap_or_default()
            )));
            if item["status"] == "queued"
                && let Some(id) = item["id"].as_str().and_then(|s| Uuid::parse_str(s).ok())
            {
                r =
                    r.child(choice(("stop-event", i), tr("Cancel"), false).on_click(
                        cx.listener(move |v, _, _, cx| v.announce(Request::Cancel(id), cx)),
                    ));
            }
            body = body.child(r);
        }
        body
    }
}
#[cfg(pwq_knowledge_capture)]
impl State {
    pub(super) fn fixture() -> Self {
        let events = json!({"session_start":{"content":"The session is starting."},"session_cancelled":{"content":"The session has been cancelled."},"recap_ready":{"content":"The session recap is ready."},"session_reminder":{"content":"Your next session is coming up."}});
        Self {
            data: Some(
                json!({"destinations":[{"label":"Discord · The Lantern Coast","events":events}],"deliveries":[]}),
            ),
            ..Self::default()
        }
    }
}
