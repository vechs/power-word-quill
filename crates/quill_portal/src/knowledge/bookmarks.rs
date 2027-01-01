//! Scoped, session-only bookmarks. Never store labels, record IDs, search
//! terms, links or document content. A digest can only select a fresh entry.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(super) const PER_CAMPAIGN: usize = 16;
const PER_TAB: usize = 256;
type Key = [u8; 32];

#[derive(Serialize, Deserialize)]
struct Bookmark {
    scope: Key,
    centre: Key,
    filter: GraphInspector,
    offset: usize,
}

#[derive(Default)]
pub(crate) struct Bookmarks(Vec<Bookmark>, Vec<Position>);

#[derive(Serialize, Deserialize)]
struct Position {
    scope: Key,
    centre: Key,
    list: bool,
    diagram: bool,
}

impl Bookmarks {
    pub(crate) fn load_positions(&mut self, data: &Value) {
        self.1 = data
            .as_array()
            .into_iter()
            .flatten()
            .take(32)
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
    }
    pub(crate) fn load(&mut self, data: &Value) {
        self.0 = data
            .as_array()
            .into_iter()
            .flatten()
            .take(PER_TAB)
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
    }
}

fn digest(scope: Key, id: &str) -> Key {
    Sha256::new()
        .chain_update(scope)
        .chain_update(id.as_bytes())
        .finalize()
        .into()
}

impl App {
    fn graph_scope(&self) -> Option<Key> {
        if self.demo && self.logged_in {
            return Some(digest([0; 32], &format!("demo/{}", self.tour.slot)));
        }
        let key = self.campaign_key(s(&self.selected, "campaign_id"))?;
        Some(digest([0; 32], &key))
    }

    pub(super) fn store_graph_bookmarks(&mut self) {
        let Some(scope) = self.graph_scope() else {
            return;
        };
        let list = &mut self.graph_bookmarks.0;
        list.retain(|b| b.scope != scope);
        list.splice(
            ..0,
            self.knowledge
                .saved
                .iter()
                .map(|(id, filter, offset)| Bookmark {
                    scope,
                    centre: digest(scope, id),
                    filter: *filter,
                    offset: *offset,
                }),
        );
        list.truncate(PER_TAB);
        self.effect(json!({"kind":"graph-bookmarks","list":self.graph_bookmarks.0}));
    }

    pub(super) fn remember_graph_position(&mut self) {
        let Some(scope) = self.graph_scope() else {
            return;
        };
        let k = &self.knowledge;
        if k.center.is_empty() {
            return;
        }
        let list = &mut self.graph_bookmarks.1;
        list.retain(|p| p.scope != scope);
        list.insert(
            0,
            Position {
                scope,
                centre: digest(scope, &k.center),
                list: k.list_mode,
                diagram: k.explore_diagram,
            },
        );
        list.truncate(32);
        self.effect(json!({"kind":"graph-positions","list":self.graph_bookmarks.1}));
    }

