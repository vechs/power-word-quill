//! Operator configuration and plugin-supplied declarations have separate trust boundaries.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
};

#[path = "../../../quill_design/src/plugins/schema.rs"]
mod schema;
pub(super) use schema::Binding;
use schema::label;

type Check<T> = Result<T, &'static str>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    directory: PathBuf,
    #[serde(default)]
    providers: Providers,
    installed: Vec<Install>,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Providers {
    entitlements: Option<String>,
    billing: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    id: String,
    manifest: PathBuf,
    enabled: bool,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    grants: Vec<String>,
    service: Option<Connection>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connection {
    endpoint: String,
    credentials_file: PathBuf,
    verification_file: Option<PathBuf>,
    backup_credentials_file: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Declaration {
    api_version: String,
    kind: String,
    metadata: Metadata,
    runtime: Runtime,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    subscriptions: Vec<String>,
    #[serde(default)]
    provides: Vec<String>,
    #[serde(default)]
    ui: Ui,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    id: String,
    name: String,
    version: String,
    publisher: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Runtime {
    #[serde(rename = "type")]
    kind: String,
    module: Option<PathBuf>,
}
#[derive(Deserialize, Default)]
#[serde(try_from = "serde_json::Value")]
struct Ui {
    pages: Vec<Page>,
}

impl TryFrom<serde_json::Value> for Ui {
    type Error = &'static str;
    fn try_from(raw: serde_json::Value) -> Result<Self, Self::Error> {
        let pages = schema::expand_pages(&raw)
            .ok_or("Invalid component definition")?
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<_, _>>()
            .map_err(|_| "Invalid plugin page")?;
        Ok(Self { pages })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    pub id: String,
    title: String,
    location: String,
    icon: String,
    component: String,
    #[serde(default, skip_serializing_if = "inline")]
    presentation: schema::Presentation,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    navigation: Vec<schema::Slot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tab: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sections: Vec<schema::Section>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    controls: Vec<Control>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Control {
    #[serde(rename = "type")]
    kind: String,
    key: String,
    label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    options: Vec<String>,
}

fn inline(p: &schema::Presentation) -> bool {
    *p == schema::Presentation::Inline
}

fn slug(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn unique<'a>(it: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = BTreeSet::new();
    it.into_iter().all(|s| seen.insert(s))
}
impl Page {
    fn valid(&self, billing: bool) -> bool {
        matches!(self.location.as_str(), "account" | "workspace" | "campaign")
            && schema::valid_slots(&self.navigation)
            && slug(&self.id)
            && label(&self.title, 64)
            && schema::icon(&self.icon)
            && self.tab.as_ref().is_none_or(|s| label(s, 32))
            && (self.component == "dashboard" || self.sections.is_empty())
            && self.text.as_ref().is_none_or(|s| label(s, 512))
            && match self.component.as_str() {
                "dashboard" => {
                    self.controls.is_empty()
                        && schema::dashboard(&self.location, billing, &self.sections)
                }
                "form" => {
                    self.location == "account"
                        && (1..=8).contains(&self.controls.len())
                        && unique(self.controls.iter().map(|v| v.key.as_str()))
                        && self.controls.iter().all(|c| {
                            slug(&c.key)
                                && label(&c.label, 64)
                                && match c.kind.as_str() {
                                    "toggle" | "text" => c.options.is_empty(),
                                    "select" => {
                                        (1..=16).contains(&c.options.len())
                                            && unique(c.options.iter().map(String::as_str))
                                            && c.options.iter().all(|s| label(s, 64))
                                    }
                                    _ => false,
                                }
                        })
                }
                "information" => self.controls.is_empty() && self.text.is_some(),
                "plan-comparison" | "subscription-manager" => {
                    billing && self.location == "account" && self.controls.is_empty()
                }
                _ => false,
            }
    }
    pub(super) fn billing(&self) -> bool {
        self.location == "account"
            && matches!(
                self.component.as_str(),
                "dashboard" | "plan-comparison" | "subscription-manager"
            )
    }

    pub(super) fn supports(&self, binding: Binding) -> bool {
        self.billing()
            && match self.component.as_str() {
                "plan-comparison" => matches!(binding, Binding::Offers | Binding::Manage),
                "subscription-manager" => binding == Binding::Manage,
                _ => self
                    .sections
                    .iter()
                    .any(|s| schema::binding(s) == Some(binding)),
            }
    }

    pub(super) fn accepts(&self, values: &Value) -> bool {
        self.component == "form"
            && values.as_object().is_some_and(|v| {
                v.len() == self.controls.len()
                    && self.controls.iter().all(|c| match c.kind.as_str() {
                        "toggle" => values[&c.key].is_boolean(),
                        "select" => values[&c.key]
                            .as_str()
                            .is_some_and(|v| c.options.iter().any(|s| s == v)),
                        "text" => values[&c.key].as_str().is_some_and(|s| {
                            s.chars().count() <= 256 && !s.chars().any(char::is_control)
                        }),
                        _ => false,
                    })
            })
    }
}
fn file(path: &Path, limit: u64) -> Check<Vec<u8>> {
    // Operator-supplied registry and credential paths may be projected ConfigMap
    // or Secret symlinks. Package paths have already been confined by child().
    if !path.is_file() {
        return Err("Expected a plugin file");
    }
    let f = std::fs::File::open(path).map_err(|_| "Cannot read plugin file")?;
    if !f.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("Expected a plugin file");
    }
    let mut bytes = Vec::new();
    f.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read plugin file")?;
    if bytes.len() as u64 > limit {
        return Err("Plugin file too large");
    }
    Ok(bytes)
}
fn child(root: &Path, p: &Path) -> Check<PathBuf> {
    // Resolve an in-tree ..data link, but never allow traversal in a supplied
    // relative name or a symlink target outside the approved directory.
    if p.components().any(|part| {
        !matches!(
            part,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    }) {
        return Err("Plugin path outside allowed directory");
    }
    let path = root
        .join(p)
        .canonicalize()
        .map_err(|_| "Missing plugin file")?;
    if !path.starts_with(root) {
        return Err("Plugin path outside allowed directory");
    }
    Ok(path)
}
fn decode<T: serde::de::DeserializeOwned>(path: &Path) -> Check<T> {
    let bytes = file(path, 128 * 1024)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "Expected UTF-8 plugin YAML")?;
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err("Unexpected control character in plugin YAML");
    }
    serde_yaml_ng::from_str(text).map_err(|_| "Invalid plugin YAML")
}
fn service(connection: &Connection) -> Check<Service> {
    let url =
        url::Url::parse(&connection.endpoint).map_err(|_| "Invalid plugin service address")?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("Use a plugin service origin");
    }
    let read_key = |path: &Path| -> Check<String> {
        let raw = file(path, 4096)?;
        let key = std::str::from_utf8(&raw)
            .map_err(|_| "Invalid plugin credential")?
            .trim();
        if key.len() < 32 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Invalid plugin credential");
        }
        Ok(key.to_owned())
    };
    let key = read_key(&connection.credentials_file)?;
    let verification = connection
        .verification_file
        .as_deref()
        .map(read_key)
        .transpose()?;
    let backup_key = connection
        .backup_credentials_file
        .as_deref()
        .map(read_key)
        .transpose()?;
    if verification.as_ref() == Some(&key)
        || backup_key
            .as_ref()
            .is_some_and(|k| k == &key || Some(k) == verification.as_ref())
    {
        return Err("Use distinct plugin credentials");
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| "Plugin transport unavailable")?;
    Ok(Service {
        origin: url.origin().ascii_serialization(),
        key,
        verification,
        backup_key,
        client,
    })
}
pub(super) fn load() -> Check<Vec<Plugin>> {
    let Ok(path) = env::var("PWQ_PLUGIN_REGISTRY") else {
        return Ok(vec![]);
    };
    registry(Path::new(&path))
}

pub(super) fn registry(path: &Path) -> Check<Vec<Plugin>> {
    let reg: Registry = decode(path)?;
    let root = reg
        .directory
        .canonicalize()
        .map_err(|_| "Missing plugin directory")?;
    if !root.is_dir()
        || reg.installed.len() > 32
        || !unique(reg.installed.iter().map(|v| v.id.as_str()))
    {
        return Err("Invalid or repeated plugin installation");
    }
    let mut plugins = vec![];
    for entry in reg.installed.into_iter().filter(|i| i.enabled) {
        let path = child(&root, &entry.manifest)?;
        let spec: Declaration = decode(&path)?;
        let m = spec.metadata;
        let policy = reg.providers.entitlements.as_ref() == Some(&m.id);
        let billing = reg.providers.billing.as_ref() == Some(&m.id);
        let provides = |s: &str| spec.provides.iter().any(|v| v == s);
        let permitted = |s: &str| spec.permissions.iter().any(|v| v == s);
        if spec.api_version != "plugins.pwq.app/v1"
            || spec.kind != "Plugin"
            || m.id != entry.id
            || !slug(&m.id)
            || !label(&m.name, 64)
            || !label(&m.publisher, 96)
            || !label(&m.version, 48)
            || m.version.split('.').count() != 3
            || !m.version.split('.').all(|v| v.parse::<u32>().is_ok())
            || spec.permissions.iter().any(|v| {
                !entry.grants.contains(v)
                    || !matches!(
                        v.as_str(),
                        "accounts.identity.read"
                            | "relays.verify"
                            | "backups.store"
                            | "campaigns.metadata.read"
                            | "sessions.metadata.read"
                            | "input.transform"
                    )
            })
            || !unique(spec.subscriptions.iter().map(String::as_str))
            || spec.subscriptions.iter().any(|v| !match v.as_str() {
                "account.created.v1" => permitted("accounts.identity.read"),
                "campaign.created.v1" => permitted("campaigns.metadata.read"),
                "session.published.v1" => permitted("sessions.metadata.read"),
                _ => false,
            })
            || spec.provides.iter().any(|v| {
                !matches!(
                    v.as_str(),
                    "entitlements" | "billing" | "transform" | "gateway" | "backups"
                )
            })
            || policy != provides("entitlements")
            || billing != provides("billing")
            || ((billing || provides("gateway") || provides("backups")) && !policy)
            || provides("backups") != permitted("backups.store")
            || (policy && (!entry.required || !permitted("accounts.identity.read")))
            || spec.ui.pages.len() > 8
            || !unique(spec.ui.pages.iter().map(|p| p.id.as_str()))
            || spec.ui.pages.iter().any(|p| !p.valid(billing))
            || provides("transform") != permitted("input.transform")
        {
            return Err("Incompatible plugin manifest, grant or provider");
        }
        let runtime = spec.runtime.kind;
        let mut remote = None;
        let mut wasm = None;
        match (runtime.as_str(), entry.service, spec.runtime.module) {
            ("service", Some(c), None) => remote = Some(service(&c)?),
            ("wasi", None, Some(module))
                if !policy && provides("transform") && spec.subscriptions.is_empty() =>
            {
                let bytes = file(
                    &child(path.parent().ok_or("Invalid plugin path")?, &module)?,
                    2 * 1024 * 1024,
                )?;
                // This runtime accepts binary core modules only. Keep validation
                // and the import checks in the guest compiler as a second step.
                if !bytes.starts_with(b"\0asm\x01\0\0\0") {
                    return Err("Expected a binary WebAssembly plugin module");
                }
                wasm = Some(guest::compile(&bytes).map_err(|_| "Invalid WASI component")?);
            }
            ("declarative", None, None)
                if spec.provides.is_empty() && spec.permissions.is_empty() => {}
            _ => return Err("Invalid plugin runtime configuration"),
        }
        if permitted("relays.verify") != remote.as_ref().is_some_and(|s| s.verification.is_some())
            || (permitted("relays.verify") && !policy)
        {
            return Err("Invalid relay verification grant");
        }
        if provides("backups") != remote.as_ref().is_some_and(|s| s.backup_key.is_some()) {
            return Err("Invalid backup storage grant");
        }
        plugins.push(Plugin {
            id: m.id,
            name: m.name,
            version: m.version,
            runtime,
            required: entry.required,
            policy,
            billing,
            gateway: provides("gateway"),
            backups: provides("backups"),
            remote,
            wasm,
            transform: provides("transform"),
            subscriptions: spec.subscriptions,
            pages: spec.ui.pages,
        });
    }
    if reg.providers.entitlements.is_some() && !plugins.iter().any(|p| p.policy)
        || reg.providers.billing.is_some() && !plugins.iter().any(|p| p.billing)
    {
        return Err("Configured plugin provider is unavailable");
    }
    if plugins.iter().map(|p| p.pages.len()).sum::<usize>() > 32
        || plugins
            .iter()
            .map(|p| serde_json::to_vec(&p.pages).map_or(512 * 1024, |b| b.len()))
            .sum::<usize>()
            > 384 * 1024
    {
        return Err("Combined plugin pages exceed client limits");
    }
    Ok(plugins)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(page: Value, billing: bool) -> bool {
        serde_json::from_value::<Page>(page).is_ok_and(|p| p.valid(billing))
    }

    #[test]
    fn dashboards_are_strictly_scoped_and_bound() {
        let mut page = json!({
            "id":"status", "location":"account", "component":"dashboard",
            "icon":"credit-card", "title":"Usage", "tab":"Plans",
            "sections":[{"component":"summary-card","source":"account.subscription"}]
        });
        assert!(valid(page.clone(), true));
        assert!(!valid(page.clone(), false));
        for sections in [
            json!([]),
            json!([{"component":"summary-card","source":"account.subscription","url":"https://example.invalid"}]),
            json!([{"component":"action","action":"billing.compare"}]),
            json!([{"component":"action","action":"billing.manage","source":"account.subscription"}]),
            json!([{"component":"action","action":"billing.manage","icon":"other"}]),
            json!([{"component":"action","action":"billing.manage","title":"\u{202E}Here"}]),
            json!([{"component":"action","action":"billing.manage"},{"component":"action","action":"billing.manage"}]),
            json!([{"component":"action","action":"billing.checkout"}]),
            json!([{"component":"usage-meter","source":"account.storage","format":"currency"}]),
            json!([{"component":"usage-meter","source":"account.unknown","format":"count"}]),
            json!([{"component":"usage-meter","source":"campaign.sessions","format":"count"}]),
        ] {
            page["sections"] = sections;
            assert!(!valid(page.clone(), true));
        }
        page["location"] = json!("campaign");
        assert!(valid(page.clone(), false));
        page["location"] = json!("workspace");
        assert!(!valid(page.clone(), false));
        page["sections"] = json!([
            {"component":"summary-card","source":"workspace.overview"},
            {"component":"usage-meter","source":"workspace.campaigns","format":"count"}
        ]);
        assert!(valid(page.clone(), false));
        page["sections"] = json!([{"component":"action","action":"billing.manage"}]);
        assert!(!valid(page.clone(), true));
        page["component"] = json!("information");
        page["text"] = json!("Plain text");
        assert!(!valid(page.clone(), true));
        page["sections"] = json!([]);
        assert!(valid(page.clone(), false));
        page["component"] = json!("form");
        page["controls"] = json!([{"key":"yes","type":"toggle","label":"Enable"}]);
        assert!(!valid(page, true));
    }
}
