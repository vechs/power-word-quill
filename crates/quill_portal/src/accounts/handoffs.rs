//! Campaign handoffs belong to the account, including when the recipient
//! has no remaining workspace. Always resolve the current offer before saving.
use super::*;

fn destinations<'a>(offer: &'a Value, spaces: &'a [Value]) -> impl Iterator<Item = &'a Value> {
    spaces.iter().filter(|space| {
        space["role"] == "owner"
            && space["id"] != offer["workspace_id"]
            && list(&offer["allowed_workspaces"]).contains(&space["id"])
    })
}

impl App {
    fn handoff(&self) -> Option<&Value> {
        list(&self.accounts.handoffs)
            .iter()
            .find(|v| v["id"] == self.get("offer"))
    }

    pub(super) fn handoff_action(&mut self, action: &str) {
        if action == "a:handoffs" {
            self.open("a:handoffs");
            self.accounts.handoffs = Value::Null;
            self.request(action, "GET", "/campaign-transfers", Value::Null);
            return;
        }
        if let Some(id) = action.strip_prefix("a:handoff-review:") {
            if self.modal == "a:handoffs"
                && list(&self.accounts.handoffs).iter().any(|v| v["id"] == id)
            {
                self.open("a:handoff-review");
                self.set("offer", id);
                if self
                    .handoff()
                    .is_some_and(|o| destinations(o, &self.accounts.spaces).next().is_none())
                {
                    self.set("destination", "new");
                }
            }
            return;
        }
        if self.modal != "a:handoff-review" || !self.get("saving").is_empty() {
            return;
        }
        let Some(offer) = self.handoff() else { return };
        let destination = self.get("destination");
        let body = match (s(offer, "direction"), action) {
            ("incoming", "a:handoff-accept") if destination == "new" => {
                let name = self.get("workspace-name").trim();
                if name.is_empty() || name.len() > 160 {
                    self.notice = "Enter a valid workspace name.".into();
                    return;
                }
                json!({"action":"accept","name":name})
            }
            ("incoming", "a:handoff-accept")
                if destinations(offer, &self.accounts.spaces).any(|v| v["id"] == destination) =>
            {
                json!({"action":"accept","workspace_id":destination})
            }
            ("incoming", "a:handoff-decline") => json!({"action":"decline"}),
            ("outgoing", "a:handoff-cancel") => json!({"action":"cancel"}),
            _ => return,
        };
        let path = format!("/campaign-transfers/{}", s(offer, "id"));
        self.set("saving", true);
        self.request("a:handoff-saved", "POST", &path, body);
    }

    pub(super) fn handoff_reply(&mut self, tag: &str, data: Value) {
        if !self.administration_available() {
            return;
        }
        let incoming = || {
            list(&data)
                .iter()
                .filter(|v| v["direction"] == "incoming")
                .count()
        };
        match tag {
            "a:handoff-count" if !self.modal.starts_with("a:handoff") => {
                self.accounts.incoming = incoming();
            }
            "a:handoffs" if self.modal == "a:handoffs" => {
                self.accounts.incoming = incoming();
                self.accounts.handoffs = data;
            }
            "a:handoff-saved" => {
                if data["id"].is_string() {
                    self.accounts.preferred = s(&data, "id").into();
                    if let Some(o) = self.handoff() {
                        self.accounts.new_campaign = s(o, "campaign_id").into();
                    }
                } else {
                    self.accounts.preferred = s(&self.workspace, "id").into();
                }
                self.accounts.handoffs = Value::Null;
                self.close();
                self.fetch_spaces();
            }
            _ => {}
        }
    }

    pub(super) fn handoff_modal(&self) -> Node {
        let mut fields = vec![];
        if let Some(offer) = self.handoff() {
            let busy = !self.get("saving").is_empty();
            fields.push(text("h3", s(offer, "name")));
            fields.push(text("small", s(offer, "workspace_name")));
            if offer["direction"] == "incoming" {
                fields.push(caption("p","You will own the campaign. Acceptance clears previous access, job history and integrations. Workspace members do not automatically gain access. Invite players again and reconnect integrations. Declining returns the campaign to the sender."));
                let mut choices = vec![("".to_owned(), "Choose a workspace".to_owned())];
                choices.extend(
                    destinations(offer, &self.accounts.spaces)
                        .map(|v| (s(v, "id").into(), s(v, "name").into())),
                );
                choices.push(("new".to_owned(), "Create a new workspace".to_owned()));
                let destination = self.get("destination");
                fields.push(labelled(
                    "Destination",
                    select("destination", destination, choices).disabled(busy),
                ));
                if destination == "new" {
                    fields.push(labelled(
                        "Workspace name",
                        field("textinput", "workspace-name", self.get("workspace-name"))
                            .disabled(busy),
                    ));
                }
                fields.push(row(vec![
                    primary("Accept transfer", "a:handoff-accept")
                        .disabled(busy || destination.is_empty()),
                    command("Decline transfer", "a:handoff-decline").disabled(busy),
                ]));
            } else if offer["direction"] == "outgoing" {
                fields.push(caption("p","Campaign access is paused until the recipient responds. Cancelling returns it to the original workspace."));
                fields.push(command("Cancel transfer", "a:handoff-cancel").disabled(busy));
            }
        } else {
            fields.push(refresh_button("Refresh campaign transfers", "a:handoffs"));
            if self.accounts.handoffs.is_null() && self.notice.is_empty() {
                fields.push(caption("p", "Loading…"));
            } else if self.accounts.handoffs.is_array() && list(&self.accounts.handoffs).is_empty()
            {
                fields.push(caption("p", "No pending campaign transfers."));
            }
            for (direction, label) in [("incoming", "Received"), ("outgoing", "Sent")] {
                let mut section = list(&self.accounts.handoffs)
                    .iter()
                    .filter(|v| v["direction"] == direction)
                    .peekable();
                if section.peek().is_some() {
                    fields.push(caption("h3", label));
                }
                for offer in section {
                    fields.push(group(
                        "card",
                        vec![
                            text("strong", s(offer, "name")),
                            text("small", s(offer, "workspace_name")),
                            command(
                                "Review transfer",
                                format!("a:handoff-review:{}", s(offer, "id")),
                            )
                            .hint(s(offer, "name")),
                        ],
                    ));
                }
            }
        }
        sheet("Campaign transfers", fields)
    }
}
