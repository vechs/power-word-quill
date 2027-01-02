//! Settings snapshots stay in memory. Never send a device setting or Local Sync data.
use super::*;
use serde_json::{Value, json};

/// One versioned server profile. Keep identity and sharing fields opaque to the editor.
#[derive(Clone, Deserialize)]
pub struct AccountPreferences {
    #[serde(skip)]
    scope: String,
    #[serde(default)]
    managed_billing: bool,
    #[serde(default, deserialize_with = "AccountPreferences::plugin_inventory")]
    plugins: Value,
    #[serde(skip)]
    plan_url: Option<String>,
    version: u64,
    display_name: String,
    default_visibility: String,
    preferences: Value,
}

impl AccountPreferences {
    /// Reserve a missing inventory for legacy servers. An explicit null or
    /// malformed declaration must never resurrect a host billing shortcut.
    ///
    /// # Errors
    /// Returns the deserializer's error if the value cannot be decoded.
    pub fn plugin_inventory<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Value, D::Error> {
        let value = Value::deserialize(input)?;
        Ok(if value.is_array() {
            value
        } else {
            Value::Array(Vec::new())
        })
    }

    /// Credential-free browser handoff for the same managed account only.
    pub fn plan_url(&self, scope: &str) -> Option<&str> {
        self.plan_url
            .as_deref()
            .filter(|_| self.scope == scope && !scope.is_empty())
    }

    /// Optional account contributions for this snapshot only.
    pub fn plugins(&self) -> &Value {
        &self.plugins
    }

    /// The shared presentation settings, initially an empty JSON object.
    pub fn values(&self) -> &Value {
        &self.preferences
    }
}

pub(crate) enum Request {
    Usage {
        scope: String,
        reply: mpsc::Sender<io::Result<Value>>,
    },
    Settings {
        scope: String,
        save: Option<Box<(AccountPreferences, Value)>>,
        plugin: Option<(String, Value)>,
        reply: mpsc::Sender<io::Result<AccountPreferences>>,
    },
}

impl Client {
    /// Fetch the current account's usage for an open, authorised plan panel.
    /// The request is never queued for replay and has no persistence path.
    pub fn account_usage(&self, scope: &str) -> mpsc::Receiver<io::Result<Value>> {
        let (reply, rx) = mpsc::channel();
        let _ = self
            .actions
            .send(Action::Preferences(Box::new(Request::Usage {
                scope: scope.into(),
                reply,
            })));
        rx
    }

    /// Read account preferences, or save an explicit edit against a previous read.
    /// An error or closed channel requires a new read, never a blind retry.
    pub fn account_preferences(
        &self,
        scope: &str,
        save: Option<(&AccountPreferences, Value)>,
    ) -> mpsc::Receiver<io::Result<AccountPreferences>> {
        let (reply, rx) = mpsc::channel();
        let _ = self
            .actions
            .send(Action::Preferences(Box::new(Request::Settings {
                scope: scope.into(),
                plugin: None,
                save: save.map(|(previous, values)| Box::new((previous.clone(), values))),
                reply,
            })));
        rx
    }

    /// Save one explicit, revision-bound plugin form and reload the account.
    /// The response must belong to the current online scope. Never retry a write.
    pub fn save_plugin_page(
        &self,
        scope: &str,
        path: String,
        body: Value,
    ) -> mpsc::Receiver<io::Result<AccountPreferences>> {
        let (reply, rx) = mpsc::channel();
        let _ = self
            .actions
            .send(Action::Preferences(Box::new(Request::Settings {
                scope: scope.into(),
                save: None,
                plugin: Some((path, body)),
                reply,
            })));
        rx
    }
}

fn plugin_path(path: &str) -> bool {
    fn slug(part: &str) -> bool {
        (1..=48).contains(&part.len())
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    }
    matches!(path.split('/').collect::<Vec<_>>().as_slice(), ["plugins", plugin, "pages", page] if slug(plugin) && slug(page))
}

impl Remote {
    pub(super) fn preferences(&self, request: Request) {
        match request {
            Request::Settings {
                scope,
                save,
                plugin,
                reply,
            } => {
                let result = self.exchange_preferences(&scope, save.map(|s| *s), plugin);
                let _ = reply.send(result);
            }
            Request::Usage { scope, reply } => {
                let result = self
                    .account
                    .as_ref()
                    .filter(|account| {
                        !scope.is_empty() && scope == account.scope() && self.reader.network.active
                    })
                    .ok_or_else(invalid)
                    .and_then(|account| {
                        fetch(&self.http, &account.origin, &account.token, "capabilities")
                    });
                let _ = reply.send(result);
            }
        }
    }

    fn exchange_preferences(
        &self,
        scope: &str,
        save: Option<(AccountPreferences, Value)>,
        plugin: Option<(String, Value)>,
    ) -> io::Result<AccountPreferences> {
        let account = self.account.as_ref().ok_or_else(invalid)?;
        if scope.is_empty() || scope != account.scope() || !self.reader.network.active {
            return Err(invalid());
        }
        let Some((mut previous, values)) = save else {
            if let Some((path, body)) = plugin {
                if !plugin_path(&path)
                    || !body["version"].is_string()
                    || !body["revision"].is_u64()
                    || !body["values"].is_object()
                {
                    return Err(invalid());
                }
                let payload = body.to_string();
                if payload.len() > 16_384 {
                    return Err(invalid());
                }
                let mut response = self
                    .http
                    .post(format!("{}/api/v1/{path}", account.origin))
                    .header(
                        "Authorization",
                        crate::signin::device_authorization(&account.token)?,
                    )
                    .header("Content-Type", "application/json")
                    .send(payload.as_bytes())
                    .map_err(|_| invalid())?;
                if !response.status().is_success() {
                    return Err(invalid());
                }
                crate::compatibility::check(response.headers())?;
                let bytes = response
                    .body_mut()
                    .with_config()
                    .limit(1024)
                    .read_to_vec()
                    .map_err(|_| invalid())?;
                let reply: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                if reply["saved"] != true {
                    return Err(invalid());
                }
            }
            let mut snapshot: AccountPreferences = fetch(
                &self.http,
                &account.origin,
                &account.token,
                "account/settings",
            )?;
            snapshot.scope = scope.to_owned();
            if snapshot.managed_billing {
                snapshot.plan_url = crate::signin::plan_url(&account.origin);
            }
            return Ok(snapshot);
        };
        if scope != previous.scope || !values.is_object() {
            return Err(invalid());
        }
        let payload = json!({
            "base": previous.version,
            "display_name": previous.display_name,
            "default_visibility": previous.default_visibility,
            "preferences": values
        });
        let mut response = self
            .http
            .put(format!("{}/api/v1/account/settings", account.origin))
            .header(
                "Authorization",
                crate::signin::device_authorization(&account.token)?,
            )
            .header("Content-Type", "application/json")
            .send(payload.to_string().as_bytes())
            .map_err(|_| invalid())?;
        if !response.status().is_success() {
            return Err(invalid());
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(8192)
            .read_to_vec()
            .map_err(|_| invalid())?;
        let reply: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        previous.version = previous.version.checked_add(1).ok_or_else(invalid)?;
        if reply["version"].as_u64() != Some(previous.version) {
            return Err(invalid());
        }
        previous.preferences = values;
        Ok(previous)
    }
}

impl std::fmt::Debug for AccountPreferences {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountPreferences").finish_non_exhaustive()
    }
}
