//! Personal, workspace and campaign document libraries. Never carry document
//! bodies across scopes or copy them into browser storage.
use super::*;
mod editor;
mod transfer;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Scope {
    #[default]
    Personal,
    Workspace,
    Campaign,
}
use Scope::{Campaign, Personal, Workspace};

impl Scope {
    fn path(self, app: &App) -> String {
        let w = s(&app.workspace, "id");
        let c = s(&app.selected, "campaign_id");
        match self {
            Personal => String::new(),
            Workspace => format!("?workspace={w}"),
            Campaign => format!("?workspace={w}&campaign={c}"),
        }
    }
    fn available(self, app: &App) -> bool {
        match self {
            Personal => true,
            Workspace => {
                app.workspace["id"].is_string()
                    && app.workspace["library_access"] != false
                    && matches!(
                        s(&app.workspace, "campaign_id"),
                        "" | "00000000-0000-0000-0000-000000000000"
                    )
            }
            Campaign => app.workspace["id"].is_string() && app.selected["campaign_id"].is_string(),
        }
    }
    fn writable(self, app: &App) -> bool {
        self.available(app)
            && match self {
                Personal => true,
                Workspace => app.workspace["role"] != "viewer",
                Campaign => app.role() != "viewer",
            }
    }
    fn next(self, app: &App) -> Option<Scope> {
        let target = match self {
            Personal => Workspace,
            Workspace => Campaign,
            Campaign => return None,
        };
        target.writable(app).then_some(target)
    }
    fn name(self, app: &App) -> String {
        match self {
            Personal => "My knowledge".into(),
            Workspace => format!("Workspace · {}", s(&app.workspace, "name")),
            Campaign => format!("Campaign · {}", s(&app.selected, "campaign")),
        }
    }
}

#[derive(Default)]
pub(crate) struct Library {
    scope: Scope,
    data: Value,
    current: String,
    positions: [String; 3],
    filter: String,
    revision: u64,
    focus: bool,
}

fn access(key: &str) -> &'static str {
    match key {
        "members" => "Members",
        "selected" => "Individual members",
        "gm" => "GM only",
        _ => "Only me",
    }
}

fn description(policy: &Value) -> String {
    format!(
        "{} · {} · {}",
        access(s(policy, "access")),
        if policy["inherited"] == true {
            "Inherited"
        } else {
            "Custom"
        },
        if policy["clone"] == true {
            "Cloning allowed"
        } else {
            "Cloning off"
        }
    )
}

impl Library {
    pub(super) fn route(&self) -> &'static str {
        match self.scope {
            Personal => "personal",
            Workspace => "workspace",
            Campaign => "transfer",
        }
    }

    fn matching(&self) -> impl Iterator<Item = &Value> {
        let q = self.filter.trim().to_lowercase();
        arr(&self.data, "pages").iter().filter(move |entry| {
            q.is_empty()
                || ["title", "text", "category", "kind"]
                    .into_iter()
                    .any(|key| s(entry, key).to_lowercase().contains(&q))
        })
    }
    fn page(&self) -> Option<&Value> {
        arr(&self.data, "pages")
            .iter()
            .find(|v| v["id"] == self.current)
    }
    fn refocus(&mut self) {
        if !self.matching().any(|v| v["id"] == self.current) {
            let selected = self
                .matching()
                .next()
                .map(|v| s(v, "id").to_owned())
                .unwrap_or_default();
            self.current = selected;
        }
    }
    fn current_load(&self, tag: &str) -> bool {
        tag.strip_prefix("c:load:")
            .and_then(|r| r.parse::<u64>().ok())
            == Some(self.revision)
    }
}

