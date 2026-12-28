//! Campaign connection indicators derive from current work, not optimistic timers.
use super::*;
use quill_design::Glyph;

#[derive(Default)]
pub(super) struct Connection {
    pub(super) online: Option<bool>,
    pub(super) paused: Vec<String>,
    pub(super) sending: usize,
    receiving: usize,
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
        let Some(cid) = selected["campaign_id"].as_str() else {
            return;
        };
        for request in pending.filter(|r| {
            r["workspace"] == workspace["id"] && s(r, "path").split('/').any(|part| part == cid)
        }) {
            if request["method"] == "GET" {
                self.receiving += 1;
            } else {
                self.sending += 1;
            }
        }
    }
    fn state(&self) -> (Glyph, &'static str) {
        if self.online == Some(false) {
            return (Glyph::CloudOffline, "Offline");
        }
        match (self.receiving > 0, self.sending > 0) {
            (true, true) => (Glyph::CloudExchange, "Uploading and downloading"),
            (false, true) => (Glyph::CloudUpload, "Uploading"),
            (true, false) => (Glyph::CloudDownload, "Downloading"),
            _ => (Glyph::CloudConnected, "Connected"),
        }
    }
}
impl App {
    // The browser keys the list by server origin and base path. Only a fresh
    // workspace and catalogue can select an account and a campaign.
    fn pause_key(&self, campaign: &str) -> Option<String> {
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
        self.pause_key(s(&self.selected, "campaign_id"))
            .is_some_and(|key| self.connection.paused.contains(&key))
    }
    pub(super) fn paused_path(&self, path: &str) -> bool {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let mut parts = path.split('/');
        matches!(parts.next(), Some(""))
            && parts.next() == Some("workspaces")
            && parts.next() == self.workspace["id"].as_str()
            && match parts.next() {
                Some("sessions" | "campaigns") => parts
                    .next()
                    .and_then(|id| self.pause_key(id))
                    .is_some_and(|key| self.connection.paused.contains(&key)),
                Some(_) => query
                    .split('&')
                    .filter_map(|pair| pair.strip_prefix("campaign_id="))
                    .filter_map(|id| self.pause_key(id))
                    .any(|key| self.connection.paused.contains(&key)),
                None => false,
            }
    }
    pub(super) fn set_campaign_paused(&mut self, paused: bool) {
        let Some(key) = self.pause_key(s(&self.selected, "campaign_id")) else {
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
        if self.campaign_paused() {
            (Glyph::CloudOffline, "Work offline")
        } else {
            self.connection.state()
        }
    }

    pub(super) fn campaign_picker(&self) -> Node {
        let name = s(&self.selected, "campaign");
        if self.demo {
            return text("h2", name);
        }
        let (glyph, status) = self.status();
        let edit =
            matches!(self.role().as_str(), "owner" | "gm") && self.administration_available();
        group(
            "campaign-picker",
            vec![
                button(name, "drawer")
                    .class("campaign-name")
                    .checked(self.drawer)
                    .hint(format!(
                        "Campaigns · {} · {name}",
                        s(&self.workspace, "name")
                    )),
                command(status, "x:status")
                    .class(if glyph == Glyph::CloudOffline {
                        "tool-icon offline"
                    } else {
                        "tool-icon"
                    })
                    .glyph(glyph.path()),
                if edit {
                    command("Campaign settings", "a:campaign-admin").glyph("edit")
                } else {
                    command("Campaign details", "x:status").glyph(Glyph::Book.path())
                }
                .class("tool-icon"),
            ],
        )
    }
    pub(super) fn connection_details(&self) -> Node {
        let count = arr(&self.catalog, "sessions")
            .iter()
            .filter(|s| s["campaign_id"] == self.selected["campaign_id"] && s["notebook"] != true)
            .count();
        let unit = if count == 1 { "session" } else { "sessions" };
        let mut items = vec![
            text("h3", s(&self.selected, "campaign")),
            text("p", s(&self.workspace, "name")),
            caption("strong", self.status().1),
            text("p", format!("{} · {count} {unit}", self.role())),
        ];
        if self.campaign_paused() {
            items.push(caption("p", "Campaign transfers are paused on this browser. Account and access checks continue."));
            items.push(
                command("Resume sync", "x:resume")
                    .glyph(Glyph::CloudConnected.path())
                    .class("primary"),
            );
            return sheet("Campaign connection", items);
        }
        if self.pause_key(s(&self.selected, "campaign_id")).is_some() {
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
        items.push(command("Refresh campaign", "x:retry").glyph("refresh"));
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
        let reads = json!({"workspace":"a","method":"GET","path":"/sessions/id/first"});
        let writes = json!({"workspace":"a","method":"PUT","path":"/campaigns/id/materials"});
        let workspace = json!({"id":"a"});
        let selected = json!({"campaign_id":"id"});
        for (requests, icon) in [
            (vec![], Glyph::CloudConnected),
            (vec![&reads], Glyph::CloudDownload),
            (vec![&writes], Glyph::CloudUpload),
            (vec![&reads, &writes], Glyph::CloudExchange),
        ] {
            c.measure(requests.into_iter(), &workspace, &selected);
            assert_eq!(c.state().0, icon);
        }
        c.measure(
            [&reads].into_iter(),
            &workspace,
            &json!({"campaign_id":"other"}),
        );
        assert_eq!(c.state().0, Glyph::CloudConnected);
        c.online = Some(false);
        assert_eq!(c.state().0, Glyph::CloudOffline);
    }
}
