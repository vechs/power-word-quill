//! Portable application state and intent handling for PWQ Server and the tour.
//! UI hosts supply platform effects. Models do not depend on a browser or GPUI.
use serde_json::{Value, json};
use std::collections::HashMap;
mod accounts;
mod collections;
mod connection;
mod history;
mod knowledge;
mod native_wizard;
mod notebook;
pub use native_wizard::NativeWizard;
mod runtime;
mod sessions;
mod shell;
mod tour;
pub use runtime::Controller;
mod view;
use view::*;
pub use view::{Choice, Node};
fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

#[derive(Default)]
pub(crate) struct App {
    labels: Value,
    accounts: accounts::State,
    collections: collections::Library,
    notebook: notebook::State,
    sessions: sessions::State,
    offline: sessions::Offline,
    offline_index: sessions::OfflineIndex,
    tour: tour::Tour,
    now: String,
    drawer: bool,
    compact: bool,
    connection: connection::Connection,
    editor_available: bool,
    generation: u64,
    route_scope: u32,
    initial_route: String,
    form_epoch: u64,
    demo: bool,
    knowledge: knowledge::Knowledge,
    graph_bookmarks: knowledge::Bookmarks,
    logged_in: bool,
    tab: String,
    profile: Value,
    zoom: accounts::preferences::DeviceZoom,
    workspace: Value,
    catalog: Value,
    selected: Value,
    transcript: Value,
    items: Vec<Value>,
    notice: String,
    modal: String,
    fields: HashMap<String, String>,
    effects: Vec<Value>,
}
impl App {
    // Compose mixed labels at presentation time from static message keys.
    // User content and wire values must never become catalogue lookups.
    fn message(&self, key: &'static str) -> &str {
        self.labels[key].as_str().unwrap_or(key)
    }

    fn message_with(&self, key: &'static str, args: &[&dyn std::fmt::Display]) -> String {
        use quill_design::messages::interpolate;
        interpolate(self.message(key), &[], args)
            .or_else(|| interpolate(key, &[], args))
            .unwrap_or_else(|| key.to_owned())
    }

    fn get(&self, key: &str) -> &str {
        self.fields.get(key).map_or("", String::as_str)
    }
    #[expect(
        clippy::needless_pass_by_value,
        reason = "Draft setters accept booleans, integers and strings uniformly"
    )]
    fn set(&mut self, key: &str, value: impl ToString) {
        self.fields.insert(key.to_owned(), value.to_string());
    }
    fn open(&mut self, modal: &str) {
        if self.modal == "a:licenses" {
            self.clear_licenses();
        }
        if self.modal == "a:wizard" {
            self.stop_wizard();
        }
        if self.modal == "a:relay" {
            self.stop_relay();
        }
        self.form_epoch += 1;
        self.fields.clear();
        modal.clone_into(&mut self.modal);
        self.notice.clear();
    }
    fn close(&mut self) {
        if self.modal.starts_with("s:query") {
            self.reset_find_draft();
        }
        if self.modal.starts_with("n:") {
            self.notebook_close();
        }
        self.open("");
    }
    fn uid(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn root(&self) -> String {
        format!("/workspaces/{}", s(&self.workspace, "id"))
    }
    fn session_path(&self) -> String {
        format!("{}/sessions/{}", self.root(), s(&self.selected, "id"))
    }
    fn materials_path(&self) -> String {
        format!(
            "{}/campaigns/{}/materials",
            self.root(),
            s(&self.selected, "campaign_id")
        )
    }
    fn role(&self) -> String {
        self.campaign_role_for(s(&self.selected, "campaign_id"))
    }
    fn campaign_role_for(&self, id: &str) -> String {
        let role = self.catalog["campaign_roles"][id]
            .as_str()
            .or_else(|| self.workspace["campaign_roles"][id].as_str())
            .unwrap_or_else(|| s(&self.workspace, "role"));
        let grants = self.catalog["owned_campaigns"]
            .as_array()
            .or_else(|| self.workspace["owned_campaigns"].as_array());
        if role != "gm" && grants.is_some_and(|g| g.iter().any(|v| v == id)) {
            "owner".into()
        } else {
            role.into()
        }
    }
    fn editor(&self) -> bool {
        matches!(self.role().as_str(), "owner" | "gm" | "editor")
    }
    fn effect(&mut self, e: Value) {
        self.effects.push(e);
    }
    fn request(&mut self, tag: &str, method: &str, path: &str, body: Value) {
        let mut request = json!({"kind":"request","tag":tag,"method":method,"path":path,"generation":self.generation,"form_epoch":self.form_epoch,"workspace":self.workspace["id"]});
        request["body"] = body;
        self.effect(request);
    }
}
