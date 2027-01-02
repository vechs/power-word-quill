//! Closed presentation vocabulary for plugin pages. Hosts bind fields to
//! local input handles. No HTML, endpoint, command or executable comes from a page.
pub mod offers;
mod schema;
use crate::{Glyph, usage::AccountUsage};
mod entry;
pub use entry::Entry;
pub use schema::{Binding as Section, Presentation, Slot, expand_pages};
use serde_json::{Value, json};

impl Section {
    /// Stable position in the account projection, independent of page order.
    pub fn metric_index(self) -> Option<usize> {
        match self {
            Self::Storage => Some(0),
            Self::Campaigns => Some(1),
            Self::Intelligence => Some(2),
            Self::Budget => Some(3),
            _ => None,
        }
    }
}

fn glyph(name: &str) -> Option<Glyph> {
    if !schema::icon(name) {
        return None;
    }
    match name {
        "spark" => Some(Glyph::Spark),
        "credit-card" => Some(Glyph::Cloud),
        "receipt" => Some(Glyph::Checklist),
        "book" => Some(Glyph::Book),
        _ => None,
    }
}

/// Safe controls understood by every account editor.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// One true or false value.
    Toggle,
    /// One of the supplied choices.
    Select(Vec<String>),
    /// Plain single-line input, never a credential field.
    Text,
}

/// A single validated control.
#[derive(Clone, PartialEq)]
pub struct Control {
    key: String,
    /// Plain display label.
    pub label: String,
    /// Host-specific input follows this shared kind.
    pub kind: Kind,
    /// Initial draft text. Toggle values use true or false.
    pub initial: String,
}

/// Only the browser's existing authenticated account workflow can start checkout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    /// Read-only information.
    Information,
    /// Account-specific plugin values.
    Form,
    /// Existing account plan and usage view.
    Plan,
    /// Current campaign, read-only apart from host navigation.
    Dashboard,
}

/// An approved display contribution. The server still authorises each write.
#[derive(Clone, PartialEq)]
pub struct Page {
    plugin: String,
    id: String,
    version: String,
    revision: u64,
    /// Show the origin next to the title.
    pub publisher: String,
    /// Use as plain text only.
    pub title: String,
    /// Optional body.
    pub text: String,
    /// Fixed host component.
    pub component: Component,
    /// Requested host surface.
    pub presentation: Presentation,
    /// Optional shortcuts in existing menus.
    pub navigation: Vec<Slot>,
    /// Local, bundled image.
    pub icon: Glyph,
    /// Ordered editable fields.
    pub controls: Vec<Control>,
    /// Short navigation label, when supplied.
    pub tab: Option<String>,
    /// Validated bindings in declared order.
    pub sections: Vec<Section>,
    descriptions: Vec<schema::Section>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Control").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Page").finish_non_exhaustive()
    }
}
fn safe(s: &str, limit: usize) -> bool {
    s.chars().count() <= limit
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn label(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty() && safe(s, 64))
}