    pub(super) fn resolve_graph_bookmarks(&mut self) {
        let Some(scope) = self.graph_scope() else {
            return;
        };
        // A saved centre is a hint only. Resolve it against newly granted items.
        if self.knowledge.center.is_empty()
            && let Some(position) = self.graph_bookmarks.1.iter().find(|p| p.scope == scope)
        {
            self.knowledge.list_mode = position.list;
            self.knowledge.explore_diagram = !position.list && position.diagram;
            if let Some(id) = self
                .items
                .iter()
                .filter_map(|v| v["id"].as_str())
                .find(|id| digest(scope, id) == position.centre)
            {
                id.clone_into(&mut self.knowledge.center);
            }
        }
        let typed = graph::has_typed_links(&self.items);
        if !typed {
            self.knowledge.filter.view.relation = None;
        }
        let saved = &mut self.knowledge.saved;
        saved.clear();
        let mut matching = self
            .graph_bookmarks
            .0
            .iter()
            .filter(|b| b.scope == scope)
            .peekable();
        if matching.peek().is_none() {
            return;
        }
        let allowed: HashMap<_, _> = self
            .items
            .iter()
            .map(|item| s(item, "id"))
            .filter(|id| !id.is_empty())
            .map(|id| (digest(scope, id), id))
            .collect();
        for b in matching.take(PER_CAMPAIGN) {
            if let Some(id) = allowed.get(&b.centre) {
                let filter = b.filter.bookmark(typed);
                let limit = filter.view.limit();
                let offset = b.offset.min(self.items.len().saturating_sub(1)) / limit * limit;
                let visit = ((*id).to_owned(), filter, offset);
                if !saved.contains(&visit) {
                    saved.push(visit);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> App {
        let mut app = App {
            logged_in: true,
            workspace: json!({"id":"workspace-17","user_id":"account-08"}),
            selected: json!({"campaign_id":"campaign-11"}),
            items: vec![
                json!({"id":"first","title":"One"}),
                json!({"id":"entry-47","title":"Two seas"}),
            ],
            tab: "Graph".into(),
            ..App::default()
        };
        app.graph_start();
        app
    }

    #[test]
    fn position_survives_reload_without_ids_or_revealing_hidden_nodes() {
        let mut app = sample();
        app.knowledge_action("k:node:entry-47", "");
        app.knowledge_action("k:list", "");
        let state = &app.effects.last().expect("saved")["list"];
        assert!(!state.to_string().contains("entry-47"));
        let mut fresh = sample();
        fresh.graph_bookmarks.load_positions(state);
        fresh.knowledge = Knowledge::default();
        fresh.graph_start();
        assert!(fresh.knowledge.list_mode);
        assert_eq!(fresh.knowledge.center, "entry-47");
        fresh.items.pop();
        fresh.knowledge = Knowledge::default();
        fresh.graph_start();
        assert_eq!(fresh.knowledge.center, "first");
        fresh.workspace["user_id"] = json!("another");
        fresh.knowledge = Knowledge::default();
        fresh.graph_start();
        assert!(!fresh.knowledge.list_mode);
    }

    #[test]
    fn only_visible_bookmarks_restore_on_a_fresh_campaign_catalogue() {
        let mut app = sample();
        app.knowledge_action("k:layers", "");
        app.knowledge_action("k:in", "");
        app.knowledge_action("k:zoom-in", "");
        app.set("k:query", "Two seas");
        let visible = app.knowledge_view();
        assert!(format!("{visible:?}").contains("k:save:entry-47"));
        app.knowledge_action("k:save:entry-47", "");
        let list = &app.effects[0]["list"];
        for value in [
            "Two seas",
            "entry-47",
            "account-08",
            "workspace-17",
            "campaign-11",
        ] {
            assert!(!list.to_string().contains(value));
        }
        let mut fresh = sample();
        fresh.graph_bookmarks.load(list);
        fresh.graph_start();
        fresh.knowledge_action("k:saved:0", "");
        assert_eq!(fresh.knowledge.center, "entry-47");
        assert_eq!(fresh.knowledge.filter, app.knowledge.filter);
        fresh.items[1]["title"] = json!("Nine seas");
        fresh.graph_start();
        assert!(!format!("{:?}", fresh.knowledge_view()).contains("Two seas"));
        fresh.items.pop();
        fresh.graph_start();
        fresh.knowledge_action("k:saved:0", "");
        assert_eq!(fresh.knowledge.center, "first");
        assert!(fresh.knowledge.saved.is_empty());
        for field in ["user_id", "id", "campaign_id"] {
            let mut other = sample();
            other.graph_bookmarks.load(list);
            if field == "campaign_id" {
                other.selected[field] = json!("another");
            } else {
                other.workspace[field] = json!("another");
            }
            other.graph_start();
            assert!(other.knowledge.saved.is_empty());
        }
    }

    #[test]
    fn forgotten_views_do_not_return_and_the_demo_expires() {
        let mut app = sample();
        app.demo = true;
        app.knowledge_action("k:save:first", "");
        app.knowledge_action("k:save:first", "");
        app.graph_start();
        assert_eq!(app.knowledge.saved.len(), 1);
        app.tour.slot += 1;
        app.graph_start();
        assert!(app.knowledge.saved.is_empty());
        app.knowledge_action("k:save:entry-47", "");
        app.knowledge_action("k:forget:0", "");
        app.graph_start();
        assert!(app.knowledge.saved.is_empty());
        assert_eq!(app.items.len(), 2);
    }
}
