//! Only a full campaign GM may approve a fixed, operator-defined notification.
//! A second server read checks the exact preview before the one-shot write.
use super::*;
use jiff::Timestamp;
use uuid::Uuid;

const EVENTS: [&str; 4] = [
    "session_start",
    "session_cancelled",
    "recap_ready",
    "session_reminder",
];

#[derive(Default)]
pub(super) struct State {
    scope: Option<Scope>,
    pending: String,
    configured: bool,
    options: Vec<Proposal>,
    deliveries: Vec<Delivery>,
    review: Option<(Uuid, Proposal)>,
    checking: Option<(Uuid, Proposal)>,
    writing: bool,
    changed: bool,
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Scope {
    workspace: Uuid,
    campaign: Uuid,
    user: Uuid,
    generation: u64,
    form: u64,
}
impl Scope {
    fn path(self) -> String {
        format!(
            "/workspaces/{}/campaigns/{}/extensions",
            self.workspace, self.campaign
        )
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Proposal {
    destination: Uuid,
    label: String,
    event: &'static str,
    preview: Value,
    at: Option<i64>,
    plan: Option<(String, u64, String)>,
}
impl Proposal {
    fn message(&self) -> &str {
        self.preview["content"]
            .as_str()
            .unwrap_or_else(|| s(&self.preview, "message"))
    }
    fn timing(&self) -> Option<String> {
        let (_, _, title) = self.plan.as_ref()?;
        Some(format!(
            "{title} · {}",
            Timestamp::from_second(self.at?).ok()?
        ))
    }
    fn body(&self, id: Uuid) -> Value {
        json!({"id":id,"destination":self.destination,"event":self.event,"at":self.at,"confirm":true})
    }
}
struct Delivery {
    id: Uuid,
    info: String,
    queued: bool,
}

fn id(v: &Value, k: &str) -> Option<Uuid> {
    Uuid::parse_str(s(v, k)).ok().filter(|v| !v.is_nil())
}
fn delivery(data: &Value, m: &Value) -> Option<Delivery> {
    let event = s(m, "event");
    let status = s(m, "status");
    if !EVENTS.contains(&event)
        || !matches!(
            status,
            "queued" | "cancelled" | "delivered" | "unconfirmed" | "expired"
        )
    {
        return None;
    }
    let target = id(m, "destination")?;
    let name = arr(data, "destinations")
        .iter()
        .find(|d| id(d, "id") == Some(target))
        .map(|d| s(d, "label"))
        .unwrap_or_default();
    let at = Timestamp::from_second(m["at"].as_i64()?).ok()?;
    Some(Delivery {
        id: id(m, "id")?,
        info: format!("{name} · {event} · {at} · {status}"),
        queued: status == "queued",
    })
}

impl App {
    fn announcement_scope(&self) -> Option<Scope> {
        if !self.administration_available()
            || self.tab != "Prepare"
            || self.campaign_paused()
            || !self.preparation_gm()
            || !self.modal.is_empty()
        {
            return None;
        }
        Some(Scope {
            workspace: id(&self.workspace, "id")?,
            campaign: id(&self.selected, "campaign_id")?,
            user: id(&self.workspace, "user_id")?,
            generation: self.generation,
            form: self.form_epoch,
        })
    }
    pub(super) fn announcements_available(&self) -> bool {
        self.announcement_scope().is_some()
    }
    fn proposals(&self, data: &Value) -> Vec<Proposal> {
        let now = self.now.parse::<Timestamp>().ok().map(|t| t.as_second());
        let next = self
            .entries()
            .filter(|m| plan(m))
            .filter_map(|m| Some((planning::upcoming(s(m, "text"), now?)?, m)))
            .min_by_key(|(at, _)| *at);
        let mut list = Vec::new();
        for d in arr(data, "destinations") {
            let Some(destination) = id(d, "id") else {
                continue;
            };
            let label = s(d, "label");
            if label.is_empty() {
                continue;
            }
            for event in EVENTS {
                let preview = &d["events"][event];
                let correct = if d["kind"] == "discord" {
                    let message = s(preview, "content");
                    !message.is_empty()
                        && *preview == json!({"content":message,"allowed_mentions":{"parse":[]}})
                } else {
                    let message = s(preview, "message");
                    matches!(s(d, "kind"), "webhook" | "loopback")
                        && !message.is_empty()
                        && *preview == json!({"message":message,"version":1,"event":event})
                };
                if !correct {
                    continue;
                }
                let (at, plan) = if event == "session_reminder" {
                    let Some((at, m)) = next else { continue };
                    let (k, v) = key(m);
                    (Some(at), Some((k, v, s(m, "title").to_owned())))
                } else {
                    (None, None)
                };
                list.push(Proposal {
                    destination,
                    label: label.into(),
                    event,
                    preview: preview.clone(),
                    at,
                    plan,
                });
            }
        }
        list
    }

    fn alert_request(
        &mut self,
        scope: Scope,
        method: &str,
        path: &str,
        body: Value,
        checking: Option<(Uuid, Proposal)>,
    ) {
        let tag = format!("k:alerts:{}", self.uid());
        self.knowledge.desk.alerts = State {
            scope: Some(scope),
            pending: tag.clone(),
            checking,
            writing: method != "GET",
            ..Default::default()
        };
        self.request(&tag, method, path, body);
    }

    pub(super) fn announcement_action(&mut self, action: &str) {
        let Some(scope) = self.announcement_scope() else {
            return;
        };
        let path = scope.path();
        if action == "load" {
            self.notice.clear();
            self.knowledge.desk.panel = "alerts";
            self.alert_request(scope, "GET", &path, Value::Null, None);
            return;
        }
        let desk = &mut self.knowledge.desk;
        let a = &mut desk.alerts;
        if desk.panel != "alerts" || a.scope != Some(scope) || !a.pending.is_empty() {
            return;
        }
        a.changed = false;
        if action == "back" {
            a.review = None;
        } else if let Some(confirm) = action.strip_prefix("confirm:") {
            if a.review
                .as_ref()
                .is_some_and(|(id, _)| id.to_string() == confirm)
            {
                let check = a.review.take();
                self.alert_request(scope, "GET", &path, Value::Null, check);
            }
        } else if a.review.is_none() {
            if let Some(i) = action
                .strip_prefix("preview:")
                .and_then(|x| x.parse::<usize>().ok())
                && let Some(choice) = a.options.get(i)
            {
                a.review = Some((Uuid::new_v4(), choice.clone()));
            } else if let Some(id) = action
                .strip_prefix("cancel:")
                .and_then(|x| Uuid::parse_str(x).ok())
                && a.deliveries.iter().any(|d| d.queued && d.id == id)
            {
                self.alert_request(scope, "DELETE", &format!("{path}/{id}"), Value::Null, None);
            }
        }
    }

    pub(crate) fn announcement_reply(&mut self, tag: &str, data: &Value) {
        let Some(scope) = self.announcement_scope() else {
            return;
        };
        let a = &self.knowledge.desk.alerts;
        if self.knowledge.desk.panel != "alerts" || a.scope != Some(scope) || a.pending != tag {
            return;
        }
        if a.writing {
            self.announcement_action("load");
            return;
        }
        if data["version"] != 1
            || !data["destinations"].is_array()
            || !data["deliveries"].is_array()
        {
            self.knowledge.desk.alerts = State::default();
            return;
        }
        let options = self.proposals(data);
        if let Some((id, approved)) = &a.checking
            && options.contains(approved)
        {
            self.alert_request(scope, "POST", &scope.path(), approved.body(*id), None);
            return;
        }
        self.knowledge.desk.alerts = State {
            scope: Some(scope),
            configured: !arr(data, "destinations").is_empty(),
            options,
            changed: a.checking.is_some(),
            deliveries: arr(data, "deliveries")
                .iter()
                .filter_map(|m| delivery(data, m))
                .collect(),
            ..Default::default()
        };
    }
    pub(super) fn announcement_view(&self, main: &mut Vec<Node>) {
        let a = &self.knowledge.desk.alerts;
        main.push(row(vec![
            caption("h2", "Announcements"),
            node("div").class("spacer"),
            refresh_button("Refresh", "k:desk:alerts:load"),
        ]));
        if a.scope.is_none() || a.scope != self.announcement_scope() {
            main.push(caption("p", "Unavailable"));
            return;
        }
        if !a.pending.is_empty() {
            main.push(caption(
                "p",
                if self.notice.is_empty() {
                    "Loading…"
                } else {
                    "Unavailable"
                },
            ));
            return;
        }
        if let Some((id, p)) = &a.review {
            main.push(group(
                "card",
                vec![
                    text("h3", &p.label),
                    text("p", p.message()),
                    p.timing()
                        .map_or_else(|| caption("p", "Now"), |t| text("p", t)),
                    row(vec![
                        command("Cancel", "k:desk:alerts:back"),
                        command("Confirm", format!("k:desk:alerts:confirm:{id}")),
                    ]),
                ],
            ));
            return;
        }
        if a.changed {
            main.push(caption(
                "p",
                "This entry changed. Review the current version.",
            ));
        }
        if a.options.is_empty() {
            main.push(caption(
                "p",
                if a.configured {
                    "No eligible announcements. Check the event settings and upcoming session time."
                } else {
                    "No announcement destinations configured for this campaign."
                },
            ));
        }
        let mut index = 0;
        for dest in a.options.chunk_by(|a, b| a.destination == b.destination) {
            let mut block = vec![text("h3", &dest[0].label)];
            for p in dest {
                let action = format!("k:desk:alerts:preview:{index}");
                if let Some(t) = p.timing() {
                    block.push(button(format!("{}  ·  {t}", p.message()), action));
                } else {
                    block.push(row(vec![
                        button(p.message(), action),
                        caption("span", "Now"),
                    ]));
                }
                index += 1;
            }
            main.push(group("card", block));
        }
        for entry in &a.deliveries {
            let mut line = vec![text("span", &entry.info)];
            if entry.queued {
                line.push(command(
                    "Cancel",
                    format!("k:desk:alerts:cancel:{}", entry.id),
                ));
            }
            main.push(row(line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (App, Value) {
        let destination = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        let plan = json!({"id":Uuid::new_v4(),"kind":"note","tags":["prep"],"title":"Secret plan","text":"When: 2027-02-07 19:30 +11:00\nPrivate text","version":2});
        let app = App {
            logged_in: true,
            tab: "Prepare".into(),
            now: "2027-02-03T00:00:00Z".into(),
            workspace: json!({"id":Uuid::new_v4(),"user_id":Uuid::new_v4(),"role":"editor"}),
            selected: json!({"campaign_id":campaign}),
            catalog: json!({"campaign_roles":{campaign.to_string():"owner"}}),
            items: vec![plan],
            ..Default::default()
        };
        let data = json!({
            "version":1,
            "destinations":[{"id":destination,"kind":"discord","label":"Discord · Coast","events":{
                "session_start":{"content":"The session is starting.","allowed_mentions":{"parse":[]}},
                "session_reminder":{"content":"Your next session is coming up.","allowed_mentions":{"parse":[]}}
            }}],
            "deliveries":[{"id":Uuid::new_v4(),"destination":destination,"at":1800000000,"event":"recap_ready","status":"queued"}]
        });
        (app, data)
    }
    fn reply(app: &mut App, data: &Value) {
        let request = app.effects.pop().expect("request");
        assert_eq!(request["method"], "GET");
        app.reply(s(&request, "tag"), data.clone());
    }
    fn review_reminder(app: &mut App, data: &Value) -> String {
        app.action("k:desk:alerts:load", "");
        reply(app, data);
        app.action("k:desk:alerts:preview:1", "");
        let review = app.knowledge.desk.alerts.review.as_ref().expect("review");
        assert_eq!(
            review.1.timing().as_deref(),
            Some("Secret plan · 2027-02-07T07:30:00Z")
        );
        assert!(app.effects.is_empty());
        format!("k:desk:alerts:confirm:{}", review.0)
    }
    #[test]
    fn missing_destinations_differ_from_empty_events_and_unavailable_service() {
        let (mut app, mut data) = fixture();
        for (response, message) in [
            (
                json!({"version":1, "destinations":[], "deliveries":[]}),
                "No announcement destinations configured for this campaign.",
            ),
            (
                {
                    data["destinations"][0]["events"] = json!({});
                    data
                },
                "No eligible announcements. Check the event settings and upcoming session time.",
            ),
            (Value::Null, "Unavailable"),
        ] {
            app.action("k:desk:alerts:load", "");
            reply(&mut app, &response);
            assert!(find(&app.desk_view(), message).is_some());
        }
        app.workspace["role"] = json!("editor");
        app.catalog = json!({});
        assert!(find(&app.desk_view(), "Announcements").is_none());
        app.action("k:desk:alerts:load", "");
        assert!(app.effects.is_empty());
    }

    #[test]
    fn approval_sends_only_reviewed_fields_once() {
        let (mut app, data) = fixture();
        let stale = review_reminder(&mut app, &data);
        app.action("k:desk:alerts:back", "");
        app.action("k:desk:alerts:preview:1", "");
        app.action(&stale, "");
        assert!(app.effects.is_empty());
        let id = app.knowledge.desk.alerts.review.as_ref().expect("review").0;
        let action = format!("k:desk:alerts:confirm:{id}");
        app.action(&action, "");
        app.action(&action, "");
        reply(&mut app, &data);
        assert_eq!(app.effects.len(), 1);
        let request = app.effects.pop().expect("post");
        assert_eq!(request["method"], "POST");
        assert_eq!(
            request["body"],
            json!({"id":id,"destination":data["destinations"][0]["id"],"event":"session_reminder","confirm":true,"at":"2027-02-07T07:30:00Z".parse::<Timestamp>().expect("fixture").as_second()})
        );
        app.action(&action, "");
        assert!(app.effects.is_empty());
        assert!(planning::reminder("When: 2027-02-30 19:30 +11:00").is_none());
        assert!(planning::reminder("When: 2027-02-07 19:30").is_none());
    }
    #[test]
    fn changed_context_or_preview_discards_consent() {
        for case in 0..9 {
            let (mut app, mut data) = fixture();
            let confirm = review_reminder(&mut app, &data);
            app.action(&confirm, "");
            match case {
                0 => app.selected["campaign_id"] = json!(Uuid::new_v4()),
                1 => app.workspace["user_id"] = json!(Uuid::new_v4()),
                2 => app.catalog = Value::Null, // Campaign ownership was withdrawn.
                3 => data["destinations"][0]["id"] = json!(Uuid::new_v4()),
                4 => {
                    data["destinations"][0]["events"]["session_reminder"]["content"] =
                        json!("Changed")
                }
                5 => app.items[0]["text"] = json!("When: 2027-02-08 19:30 +11:00"),
                6 => app.action("k:desk:plan", ""),
                7 => app.now = "2027-02-07T07:31:00Z".into(),
                _ => app.demo = true,
            }
            reply(&mut app, &data);
            assert!(app.effects.is_empty(), "case {case}");
        }
    }

    #[test]
    fn only_current_queued_deliveries_can_be_cancelled() {
        let (mut app, data) = fixture();
        app.action("k:desk:alerts:load", "");
        reply(&mut app, &data);
        app.action(&format!("k:desk:alerts:cancel:{}", Uuid::new_v4()), "");
        assert!(app.effects.is_empty());
        let id = s(&data["deliveries"][0], "id");
        app.action(&format!("k:desk:alerts:cancel:{id}"), "");
        let request = app.effects.pop().expect("cancel");
        assert_eq!(request["method"], "DELETE");
        assert!(s(&request, "path").ends_with(&format!("/extensions/{id}")));
        assert!(request["body"].is_null());
        app.reply(s(&request, "tag"), Value::Null);
        reply(&mut app, &data);
        app.catalog = Value::Null;
        app.action("k:desk:alerts:load", "");
        assert!(!app.announcements_available() && app.effects.is_empty());
    }
    fn find<'a>(node: &'a Node, title: &str) -> Option<&'a Node> {
        if node.text == title {
            return Some(node);
        }
        node.children.iter().find_map(|n| find(n, title))
    }

    #[test]
    fn accessible_controls_show_exact_preview_and_disappear_on_revocation() {
        let (mut app, mut data) = fixture();
        let mut view = app.desk_view();
        app.action(&find(&view, "Announcements").expect("open").action, "");
        data["destinations"][0]["events"]["recap_ready"] =
            json!({"content":"Unexpected","token":"hidden"});
        reply(&mut app, &data);
        view = app.desk_view();
        assert!(find(&view, "Unexpected").is_none());
        let start = find(&view, "The session is starting.").expect("event");
        app.action(&start.action, "");
        view = app.desk_view();
        let preview = &data["destinations"][0]["events"]["session_start"];
        assert!(find(&view, s(preview, "content")).is_some());
        assert!(find(&view, &preview.to_string()).is_none());
        assert!(find(&view, "Confirm").is_some());
        app.catalog = Value::Null;
        view = app.desk_view();
        assert!(find(&view, "Announcements").is_none());
        assert!(find(&view, "Discord · Coast").is_none());
        assert!(app.effects.is_empty());
    }
}
