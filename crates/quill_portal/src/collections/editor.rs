use super::*;

pub(super) const CATEGORIES: [&str; 9] = [
    "Session",
    "Character",
    "Monster",
    "Lore",
    "Location",
    "Faction",
    "Item",
    "Quest",
    "Event",
];

pub(super) fn valid(title: &str, body: &str) -> bool {
    !title.trim().is_empty()
        && title.trim().len() <= 240
        && !body.trim().is_empty()
        && body.len() <= 1_048_576
        && !title.bytes().any(|b| b < 32)
        && !body
            .bytes()
            .any(|b| b < 32 && !matches!(b, b'\t' | b'\n' | b'\r'))
}
fn submit(name: &str) -> Node {
    button(name, "c:submit").class("primary")
}

impl App {
    fn start_draft(&mut self, mode: &str) {
        let scope = self.collections.scope;
        let fresh = matches!(mode, "c:new" | "c:defaults" | "c:choose");
        let Some(page) = (if fresh {
            Some(&self.collections.data["defaults"])
        } else {
            self.collections.page()
        }) else {
            return;
        };
        if mode == "c:choose" && scope != Personal {
            return;
        }
        if matches!(mode, "c:clone" | "c:export") {
            if !self.can_transfer(page) || (mode == "c:clone" && scope == Personal) {
                return;
            }
        } else if !scope.writable(self)
            || (!fresh && page["own"] != true)
            || (scope == Campaign && !matches!(mode, "c:defaults" | "c:permissions"))
        {
            return;
        }
        let page = page.clone();
        self.open(mode);
        self.set(
            "c:epoch",
            self.collections.data["defaults"]["version"]
                .as_u64()
                .unwrap_or_default(),
        );
        self.set("c:id", s(&page, "id"));
        self.set(
            "c:base",
            if matches!(mode, "c:new" | "c:choose") {
                0
            } else {
                page["version"].as_u64().unwrap_or_default()
            },
        );
        match mode {
            "c:new" | "c:edit" => {
                self.set("c:title", s(&page, "title"));
                self.set("c:text", s(&page, "text"));
                self.set("c:category", page["category"].as_str().unwrap_or("Lore"));
            }
            "c:defaults" | "c:permissions" => {
                self.set("c:access", s(&page, "access"));
                self.set(
                    "c:inherited",
                    page["inherited"] == true && !(fresh && scope == Personal),
                );
                self.set("c:clone", page["clone"] == true);
            }
            "c:export" => self.request_export("preview"),
            "c:promote" => {
                if let Some(next) = scope.next(self) {
                    self.request(
                        "c:destination",
                        "GET",
                        &format!(
                            "/collections/defaults{}&origin={}",
                            next.path(self),
                            s(&page, "id")
                        ),
                        Value::Null,
                    );
                }
            }
            _ => {}
        }
    }
    pub(super) fn draft_current(&self) -> bool {
        let lib = &self.collections;
        let key = self.get("c:id");
        let epoch = self.get("c:epoch").parse::<u64>().ok();
        if matches!(self.modal.as_str(), "c:clone" | "c:export") {
            return lib.page().is_some_and(|p| {
                p["id"] == key
                    && self.can_transfer(p)
                    && p["version"].as_u64() == self.get("c:base").parse().ok()
            });
        }
        lib.scope.writable(self)
            && epoch.is_some()
            && lib.data["defaults"]["version"].as_u64() == epoch
            && (key.is_empty()
                || lib.page().is_some_and(|p| {
                    p["id"] == key
                        && p["own"] == true
                        && p["version"].as_u64() == self.get("c:base").parse().ok()
                }))
    }
    fn edit_request(&mut self, op: &str, mut change: Value) {
        let scope = self.collections.scope;
        change["action"] = json!(op);
        change["base"] = json!(self.get("c:base").parse::<u64>().ok());
        if !self.get("c:id").is_empty() {
            change["id"] = json!(self.get("c:id"));
        }
        if scope != Personal {
            change["workspace"] = self.workspace["id"].clone();
        }
        if scope == Campaign {
            change["campaign"] = self.selected["campaign_id"].clone();
        }
        self.set("c:busy", true);
        self.request(&format!("c:saved:{op}"), "POST", "/collections", change);
    }
    fn submit_collection(&mut self) {
        let scope = self.collections.scope;
        if self.get("c:busy") == "true" || !self.draft_current() {
            return;
        }
        let epoch = self.get("c:epoch").parse::<u64>().ok();
        match self.modal.as_str() {
            "c:clone" if scope != Personal => self.edit_request("clone", json!({})),
            "c:export" if !self.get("c:format").is_empty() => self.request_export("download"),
            "c:new" | "c:edit" | "c:import"
                if scope != Campaign && self.get("c:preview") != "true" =>
            {
                let (title, body, category) = (
                    self.get("c:title"),
                    self.get("c:text"),
                    self.get("c:category"),
                );
                if !valid(title, body) || !CATEGORIES.contains(&category) {
                    self.notice = "Check the title, category and text size.".into();
                    return;
                }
                self.edit_request("write",json!({"title":title.trim(),"text":body,"category":category,"policy_epoch":epoch}));
            }
            "c:permissions" | "c:defaults" => self.modal = "c:confirm".into(),
            "c:confirm" => {
                let op = if self.get("c:id").is_empty() {
                    "defaults"
                } else {
                    "permissions"
                };
                self.edit_request(op,json!({"policy_epoch":epoch,"inherited":self.get("c:inherited")=="true","access":self.get("c:access"),"clone":self.get("c:clone")=="true"}));
            }
            "c:delete" if scope != Campaign => self.edit_request("delete", json!({})),
            "c:promote" => {
                if let Some(next) = scope.next(self)
                    && let Ok(policy) = self.get("c:policy").parse::<u64>()
                {
                    let id = if next == Campaign {
                        &self.selected["campaign_id"]
                    } else {
                        &self.workspace["id"]
                    };
                    self.edit_request("promote", json!({"target":id,"policy_epoch":policy}));
                }
            }
            _ => {}
        }
    }
    fn collection_selection(&self) -> (usize, usize) {
        self.get("c:selection")
            .split_once(',')
            .map(|(start, end)| {
                (
                    start.parse().unwrap_or_default(),
                    end.parse().unwrap_or_default(),
                )
            })
            .unwrap_or_default()
    }
    pub(super) fn collection_edit(&mut self, action: &str, value: &str) {
        match action {
            "c:import" if self.modal == "c:choose" => self.read_transfer(value),
            "c:clone" | "c:export" | "c:choose" | "c:new" | "c:edit" | "c:delete" | "c:promote"
            | "c:permissions" | "c:defaults" => self.start_draft(action),
            "c:submit" => self.submit_collection(),
            "c:back" => {
                self.modal = if self.get("c:id").is_empty() {
                    "c:defaults"
                } else {
                    "c:permissions"
                }
                .into()
            }
            "c:selection" => self.set("c:selection", value),
            "c:override" => self.set("c:inherited", self.get("c:inherited") != "true"),
            "c:preview" => self.set("c:preview", self.get("c:preview") != "true"),
            _ => {
                if let Some(format) = action
                    .strip_prefix("c:")
                    .and_then(quill_design::composer::format_action)
                {
                    let (a, b) = self.collection_selection();
                    self.set("c:text", format.apply(self.get("c:text"), a..b, "Text"));
                }
            }
        }
    }
    fn draft_form(&self) -> Node {
        let mut fields = vec![
            labelled("Title", field("textinput", "c:title", self.get("c:title"))),
            labelled(
                "Category",
                select(
                    "c:category",
                    self.get("c:category"),
                    CATEGORIES
                        .into_iter()
                        .map(|k| (k.into(), if k == "Event" { "Timeline" } else { k }.into()))
                        .collect(),
                ),
            ),
            text(
                "small",
                if self.collections.scope == Personal {
                    "Private to your account".into()
                } else {
                    let policy = self
                        .collections
                        .page()
                        .filter(|_| !self.get("c:id").is_empty())
                        .unwrap_or_else(|| &self.collections.data["defaults"]);
                    description(policy)
                },
            ),
        ];
        if self.get("c:preview") == "true" {
            let mut fields = vec![
                text("h1", self.get("c:title")),
                text("small", self.get("c:category")),
                notebook::prose::toolbar("c", true),
            ];
            fields.extend(self.note_prose(&json!({"text":self.get("c:text")})));
            return sheet("Preview", fields);
        }
        let title = fields.remove(0);
        let save = submit(if self.modal == "c:import" {
            "Confirm"
        } else {
            "Save"
        });
        fields.insert(0, group("composer-heading", vec![title, save]));
        fields.push(notebook::prose::toolbar("c", false));
        let mut body = field("textarea", "c:text", self.get("c:text"));
        (body.start, body.end) = self.collection_selection();
        fields.push(labelled("Text", body));
        if self.modal == "c:import" {
            fields.push(caption("small","Only the reviewed title, category and text are sent to your account when you confirm."));
            return sheet("Import documents · My knowledge", fields);
        }
        dialog(
            if self.modal == "c:new" {
                "New entry"
            } else {
                "Edit"
            },
            fields,
        )
    }
    fn permission_form(&self) -> Node {
        let defaults = self.modal == "c:defaults";
        let personal = self.collections.scope == Personal;
        let inherited = self.get("c:inherited") == "true";
        let mut fields = vec![text(
            "p",
            if personal && defaults {
                "Personal pages stay private. These defaults apply to your workspaces and campaigns."
            } else if defaults {
                "Inherit from the closest parent with custom permissions."
            } else {
                "Turn off inheritance to keep this page independent."
            },
        )];
        let parent = if !defaults {
            self.collections.scope
        } else if self.collections.scope == Campaign {
            Workspace
        } else {
            Personal
        };
        if !personal || !defaults {
            fields.push(row(vec![
                text(
                    "small",
                    format!(
                        "{} · {}",
                        parent.name(self),
                        description(&self.collections.data["defaults"])
                    ),
                ),
                command(if inherited { "Override" } else { "Inherit" }, "c:override"),
            ]));
        }
        if !inherited {
            if !personal || defaults {
                let mut options = vec!["private", "members"];
                if !defaults
                    && self.collections.scope == Campaign
                    && let Some(page) = self.collections.page()
                    && matches!(s(page, "access"), "gm" | "selected")
                {
                    options.push(s(page, "access"));
                    fields.push(caption(
                        "small",
                        "Use Notebook to change individual recipients or GM-only access.",
                    ));
                }
                fields.push(labelled(
                    "Readers",
                    select(
                        "c:access",
                        self.get("c:access"),
                        options
                            .into_iter()
                            .map(|k| (k.into(), access(k).into()))
                            .collect(),
                    ),
                ));
            }
            fields.push(labelled(
                "Allow readers to clone a text copy",
                field("checkbox", "c:clone", "").checked(self.get("c:clone") == "true"),
            ));
        }
        fields.push(submit("Save"));
        dialog(
            if defaults {
                "My sharing defaults"
            } else {
                "Permissions"
            },
            fields,
        )
    }
    pub(super) fn collection_form(&self) -> Node {
        let title = self
            .collections
            .page()
            .map(|v| s(v, "title"))
            .unwrap_or_default();
        match self.modal.as_str() {
            "c:choose" => sheet(
                "Import documents · My knowledge",
                vec![
                    caption(
                        "p",
                        "Choose a UTF-8 Markdown, Obsidian or JSON file up to 2 MiB. Review it before saving.",
                    ),
                    field("file", "c:import", "")
                        .action("c:import")
                        .hint("Choose file…"),
                ],
            ),
            "c:clone" => sheet(
                "Clone to My knowledge",
                vec![
                    text(
                        "p",
                        format!(
                            "Create an independent text copy of “{title}” without links or attachments?"
                        ),
                    ),
                    submit("Clone"),
                ],
            ),
            "c:export" => self.export_form(),
            "c:new" | "c:edit" | "c:import" => self.draft_form(),
            "c:defaults" | "c:permissions" => self.permission_form(),
            "c:confirm" => sheet(
                "Confirm permissions",
                vec![
                    text(
                        "p",
                        if self.get("c:id").is_empty() {
                            "Apply these defaults to all inheriting pages here and in lower scopes?"
                        } else {
                            "Change permissions for this page?"
                        },
                    ),
                    caption(
                        "p",
                        "Changing a campaign audience clears its comments and reactions.",
                    ),
                    row(vec![command("Back", "c:back"), submit("Confirm")]),
                ],
            ),
            "c:delete" => sheet(
                "Remove entry",
                vec![
                    text(
                        "p",
                        format!("Remove “{title}”? Promoted copies will remain."),
                    ),
                    submit("Remove"),
                ],
            ),
            "c:promote" => {
                let mut fields = vec![
                    text("strong", title),
                    text(
                        "p",
                        format!(
                            "From {} · v{}",
                            self.collections.scope.name(self),
                            self.get("c:base")
                        ),
                    ),
                    caption(
                        "small",
                        "Creates a linked copy of the title, category and text. Images, secrets, comments and audience overrides stay behind.",
                    ),
                ];
                if let Some(dest) = self.collections.scope.next(self) {
                    fields.push(text("p", format!("To {}", dest.name(self))));
                }
                if self.get("c:destination").is_empty() {
                    fields.push(caption("small", "Checking the destination audience…"));
                } else {
                    fields.push(text("p", self.get("c:destination")));
                    let count = self.get("c:duplicates");
                    if !count.is_empty() {
                        fields.push(text(
                            "small",
                            format!(
                                "Previous copies here · {count}. Promotion creates a new entry."
                            ),
                        ));
                    }
                    fields.push(submit("Promote"));
                }
                sheet("Promote entry", fields)
            }
            _ => sheet("Library", vec![]),
        }
    }
}
