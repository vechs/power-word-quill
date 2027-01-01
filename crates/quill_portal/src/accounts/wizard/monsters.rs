//! GM-only encounter search and personal/workspace monster collections.
//! Snapshot indices are local. Only a creature's name, adjusted level and
//! count become part of an encounter, including when copying from a workspace.
use super::*;
use quill_design::Glyph;

const SCOPES: [(&str, &str); 4] = [
    ("personal", "Personal"),
    ("workspace", "Workspace"),
    ("campaign", "Campaign"),
    ("index", "PF2e index"),
];

#[derive(Default)]
pub(super) struct Browser {
    pub(super) results: Value,
    query: String,
    page: u64,
    filters: [bool; 4],
    remaster: bool,
    expanded: bool,
    current: Value,
    shared: bool,
    campaign_copy: bool,
}
impl Browser {
    fn scope(&self, encounter: bool) -> String {
        let selected = SCOPES
            .iter()
            .zip(self.filters)
            .filter_map(|((key, _), on)| on.then_some(*key))
            .collect::<Vec<_>>();
        if selected.is_empty() {
            if encounter {
                "all"
            } else {
                "personal,workspace"
            }
            .into()
        } else {
            selected.join(",")
        }
    }
    // An encounter needs a roster only. Do not retain a returned editable
    // document, version, author or other collection metadata in this view.
    pub(super) fn receive(&mut self, mut data: Value, encounter: bool) {
        self.results = Value::Null;
        let page = data.get("page").map_or(Some(0), Value::as_u64);
        if page != Some(self.page) {
            return;
        }
        let Some(Value::Array(mut rows)) = data.get_mut("monsters").map(Value::take) else {
            return;
        };
        let scope = self.scope(encounter);
        rows.retain_mut(|v| {
            let source = s(v, "scope");
            let name = s(v, "name");
            if scope_label(source).is_empty()
                || (scope != "all" && !scope.split(',').any(|key| key == source))
                || (self.remaster && source == "index" && v["remaster"] != true)
                || name.trim().is_empty()
                || name.chars().count() > 80
                || name.chars().any(char::is_control)
                || !v["level"].is_i64()
            {
                return false;
            }
            if encounter {
                let Some(fields) = v.as_object_mut() else {
                    return false;
                };
                fields.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "scope"
                            | "name"
                            | "level"
                            | "adjustment"
                            | "collection"
                            | "pack"
                            | "handle"
                            | "version"
                            | "game_sources"
                            | "publication"
                            | "remaster"
                    )
                });
                true
            } else {
                matches!(source, "personal" | "workspace")
                    && !s(v, "id").is_empty()
                    && v["version"].as_i64().is_some_and(|n| n > 0)
                    && v["draft"]["system"] == "pf2e"
                    && v["draft"]["kind"] == "monster"
                    && v["draft"]["name"] == name
            }
        });
        self.results = json!({"monsters":rows,"page":self.page,"more":self.page < 1999 && data["more"] == true});
    }

    pub(super) fn live_query(&self) -> Option<Value> {
        (self.filters[3]||!self.filters.contains(&true)).then(||json!({"op":"search","q":self.query,"page":self.page,"kind":"monster","component":"","remaster":self.remaster}))
    }

    pub(super) fn extend_live(&mut self, data: &Value) {
        if data["page"] != self.page {
            return;
        }
        let mut rows = arr(&self.results, "monsters").to_vec();
        for t in arr(data, "templates") {
            if t["kind"] != "monster"
                || !t["level"].is_i64()
                || self.remaster && t["remaster"] != true
            {
                continue;
            }
            let mut v = t.clone();
            v["scope"] = json!("index");
            v["name"] = v["title"].take();
            rows.push(v);
        }
        self.receive(json!({"monsters":rows,"page":self.page,"more":self.results["more"]==true || data["more"]==true}),true);
    }

    fn filtered(&self) -> bool {
        self.remaster || self.filters.contains(&true)
    }
}
fn scope_label(key: &str) -> &'static str {
    SCOPES.iter().find(|(id, _)| *id == key).map_or("", |v| v.1)
}
fn toggle(title: &'static str, id: &str, on: bool) -> Node {
    command(title, format!("a:wizard-monster:{id}"))
        .class("template-component")
        .checked(on)
        .glyph(if on { Glyph::Check } else { Glyph::Add }.path())
}
fn description(v: &Value) -> String {
    let source = if v["scope"] == "index" {
        templates::source(v)
    } else {
        [scope_label(s(v, "scope")), s(v, "collection")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / ")
    };
    let adj = match s(v, "adjustment") {
        "weak" => " · Weak",
        "elite" => " · Elite",
        _ => "",
    };
    format!("{} · Level {}{adj} · {source}", s(v, "name"), v["level"])
}
impl App {
    pub(super) fn available_group(&self) -> Option<usize> {
        let count = self.accounts.wizard.creatures;
        (0..count)
            .find(|i| self.get(&format!("wizard-{i}-name")).trim().is_empty())
            .or_else(|| (count < 12).then_some(count))
    }

    fn search_monsters(&mut self, page: u64) {
        let q = self.get("wizard-monster-search").trim().to_owned();
        let w = &mut self.accounts.wizard;
        let live = w.foundry() && w.kind == "encounter";
        let b = &mut w.monsters;
        b.results = Value::Null;
        if q.chars().count() > 80 || q.len() > 150 || page >= 2000 {
            self.notice = "Use a shorter monster name.".into();
            return;
        }
        b.query = q;
        b.page = page;
        let mut scope = b.scope(w.kind == "encounter");
        if live {
            if scope == "index" {
                if let Some(query) = b.live_query() {
                    self.catalogue(catalogue::Job::Roster, query);
                }
                return;
            }
            if scope == "all" {
                scope = "personal,workspace,campaign".into();
            } else if let Some(local) = scope.strip_suffix(",index") {
                scope = local.into();
            }
        }
        let mut path = format!(
            "/monsters?scope={scope}&q={}&page={page}",
            pack_query(&b.query)
        );
        if b.remaster {
            path.push_str("&remaster=true");
        }
        self.wizard_request("a:wizard-monsters", "GET", &path, Value::Null);
    }

    pub(super) fn monster_action(&mut self, a: &str) {
        let w = &self.accounts.wizard;
        let b = &w.monsters;
        let encounter = w.kind == "encounter";
        let current = b.query == self.get("wizard-monster-search").trim() && b.results.is_object();
        let page = b.results["page"].as_u64().unwrap_or_default();
        match (w.step, a) {
            (Step::List, "manage") | (Step::Edit, "browse")
                if w.step == Step::List || (encounter && self.available_group().is_some()) =>
            {
                self.accounts.wizard.step = Step::Monsters;
                self.search_monsters(0);
            }
            (Step::Monsters, "back") if encounter => {
                self.accounts.wizard.step = Step::Edit;
                self.accounts.wizard.monsters.results = Value::Null;
            }
            (Step::Monsters, "back") => self.wizard_list(),
            (Step::Monsters, "search") => self.search_monsters(0),
            (Step::Monsters, "filters") => self.accounts.wizard.monsters.expanded = !b.expanded,
            (Step::Monsters, "clear") if b.expanded => {
                self.accounts.wizard.monsters = Browser {
                    expanded: true,
                    ..Browser::default()
                };
                self.search_monsters(0);
            }
            (Step::Monsters, "remaster") if b.expanded && encounter => {
                self.accounts.wizard.monsters.remaster = !b.remaster;
                self.search_monsters(0);
            }
            (Step::Monsters, "next") if current && b.results["more"] == true => {
                self.search_monsters(page + 1)
            }
            (Step::Monsters, "prev") if current && page > 0 => self.search_monsters(page - 1),
            (Step::Monsters, id)
                if b.expanded
                    && SCOPES
                        .iter()
                        .take(if encounter { 4 } else { 2 })
                        .any(|s| s.0 == id) =>
            {
                if let Some(index) = SCOPES.iter().position(|s| s.0 == id) {
                    self.accounts.wizard.monsters.filters[index] = !b.filters[index];
                    self.search_monsters(0);
                }
            }
            (Step::Monsters, id) if current => {
                let key = id.strip_prefix("verified:").unwrap_or(id);
                let Some(v) = key
                    .strip_prefix("pick:")
                    .and_then(|n| n.parse::<usize>().ok())
                    .and_then(|i| arr(&b.results, "monsters").get(i))
                else {
                    return;
                };
                if encounter {
                    if key == id && v["handle"].is_u64() {
                        let q = json!({"op":"verify","version":v["version"],"handle":v["handle"]});
                        self.catalogue(catalogue::Job::UseRoster(id.into()), q);
                        return;
                    }
                    let Some(i) = self.available_group() else {
                        return;
                    };
                    let Some(level) = v["level"].as_i64().filter(|x| (-1..=25).contains(x)) else {
                        return;
                    };
                    let name = s(v, "name").to_owned();
                    let sources = Wizard::provenance(v);
                    self.accounts.wizard.remember(sources);
                    self.set(&format!("wizard-{i}-name"), name);
                    self.set(&format!("wizard-{i}-level"), level.to_string());
                    let w = &mut self.accounts.wizard;
                    w.creatures = w.creatures.max(i + 1);
                    w.step = Step::Edit;
                    w.monsters.results = Value::Null;
                    w.monsters.expanded = false;
                } else if matches!(s(v, "scope"), "personal" | "workspace")
                    && v["draft"]["kind"] == "monster"
                    && v["draft"]["system"] == "pf2e"
                {
                    self.accounts.wizard.monsters.current = v.clone();
                    self.accounts.wizard.step = Step::CollectionMonster;
                }
            }
            (Step::CollectionMonster, "back") => {
                self.accounts.wizard.monsters.current = Value::Null;
                self.accounts.wizard.step = Step::Monsters;
                self.search_monsters(page);
            }
            (Step::CollectionMonster, "edit" | "copy")
                if a == "copy" || b.current["editable"] == true =>
            {
                let entry = b.current.clone();
                let copy = a == "copy";
                self.wizard_edit("monster", &entry["draft"]);
                self.accounts.wizard.remember(Wizard::provenance(&entry));
                self.set("wizard-collection", s(&entry, "collection"));
                let b = &mut self.accounts.wizard.monsters;
                b.results = Value::Null;
                b.campaign_copy = copy;
                b.shared = !copy && entry["shared"] == true;
                if copy {
                    b.current = Value::Null;
                }
            }
            (Step::CollectionMonster, "delete") if b.current["editable"] == true => {
                self.accounts.wizard.step = Step::DeleteMonster
            }
            (Step::DeleteMonster, "back") => self.accounts.wizard.step = Step::CollectionMonster,
            (Step::DeleteMonster, "confirm") if b.current["editable"] == true => {
                let v = &b.current;
                self.wizard_request("a:wizard-monster-deleted","POST","/monsters",json!({"scope":v["scope"],"id":v["id"],"version":v["version"],"base":w.data["revision"],"delete":true}));
            }
            (Step::Edit, "share") if w.kind == "monster" && self.monster_scope() == "workspace" => {
                self.accounts.wizard.monsters.shared = !b.shared
            }
            _ => {}
        }
    }

    pub(super) fn monster_scope(&self) -> &str {
        let w = &self.accounts.wizard;
        if w.selected.is_some() || w.monsters.campaign_copy || w.uses_foundry() {
            return "campaign";
        }
        if w.monsters.current.is_object() {
            return s(&w.monsters.current, "scope");
        }
        match self.get("wizard-scope") {
            "personal" => "personal",
            "workspace" => "workspace",
            _ => "campaign",
        }
    }
    pub(super) fn save_collection_monster(&mut self, draft: &Value) {
        let w = &self.accounts.wizard;
        let scope = self.monster_scope();
        let mut body = json!({"base":w.data["revision"],"scope":scope,"draft":draft,"collection":self.get("wizard-collection").trim()});
        if scope == "workspace" {
            body["shared"] = json!(w.monsters.shared);
        }
        if w.monsters.current.is_object() {
            body["id"] = w.monsters.current["id"].clone();
            body["version"] = w.monsters.current["version"].clone();
        }
        self.wizard_request("a:wizard-monster-saved", "POST", "/monsters", body);
    }
    pub(super) fn monster_destination(&self, rows: &mut Vec<Node>) {
        let w = &self.accounts.wizard;
        let b = &w.monsters;
        let scope = self.monster_scope();
        if !w.uses_foundry() && w.selected.is_none() && !b.campaign_copy && b.current.is_null() {
            rows.push(labelled(
                "Save in",
                select(
                    "wizard-scope",
                    scope,
                    ["campaign", "personal", "workspace"]
                        .map(|id| (id.to_owned(), self.message(scope_label(id)).into()))
                        .to_vec(),
                ),
            ));
        } else {
            rows.push(caption("strong", scope_label(scope)));
        }
        if scope == "workspace" {
            rows.push(toggle("Share with workspace GMs", "share", b.shared));
            rows.push(caption("small","Sharing lets authorised workspace GMs use and copy this monster. Existing copies remain independent."));
        }
        if scope != "campaign" {
            rows.push(caption("small","Find this monster under Monster collections. Drafts and Foundry publication are campaign features."));
        }
    }

    pub(super) fn monster_panel(&self, rows: &mut Vec<Node>) {
        let w = &self.accounts.wizard;
        let encounter = w.kind == "encounter";
        let b = &w.monsters;
        let back = "a:wizard-monster:back";
        if w.step == Step::DeleteMonster {
            rows.push(caption(
                "strong",
                "Delete this monster from the collection?",
            ));
            rows.push(text("p", description(&b.current)));
            rows.push(row(vec![
                command("Cancel", back),
                command("Delete monster", "a:wizard-monster:confirm").glyph(Glyph::Remove.path()),
            ]));
            return;
        }
        if w.step == Step::CollectionMonster {
            let mut tools = vec![
                command("Back to monsters", back).glyph(Glyph::Back.path()),
                command("Copy to campaign", "a:wizard-monster:copy").glyph(Glyph::Copy.path()),
            ];
            if b.current["editable"] == true {
                tools.push(command("Edit", "a:wizard-monster:edit").glyph(Glyph::Edit.path()));
                tools
                    .push(command("Delete", "a:wizard-monster:delete").glyph(Glyph::Remove.path()));
            }
            rows.push(row(tools));
            rows.push(text("small", description(&b.current)));
            fields::details(rows, &b.current);
            return;
        }
        rows.push(row(vec![
            command(
                if encounter {
                    "Return to encounter"
                } else {
                    "Back to library"
                },
                back,
            )
            .glyph(Glyph::Back.path()),
            caption(
                "h3",
                if encounter {
                    "Choose a monster"
                } else {
                    "Monster collections"
                },
            ),
        ]));
        rows.push(labelled(
            "Monster name",
            field(
                "textinput",
                "wizard-monster-search",
                self.get("wizard-monster-search"),
            ),
        ));
        let mut controls = vec![
            command("Search monsters", "a:wizard-monster:search").glyph(Glyph::Search.path()),
            tool_icon("Filter monsters", "a:wizard-monster:filters", Glyph::Filter)
                .class("tool-icon template-component")
                .checked(b.expanded || b.filtered()),
        ];
        if b.filtered() && !b.expanded {
            let mut labels = SCOPES
                .iter()
                .zip(b.filters)
                .filter(|(_, on)| *on)
                .map(|((_, name), _)| self.message(name))
                .collect::<Vec<_>>();
            if b.remaster {
                labels.push(self.message("Remaster Only"));
            }
            controls.push(text("small", labels.join(" · ")));
        }
        rows.push(row(controls));
        if b.expanded {
            let mut options = SCOPES
                .iter()
                .zip(b.filters)
                .take(if encounter { 4 } else { 2 })
                .map(|((id, label), on)| toggle(label, id, on))
                .collect::<Vec<_>>();
            if encounter {
                options.push(toggle("Remaster Only", "remaster", b.remaster));
            }
            rows.push(group("card wizard-monster-filters",vec![
                group("row wizard-filter-head",vec![caption("strong","Sources"),tool_icon("Clear filters","a:wizard-monster:clear",Glyph::FilterCircleXmark).disabled(!b.filtered())]),
                row(options),
                caption("small",if encounter{"No selection includes every source. Remaster Only applies to the index."}else{"No selection includes both collections."})
            ]));
        }
        if !b.results.is_object() || b.query != self.get("wizard-monster-search").trim() {
            return;
        }
        let matches = arr(&b.results, "monsters");
        if matches.is_empty() {
            rows.push(caption(
                "small",
                if encounter {
                    "No matching monsters. Try clearing the filters or enter a creature manually."
                } else {
                    "No matching monsters. Create a monster and save it to Personal or Workspace."
                },
            ));
        }
        let page = b.results["page"].as_u64().unwrap_or(0);
        if page > 0 || b.results["more"] == true {
            rows.push(row(vec![
                command("Previous page", "a:wizard-monster:prev")
                    .disabled(page == 0)
                    .glyph(Glyph::Previous.path()),
                text("strong", (page + 1).to_string()),
                command("Next page", "a:wizard-monster:next")
                    .disabled(b.results["more"] != true)
                    .glyph(Glyph::Next.path()),
            ]));
        }
        if encounter && !matches.is_empty() {
            rows.push(caption("small","Choose a monster to copy its name and adjusted level into the encounter. Existing groups stay editable."));
        }
        for (i, v) in matches.iter().enumerate() {
            let unavailable =
                encounter && !v["level"].as_i64().is_some_and(|n| (-1..=25).contains(&n));
            rows.push(
                button(description(v), format!("a:wizard-monster:pick:{i}"))
                    .class("foundry-entry")
                    .disabled(unavailable),
            );
        }
    }
}
