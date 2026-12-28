//! Campaign connection indicators derive from current work, not optimistic timers.
use super::*;
use quill_design::Glyph;

#[derive(Default)]
pub(super) struct Connection {
    pub(super) online: Option<bool>,
    sending: usize,
    receiving: usize,
}
impl Connection {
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
    pub(super) fn campaign_picker(&self) -> Node {
        let name = s(&self.selected, "campaign");
        if self.demo {
            return text("h2", name);
        }
        let (glyph, status) = self.connection.state();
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
        let mut items = vec![
            text("h3", s(&self.selected, "campaign")),
            text("p", s(&self.workspace, "name")),
            caption("strong", self.connection.state().1),
            text(
                "p",
                format!(
                    "{} · {} sessions",
                    self.role(),
                    arr(&self.catalog, "sessions")
                        .iter()
                        .filter(|s| s["campaign_id"] == self.selected["campaign_id"]
                            && s["notebook"] != true)
                        .count()
                ),
            ),
        ];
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
