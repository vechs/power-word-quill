//! Same-origin, campaign-scoped managed grants. No response bodies in
//! diagnostics. A newly issued secret goes only to the initiating copy action.
use super::*;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Audience {
    Api,
    Mcp,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Read {
    #[serde(rename = "sessions:read")]
    Sessions,
    #[serde(rename = "knowledge:read")]
    Knowledge,
    #[serde(rename = "notes:read")]
    Notes,
}

#[derive(Clone, Copy, Deserialize)]
pub(crate) struct Features {
    pub developer_api: bool,
    pub hosted_mcp: bool,
}

#[derive(Deserialize)]
struct Discovery {
    version: u32,
    deployment: String,
    capabilities: Features,
}

impl Discovery {
    fn managed(self) -> Option<Features> {
        (self.version == 1
            && self.deployment == "managed"
            && (self.capabilities.developer_api || self.capabilities.hosted_mcp))
            .then_some(self.capabilities)
    }
}

impl Features {
    pub fn allows(self, audience: Audience) -> bool {
        match audience {
            Audience::Api => self.developer_api,
            Audience::Mcp => self.hosted_mcp,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Scope {
    pub account: Uuid,
    pub workspace: Uuid,
    pub campaign: Uuid,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Grant {
    pub id: Uuid,
    pub workspace: Uuid,
    pub campaign: Uuid,
    pub audience: Audience,
    pub scopes: Vec<Read>,
    pub expires: String,
}

impl Grant {
    fn in_scope(&self, scope: Scope) -> bool {
        self.workspace == scope.workspace && self.campaign == scope.campaign
    }

    pub fn expiry(&self) -> Option<jiff::Timestamp> {
        self.expires.parse().ok()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Operation {
    List,
    Issue(Audience, Vec<Read>),
    Revoke(Grant),
}

pub(crate) struct ResultPage {
    pub grants: Vec<Grant>,
    pub features: Features,
    pub issued: Option<Zeroizing<String>>,
}

fn valid(scopes: &[Read]) -> bool {
    !scopes.is_empty()
        && scopes
            .iter()
            .enumerate()
            .all(|(i, s)| !scopes[..i].contains(s))
}

fn receipt(bytes: &[u8]) -> Option<(Uuid, String, Zeroizing<String>)> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Issued<'a> {
        id: Uuid,
        expires: &'a str,
        token: &'a str,
    }
    let receipt: Issued<'_> = serde_json::from_slice(bytes).ok()?;
    let token = receipt.token;
    if receipt.id.is_nil()
        || receipt.expires.parse::<jiff::Timestamp>().ok()? <= jiff::Timestamp::now()
        || !token.starts_with("pwq_")
        || token.len() <= 4
        || token.len() > 256
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return None;
    }
    Some((
        receipt.id,
        receipt.expires.to_owned(),
        Zeroizing::new(token.to_owned()),
    ))
}

fn scoped(bytes: &[u8], scope: Scope) -> Option<Vec<Grant>> {
    let mut grants: Vec<Grant> = serde_json::from_slice(bytes).ok()?;
    let mut ids = std::collections::HashSet::new();
    if grants
        .iter()
        .any(|g| g.id.is_nil() || !ids.insert(g.id) || !valid(&g.scopes) || g.expiry().is_none())
    {
        return None;
    }
    let now = jiff::Timestamp::now();
    grants.retain(|g| g.in_scope(scope) && g.expiry().is_some_and(|time| time > now));
    Some(grants)
}

impl Api {
    pub fn developer_features(&self) -> Option<Features> {
        if !self.url.starts_with("https://") {
            return None;
        }
        self.get::<Discovery>("capabilities").ok()?.managed()
    }

    fn grant_url(&self) -> String {
        format!("{}/cloud/grants", self.url)
    }

    pub fn developer(
        &self,
        scope: Scope,
        operation: &Operation,
        closed: &AtomicBool,
    ) -> Option<ResultPage> {
        let active =
            || (!closed.load(Ordering::Acquire) && self.check_active().is_ok()).then_some(());
        active()?;
        let features = self.developer_features()?;
        active()?;
        if !self.workspaces().ok()?.iter().any(|w| {
            w.id == scope.workspace
                && w.user_id == Some(scope.account)
                && !w.departed_campaigns.contains(&scope.campaign)
        }) {
            return None;
        }
        active()?;
        let _read = self.activity.download();
        let url = self.grant_url();
        let mut response = self
            .agent
            .get(&url)
            .header("Authorization", self.bearer().ok()?)
            .call()
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let bytes = Zeroizing::new(
            response
                .body_mut()
                .with_config()
                .limit(1024 * 1024)
                .read_to_vec()
                .ok()?,
        );
        let mut grants = scoped(&bytes, scope)?;
        active()?;
        let mut issued = None;
        match operation {
            Operation::List => {}
            Operation::Issue(audience, scopes) => {
                if !features.allows(*audience) || !valid(scopes) {
                    return None;
                }
                let _write = self.activity.upload();
                let body = json!({"workspace":scope.workspace,"campaign":scope.campaign,"audience":audience,"scopes":scopes});
                let request = self
                    .agent
                    .post(&url)
                    .header("Authorization", self.bearer().ok()?)
                    .header("Content-Type", "application/json");
                active()?;
                let mut reply = request.send(body.to_string().as_bytes()).ok()?;
                if !reply.status().is_success() {
                    return None;
                }
                let bytes = Zeroizing::new(
                    reply
                        .body_mut()
                        .with_config()
                        .limit(4096)
                        .read_to_vec()
                        .ok()?,
                );
                let (id, expires, key) = receipt(&bytes)?;
                if grants.iter().any(|g| g.id == id) {
                    return None;
                }
                grants.insert(
                    0,
                    Grant {
                        id,
                        expires,
                        workspace: scope.workspace,
                        campaign: scope.campaign,
                        audience: *audience,
                        scopes: scopes.clone(),
                    },
                );
                issued = Some(key);
            }
            Operation::Revoke(grant) => {
                if !grants.contains(grant) {
                    return None;
                }
                let _write = self.activity.upload();
                let request = self
                    .agent
                    .delete(format!("{url}/{}", grant.id))
                    .header("Authorization", self.bearer().ok()?);
                active()?;
                if !request.call().ok()?.status().is_success() {
                    return None;
                }
                grants.retain(|g| g.id != grant.id);
            }
        }
        active()?;
        Some(ResultPage {
            grants,
            features,
            issued,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_managed_capabilities_enable_each_audience() {
        let enabled = |version, deployment: &str, api, mcp| {
            serde_json::from_value::<Discovery>(
            json!({"deployment":deployment,"version":version,"capabilities":{"developer_api":api,"hosted_mcp":mcp}})
        ).expect("fixture").managed()
        };
        assert!(enabled(1, "self_hosted", true, true).is_none());
        assert!(enabled(2, "managed", true, true).is_none());
        assert!(enabled(1, "managed", false, false).is_none());
        let mcp = enabled(1, "managed", false, true).expect("MCP");
        assert!(mcp.allows(Audience::Mcp) && !mcp.allows(Audience::Api));
        assert!(!valid(&[]) && !valid(&[Read::Notes, Read::Notes]));
        let api =
            Api::new("https://example.org/test", "1".repeat(64), Arc::default()).expect("api");
        assert_eq!(api.grant_url(), "https://example.org/test/cloud/grants");
    }

    #[test]
    fn grant_metadata_stays_scoped_and_secrets_are_one_use() {
        let scope = Scope {
            account: Uuid::new_v4(),
            workspace: Uuid::new_v4(),
            campaign: Uuid::new_v4(),
        };
        let id = Uuid::new_v4();
        let mut row = json!({"id":id,"workspace":scope.workspace,"campaign":scope.campaign,"audience":"api","scopes":["notes:read"],"expires":"2099-01-01T10:00:00Z"});
        let bytes = json!([row]).to_string();
        assert_eq!(scoped(bytes.as_bytes(), scope).expect("valid").len(), 1);
        assert!(
            scoped(
                bytes.as_bytes(),
                Scope {
                    campaign: Uuid::new_v4(),
                    ..scope
                }
            )
            .expect("foreign")
            .is_empty()
        );
        assert!(scoped(json!([row, row]).to_string().as_bytes(), scope).is_none());
        row["token"] = json!("pwq_synthetic");
        assert!(scoped(json!([row]).to_string().as_bytes(), scope).is_none());
        let mut response = json!({"id":id,"expires":row["expires"],"token":row["token"]});
        assert!(receipt(response.to_string().as_bytes()).is_some());
        response["token"] = json!("pwq_extra\nsecret");
        assert!(receipt(response.to_string().as_bytes()).is_none());
    }
}
