//! Closed presentation vocabulary for account plugins. Hosts bind fields to
//! local input handles. No HTML, endpoint, command or executable comes from a page.
use crate::Glyph;
use serde_json::{Value, json};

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
    /// Local, bundled image.
    pub icon: Glyph,
    /// Ordered editable fields.
    pub controls: Vec<Control>,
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

impl Page {
    fn parse(plugin: &Value, item: &Value) -> Option<Self> {
        if item["location"] != "account" {
            return None;
        }
        let component = match item["component"].as_str()? {
            "form" => Component::Form,
            "information" => Component::Information,
            "plan-comparison" | "subscription-manager" => Component::Plan,
            _ => return None,
        };
        let icon = match item["icon"].as_str().unwrap_or("book") {
            "spark" => Glyph::Spark,
            "credit-card" => Glyph::Cloud,
            "receipt" => Glyph::Checklist,
            "book" => Glyph::Book,
            _ => return None,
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
            plugin: identifier(&plugin["id"])?.into(),
            id: identifier(&item["id"])?.into(),
            version: label(&plugin["version"])?.into(),
            revision,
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
    let mut pages = Vec::new();
    for plugin in plugins.as_array().into_iter().flatten().take(32) {
        for item in plugin["pages"].as_array().into_iter().flatten().take(16) {
            if let Some(page) = Page::parse(plugin, item)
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
