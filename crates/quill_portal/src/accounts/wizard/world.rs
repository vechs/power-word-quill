//! A separate, temporary GM-only name picker. The approved relay is read again
//! before handing off the key and again before using one editable label.
use super::*;
use quill_design::pf2e_editor::{Section, sections};

#[derive(PartialEq, Eq)]
struct Target {
    world: String,
    relay: String,
    revision: u64,
}
impl Target {
    fn parse(d: &Value) -> Option<Self> {
        if d["browser"] != true
            || d["configured"] != true
            || d["provider"] != "foundry"
            || !s(d, "relay_url").starts_with("https://")
            || s(d, "world").is_empty()
        {
            return None;
        }
        Some(Self {
            world: s(d, "world").into(),
            relay: s(d, "relay_url").into(),
            revision: d["revision"].as_u64()?,
        })
    }
}
enum Access {
    Confirm,
    Connecting,
    Ready(Vec<String>, bool),
}
pub(super) struct Lookup {
    target: Target,
    access: Access,
    section: Section,
}

impl App {
    pub(super) fn world_section(&self) -> Option<Section> {
        let w = &self.accounts.wizard;
        if !self.accounts.secure
            || self.role() != "owner"
            || !w.can_publish()
            || w.paired_target().is_some()
            || w.step != Step::Edit
            || w.kind != "monster"
            || w.data["system"] != "pf2e"
        {
            return None;
        }
        sections("monster")
            .iter()
            .copied()
            .find(|s| Some(s.key) == w.parts.open && (s.automated() || s.key == "attacks"))
    }
    pub(super) fn world_action(&mut self, action: &str) {
        let Some(section) = self.world_section() else {
            return;
        };
        let w = &self.accounts.wizard;
        match (action, w.world.as_ref().map(|l| &l.access)) {
            ("a:wizard-world", None) => {}
            ("a:wizard-world-stop", _) => {
                self.end_world();
                return;
            }
            ("a:wizard-world-start", Some(Access::Confirm)) => {
                let token = self.get("wizard-token");
                if token.len() != 64
                    || !token
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                {
                    self.notice = "Enter the separate 64-character GM library token.".into();
                    return;
                }
            }
            ("a:wizard-world-use", Some(Access::Ready(names, _)))
                if self
                    .get("wizard-world-choice")
                    .parse::<usize>()
                    .is_ok_and(|i| i < names.len()) => {}
            _ => return,
        }
        if action == "a:wizard-world" {
            self.notice.clear();
            self.set(
                "wizard-world-query",
                self.get("wizard-component-query").to_owned(),
            );
            self.accounts.wizard.parts.open = Some(section.key);
        }
        self.accounts.wizard.pending = action.into();
        let path = format!(
            "{}/campaigns/{}/vtt",
            self.root(),
            s(&self.selected, "campaign_id")
        );
        self.request(action, "GET", &path, Value::Null);
    }
    pub(super) fn world_reply(&mut self, tag: &str, data: &Value) {
        let (Some(section), Some(target)) = (self.world_section(), Target::parse(data)) else {
            self.end_world();
            self.notice = "Live component names need a browser-enabled Foundry relay.".into();
            return;
        };
        let w = &mut self.accounts.wizard;
        if tag == "a:wizard-world" {
            w.world = Some(Lookup {
                target,
                access: Access::Confirm,
                section,
            });
            return;
        }
        let Some(lookup) = w
            .world
            .as_mut()
            .filter(|l| l.target == target && l.section == section)
        else {
            self.invalidate_world();
            return;
        };
        match (tag, &lookup.access) {
            ("a:wizard-world-start", Access::Confirm) => {
                let Some(token) = self.fields.remove("wizard-token") else {
                    self.end_world();
                    return;
                };
                lookup.access = Access::Connecting;
                self.notice.clear();
                self.effect(json!({"kind":"a:wizard-world-start","epoch":self.accounts.wizard.epoch,"relay":target.relay,"world":target.world,"token":token}));
            }
            ("a:wizard-world-use", Access::Ready(names, _)) => {
                let name = self
                    .fields
                    .get("wizard-world-choice")
                    .and_then(|v| v.parse::<usize>().ok())
                    .and_then(|i| names.get(i))
                    .cloned();
                self.end_world();
                if let Some(name) = name {
                    self.add_part(section, &json!({"name":name}));
                    self.notice =
                        "Copied the name only. Enter and verify all mechanics before saving."
                            .into();
                }
            }
            _ => self.end_world(),
        }
    }
    pub(super) fn world_status(&mut self, msg: &Value) {
        let Some(world) = &mut self.accounts.wizard.world else {
            return;
        };
        if msg["status"] == "choices"
            && matches!(world.access, Access::Connecting)
            && msg["choices"].is_array()
            && arr(msg, "choices").len() <= 2048
        {
            let names = arr(msg, "choices")
                .iter()
                .filter(|v| v["pf2eKind"] == world.section.key)
                .map(|v| s(v, "name").trim())
                .filter(|name| {
                    !name.is_empty()
                        && name.chars().count() <= 80
                        && !name.contains(['<', '>'])
                        && !name.chars().any(char::is_control)
                })
                .map(str::to_owned)
                .collect();
            world.access = Access::Ready(names, msg["truncated"] == true);
        } else {
            self.invalidate_world();
        }
    }
    pub(in super::super) fn invalidate_world(&mut self) {
        if self.accounts.wizard.world.is_some()
            || self.accounts.wizard.pending.starts_with("a:wizard-world")
        {
            self.end_world();
            self.notice =
                "Live names expired or the relay changed. Reconnect to search again.".into();
        }
    }
    pub(super) fn end_world(&mut self) {
        self.accounts.wizard.world = None;
        self.fields.remove("wizard-token");
        self.fields.remove("wizard-world-query");
        self.fields.remove("wizard-world-choice");
        self.effect(json!({"kind":"a:wizard-world-stop","epoch":self.accounts.wizard.epoch}));
    }
    pub(super) fn world_panel(&self, world: &Lookup) -> Node {
        let mut rows = vec![
            text(
                "strong",
                format!("{} · {}", world.target.world, world.target.relay),
            ),
            caption("h3", world.section.label),
        ];
        match &world.access {
            Access::Confirm => {
                rows.push(caption("small","Read names for one minute. Enter the separate GM library token for this world. Never use the GM registration key."));
                rows.push(secret("GM library token", "wizard-token"));
                rows.push(command("Read names", "a:wizard-world-start"));
            }
            Access::Connecting => rows.push(caption("p", "Reading authorised names…")),
            Access::Ready(names, truncated) => {
                let q = self.get("wizard-world-query").trim().to_lowercase();
                let mut options =
                    vec![(String::new(), self.message("Choose a component").to_owned())];
                options.extend(
                    names
                        .iter()
                        .enumerate()
                        .filter(|(_, name)| name.to_lowercase().contains(&q))
                        .take(40)
                        .map(|(i, name)| (i.to_string(), name.clone())),
                );
                let choice = self.get("wizard-world-choice");
                let current = !choice.is_empty() && options.iter().any(|(k, _)| k == choice);
                rows.push(labelled(
                    "Filter names",
                    field(
                        "search",
                        "wizard-world-query",
                        self.get("wizard-world-query"),
                    ),
                ));
                if options.len() == 1 {
                    rows.push(caption(
                        "small",
                        "No matching live names. Try another name or create a custom component.",
                    ));
                } else {
                    rows.push(labelled(
                        "Matching names",
                        select("wizard-world-choice", choice, options),
                    ));
                    rows.push(command("Use name", "a:wizard-world-use").disabled(!current));
                }
                rows.push(caption(
                    "small",
                    "Up to 40 matches. Only the selected name is copied into your edit.",
                ));
                if *truncated {
                    rows.push(caption("small", "Foundry returned a partial directory."));
                }
            }
        }
        rows.push(command("Cancel", "a:wizard-world-stop"));
        rows.insert(0, caption("h3", "Live Foundry"));
        group("wizard-panel wizard-world", rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn destination() -> Value {
        json!({"provider":"foundry","configured":true,"browser":true,"revision":8,"relay_url":"https://relay.example","world":"bay"})
    }

    fn setup() -> App {
        let mut app = App {
            logged_in: true,
            tab: "Foundry".into(),
            workspace: json!({"id":"w","role":"owner"}),
            selected: json!({"campaign_id":"c"}),
            ..App::default()
        };
        app.accounts.secure = true;
        app.accounts_action("a:wizard", "");
        app.accounts_reply(
            "a:wizard-load",
            json!({"review_provider":"foundry","system":"pf2e","drafts":[]}),
        );
        app.accounts_action("a:wizard-new:monster", "");
        app.set("wizard-name", "Fox");
        app.accounts_action("a:wizard-pf:open:actions", "");
        app.effects.clear();
        app.accounts_action("a:wizard-world", "");
        assert_eq!(
            app.effects.pop().expect("read")["path"],
            "/workspaces/w/campaigns/c/vtt"
        );
        app.accounts_reply("a:wizard-world", destination());
        app.set("wizard-token", "a".repeat(64));
        assert!(!format!("{:?}", app.wizard_workspace()).contains(&"a".repeat(64)));
        app.accounts_action("a:wizard-world-start", "");
        let read = app.effects.pop().expect("recheck");
        assert!(!read.to_string().contains(&"a".repeat(64)));
        app
    }

    fn connected() -> App {
        let mut app = setup();
        app.accounts_reply("a:wizard-world-start", destination());
        assert_eq!(
            app.effects.pop().expect("WS")["kind"],
            "a:wizard-world-start"
        );
        assert!(app.get("wizard-token").is_empty());
        let choices = json!({"epoch":app.form_epoch,"status":"choices","choices":[{"name":"Flash","pf2eKind":"actions","description":"private"},{"name":"Blade","pf2eKind":"items"}]});
        app.accounts_action("a:wizard-status", &choices.to_string());
        let panel = format!("{:?}", app.wizard_workspace());
        assert!(panel.contains("Flash") && !panel.contains("private") && !panel.contains("Blade"));
        app.set("wizard-world-choice", "0");
        app.accounts_action("a:wizard-world-use", "");
        assert_eq!(app.effects.pop().expect("final check")["method"], "GET");
        app
    }

    #[test]
    fn destination_changed_before_handoff_never_transmits_token() {
        let mut app = setup();
        let mut changed = destination();
        changed["relay_url"] = json!("https://different.example");
        app.accounts_reply("a:wizard-world-start", changed);
        assert!(
            app.effects
                .iter()
                .all(|e| e["kind"] == "a:wizard-world-stop")
        );
        assert!(app.get("wizard-token").is_empty());
    }

    #[test]
    fn individual_names_require_current_relay_and_an_explicit_pick() {
        for mode in ["expired", "changed", "valid"] {
            let mut app = connected();
            let mut preset = destination();
            if mode == "changed" {
                preset["revision"] = json!(9);
            }
            if mode == "expired" {
                app.accounts_action(
                    "a:wizard-status",
                    &json!({"epoch":app.form_epoch,"status":"expired"}).to_string(),
                );
            }
            app.accounts_reply("a:wizard-world-use", preset);
            assert!(app.accounts.wizard.world.is_none());
            if mode == "valid" {
                assert_eq!(app.get("wizard-action-0-name"), "Flash");
                assert!(app.get("wizard-action-0-cost").is_empty());
                assert!(app.wizard_draft().is_err());
            } else {
                assert!(app.get("wizard-action-0-name").is_empty());
            }
            assert!(
                app.effects
                    .iter()
                    .all(|e| e["kind"] == "a:wizard-world-stop")
            );
        }
    }
}
