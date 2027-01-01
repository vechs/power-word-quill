//! Opt-in owner data and private member preferences. A private link's outbox can survive a restart or a
//! dropped response. A remote value never replaces local data on the worker.
use super::*;
use quill_core::campaign_replica::{self, Ledger, State};
use quill_sync::replication::{Manifest, merge};
use std::collections::BTreeSet;

mod identities;
mod views;
use crate::ui::portable_views::atlas;
const KINDS: [&str; 11] = [
    "roster",
    "actors",
    "chapters",
    "references",
    "identities",
    "vocabulary",
    "attribution",
    "searches",
    "views",
    "atlas",
    "pins",
];

fn snapshot(
    p: &Profile,
    c: &campaigns::Campaign,
    folder: &Path,
    ids: &BTreeSet<Uuid>,
    kind: &str,
) -> StorageResult<Value> {
    if kind == "atlas" {
        return atlas::snapshot(folder);
    }
    if kind == "views" {
        return crate::ui::portable_views::snapshot(folder);
    }
    if kind == "identities" {
        let s = Settings::load()?;
        if s.root != p.root || s.demo {
            return Err(invalid().into());
        }
        return identities::snapshot(c, &s);
    }
    campaign_replica::snapshot(c, folder, ids, kind)
}

#[derive(Deserialize)]
struct Reply {
    account: Uuid,
    workspace: Uuid,
    campaign: Uuid,
    kind: String,
    version: u64,
    body: Value,
}

fn path(profile: &Profile) -> String {
    format!(
        "workspaces/{}/campaigns/{}/sync",
        profile.workspace.id, profile.campaign
    )
}
fn remote(api: &Api, p: &Profile, kind: &str, version: u64) -> StorageResult<Value> {
    let value: Reply = api.get(&format!("{}/{kind}", path(p)))?;
    if Some(value.account) != p.workspace.user_id
        || value.workspace != p.workspace.id
        || value.campaign != p.campaign
        || value.kind != kind
        || value.version != version
    {
        return Err(invalid().into());
    }
    Ok(value.body)
}

fn selected(profile: &Profile, heads: &BTreeMap<Uuid, Head>, folder: &Path) -> BTreeSet<Uuid> {
    heads
        .iter()
        .filter(|(id, h)| {
            !h.deleted && profile.scope.includes(**id) && archive::package(folder, **id).is_dir()
        })
        .map(|(id, _)| *id)
        .collect()
}

