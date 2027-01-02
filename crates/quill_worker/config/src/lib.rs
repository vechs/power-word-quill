//! Layered PWQ configuration. No process environment mutation or secret diagnostics.
#![forbid(unsafe_code)]
use serde_json::{Value, json};
use serde_yaml_ng::Value as Yaml;
pub use std::env::VarError;
use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    io::ErrorKind,
    sync::{OnceLock, RwLock},
};

#[derive(Clone, Copy)]
struct Field {
    scope: &'static str,
    name: &'static str,
    path: &'static str,
    kind: &'static str,
    default: &'static str,
}
fn fields() -> impl Iterator<Item = Field> {
    include_str!("settings.txt").lines().map(|line| {
        let mut parts = line.splitn(6, ' ');
        let mut next = || parts.next().expect("checked configuration registry");
        Field {
            scope: next(),
            name: next(),
            path: next(),
            kind: next(),
            default: next(),
        }
    })
}

type Values = BTreeMap<String, String>;
#[derive(Default)]
struct Snapshot {
    values: Values,
    sources: Values,
}
static ACTIVE: OnceLock<RwLock<Snapshot>> = OnceLock::new();

fn flatten(node: &Yaml, prefix: &str, out: &mut Values) -> Result<(), String> {
    let map = node.as_mapping().ok_or("Expected YAML mapping")?;
    for (key, value) in map {
        let key = key.as_str().ok_or("Invalid configuration key")?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
        {
            return Err("Invalid configuration key".into());
        }
        let path = format!("{prefix}{key}");
        if let Some(f) = fields().find(|f| {
            f.path == path
                || (f.kind.starts_with("secret") && path.strip_suffix("_file") == Some(f.path))
        }) {
            if value.is_null() {
                continue;
            }
            let val = match value {
                Yaml::String(s) => s.clone(),
                Yaml::Bool(b) => b.to_string(),
                Yaml::Number(n) => n.to_string(),
                Yaml::Sequence(seq) if f.kind == "list" => seq
                    .iter()
                    .map(|s| s.as_str().ok_or("Invalid list entry"))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(","),
                _ if f.kind.ends_with("json") && f.path == path => {
                    serde_json::to_string(value).map_err(|_| "Invalid structured setting")?
                }
                _ => return Err(format!("Invalid value for {}", f.name)),
            };
            out.insert(path, val);
        } else if fields().any(|f| f.path.starts_with(&format!("{path}."))) {
            flatten(value, &format!("{path}."), out)?;
        } else {
            return Err(format!(
                "Unknown configuration key under {}",
                prefix.trim_end_matches('.')
            ));
        }
    }
    Ok(())
}

