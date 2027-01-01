//! Campaign handoffs belong to the account, including when the recipient
//! has no remaining workspace. Always resolve the current offer before saving.
use super::*;

impl App {
    fn destinations<'a>(&'a self, offer: Option<&'a Value>) -> impl Iterator<Item = &'a Value> {
        self.accounts.spaces.iter().filter(move |space| {
            space["role"] == "owner"
                && match offer {
                    Some(row) => {
                        space["id"] != row["workspace_id"]
                            && list(&row["allowed_workspaces"]).contains(&space["id"])
                    }
                    None => space["id"] != self.workspace["id"],
                }
        })
    }

    pub(super) fn default_destination(&mut self, incoming: bool) {
        let offer = if incoming { self.handoff() } else { None };
        if self.destinations(offer).next().is_none() {
            self.set("destination", "new");
        }
    }

    pub(super) fn destination_fields(&self, offer: Option<&Value>, fields: &mut Vec<Node>) {
        let busy = !self.get("saving").is_empty();
        let mut choices = vec![("".to_owned(), "Choose a workspace".to_owned())];
        choices.extend(
            self.destinations(offer)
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
                field("textinput", "workspace-name", self.get("workspace-name")).disabled(busy),
            ));
        }
    }

    pub(super) fn destination_payload(
        &self,
        offer: Option<&Value>,
        body: &mut Value,
    ) -> Result<(), &'static str> {
        let destination = self.get("destination");
        if destination == "new" {
            let name = self.get("workspace-name").trim();
            if name.is_empty() || name.len() > 160 {
                return Err("Enter a valid workspace name.");
            }
            body["name"] = json!(name);
        } else if self.destinations(offer).any(|v| v["id"] == destination) {
            body["workspace_id"] = json!(destination);
        } else {
            return Err("Choose a workspace");
        }
        Ok(())
    }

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
                self.default_destination(true);
            }
            return;
        }
        if self.modal != "a:handoff-review" || !self.get("saving").is_empty() {
            return;
        }
        let Some(offer) = self.handoff() else { return };
        let body = match (s(offer, "direction"), action) {
            ("incoming", "a:handoff-accept") => {
                let mut body = json!({"action":"accept"});
                if let Err(message) = self.destination_payload(Some(offer), &mut body) {
                    self.notice = message.into();
                    return;
                }
                body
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
                self.destination_fields(Some(offer), &mut fields);
                fields.push(row(vec![
                    primary("Accept transfer", "a:handoff-accept")
                        .disabled(busy || self.get("destination").is_empty()),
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