impl App {
    fn collection(&mut self, scope: Scope, focus: String) {
        if !scope.available(self) {
            self.notice = "This library is unavailable.".into();
            return;
        }
        let mut positions = std::mem::take(&mut self.collections.positions);
        if self.tab == "Collections" {
            positions[self.collections.scope as usize].clone_from(&self.collections.current);
        } else if self.tab == "Knowledge" {
            positions[Campaign as usize] = self.current_journal_id();
        }
        let specific = !focus.is_empty();
        let focus = if specific {
            focus
        } else {
            positions[scope as usize].clone()
        };
        self.go("Collections");
        self.collections = Library {
            scope,
            focus: specific,
            positions,
            current: focus,
            ..Library::default()
        };
        self.collections_refresh();
    }
    pub(crate) fn collections_refresh(&mut self) {
        if self.tab != "Collections" || self.demo || !self.logged_in {
            return;
        }
        self.collections.revision += 1;
        self.request(
            &format!("c:load:{}", self.collections.revision),
            "GET",
            &format!("/collections{}", self.collections.scope.path(self)),
            Value::Null,
        );
    }
    pub(crate) fn collections_error(&mut self, tag: &str, message: &str) {
        if tag.starts_with("c:load:") {
            if !self.collections.current_load(tag) {
                return;
            }
            self.collections.data = Value::Null;
            self.collections.current.clear();
            if self.modal.starts_with("c:") {
                self.close();
            }
        }
        self.fields.remove("c:busy");
        message.clone_into(&mut self.notice);
    }
    pub(crate) fn collections_reply(&mut self, tag: &str, data: Value) {
        if self.tab != "Collections" || self.demo || !self.logged_in {
            return;
        }
        if self.collections.current_load(tag) {
            self.collections.data = data;
            if self.collections.focus && self.collections.page().is_none() {
                self.notice = "The source is unavailable.".into();
            }
            self.collections.focus = false;
            self.collections.refocus();
            if self.modal.starts_with("c:") && !self.draft_current() {
                let id = self.get("c:id");
                let may_keep = matches!(self.modal.as_str(), "c:edit" | "c:new" | "c:import")
                    && self.collections.scope.writable(self)
                    && (id.is_empty()
                        || arr(&self.collections.data, "pages")
                            .iter()
                            .any(|v| v["id"] == id && v["own"] == true));
                if !may_keep {
                    self.close();
                }
                self.notice =
                    "The document or its permissions changed. Reopen it to continue.".into();
            }
        } else if tag.starts_with("c:export:") {
            self.export_reply(tag, &data);
        } else if let Some(op) = tag.strip_prefix("c:saved:") {
            let scope = self.collections.scope;
            let dest = match op {
                "clone" => Personal,
                "promote" => scope.next(self).unwrap_or(scope),
                _ => scope,
            };
            let id = match op {
                "delete" => String::new(),
                "defaults" => self.collections.current.clone(),
                _ => s(&data, "id").to_owned(),
            };
            self.collection(dest, id);
        } else if tag == "c:destination" && self.modal == "c:promote" {
            self.set("c:policy", data["version"].as_u64().unwrap_or_default());
            let mut policy = data;
            policy["access"] = if policy["visibility"] == "campaign" {
                json!("members")
            } else {
                json!("private")
            };
            self.set("c:destination", description(&policy));
            if let Some(n) = policy["promotions"].as_u64() {
                self.set("c:duplicates", n);
            }
        }
    }
    pub(crate) fn collections_action(&mut self, action: &str, value: &str) {
        if self.demo || !self.logged_in {
            return;
        }
        match action {
            "collection:personal" => self.collection(Personal, String::new()),
            "collection:workspace" => self.collection(Workspace, String::new()),
            "collection:campaign" => self.collection(Campaign, String::new()),
            _ if self.tab != "Collections" => {}
            "c:refresh" => self.collections_refresh(),
            "c:filter" => {
                value.clone_into(&mut self.collections.filter);
                self.collections.refocus();
            }
            a if a.starts_with("c:page:") => {
                if self.collections.matching().any(|v| v["id"] == a[7..]) {
                    a[7..].clone_into(&mut self.collections.current);
                }
            }
            "c:note" | "c:knowledge"
                if self.collections.scope == Campaign && self.collections.page().is_some() =>
            {
                let id = self.collections.current.clone();
                if action == "c:knowledge" {
                    self.open_journal(&id);
                } else {
                    self.open_note(&id);
                }
            }
            "c:source" => {
                if let Some(page) = self.collections.page()
                    && page["own"] == true
                    && page["source"]["id"].is_string()
                {
                    self.collection(
                        if self.collections.scope == Campaign {
                            Workspace
                        } else {
                            Personal
                        },
                        s(&page["source"], "id").to_owned(),
                    );
                }
            }
            _ => self.collection_edit(action, value),
        }
    }
    pub(crate) fn collections_view(&self) -> Node {
        let library = &self.collections;
        let scope = library.scope;
        let mut tabs = vec![caption("h2", "Transfer")];
        for (tier, action) in [
            (Personal, "collection:personal"),
            (Workspace, "collection:workspace"),
            (Campaign, "collection:campaign"),
        ] {
            if tier.available(self) {
                tabs.push(button(tier.name(self), action).checked(scope == tier));
            }
        }
        tabs.push(node("div").class("spacer"));
        tabs.push(if self.workspace.is_object() {
            command("Home", "tab:Home")
        } else {
            command("Settings", "tab:Settings")
        });
        let mut toolbar = vec![command("Refresh", "c:refresh").glyph("refresh")];
        if scope == Campaign && self.wizard_available() {
            toolbar.push(command("Campaign wizard drafts", "a:wizard"));
        }
        let mut content = vec![group("row transfer-scopes", tabs)];
        if library.data.is_null() {
            content.push(row(toolbar));
            if self.notice.is_empty() {
                content.push(caption("p", "Loading library…"));
            }
            return group("notebook-screen", content);
        }
        if scope.writable(self) {
            if scope != Campaign {
                toolbar.push(command("New entry", "c:new").class("primary"));
            }
            toolbar.push(command("My sharing defaults", "c:defaults"));
        }
        if scope == Personal {
            toolbar.push(command("Import documents", "c:choose"));
        }
        toolbar.push(text("small", description(&library.data["defaults"])));
        content.push(row(toolbar));
        let mut list = vec![];
        for page in library.matching() {
            list.push(
                button(s(page, "title"), format!("c:page:{}", s(page, "id")))
                    .checked(page["id"] == library.current)
                    .class("note-result")
                    .child(text(
                        "small",
                        format!("{} · {}", category(page), access(s(page, "access"))),
                    )),
            );
        }
        let index = group(
            "",
            vec![
                field("search", "c:filter", &library.filter)
                    .hint("Search knowledge")
                    .action("c:filter"),
                group("note-index", list),
            ],
        );
        let detail = library.page().map_or_else(
            || {
                text(
                    "p",
                    if library.filter.is_empty() {
                        "No pages in this library."
                    } else {
                        "No matching materials."
                    },
                )
                .class("card")
            },
            |page| self.collection_detail(page),
        );
        content.push(group(
            "notebook",
            vec![index, group("note-page", vec![detail])],
        ));
        group("notebook-screen", content)
    }
    fn collection_detail(&self, page: &Value) -> Node {
        let mut actions = vec![];
        if self.collections.scope == Campaign {
            actions.push(command("Notebook", "c:note"));
            if page["kind"] == "knowledge" {
                actions.push(command("Knowledge", "c:knowledge"));
            }
        }
        if page["own"] == true
            && page["source"]["id"].is_string()
            && (self.collections.scope != Campaign || Workspace.available(self))
        {
            actions.push(button(
                format!("Source · v{}", page["source"]["version"]),
                "c:source",
            ));
        }
        let scope = self.collections.scope;
        if page["own"] == true && scope.writable(self) {
            if scope != Campaign {
                actions.push(command("Edit", "c:edit").glyph("edit"));
            }
            actions.push(command("Permissions", "c:permissions"));
            if let Some(next) = scope.next(self) {
                actions.push(
                    button(format!("Promote to {}", next.name(self)), "c:promote").class("primary"),
                );
            }
            if scope != Campaign {
                actions.push(
                    command("Remove", "c:delete")
                        .glyph("delete")
                        .class("danger"),
                );
            }
        }
        if self.can_transfer(page) {
            if scope != Personal {
                actions.push(command("Clone to My knowledge", "c:clone"));
            }
            actions.push(command("Export to File", "c:export"));
        }
        node("article")
            .child(text("p", category(page)).class("kicker"))
            .child(text("h1", s(page, "title")))
            .child(text("small", description(page)))
            .children(self.note_prose(page))
            .child(row(actions))
    }
    pub(crate) fn collections_modal(&self) -> Node {
        self.collection_form()
    }
}
fn category(page: &Value) -> &str {
    page["category"].as_str().unwrap_or_else(|| s(page, "kind"))
}

#[cfg(test)]
mod tests;