// Narrowing the shared session list must not remove the other sessions' data.
fn keep_unselected(kind: &str, new: &mut Value, prior: &Value, ids: &BTreeSet<Uuid>) {
    if kind == "pins" {
        quill_core::references::Library::retain_unmatched_preferences(new, prior);
        return;
    }
    let (target, old) = match kind {
        "chapters" | "attribution" => (new, prior),
        "actors" => (&mut new["stages"], &prior["stages"]),
        _ => return,
    };
    if let (Some(target), Some(old)) = (target.as_object_mut(), old.as_object()) {
        for (key, value) in old {
            if Uuid::parse_str(key).is_ok_and(|k| !ids.contains(&k)) {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

// Bound to a single Engine (credential, account, workspace and campaign).
// Keep this independent of transient failures in neighbouring sections.
// A content cursor can change on every transcript update, so it must never
// be used to decide when to replay a rejected write.
#[derive(Default)]
pub(super) struct Denials {
    access: Option<String>,
    credential: bool,
    sections: BTreeSet<&'static str>,
}

#[derive(Default)]
pub(super) struct Report {
    pub review: bool,
    pub blocked: Vec<(&'static str, Fault)>,
}

impl Report {
    fn denied(issue: Fault) -> Self {
        Self {
            review: false,
            blocked: vec![("inventory", issue)],
        }
    }

    pub(super) fn poll_interval(&self) -> Duration {
        // If metadata is entirely unavailable, only probe the read-only
        // inventory at the same cadence as a background account check.
        if matches!(self.blocked.as_slice(), [("inventory", _)]) {
            Duration::from_secs(300)
        } else {
            Duration::from_secs(30)
        }
    }
}

impl Engine {
    pub(crate) fn retry_reviewed(&mut self, kind: &'static str) {
        self.metadata_denials.sections.remove(kind);
        self.verified_account = false;
        self.metadata_checked = None;
    }

    pub(super) fn replicate_metadata(
        &mut self,
        folder: &campaigns::Campaign,
        storage: &store::Library,
    ) -> StorageResult<Report> {
        let profile = &self.profile;
        let account = profile.workspace.user_id.ok_or_else(invalid)?;
        let db = Ledger::open(&self.dir)?;
        let ids = selected(profile, &self.heads, &storage.folder);
        let route = path(profile);
        let (epoch, checkpoint) = db.read("inventory")?;
        let previous = checkpoint
            .base
            // The inventory is a conditional-read hint, never a write baseline.
            // A changed wire format only requires a fresh full manifest.
            .and_then(|value| serde_json::from_value::<Manifest>(value).ok())
            .filter(|m| {
                m.matches(
                    &account.to_string(),
                    &profile.workspace.id.to_string(),
                    &profile.campaign.to_string(),
                ) && !m.unchanged
                    && m.removed.is_empty()
                    && m.cursor
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            });
        let request = previous
            .as_ref()
            .map_or_else(|| route.clone(), |m| format!("{route}?cursor={}", m.cursor));
        let manifest: Manifest = match self.api.get(&request) {
            Ok(manifest) => manifest,
            Err(error) => match Fault::classify(error.as_ref()) {
                issue @ (Fault::Access | Fault::Credential) => return Ok(Report::denied(issue)),
                _ => return Err(error),
            },
        };
        if !manifest.matches(
            &account.to_string(),
            &profile.workspace.id.to_string(),
            &profile.campaign.to_string(),
        ) || !manifest.removed.is_empty()
        {
            return Err(invalid().into());
        }
        let manifest = if manifest.unchanged {
            previous
                .filter(|m| {
                    m.cursor == manifest.cursor
                        && m.access == manifest.access
                        && m.metadata_allowed == manifest.metadata_allowed
                        && manifest.resources.is_empty()
                })
                .ok_or_else(invalid)?
        } else {
            db.save(
                "inventory",
                epoch,
                &State {
                    base: Some(serde_json::to_value(&manifest)?),
                    ..State::default()
                },
            )?;
            manifest
        };
        if self.metadata_denials.access != manifest.access {
            self.metadata_denials = Denials {
                access: manifest.access.clone(),
                ..Default::default()
            };
        }
        // An inventory without private grants can legitimately omit every
        // previously saved version. Never treat it as a reset or a data fault.
        if manifest.metadata_allowed == Some(false) || self.metadata_denials.credential {
            return Ok(Report::denied(Fault::Credential));
        }
        let mut report = Report::default();
        for kind in KINDS
            .into_iter()
            .filter(|k| profile.scope.private_enabled(k))
        {
            self.api.check_active()?;
            if self.metadata_denials.sections.contains(kind) {
                report.blocked.push((kind, Fault::Access));
                continue;
            }
            match self.replicate_kind(kind, folder, &storage.folder, &db, &ids, &manifest) {
                Ok(review) => report.review |= review,
                Err(error) => {
                    // A rejected value must not block unrelated resources. Do
                    // stop on cancellation, a dead connection, revoked login or
                    // overload, rather than fanning out more failing requests.
                    self.api.check_active()?;
                    let issue = Fault::classify(error.as_ref());
                    match issue {
                        Fault::Offline | Fault::Expired | Fault::Busy => return Err(error),
                        Fault::Credential => {
                            self.metadata_denials.credential = true;
                            return Ok(Report::denied(issue));
                        }
                        Fault::Access => {
                            self.metadata_denials.sections.insert(kind);
                        }
                        _ => {}
                    }
                    report.blocked.push((kind, issue));
                }
            }
        }
        Ok(report)
    }

    fn replicate_kind(
        &self,
        kind: &str,
        folder: &campaigns::Campaign,
        root: &Path,
        db: &Ledger,
        ids: &BTreeSet<Uuid>,
        manifest: &Manifest,
    ) -> StorageResult<bool> {
        let profile = &self.profile;
        let (mut generation, mut state) = db.read(kind)?;
        let version = manifest
            .resources
            .get(kind)
            .map(|v| v.parse::<u64>())
            .transpose()?
            .unwrap_or(0);
        if version < state.version {
            // A narrower grant can hide an acknowledged section. Ask for its
            // current status once so a 403 pauses this section. Never reset
            // the baseline or publish over an absent or regressed revision.
            if !manifest.resources.contains_key(kind) {
                remote(&self.api, profile, kind, state.version)?;
            }
            return Err(invalid().into());
        }
        let mut local = snapshot(profile, folder, root, ids, kind)?;
        if let Some(base) = &state.base {
            keep_unselected(kind, &mut local, base, ids);
            if kind == "atlas" {
                atlas::retain_unmatched(root, &mut local, base)?;
            }
        }
        if version != state.version {
            let remote = if let Some((v, prior, _)) = &state.review
                && *v == version
                && prior == &local
            {
                return Ok(true);
            } else {
                remote(&self.api, profile, kind, version)?
            };
            if remote == local || state.pending.as_ref().is_some_and(|(_, v)| *v == remote) {
                state = State {
                    base: Some(remote),
                    version,
                    ..State::default()
                };
                db.save(kind, generation, &state)?;
            } else {
                state.review = Some((version, local, remote));
                state.pending = None;
                db.save(kind, generation, &state)?;
                return Ok(true);
            }
            return Ok(false);
        }
        if state.base.as_ref() == Some(&local)
            || (kind == "pins" && version == 0 && local == json!({"order":[]}))
            || (matches!(
                kind,
                "identities" | "atlas" | "searches" | "vocabulary" | "attribution"
            ) && version == 0
                && local == json!({}))
        {
            if state.pending.take().is_some() || state.review.is_some() {
                state.review = None;
                db.save(kind, generation, &state)?;
            }
            return Ok(false);
        }
        // Every identity or atlas change requires
        // approving the exact upload separately. Never infer consent from
        // a previous pending operation with different content.
        if matches!(kind, "identities" | "atlas")
            && !state.pending.as_ref().is_some_and(|(_, v)| v == &local)
        {
            if !state
                .review
                .as_ref()
                .is_some_and(|(v, prior, _)| *v == version && prior == &local)
            {
                state.review = Some((version, local, state.base.clone().unwrap_or_default()));
                state.pending = None;
                db.save(kind, generation, &state)?;
            }
            return Ok(true);
        }
        if self.scope_changed() {
            return Err(invalid().into());
        }
        // A new choice of scope or local change supersedes unsent content.
        if !state.pending.as_ref().is_some_and(|(_, v)| v == &local) {
            state.pending = Some((Uuid::new_v4(), local.clone()));
            generation = db.save(kind, generation, &state)?;
        }
        let operation = state.pending.as_ref().ok_or_else(invalid)?.0;
        let next = self.api.put(
                &format!("{}/{kind}", path(profile)),
                &json!({"operation":operation,"account":profile.workspace.user_id,"base":version,"body":local}),
            )?;
        if version.checked_add(1) != Some(next) {
            return Err(invalid().into());
        }
        db.save(
            kind,
            generation,
            &State {
                version: next,
                base: Some(local),
                ..State::default()
            },
        )?;
        Ok(false)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Desktop,
    Server,
    Merge,
}
#[derive(Clone)]
pub(crate) struct Comparison {
    pub kind: &'static str,
    pub local: Value,
    pub remote: Value,
    pub merged: Option<Value>,
    generation: i64,
    version: u64,
    dir: PathBuf,
}
/// Identifies one observed conflict without retaining either payload.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReviewKey {
    kind: &'static str,
    generation: i64,
}

pub(crate) struct Checkpoint {
    pub kind: &'static str,
    pub enabled: bool,
    pub version: u64,
    pub pending: bool,
    pub review: Option<ReviewKey>,
}

impl Profile {
    // Report acknowledgements only. Never transfer payloads to the UI or
    // create a new ledger as a side effect of checking an offline link.
    pub(crate) fn checkpoints(&self) -> StorageResult<Vec<Checkpoint>> {
        let dir = self.directory()?;
        let db = if self.scope.has_private() && dir.join("replication.sqlite3").try_exists()? {
            Some(Ledger::open(&dir)?)
        } else {
            None
        };
        let mut rows = Vec::new();
        for kind in KINDS {
            let enabled = self.scope.private_enabled(kind);
            let (generation, state) = match &db {
                Some(db) if enabled => db.read(kind)?,
                _ => (0, State::default()),
            };
            rows.push(Checkpoint {
                kind,
                enabled,
                version: state.version,
                pending: state.pending.is_some(),
                review: state
                    .review
                    .is_some()
                    .then_some(ReviewKey { kind, generation }),
            });
        }
        Ok(rows)
    }

    pub(crate) fn metadata_comparison(
        &self,
        target: Option<ReviewKey>,
    ) -> StorageResult<Option<Comparison>> {
        comparison(self.directory()?, &self.scope, target)
    }
}

// A targeted review cannot fall through to a different conflict, even when
// another replica resolves the selected section between preview and click.
fn comparison(
    dir: PathBuf,
    scope: &Scope,
    target: Option<ReviewKey>,
) -> StorageResult<Option<Comparison>> {
    if scope.paused || !dir.join("replication.sqlite3").try_exists()? {
        return Ok(None);
    }
    let db = Ledger::open(&dir)?;
    for kind in KINDS
        .into_iter()
        .filter(|k| scope.private_enabled(k) && target.is_none_or(|t| t.kind == *k))
    {
        let (generation, state) = db.read(kind)?;
        if target.is_some_and(|t| t.generation != generation) {
            return Err(invalid().into());
        }
        if let Some((version, local, remote)) = state.review {
            let merged = state
                .base
                .or_else(|| matches!(kind, "searches" | "vocabulary").then(|| json!({})))
                .filter(|_| !matches!(kind, "identities" | "atlas"))
                .and_then(|b| {
                    if kind == "views" {
                        views::combine(b, &local, &remote)
                    } else {
                        merge(&b, &local, &remote)
                    }
                })
                .filter(|v| v != &local && v != &remote);
            return Ok(Some(Comparison {
                kind,
                local,
                remote,
                merged,
                generation,
                version,
                dir,
            }));
        }
    }
    Ok(None)
}
impl Comparison {
    pub(crate) fn current(&self, p: &Profile) -> bool {
        p.scope.private_enabled(self.kind)
            && !p.scope.paused
            && p.directory().is_ok_and(|d| d == self.dir)
    }
    pub(crate) fn verify(&self, p: &Profile, api: &Api) -> Result<(), Fault> {
        if !self.current(p) {
            return Err(Fault::Conflict);
        }
        let value = remote(api, p, self.kind, self.version)
            .map_err(|error| Fault::classify(error.as_ref()))?;
        if value != self.remote {
            return Err(Fault::Conflict);
        }
        Ok(())
    }
    pub(crate) fn apply(
        &self,
        p: &Profile,
        choice: Choice,
        settings: &mut Settings,
    ) -> StorageResult<()> {
        if !self.current(p) {
            return Err(invalid().into());
        }
        let db = Ledger::open(&self.dir)?;
        let (generation, state) = db.read(self.kind)?;
        if generation != self.generation
            || !state
                .review
                .is_some_and(|(v, l, r)| v == self.version && l == self.local && r == self.remote)
        {
            return Err(invalid().into());
        }
        let c = campaigns::load(&p.root)?
            .into_iter()
            .find(|c| c.id == p.campaign)
            .ok_or_else(invalid)?;
        let folder = p.root.join(&c.name).join(".callnotes");
        let heads = store::read(&self.dir.join("heads.json"))?.unwrap_or_default();
        let ids = selected(p, &heads, &folder);
        let mut local = snapshot(p, &c, &folder, &ids, self.kind)?;
        if let Some(base) = &state.base {
            keep_unselected(self.kind, &mut local, base, &ids);
            if self.kind == "atlas" {
                atlas::retain_unmatched(&folder, &mut local, base)?;
            }
        }
        if local != self.local
            || (self.kind == "identities" && identities::snapshot(&c, settings)? != local)
        {
            return Err(invalid().into());
        }
        let mut target = match choice {
            Choice::Desktop => local.clone(),
            Choice::Server => self.remote.clone(),
            Choice::Merge => self.merged.clone().ok_or_else(invalid)?,
        };
        keep_unselected(self.kind, &mut target, &self.remote, &ids);
        if self.kind == "atlas" && matches!(choice, Choice::Desktop) {
            atlas::retain_unmatched(&folder, &mut target, &self.remote)?;
        }
        if !matches!(choice, Choice::Desktop) {
            db.backup(self.kind, &local)?;
            if self.kind == "identities" {
                let mut next = settings.clone();
                identities::install(&c, &mut next, &target)?;
                next.save()?;
                *settings = next;
            } else if self.kind == "atlas" {
                atlas::apply(&p.root, c.id, &folder, &target, &local)?;
            } else if self.kind == "views" {
                crate::ui::portable_views::apply(&folder, &target)?;
            } else {
                if self.kind == "roster"
                    && let Some(names) = settings.speaker_bindings.get(&c.id)
                {
                    // An old roster writer cannot silently detach private ID
                    // mappings. Resolve affected speakers in Edit campaign first.
                    let members: Vec<String> = serde_json::from_value(target["members"].clone())?;
                    crate::identity::validate(&members, names)?;
                }
                campaign_replica::apply(&p.root, &c, &folder, &ids, self.kind, &target)?;
            }
        }
        let mut next = State {
            base: Some(self.remote.clone()),
            version: self.version,
            ..State::default()
        };
        if target != self.remote {
            next.pending = Some((Uuid::new_v4(), target));
        }
        db.save(self.kind, generation, &next)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targeted_review_reopens_the_exact_durable_section_or_stops() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().to_owned();
        let mut scope = Scope {
            metadata: true,
            ..Scope::default()
        };
        let first = ReviewKey {
            kind: "actors",
            generation: 1,
        };
        let choose = |scope: &Scope, target| comparison(path.clone(), scope, target);
        assert!(choose(&scope, None)?.is_none());
        assert!(!path.join("replication.sqlite3").exists());
        let state = State {
            review: Some((2, json!({"value":"local"}), json!({"value":"remote"}))),
            ..State::default()
        };
        {
            let db = Ledger::open(&path)?;
            db.save("roster", 0, &state)?;
            db.save("actors", 0, &state)?;
        }
        assert_eq!(choose(&scope, None)?.map(|i| i.kind), Some("roster"));
        assert_eq!(choose(&scope, Some(first))?.map(|i| i.kind), Some("actors"));
        scope.paused = true;
        assert!(choose(&scope, Some(first))?.is_none());
        scope.paused = false;
        scope.metadata = false;
        assert!(choose(&scope, Some(first))?.is_none());
        scope.metadata = true;
        Ledger::open(&path)?.save("actors", 1, &State::default())?;
        assert!(choose(&scope, Some(first)).is_err());
        assert_eq!(choose(&scope, None)?.map(|i| i.kind), Some("roster"));
        Ok(())
    }

    #[test]
    fn private_data_never_implies_identity_consent() {
        let mut scope = Scope {
            metadata: true,
            ..Scope::default()
        };
        assert!(!scope.private_enabled("identities"));
        assert!(!scope.private_enabled("attribution"));
        assert!(!scope.private_enabled("vocabulary"));
        assert!(!scope.private_enabled("searches"));
        assert!(!scope.private_enabled("views"));
        assert!(!scope.private_enabled("atlas"));
        scope.metadata = false;
        scope.identities = true;
        assert!(scope.has_private());
        assert!(scope.private_enabled("identities"));
        assert!(!scope.private_enabled("roster"));
    }
    #[test]
    fn excluding_a_session_preserves_its_server_chapters() {
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let old = json!({one.to_string():[1],two.to_string():[2]});
        let mut incoming = json!({});
        keep_unselected("chapters", &mut incoming, &old, &[one].into());
        assert_eq!(incoming, json!({two.to_string():[2]}));
    }
}
