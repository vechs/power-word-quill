//! Campaign connection indicators derive from current work, not optimistic timers.
use super::*;
use quill_design::{Glyph, sync::State};

// Use the same route boundaries for transfer arrows and explicit pause.
// A session ID or document name elsewhere in a path cannot select a campaign.
fn campaign_route(path: &str, workspace: &Value, matches_campaign: impl Fn(&str) -> bool) -> bool {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let mut parts = path.split('/');
    parts.next() == Some("")
        && parts.next() == Some("workspaces")
        && parts.next() == workspace["id"].as_str()
        && match parts.next() {
            Some("sessions" | "campaigns") => parts.next().is_some_and(matches_campaign),
            Some(_) => query
                .split('&')
                .filter_map(|pair| pair.strip_prefix("campaign_id="))
                .any(matches_campaign),
            None => false,
        }
}

#[derive(Default)]
pub(super) struct Connection {
    pub(super) online: Option<bool>,
    pub(super) paused: Vec<String>,
    pub(super) sending: usize,
    receiving: usize,
    // Aggregate ephemeral categories only. Never retain URLs, IDs or payloads.
    transfers: Vec<(&'static str, State, usize)>,
}
impl Connection {
    pub(super) fn restore(&mut self, value: &Value) {
        self.paused = value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|key| key.len() <= 128)
            .take(1024)
            .map(str::to_owned)
            .collect();
    }