fn normalize(f: Field, val: &str) -> Result<String, String> {
    let bad = || format!("Invalid {}", f.name);
    let valid = match f.kind {
        "bool" => {
            return match val.to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Ok("1".into()),
                "false" | "0" | "no" | "off" => Ok("0".into()),
                _ => Err(bad()),
            };
        }
        "address" => val.parse::<std::net::SocketAddr>().is_ok(),
        "secret_json" | "json" => val.is_empty() || serde_json::from_str::<Value>(val).is_ok(),
        kind if kind.contains('|') => kind.split('|').any(|item| item == val),
        kind if kind.contains(':') => {
            let (lo, hi) = kind.split_once(':').expect("registry range");
            val.parse::<u32>()
                .is_ok_and(|n| (lo.parse().expect("min")..=hi.parse().expect("max")).contains(&n))
        }
        _ => true,
    };
    if !valid {
        return Err(bad());
    }
    Ok(val.into())
}
fn load(
    scope: &str,
    config: Option<&str>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Snapshot, String> {
    let mut yaml = Values::new();
    if let Some(path) = config {
        let raw = fs::read_to_string(path).map_err(|_| "Cannot read PWQ_CONFIG_FILE")?;
        let data: Yaml =
            serde_yaml_ng::from_str(&raw).map_err(|_| "Invalid YAML in PWQ_CONFIG_FILE")?;
        if !data.is_null() {
            flatten(&data, "", &mut yaml)?;
        }
    }
    let mut snapshot = Snapshot::default();
    for f in fields().filter(|f| f.scope == scope) {
        let mut source = "default";
        let mut value = yaml.remove(f.path).inspect(|_| source = "yaml");
        if let Some(v) = lookup(f.name) {
            source = "environment";
            value = Some(v);
        }
        if f.kind.starts_with("secret") {
            let file = lookup(&format!("{}_FILE", f.name))
                .or_else(|| yaml.remove(&format!("{}_file", f.path)));
            if let Some(path) = file.filter(|p| !p.is_empty()) {
                match fs::read_to_string(path) {
                    Ok(text) if !text.trim().is_empty() => {
                        value = Some(text.trim_end_matches(['\r', '\n']).into());
                        source = "secret file";
                    }
                    Err(e)
                        if e.kind() == ErrorKind::NotFound
                            && value.as_ref().is_some_and(|v| !v.is_empty()) =>
                    {
                        source = if source == "environment" {
                            "environment fallback"
                        } else {
                            "yaml fallback"
                        };
                    }
                    _ => return Err(format!("Cannot read {}_FILE", f.name)),
                }
            }
        }
        if value.is_none() && option_env!("PWQ_SERVER_IMAGE") == Some("1") {
            value = match f.name {
                "PWQ_LISTEN" => Some("0.0.0.0:8700".into()),
                "PWQ_PORTAL_DIR" => Some("/usr/share/pwq/hybrid".into()),
                "PWQ_MEDIA_DIR" => Some("/var/lib/pwq/media".into()),
                _ => None,
            };
            if value.is_some() {
                source = "image";
            }
        }
        if let Some(v) = value {
            let val = normalize(f, &v)?;
            snapshot.values.insert(f.name.into(), val);
        }
        snapshot.sources.insert(f.name.into(), source.into());
    }
    let read = |k: &str| snapshot.values.get(k).map(String::as_str).unwrap_or("");
    if scope == "server" {
        let seconds = read("PWQ_CLUSTER_METRICS_SECONDS")
            .parse::<u32>()
            .unwrap_or(0);
        if seconds > 0 && (seconds < 15 || read("PWQ_METRICS_LISTEN").is_empty()) {
            return Err("Check PWQ_CLUSTER_METRICS_SECONDS and PWQ_METRICS_LISTEN".into());
        }
        let models = read("PWQ_MANAGED_MODELS");
        if !models.is_empty()
            && (models.split(',').count() > 24
                || models.split(',').map(str::trim).any(|m| {
                    m.is_empty()
                        || m.len() > 80
                        || !m
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
                }))
        {
            return Err("Invalid PWQ_MANAGED_MODELS".into());
        }
    }
    Ok(snapshot)
}

fn current(scope: &str) -> Result<Snapshot, String> {
    let path = match env::var("PWQ_CONFIG_FILE") {
        Ok(path) if !path.is_empty() => Some(path),
        Err(VarError::NotUnicode(_)) => return Err("Invalid PWQ_CONFIG_FILE".into()),
        _ => None,
    };
    for f in fields().filter(|f| f.scope == scope) {
        if matches!(env::var(f.name), Err(VarError::NotUnicode(_)))
            || f.kind.starts_with("secret")
                && matches!(
                    env::var(format!("{}_FILE", f.name)),
                    Err(VarError::NotUnicode(_))
                )
        {
            return Err(format!("Invalid {}", f.name));
        }
    }
    load(scope, path.as_deref(), |key| {
        // Compose expands omitted substitutions into empty strings. Keep
        // explicit empty buckets invalid so media cannot fall back to disk.
        env::var(key)
            .ok()
            .filter(|v| !v.is_empty() || key == "PWQ_S3_BUCKET" || key.starts_with("AWS_"))
    })
}

/// Load one service's settings once, before processing requests.
/// # Errors
/// Reject invalid settings and unreadable files without including their contents.
pub fn init(scope: &str) -> Result<(), String> {
    ACTIVE
        .set(RwLock::new(current(scope)?))
        .map_err(|_| "Already configured".into())
}

/// Reopen the projected file so atomic directory swaps are visible. Other
/// settings keep their startup values until the service is restarted.
/// # Errors
/// An invalid candidate leaves the active snapshot untouched.
pub fn reload() -> Result<(), String> {
    let next = current("server")?;
    let mut active = ACTIVE
        .get()
        .ok_or("Not configured")?
        .write()
        .map_err(|_| "Config lock")?;
    apply_live(&mut active, next)
}

fn apply_live(active: &mut Snapshot, next: Snapshot) -> Result<(), String> {
    let live = ["PWQ_MANAGED_MODELS", "PWQ_REQUIRE_INVITATION"];
    if fields()
        .any(|f| !live.contains(&f.name) && active.values.get(f.name) != next.values.get(f.name))
    {
        return Err("Configuration changes require restart".into());
    }
    // Only a whole validated snapshot may cross the lock. All non-live
    // values have already been checked for equality above.
    *active = next;
    Ok(())
}

/// Read an effective setting.
/// # Errors
/// Returns NotPresent if absent.
pub fn var(name: impl AsRef<str>) -> Result<String, VarError> {
    let Some(active) = ACTIVE.get() else {
        return env::var(name.as_ref());
    };
    // Writers replace an immutable snapshot as one unit. Even an
    // interrupted reload can expose only the old or new complete value.
    active
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .values
        .get(name.as_ref())
        .cloned()
        .ok_or(VarError::NotPresent)
}
/// Read a configured path or command.
pub fn var_os(name: &str) -> Option<OsString> {
    var(name).ok().map(OsString::from)
}

/// Export only public metadata, never credentials, paths, hosts or account data.
pub fn report(scope: &str) -> Value {
    let Some(active) = ACTIVE.get() else {
        return Value::Array(Vec::new());
    };
    let snapshot = active
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let rows=fields().filter(|f| f.scope==scope).map(|f|{
        let value=snapshot.values.get(f.name);
        let configured=value.is_some_and(|v|!v.is_empty());
        let visible=match f.kind {
            "bool"=>Value::Bool(value.map_or(f.default=="true",|v|v=="1")),
            kind if kind.contains(':') || kind.contains('|') => Value::String(value.map_or(f.default,String::as_str).to_owned()),
            _ if configured=>Value::String("[redacted]".into()),
            _=>Value::Null,
        };
        json!({"name":f.name,"source":snapshot.sources[f.name],"configured":configured,"value":visible})
    });
    Value::Array(rows.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_secrets_and_environment() {
        let root = tempfile::tempdir().expect("directory");
        let path = root.path().join("config.yaml");
        let secret = root.path().join("password");
        fs::write(&path,format!("security:\n  admin_password: yaml\n  admin_password_file: {}\nserver:\n  demo: true\n",secret.display())).expect("fixture");
        let read = || {
            load("server", path.to_str(), |k| match k {
                "PWQ_ADMIN_PASSWORD" => Some("inline".into()),
                "PWQ_DEMO" => Some("off".into()),
                _ => None,
            })
        };
        let fallback = read().expect("fallback");
        assert_eq!(fallback.values["PWQ_ADMIN_PASSWORD"], "inline");
        assert_eq!(fallback.values["PWQ_DEMO"], "0");
        fs::write(&secret, "mounted\n").expect("fixture");
        assert_eq!(
            read().expect("file").values["PWQ_ADMIN_PASSWORD"],
            "mounted"
        );
        fs::write(&secret, "").expect("empty");
        assert!(read().is_err());
    }
    #[test]
    fn validate_before_replacing_snapshot() {
        let read = |models: &str, port: &str| {
            load("server", None, |key| match key {
                "PWQ_MANAGED_MODELS" => Some(models.into()),
                "PWQ_SMTP_PORT" => Some(port.into()),
                _ => None,
            })
        };
        let mut active = read("small", "587").expect("initial");
        assert!(read("large", "0").is_err());
        assert!(apply_live(&mut active, read("large", "465").expect("restart")).is_err());
        assert_eq!(active.values["PWQ_MANAGED_MODELS"], "small");
        apply_live(&mut active, read("large", "587").expect("valid")).expect("reload");
        assert_eq!(active.values["PWQ_MANAGED_MODELS"], "large");
    }
    #[test]
    fn typed_lists_and_nested_mappings() {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("config.yaml");
        fs::write(&path,"inference:\n  models: [small, large]\nvtt:\n  foundry:\n    wizard_bindings: [{world: synthetic}]").expect("config");
        let config = load("server", path.to_str(), |_| None).expect("settings");
        assert_eq!(config.values["PWQ_MANAGED_MODELS"], "small,large");
        assert_eq!(
            config.values["PWQ_WIZARD_BINDINGS"],
            r#"[{"world":"synthetic"}]"#
        );
    }
}
