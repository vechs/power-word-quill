//! Portable account-scoped campaign checkpoints. The cursor is an optimisation,
//! never proof of access. A fresh manifest replaces missing resources.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Authorised full or incremental resource inventory, scoped independently of
/// the server URL. Keep separate storage roots for different origins.
#[derive(Serialize, Deserialize, Clone)]
pub struct Manifest {
    /// Protocol generation.
    pub version: u8,
    /// Authenticated account.
    pub account: String,
    /// Workspace identity.
    pub workspace: String,
    /// Campaign identity.
    pub campaign: String,
    /// Opaque token for conditional reads.
    pub cursor: String,
    /// Opaque access revision, independent of changes to document content.
    /// Older servers omit it. Never use it to authorise a local or remote read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    /// Whether this credential supports metadata, prior to per-kind policy checks.
    /// Absent on servers that predate native metadata sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_allowed: Option<bool>,
    /// No differences since the supplied cursor.
    pub unchanged: bool,
    /// Resource key to opaque revision.
    pub resources: BTreeMap<String, String>,
    /// Previously known keys no longer in scope.
    pub removed: Vec<String>,
}
impl Manifest {
    /// Reject unsolicited deltas and responses for a different link.
    pub fn matches(&self, account: &str, workspace: &str, campaign: &str) -> bool {
        self.version == 1
            && self.account == account
            && self.workspace == workspace
            && self.campaign == campaign
            && !self.cursor.is_empty()
            && self.cursor.len() <= 128
            && self.access.as_ref().is_none_or(|value| {
                !value.is_empty()
                    && value.len() <= 128
                    && value
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            })
            && self.resources.len() <= 100_000
            && self
                .resources
                .iter()
                .all(|(k, v)| !k.is_empty() && k.len() <= 160 && !v.is_empty() && v.len() <= 128)
    }
    /// Body of a delta request. Only identities and revisions leave the client.
    pub fn request(&self) -> Value {
        serde_json::json!({"version":1,"account":self.account,"workspace":self.workspace,"campaign":self.campaign,"known":self.resources})
    }
    /// Apply an authenticated delta only to the exact checkpoint it follows.
    pub fn advance(&mut self, base: &str, next: Self) -> bool {
        if base != self.cursor
            || !next.matches(&self.account, &self.workspace, &self.campaign)
            || next.unchanged
            || next
                .removed
                .iter()
                .any(|k| !self.resources.contains_key(k) || next.resources.contains_key(k))
        {
            return false;
        }
        for key in next.removed {
            self.resources.remove(&key);
        }
        self.resources.extend(next.resources);
        self.cursor = next.cursor;
        self.access = next.access;
        self.metadata_allowed = next.metadata_allowed;
        true
    }
}

/// A provider's reviewed public projection. Re-read under the live grant
/// and compare the complete observation before using it. This value cannot
/// authorise a read or a write, and deliberately has no wire format.
#[derive(PartialEq, Eq)]
pub struct Observation<T> {
    provider: &'static str,
    scope: String,
    /// Stable provider document identity.
    pub id: String,
    revision: String,
    /// Only the fields the user actually reviewed, or a digest of them.
    pub observation: T,
}

impl<T> Observation<T> {
    /// Bind the identity to the registration (including account and world).
    /// Pass an opaque scope, never a token or connection string.
    pub fn new(
        provider: &'static str,
        scope: &str,
        id: &str,
        revision: &str,
        observation: T,
    ) -> Self {
        Self {
            provider,
            scope: scope.to_owned(),
            id: id.to_owned(),
            revision: revision.to_owned(),
            observation,
        }
    }
}

impl<T> std::fmt::Debug for Observation<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Observation")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