    pub(super) fn measure<'a>(
        &mut self,
        pending: impl Iterator<Item = &'a Value>,
        workspace: &Value,
        selected: &Value,
    ) {
        self.sending = 0;
        self.receiving = 0;
        self.transfers.clear();
        let Some(cid) = selected["campaign_id"].as_str() else {
            return;
        };
        for request in pending.filter(|r| {
            r["workspace"] == workspace["id"]
                && campaign_route(s(r, "path"), workspace, |id| id == cid)
        }) {
            let state = if request["method"] == "GET" {
                self.receiving += 1;
                State::Reading
            } else {
                self.sending += 1;
                State::Sending
            };
            let path = s(request, "path").split('?').next().unwrap_or_default();
            let mut route = path.split('/').skip(3);
            let resource = match route.next() {
                Some("sessions") => match route.nth(2) {
                    Some("audio" | "microphone") => "Audio",
                    Some("intelligence") => "Campaign Intelligence",
                    _ => "Sessions",
                },
                Some("campaigns") if route.nth(1) == Some("materials") => "Documents",
                _ => "Campaign",
            };
            if let Some((_, _, count)) = self
                .transfers
                .iter_mut()
                .find(|(r, d, _)| *r == resource && *d == state)
            {
                *count += 1;
            } else {
                self.transfers.push((resource, state, 1));
            }
        }
    }
    fn state(&self, paused: bool) -> (Glyph, &'static str) {
        quill_design::navigation::cloud_status(
            self.online != Some(false),
            paused,
            (self.receiving > 0, self.sending > 0),
        )
    }
}
impl App {
    // The browser keys the list by server origin and base path. Only a fresh
    // workspace and catalogue can select an account and a campaign.
    pub(super) fn campaign_key(&self, campaign: &str) -> Option<String> {
        let user = self.workspace["user_id"].as_str()?;
        let wid = self.workspace["id"].as_str()?;
        (self.logged_in
            && !self.demo
            && [user, wid, campaign].iter().all(|id| {
                !id.is_empty()
                    && id.len() <= 40
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
        .then(|| format!("{user}/{wid}/{campaign}"))
    }
    pub(super) fn campaign_paused(&self) -> bool {
        self.campaign_key(s(&self.selected, "campaign_id"))
            .is_some_and(|key| self.connection.paused.contains(&key))
    }
    pub(super) fn paused_path(&self, path: &str) -> bool {
        campaign_route(path, &self.workspace, |id| {
            self.campaign_key(id)
                .is_some_and(|key| self.connection.paused.contains(&key))
        })
    }
    pub(super) fn set_campaign_paused(&mut self, paused: bool) {
        let Some(key) = self.campaign_key(s(&self.selected, "campaign_id")) else {
            return;
        };
        if self.modal != "x:status" || paused == self.campaign_paused() {
            return;
        }
        if paused && self.connection.paused.len() >= 1024 {
            self.notice = "Resume another campaign before pausing more.".into();
            return;
        }
        if paused && self.room_open() {
            self.notice = "Leave the microphone room before working offline.".into();
            return;
        }
        if paused && self.resume_action().is_some() {
            self.notice =
                "Finish or discard your open writing draft before working offline.".into();
            return;
        }
        if paused && self.offline_waiting() {
            self.notice =
                "Review the existing offline changes before starting another draft.".into();
            return;
        }
        self.close();
        if paused {
            self.connection.paused.push(key);
            self.generation += 1;
            self.effect(json!({"kind":"s:stop"}));
            let writing = matches!(self.tab.as_str(), "Notebook" | "Knowledge");
            if writing {
                self.retain_writing();
            } else {
                self.items.clear();
            }
            self.notebook = Default::default();
            self.knowledge = Default::default();
            self.sessions = Default::default();
            if self.tab != "Transcript"
                || self.selected["access"]["copy"] == false
                || self.transcript["live"] != false
            {
                self.transcript = Value::Null;
                if !writing {
                    if self.tab == "Wizard" {
                        self.stop_wizard();
                    }
                    self.tab = "Home".into();
                }
            }
        } else {
            self.connection.paused.retain(|k| k != &key);
            self.notebook = Default::default();
            self.accounts_refresh();
            self.go(&self.tab.clone());
        }
        self.effect(json!({"kind":"pause-list","list":self.connection.paused}));
    }
    fn status(&self) -> (Glyph, &'static str) {
        self.connection.state(self.campaign_paused())
    }

    pub(super) fn campaign_control(&self) -> Node {
        let editable = self.role() == "owner";
        let (label, glyph) = quill_design::navigation::campaign_control(editable);
        command(label, "a:campaign-admin").glyph(glyph.path())
    }

    pub(super) fn campaign_picker(&self) -> Node {
        let name = s(&self.selected, "campaign");
        if self.demo {
            return text("h2", name);
        }
        let (glyph, status) = self.status();
        let mut parts = vec![
            button(name, "drawer")
                .class("campaign-name")
                .checked(self.drawer)
                .hint(format!(
                    "{} · {} · {name}",
                    self.message("Choose campaign"),
                    s(&self.workspace, "name")
                )),
            command(status, "x:status")
                .hint("Campaign connection")
                .class(if glyph == Glyph::CloudOffline {
                    "tool-icon offline"
                } else {
                    "tool-icon"
                })
                .glyph(glyph.path()),
        ];
        if self.administration_available() && !self.campaign_paused() {
            parts.push(self.campaign_control().class("tool-icon"));
        }
        group("campaign-picker", parts)
    }
    pub(crate) fn campaign_session_count(&self) -> usize {
        arr(&self.catalog, "sessions")
            .iter()
            .filter(|s| s["campaign_id"] == self.selected["campaign_id"] && s["notebook"] != true)
            .count()
    }

    pub(super) fn connection_details(&self) -> Node {
        let count = self.campaign_session_count();
        let unit = if count == 1 { "session" } else { "sessions" };
        let mut items = vec![
            text("h3", s(&self.selected, "campaign")),
            text("p", s(&self.workspace, "name")),
            caption("strong", self.status().1),
            text("p", format!("{} · {count} {unit}", self.role())),
        ];
        if self.tab == "Transcript" {
            items.extend(self.offline_bar());
        }
        if self.campaign_paused() {
            items.push(caption("p", "Campaign transfers are paused on this browser. Account and access checks continue."));
            items.push(
                command("Resume sync", "x:resume")
                    .glyph(Glyph::CloudConnected.path())
                    .class("primary"),
            );
            return sheet("Campaign connection", items);
        }
        items.extend(self.campaign_cards(count));
        items.extend(self.writing_overview());
        if self.connection.online != Some(false) {
            items.extend(
                self.connection
                    .transfers
                    .iter()
                    .map(|&(name, state, count)| {
                        let (glyph, status) = state.presentation();
                        row(vec![
                            caption("strong", name),
                            caption("span", status).glyph(glyph.path()),
                            text("small", count.to_string()),
                        ])
                    }),
            );
        }
        if self
            .campaign_key(s(&self.selected, "campaign_id"))
            .is_some()
        {
            items.push(command("Work offline", "x:pause").glyph(Glyph::CloudOffline.path()));
            items.push(caption("small","Keep this completed transcript open. Audio and document transfers stop. Requests already sent may finish."));
            if matches!(self.tab.as_str(), "Notebook" | "Knowledge") {
                items.push(caption("small","Keep open to draft title and text changes to your private entries. Save each draft before resuming, then reopen the entry online to compare."));
            }
            if self.offline_editable() {
                items.push(caption("small","Transcript corrections are stored on this browser until reviewed or signed out. Resume sync to compare before saving to the server."));
            }
        }
        if self.connection.online == Some(false) {
            items.push(caption(
                "p",
                "Changes require a connection. Keep unsaved text here until the server responds.",
            ));
        }
        items.push(refresh_button("Refresh campaign", "x:retry"));
        if self.administration_available() {
            items.push(
                command("Workspace settings", "a:workspace-admin").glyph(Glyph::Settings.path()),
            );
        }
        sheet("Campaign connection", items)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measure_only_selected_campaign() {
        let mut c = Connection::default();
        let reads =
            json!({"workspace":"a","method":"GET","path":"/workspaces/a/sessions/id/first"});
        let writes =
            json!({"workspace":"a","method":"PUT","path":"/workspaces/a/campaigns/id/materials"});
        let scoped = json!({"workspace":"a","method":"GET","path":"/workspaces/a/members?limit=25&campaign_id=id"});
        let other =
            json!({"workspace":"a","method":"GET","path":"/workspaces/a/sessions/other/id"});
        let stale =
            json!({"workspace":"b","method":"GET","path":"/workspaces/a/sessions/id/first"});
        let workspace = json!({"id":"a"});
        let selected = json!({"campaign_id":"id"});
        for (requests, icon) in [
            (vec![], Glyph::CloudConnected),
            (vec![&other, &stale], Glyph::CloudConnected),
            (vec![&scoped], Glyph::CloudDownload),
            (vec![&reads], Glyph::CloudDownload),
            (vec![&writes], Glyph::CloudUpload),
            (vec![&reads, &writes], Glyph::CloudExchange),
        ] {
            c.measure(requests.into_iter(), &workspace, &selected);
            assert_eq!(c.state(false).0, icon);
        }
        let audio = json!({"workspace":"a","method":"GET","path":"/workspaces/a/sessions/id/first/audio?start=0"});
        c.measure(
            [&reads, &audio, &stale, &other, &writes, &reads].into_iter(),
            &workspace,
            &selected,
        );
        assert_eq!(
            c.transfers,
            vec![
                ("Sessions", State::Reading, 2),
                ("Audio", State::Reading, 1),
                ("Documents", State::Sending, 1)
            ]
        );
        c.measure(
            [&reads].into_iter(),
            &workspace,
            &json!({"campaign_id":"other"}),
        );
        assert_eq!(c.state(false).0, Glyph::CloudConnected);
        assert!(c.transfers.is_empty());
        c.online = Some(false);
        assert_eq!(c.state(false).0, Glyph::CloudOffline);
    }
}