fn identifier(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 48
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

impl Control {
    fn parse(item: &Value, values: &Value) -> Option<Self> {
        let key = identifier(&item["key"])?;
        let current = values.get(key);
        let (kind, initial) = match item["type"].as_str()? {
            "toggle" => (
                Kind::Toggle,
                current.map_or(Some(false), Value::as_bool)?.to_string(),
            ),
            "text" => (
                Kind::Text,
                current.map_or(Some(""), Value::as_str)?.to_owned(),
            ),
            "select" => {
                let raw = item["options"].as_array()?;
                if !(1..=16).contains(&raw.len()) {
                    return None;
                }
                let mut options = Vec::new();
                for option in raw {
                    let text = label(option)?.to_owned();
                    if options.contains(&text) {
                        return None;
                    }
                    options.push(text);
                }
                let choice = current
                    .map_or(Some(options[0].as_str()), Value::as_str)?
                    .to_owned();
                (Kind::Select(options), choice)
            }
            _ => return None,
        };
        let control = Self {
            key: key.into(),
            label: label(&item["label"])?.into(),
            kind,
            initial,
        };
        control.encode(&control.initial)?;
        Some(control)
    }

    fn encode(&self, input: &str) -> Option<Value> {
        match &self.kind {
            Kind::Toggle => Some(Value::Bool(input.parse().ok()?)),
            Kind::Text if safe(input, 256) => Some(json!(input)),
            Kind::Select(options) if options.iter().any(|s| s == input) => Some(json!(input)),
            _ => None,
        }
    }
}

/// Check a local definition before supplying any device values.
pub fn valid_local_page(item: &Value) -> bool {
    let Some(fields) = item.as_object() else {
        return false;
    };
    if fields.keys().any(|k| {
        !matches!(
            k.as_str(),
            "id" | "title"
                | "location"
                | "component"
                | "icon"
                | "text"
                | "tab"
                | "presentation"
                | "navigation"
                | "controls"
        )
    }) || ["text", "icon", "tab"]
        .iter()
        .any(|k| fields.get(*k).is_some_and(|v| !v.is_string()))
    {
        return false;
    }
    let mut page = item.clone();
    match item["component"].as_str() {
        Some("information")
            if !fields.contains_key("controls")
                && item["text"].as_str().is_some_and(|s| schema::label(s, 512)) => {}
        Some("form") => {
            let Some(controls) = item["controls"].as_array() else {
                return false;
            };
            if !controls.iter().all(|c| {
                c.as_object().is_some_and(|obj| {
                    obj.keys().all(|k| {
                        matches!(k.as_str(), "key" | "label" | "type")
                            || (k == "options" && c["type"] == "select")
                    })
                })
            }) {
                return false;
            }
            page["revision"] = json!(0);
        }
        _ => return false,
    }
    Page::parse(
        &json!({"id":"local","name":"Local","version":"1"}),
        &page,
        "account",
    )
    .is_some()
}

impl Page {
    /// Short plain label for menus.
    pub fn link_title(&self) -> &str {
        self.tab.as_deref().unwrap_or(&self.title)
    }

    /// Check placement after the host has authorised this page.
    pub fn contributes(&self, slot: Slot) -> bool {
        self.navigation.contains(&slot)
    }

    /// Return only the current plan label for this exact dashboard.
    pub fn plan_tier<'a>(&self, data: &'a Value) -> Option<&'a str> {
        if account_plan(data).as_ref() != Some(self) {
            return None;
        }
        data["tier"].as_str()
    }

    /// Whether this occupies the unique account subscription slot.
    pub fn is_plan(&self) -> bool {
        self.component == Component::Plan
    }

    fn description(&self, section: Section) -> Option<&schema::Section> {
        self.descriptions
            .get(self.sections.iter().position(|v| *v == section)?)
    }

    /// Optional publisher-provided plain text, with host fallback.
    pub fn section_title(&self, section: Section) -> Option<&str> {
        self.description(section)?.title.as_deref()
    }

    /// Optional icon from the bundled catalogue.
    pub fn section_icon(&self, section: Section) -> Option<Glyph> {
        glyph(self.description(section)?.icon.as_deref()?)
    }

    /// Omitted meters and their auxiliary details stay hidden on every host.
    pub fn project_usage(&self, data: &Value) -> AccountUsage {
        let mut usage = AccountUsage::project(data);
        let mut metrics = usage.metrics.into_iter().map(Some).collect::<Vec<_>>();
        usage.metrics = self
            .sections
            .iter()
            .filter_map(|s| metrics.get_mut(s.metric_index()?)?.take())
            .collect();
        if !self.sections.contains(&Section::Storage) {
            usage.breakdown.clear();
        }
        if !self.sections.contains(&Section::Intelligence)
            && !self.sections.contains(&Section::Budget)
        {
            usage.resets_at = None;
        }
        usage
    }

    fn parse(plugin: &Value, item: &Value, location: &str) -> Option<Self> {
        if item["location"] != location {
            return None;
        }
        let presentation = item
            .get("presentation")
            .map(serde::Deserialize::deserialize)
            .transpose()
            .ok()?
            .unwrap_or_default();
        let navigation: Vec<Slot> = item
            .get("navigation")
            .map(serde::Deserialize::deserialize)
            .transpose()
            .ok()?
            .unwrap_or_default();
        if !schema::valid_slots(&navigation) {
            return None;
        }
        let account = location == "account";
        let mut descriptions = Vec::new();
        let mut sections = Vec::new();
        let component = match item["component"].as_str()? {
            "form" if account => Component::Form,
            "information" => Component::Information,
            "dashboard" => {
                let raw = item["sections"].as_array().filter(|v| v.len() <= 12)?;
                descriptions = raw
                    .iter()
                    .map(|s| serde_json::from_value(s.clone()))
                    .collect::<Result<_, _>>()
                    .ok()?;
                if !schema::dashboard(location, account, &descriptions) {
                    return None;
                }
                sections = descriptions
                    .iter()
                    .map(schema::binding)
                    .collect::<Option<_>>()?;
                if account {
                    Component::Plan
                } else {
                    Component::Dashboard
                }
            }
            "plan-comparison" | "subscription-manager" if account => {
                sections = vec![
                    Section::Summary,
                    Section::Storage,
                    Section::Campaigns,
                    Section::Intelligence,
                    Section::Budget,
                    Section::Offers,
                    Section::Manage,
                    Section::Compare,
                ];
                Component::Plan
            }
            _ => return None,
        };
        let icon = glyph(item["icon"].as_str().unwrap_or("book"))?;
        let tab = if item["tab"].is_null() {
            None
        } else {
            Some(
                item["tab"]
                    .as_str()
                    .filter(|t| schema::label(t, 32))?
                    .to_owned(),
            )
        };
        let text = item["text"].as_str().unwrap_or_default();
        if !safe(text, 512) {
            return None;
        }
        let mut controls = Vec::new();
        let mut revision = 0;
        if component == Component::Form {
            revision = item["revision"].as_u64()?;
            let raw = item["controls"].as_array()?;
            if !(1..=8).contains(&raw.len()) {
                return None;
            }
            for c in raw {
                let control = Control::parse(c, &item["values"])?;
                if controls.iter().any(|old: &Control| old.key == control.key) {
                    return None;
                }
                controls.push(control);
            }
        }
        Some(Self {
            presentation,
            navigation,
            plugin: identifier(&plugin["id"])?.into(),
            id: identifier(&item["id"])?.into(),
            version: label(&plugin["version"])?.into(),
            revision,
            tab,
            sections,
            descriptions,
            publisher: label(&plugin["name"])?.into(),
            title: label(&item["title"])?.into(),
            component,
            icon,
            text: text.into(),
            controls,
        })
    }

    /// Apply a confirmed acknowledgement to the original projection only.
    /// Other edits in the open account dialog remain untouched.
    pub fn acknowledge(&self, plugins: &mut Value, draft: &[String]) -> bool {
        let Some(payload) = self.submission(draft) else {
            return false;
        };
        let Some(next) = self.revision.checked_add(1) else {
            return false;
        };
        for plugin in plugins.as_array_mut().into_iter().flatten() {
            if plugin["id"] != self.plugin || plugin["version"] != self.version {
                continue;
            }
            for page in plugin["pages"].as_array_mut().into_iter().flatten() {
                if page["id"] == self.id && page["revision"] == self.revision {
                    page["revision"] = json!(next);
                    page["values"] = payload["values"].clone();
                    return true;
                }
            }
        }
        false
    }

    /// Build a relative API path exclusively from validated identifiers.
    pub fn path(&self) -> String {
        format!("plugins/{}/pages/{}", self.plugin, self.id)
    }

    /// Match a capabilities page with its account projection across user edits.
    /// Saves must still check the original revision.
    pub fn discovery_key(&self) -> String {
        format!("{}@0:{}", self.path(), self.version)
    }

    /// Compare the original form against refreshed snapshots. Keep this local
    /// to the draft, separate from the API path and browser history.
    pub fn draft_key(&self) -> String {
        format!("{}@{}:{}", self.path(), self.revision, self.version)
    }

    /// Include all fields, the exact plugin definition and the user's original revision.
    /// Unsupported values and partial submissions cannot produce a request.
    pub fn submission(&self, draft: &[String]) -> Option<Value> {
        if self.component != Component::Form || draft.len() != self.controls.len() {
            return None;
        }
        let mut values = json!({});
        for (control, value) in self.controls.iter().zip(draft) {
            values[&control.key] = control.encode(value)?;
        }
        Some(json!({"revision":self.revision,"version":self.version,"values":values}))
    }
}