/// Outcome for one complete, independently versioned value.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// Both copies agree.
    Equal,
    /// Only the local copy changed.
    Publish,
    /// Only the remote copy changed.
    Receive,
    /// Both copies changed or no common ancestor is known.
    Conflict,
}
/// Compare complete values. Absence of a baseline cannot authorise overwrites.
pub fn compare<T: PartialEq>(base: Option<&T>, local: &T, remote: &T) -> Decision {
    if local == remote {
        Decision::Equal
    } else if base == Some(remote) {
        Decision::Publish
    } else if base == Some(local) {
        Decision::Receive
    } else {
        Decision::Conflict
    }
}

/// Merge disjoint changes to JSON objects, including independent key deletions.
/// Arrays and scalar fields are indivisible. Missing and explicit null differ.
pub fn merge(base: &Value, local: &Value, remote: &Value) -> Option<Value> {
    match compare(Some(base), local, remote) {
        Decision::Equal | Decision::Publish => Some(local.clone()),
        Decision::Receive => Some(remote.clone()),
        Decision::Conflict => {
            let (b, l, r) = (base.as_object()?, local.as_object()?, remote.as_object()?);
            let mut result = l.clone();
            for key in b.keys().chain(r.keys().filter(|k| !b.contains_key(*k))) {
                let (old, left, right) = (b.get(key), l.get(key), r.get(key));
                if left == right || right == old {
                    continue;
                }
                if left == old {
                    if let Some(v) = right {
                        result.insert(key.clone(), v.clone());
                    } else {
                        result.remove(key);
                    }
                } else {
                    result.insert(key.clone(), merge(old?, left?, right?)?);
                }
            }
            Some(Value::Object(result))
        }
    }
}
impl std::fmt::Debug for Manifest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Manifest")
            .field("version", &self.version)
            .field("resources", &self.resources.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn observations_are_bound_to_the_provider_and_reviewed_content() {
        let source = |provider, scope: &str, body: &str| {
            Observation::new(provider, scope, "1", "a", body.to_owned())
        };
        let live = source("journal", "world-a", "private");
        assert_ne!(live, source("item", "world-a", "private"));
        assert_ne!(live, source("journal", "world-b", "private"));
        assert_ne!(live, source("journal", "world-a", "edited"));
        assert!(!format!("{live:?}").contains("private"));
    }

    #[test]
    fn nested_merge_preserves_removals_nulls_and_independent_fields() {
        let base = json!({"x":{"a":1,"b":2},"obsolete":true});
        let local = json!({"x":{"a":3,"b":2}});
        let remote = json!({"x":{"a":1,"b":null},"obsolete":true});
        assert_eq!(
            merge(&base, &local, &remote),
            Some(json!({"x":{"a":3,"b":null}}))
        );
        assert!(merge(&base, &local, &json!({"x":{"a":4,"b":2}})).is_none());
        assert!(merge(&base, &local, &json!({"x":base["x"],"obsolete":false})).is_none());
        assert_eq!(compare(None, &local, &remote), Decision::Conflict);
    }
    #[test]
    fn wrong_account_or_stale_delta_cannot_remove_cached_content() {
        let Ok(mut m) = serde_json::from_value::<Manifest>(
            json!({"version":1,"account":"a","workspace":"w","campaign":"c","cursor":"1","unchanged":false,"resources":{"note":"1"},"removed":[]}),
        ) else {
            panic!("invalid fixture")
        };
        let mut d = m.clone();
        assert_eq!(m.access, None);
        assert_eq!(m.metadata_allowed, None);
        d.cursor = "2".into();
        d.access = Some("changed".into());
        d.metadata_allowed = Some(false);
        d.resources.clear();
        d.removed.push("note".into());
        assert!(!m.advance("0", d.clone()));
        d.account = "b".into();
        assert!(!m.advance("1", d.clone()));
        assert_eq!(m.resources.len(), 1);
        d.account = "a".into();
        assert!(m.advance("1", d));
        assert!(m.resources.is_empty());
        assert_eq!(m.access.as_deref(), Some("changed"));
        assert_eq!(m.metadata_allowed, Some(false));
        m.access = Some("bad access".into());
        assert!(!m.matches("a", "w", "c"));
    }
}
