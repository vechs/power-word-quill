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
    #[serde(skip)]
    plan_url: Option<String>,
    version: u64,
    display_name: String,
    default_visibility: String,
    preferences: Value,
}

impl AccountPreferences {
    /// Credential-free browser handoff for the same managed account only.
    pub fn plan_url(&self, scope: &str) -> Option<&str> {
        self.plan_url
            .as_deref()
            .filter(|_| self.scope == scope && !scope.is_empty())
    }

    /// The shared presentation settings, initially an empty JSON object.
    pub fn values(&self) -> &Value {
        &self.preferences
    }
}

pub(crate) struct Request {
    scope: String,
    save: Option<(AccountPreferences, Value)>,
    reply: mpsc::Sender<io::Result<AccountPreferences>>,
}

impl Client {
    /// Read account preferences, or save an explicit edit against a previous read.
    /// An error or closed channel requires a new read, never a blind retry.
    pub fn account_preferences(
        &self,
        scope: &str,
        save: Option<(&AccountPreferences, Value)>,
    ) -> mpsc::Receiver<io::Result<AccountPreferences>> {
        let (reply, rx) = mpsc::channel();
        let _ = self.actions.send(Action::Preferences(Box::new(Request {
            scope: scope.into(),
            save: save.map(|(previous, values)| (previous.clone(), values)),
            reply,
        })));
        rx
    }
}

impl Remote {
    pub(super) fn preferences(&self, request: Request) {
        let result = self.exchange_preferences(&request.scope, request.save);
        let _ = request.reply.send(result);
    }

    fn exchange_preferences(
        &self,
        scope: &str,
        save: Option<(AccountPreferences, Value)>,
    ) -> io::Result<AccountPreferences> {
        let account = self.account.as_ref().ok_or_else(invalid)?;
        if scope.is_empty() || scope != account.scope() || !self.reader.network.active {
            return Err(invalid());
        }
        let Some((mut previous, values)) = save else {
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