/// Project a server's optional plugins array. Skip unsupported contributions
/// independently so an upgrade cannot hide unrelated settings.
pub fn account_pages(plugins: &Value) -> Vec<Page> {
    pages_at(plugins, "account")
}

/// Read-only contributions for members of the current workspace.
pub fn workspace_pages(plugins: &Value) -> Vec<Page> {
    pages_at(plugins, "workspace")
}

/// Campaign pages operate only on the host's current authorised selection.
pub fn campaign_pages(plugins: &Value) -> Vec<Page> {
    pages_at(plugins, "campaign")
}

/// Validate an offer or current tier handle before dispatch.
pub fn tier_id(name: &str) -> bool {
    name.len() <= 32
        && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

/// Resolve a subscription slot against the current capabilities snapshot.
pub fn account_plan(data: &Value) -> Option<Page> {
    if data.get("plugins").is_some_and(|v| !v.is_array()) {
        return None;
    }
    plan_page(
        &data["plugins"],
        data["version"] == 1
            && data["deployment"] == "managed"
            && data["capabilities"]["billing"] == true
            && data["tier"].as_str().is_some_and(tier_id),
    )
}

/// A supplied inventory is authoritative, even when empty. Older managed
/// servers without an inventory retain a single compatibility contribution.
pub fn plan_page(plugins: &Value, managed_billing: bool) -> Option<Page> {
    if !managed_billing {
        return None;
    }
    if plugins.is_null() {
        return Page::parse(
            &json!({"id":"builtin","name":"PWQ","version":"1"}),
            &json!({"id":"plans","title":"Plan and usage","tab":"Plan","icon":"credit-card","component":"plan-comparison","location":"account"}),
            "account",
        );
    }
    let mut plans = account_pages(plugins).into_iter().filter(Page::is_plan);
    let page = plans.next()?;
    plans.next().is_none().then_some(page)
}

fn pages_at(plugins: &Value, location: &str) -> Vec<Page> {
    let mut pages = Vec::new();
    for plugin in plugins.as_array().into_iter().flatten().take(33) {
        for item in plugin["pages"].as_array().into_iter().flatten().take(16) {
            if let Some(page) = Page::parse(plugin, item, location)
                && !pages
                    .iter()
                    .any(|p: &Page| p.id == page.id && p.plugin == page.plugin)
            {
                pages.push(page);
            }
        }
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_reuse_components_and_protect_host_bindings() -> Result<(), &'static str> {
        let mut ui = json!({
            "components":{
              "options":{"type":"select","options":["Blue","Red"]},
              "settings":{"component":"form","location":"account","icon":"book"},
              "meter":{"component":"usage-meter","source":"campaign.sessions","format":"count"}
            },
            "pages":[
                {"extends":"settings","id":"test","title":"Settings","presentation":"modal","navigation":["account-menu","navbar"],
                 "controls":[{"extends":"options","key":"ink","label":"Ink"},{"extends":"options","key":"paper","label":"Paper"}]},
                {"component":"dashboard","location":"campaign","id":"table","title":"Table","sections":[{"extends":"meter","title":"Games"}]}
            ]
        });
        let mut pages = expand_pages(&ui).ok_or("Expansion failed")?;
        assert!(valid_local_page(&pages[0]));
        assert!(!valid_local_page(&pages[1]));
        pages[0]["revision"] = json!(1);
        let plugins = json!([{"id":"example","name":"Example","version":"1","pages":pages}]);
        let page = account_pages(&plugins).pop().ok_or("Missing form")?;
        assert!(page.contributes(Slot::Navbar));
        assert_eq!(page.presentation, Presentation::Modal);
        assert_eq!(
            campaign_pages(&plugins)[0].sections,
            [Section::SessionCount]
        );
        for invalid in [json!(["navbar", "navbar"]), json!(["foreign"]), Value::Null] {
            let mut bad = plugins.clone();
            bad[0]["pages"][0]["navigation"] = invalid;
            assert!(account_pages(&bad).is_empty());
        }
        ui["pages"][1]["sections"][0]["source"] = json!("account.campaigns");
        assert!(expand_pages(&ui).is_none());
        ui["components"]["options"]["extends"] = json!("options");
        assert!(expand_pages(&ui).is_none());
        Ok(())
    }

    #[test]
    fn dashboard_filters_orders_and_revokes() -> Result<(), &'static str> {
        let mut data = json!({"version":1,"deployment":"managed","capabilities":{"billing":true},"tier":"Test"});
        assert!(account_plan(&data).is_some());
        let page = json!({"location":"account","id":"billing","title":"Billing","component":"dashboard",
          "sections":[{"component":"usage-meter","source":"account.budget","format":"currency","title":"Budget"},
                      {"component":"usage-meter","source":"account.storage","format":"bytes"}]});
        data["plugins"] = json!([{"id":"fixture","name":"Fixture","version":"1","pages":[page]}]);
        let Some(plan) = account_plan(&data) else {
            return Err("missing declared page");
        };
        assert_eq!(plan.section_title(Section::Budget), Some("Budget"));
        assert_eq!(
            plan.project_usage(&data)
                .metrics
                .iter()
                .map(|(k, _)| *k)
                .collect::<Vec<_>>(),
            ["Monthly AI budget", "Storage"]
        );
        assert!(workspace_pages(&data["plugins"]).is_empty());
        data["plugins"][0]["pages"][0]["sections"][1]["format"] = json!("count");
        assert!(account_plan(&data).is_none());
        data["plugins"] = json!([]);
        assert!(plan.plan_tier(&data).is_none());
        assert!(account_plan(&data).is_none());
        Ok(())
    }

    fn fixture() -> Value {
        json!([{"id":"test","version":"1.2.3","name":"Test","pages":[{
            "id":"reading","title":"Reader","icon":"book","component":"form","location":"account",
            "revision":7,"controls":[{"type":"toggle","key":"compact","label":"Compact"},
            {"type":"select","key":"layout","label":"Layout","options":["List","Grid"]},
            {"type":"text","key":"title","label":"Title"}],"values":{"compact":true}
        }]}])
    }
    #[test]
    fn submits_only_declared_valid_values() {
        let pages = account_pages(&fixture());
        let page = &pages[0];
        assert_eq!(page.path(), "plugins/test/pages/reading");
        let mut values = page
            .controls
            .iter()
            .map(|c| c.initial.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            page.submission(&values),
            Some(
                json!({"version":"1.2.3","revision":7,"values":{"compact":true,"layout":"List","title":""}})
            )
        );
        values[1] = "Gone".into();
        assert!(page.submission(&values).is_none());
        assert!(page.submission(&values[..1]).is_none());
    }
    #[test]
    fn ignores_untrusted_routes_and_foreign_controls() {
        let mut payload = fixture();
        for field in ["id", "component", "icon", "location", "revision"] {
            payload[0]["pages"][0][field] = json!("../secrets");
            assert!(account_pages(&payload).is_empty());
            payload = fixture();
        }
        payload[0]["pages"][0]["controls"][0]["type"] = json!("script");
        assert!(account_pages(&payload).is_empty());
        assert!(account_pages(&Value::Null).is_empty());
    }
}
