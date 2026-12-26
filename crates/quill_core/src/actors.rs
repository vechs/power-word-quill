//! Campaign catalogue and independent, inheritable session casts.
use crate::{archive, invalid, StorageResult};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};
use uuid::Uuid;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Cast {
    groups: BTreeMap<String, Vec<String>>,
    pub(crate) stages: BTreeMap<Uuid, Vec<String>>,
}

/// Campaign catalogue and cast for the selected session.
#[derive(Serialize)]
pub struct State {
    /// All actor names in the campaign.
    pub actors: Vec<String>,
    /// Named groups and their member actors.
    pub groups: BTreeMap<String, Vec<String>>,
    /// Actors on stage in the selected session.
    pub current: Vec<String>,
    // The desktop needs each row's own cast in All sessions. Reuse the
    // already loaded file without expanding the public state or assistant input.
    /// Casts indexed by session for multi-session edits.
    #[serde(skip)]
    pub stages: BTreeMap<Uuid, Vec<String>>,
}

debug_summary!(State, "actors" => actors.len(), "groups" => groups.len(), "current" => current.len());

impl State {
    /// Transcript choices combine the shared cast with the campaign's default actors.
    /// A default does not implicitly join any session or the GM's live cast.
    pub fn picker_actors(
        &self,
        sessions: impl IntoIterator<Item = Uuid>,
        campaign: &crate::campaigns::Campaign,
    ) -> Vec<String> {
        self.choices(sessions, campaign.default_actors.values())
    }

    /// Return actors present in every requested cast.
    pub fn shared_actors(&self, sessions: impl IntoIterator<Item = Uuid>) -> Vec<String> {
        self.choices(sessions, std::iter::empty())
    }

    fn choices<'a>(
        &'a self,
        sessions: impl IntoIterator<Item = Uuid>,
        defaults: impl Iterator<Item = &'a String>,
    ) -> Vec<String> {
        let mut sessions = sessions.into_iter();
        let Some(first) = sessions.next() else {
            return Vec::new();
        };
        let mut choices = BTreeMap::new();
        for name in self.stages.get(&first).into_iter().flatten() {
            choices.entry(name.to_lowercase()).or_insert(name.as_str());
        }
        for id in sessions {
            if choices.is_empty() {
                break;
            }
            let names: std::collections::HashSet<_> = self
                .stages
                .get(&id)
                .into_iter()
                .flatten()
                .map(|name| name.to_lowercase())
                .collect();
            choices.retain(|key, _| names.contains(key));
        }
        for name in defaults
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
        {
            choices.entry(name.to_lowercase()).or_insert(name);
        }
        choices.into_values().map(str::to_owned).collect()
    }
}

fn read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> StorageResult<T> {
    Ok(serde_json::from_value::<Option<T>>(archive::read_json(path)?)?.unwrap_or_default())
}

fn add(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|s| s == name) {
        list.push(name.into());
        list.sort_by_cached_key(|s| s.to_lowercase());
    }
}

impl Cast {
    fn into_state(self, actors: Vec<String>, session: Option<Uuid>) -> State {
        State {
            actors,
            groups: self.groups,
            current: session
                .and_then(|id| self.stages.get(&id).cloned())
                .unwrap_or_default(),
            stages: self.stages,
        }
    }
}

pub(crate) fn rename(
    folder: &Path,
    session: Option<Uuid>,
    original: &str,
    replacement: &str,
    save_defaults: impl FnOnce() -> StorageResult<()>,
) -> StorageResult<State> {
    let roster = folder.join("actors.json");
    let path = folder.join("Cast.json");
    let mut actors: Vec<String> = read(&roster)?;
    let mut cast: Cast = read(&path)?;
    if replacement.is_empty() || replacement.contains(['\r', '\n']) {
        return Err(invalid("Enter a name on one line."));
    }
    if !actors.iter().any(|name| name == original) {
        return Err(invalid("Choose an actor from this campaign."));
    }
    if original == replacement {
        return Ok(cast.into_state(actors, session));
    }
    let folded = replacement.to_lowercase();
    if actors
        .iter()
        .any(|name| name != original && name.to_lowercase() == folded)
    {
        return Err(invalid("An actor with that name already exists."));
    }

    // Names are keys in both files. Keep the originals for rollback if a later
    // write fails, and leave the session journals and published feeds alone.
    let _edits = archive::session_edits(
        folder,
        cast.stages
            .iter()
            .filter_map(|(&id, names)| names.iter().any(|n| n == original).then_some(id)),
    )?;
    let old_actors = serde_json::to_value(&actors)?;
    let old_cast = serde_json::to_value(&cast)?;
    for list in std::iter::once(&mut actors)
        .chain(cast.groups.values_mut())
        .chain(cast.stages.values_mut())
    {
        let before = list.len();
        list.retain(|name| name != original);
        if list.len() != before {
            add(list, replacement);
        }
    }
    let new_cast = serde_json::to_value(&cast)?;
    archive::write_json(&roster, &serde_json::to_value(&actors)?)?;
    if new_cast != old_cast {
        if let Err(error) = archive::write_json(&path, &new_cast) {
            archive::write_json(&roster, &old_actors)?;
            return Err(error);
        }
    }
    if let Err(error) = save_defaults() {
        let restore = archive::write_json(&roster, &old_actors);
        if new_cast != old_cast {
            archive::write_json(&path, &old_cast)?;
        }
        restore?;
        return Err(error);
    }
    Ok(cast.into_state(actors, session))
}

pub(crate) fn forget(
    folder: &Path,
    sessions: &std::collections::HashSet<Uuid>,
) -> StorageResult<()> {
    let path = folder.join("Cast.json");
    let mut cast: Cast = read(&path)?;
    let before = cast.stages.len();
    cast.stages.retain(|id, _| !sessions.contains(id));
    if before != cast.stages.len() {
        archive::write_json(&path, &serde_json::to_value(cast)?)?;
    }
    Ok(())
}

/// Read the catalogue, applying the requested edit first if supplied.
///
/// # Errors
/// Rejects unknown actors and invalid names. Reading or saving the catalogue or cast can
/// also fail.
pub fn state(
    folder: &Path,
    session: Option<Uuid>,
    inherit: Option<Uuid>,
    action: &str,
    name: &str,
    group: &str,
) -> StorageResult<State> {
    let path = folder.join("Cast.json");
    let roster = folder.join("actors.json");
    let mut actors: Vec<String> = read(&roster)?;
    let mut cast: Cast = read(&path)?;
    let name = name.trim();
    let group = group.trim();
    if (!action.is_empty() && action != "group" && name.is_empty())
        || [name, group].iter().any(|s| s.contains(['\r', '\n']))
    {
        return Err(invalid("Enter a name on one line."));
    }
    let existing = actors
        .iter()
        .find(|s| s.to_lowercase() == name.to_lowercase())
        .cloned();
    let name = existing.as_deref().unwrap_or(name);
    if matches!(action, "remove" | "assign" | "import") && existing.is_none() {
        return Err(invalid("Choose an actor from this campaign."));
    }
    let _edits = match action {
        "remove" => Some(archive::session_edits(
            folder,
            cast.stages
                .iter()
                .filter_map(|(&id, names)| names.iter().any(|n| n == name).then_some(id)),
        )?),
        "add" | "import" | "dismiss" => session
            .map(|id| archive::session_edit(folder, id))
            .transpose()?,
        _ if inherit.is_some() => session
            .map(|id| archive::session_edit(folder, id))
            .transpose()?,
        _ => None,
    };
    let mut save_cast = !action.is_empty();
    if let (Some(id), Some(previous)) = (session, inherit) {
        if !cast.stages.contains_key(&id) {
            let previous = cast.stages.get(&previous).cloned().unwrap_or_default();
            cast.stages.insert(id, previous);
            save_cast = true;
        }
    }
    match action {
        "" => {}
        "group" => {
            if group.is_empty()
                || cast
                    .groups
                    .keys()
                    .any(|g| g.to_lowercase() == group.to_lowercase())
            {
                return Err(invalid("Enter a unique group name."));
            }
            cast.groups.insert(group.into(), Vec::new());
        }
        "add" | "assign" => {
            if action == "add" {
                add(&mut actors, name);
                if let Some(id) = session {
                    add(cast.stages.entry(id).or_default(), name);
                }
            }
            if action == "assign" || !group.is_empty() {
                for members in cast.groups.values_mut() {
                    members.retain(|s| s != name);
                }
                if !group.is_empty() {
                    add(
                        cast.groups
                            .get_mut(group)
                            .ok_or_else(|| invalid("Choose an existing group."))?,
                        name,
                    );
                }
            }
        }
        "remove" => {
            actors.retain(|s| s != name);
            for members in cast.groups.values_mut().chain(cast.stages.values_mut()) {
                members.retain(|s| s != name);
            }
        }
        "import" | "dismiss" => {
            let id = session.ok_or_else(|| invalid("Select a session first."))?;
            let current = cast.stages.entry(id).or_default();
            if action == "import" {
                add(current, name);
            } else {
                current.retain(|s| s != name);
            }
        }
        _ => return Err(invalid("Unknown actor action.")),
    }
    if matches!(action, "add" | "remove") {
        archive::write_json(&roster, &serde_json::to_value(&actors)?)?;
    }
    if save_cast {
        archive::write_json(&path, &serde_json::to_value(&cast)?)?;
    }
    Ok(cast.into_state(actors, session))
}

#[test]
fn picker_uses_only_the_target_sessions_and_keeps_other_casts_private() -> StorageResult<()> {
    let d = tempfile::tempdir()?;
    let (a, b, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let act = |session, action, name| state(d.path(), session, None, action, name, "");
    act(None, "add", "Test")?;
    act(Some(a), "add", "Mira")?;
    act(Some(a), "add", "Bryn")?;
    act(Some(b), "import", "Bryn")?;
    let all = act(None, "", "")?;
    assert_eq!(all.shared_actors([a]), ["Bryn", "Mira"]);
    assert_eq!(all.shared_actors([b, a]), ["Bryn"]);
    assert!(all.shared_actors([a, other]).is_empty());
    assert!(all.shared_actors([]).is_empty());
    assert!(serde_json::to_value(&all)?.get("stages").is_none());
    let changed = act(Some(b), "dismiss", "Bryn")?;
    assert!(changed.shared_actors([a, b]).is_empty());
    assert_eq!(changed.shared_actors([a]), ["Bryn", "Mira"]);
    Ok(())
}

#[test]
fn transcript_picker_adds_defaults_without_changing_the_cast() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let mut campaign = crate::campaigns::create(dir.path(), "Harbour", "Server")?;
    campaign.default_actors = [
        ("Robin".into(), "MIRA".into()),
        ("Taylor".into(), "Ash".into()),
        ("Sam".into(), "ash".into()),
    ]
    .into();
    let (a, b, empty) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let act = |session, action, name| state(dir.path(), session, None, action, name, "");
    act(None, "add", "Offstage")?;
    act(Some(a), "add", "Mira")?;
    act(Some(a), "add", "Bryn")?;
    act(Some(b), "import", "Bryn")?;
    let all = act(None, "", "")?;
    assert_eq!(all.picker_actors([a], &campaign), ["ash", "Bryn", "Mira"]);
    assert_eq!(
        all.picker_actors([a, b], &campaign),
        ["ash", "Bryn", "MIRA"]
    );
    assert_eq!(all.picker_actors([empty], &campaign), ["ash", "MIRA"]);
    assert!(all.picker_actors([], &campaign).is_empty());
    assert_eq!(all.shared_actors([a]), ["Bryn", "Mira"]);
    Ok(())
}

#[test]
fn cast_inherits_once_and_stays_independent() -> StorageResult<()> {
    let d = tempfile::tempdir()?;
    let a = Some(Uuid::new_v4());
    let b = Some(Uuid::new_v4());
    let act =
        |sid, previous, action, name, group| state(d.path(), sid, previous, action, name, group);
    act(a, None, "group", "", "North")?;
    act(a, None, "add", "Mira", "North")?;
    assert_eq!(act(b, a, "", "", "")?.current, ["Mira"]);
    act(b, None, "dismiss", "Mira", "")?;
    assert!(act(b, a, "", "", "")?.current.is_empty());
    assert_eq!(act(a, None, "", "", "")?.current, ["Mira"]);
    act(b, None, "import", "Mira", "")?;
    assert!(act(a, None, "remove", "mira", "")?.groups["North"].is_empty());
    assert!(act(b, None, "", "", "")?.current.is_empty());
    Ok(())
}

#[test]
fn rename_updates_the_campaign_without_rewriting_history() -> StorageResult<()> {
    use crate::campaigns;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let campaign = campaigns::create(root, "Harbour", "Server")?;
    let folder = root.join(&campaign.name).join(".callnotes");
    campaigns::update_roster(
        root,
        campaign.id,
        &campaign.name,
        &campaign.server_name,
        vec!["Robin".into(), "Sam".into()],
        Some(&BTreeMap::from([
            ("Robin".into(), "mira".into()),
            ("Sam".into(), "Bryn".into()),
        ])),
    )?;
    let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    state(&folder, None, None, "group", "", "Crew")?;
    state(&folder, Some(a), None, "add", "Mira", "Crew")?;
    state(&folder, Some(a), None, "add", "Bryn", "Crew")?;
    state(&folder, Some(b), None, "import", "Mira", "")?;
    state(&folder, Some(c), None, "import", "Bryn", "")?;
    let feed = root.join(&campaign.name).join(format!("{a}.jsonl"));
    let line = "{\"seq\":1,\"type\":\"speech\",\"actor\":\"Mira\"}\n";
    std::fs::write(&feed, line)?;

    let rename = |old, new| campaigns::rename_actor(root, campaign.id, Some(a), old, new);
    for invalid in ["  ", "bRyN", "two\nlines"] {
        assert!(rename("Mira", invalid).is_err());
    }
    assert!(rename("Missing", "New").is_err());
    let (_, updated) = rename("Mira", "  Astra  ")?;
    assert_eq!(updated.current, ["Astra", "Bryn"]);
    assert_eq!(updated.groups["Crew"], ["Astra", "Bryn"]);
    rename("Astra", "ASTRA")?;
    let reopened = state(&folder, None, None, "", "", "")?;
    assert_eq!(reopened.actors, ["ASTRA", "Bryn"]);
    assert_eq!(reopened.stages[&a], ["ASTRA", "Bryn"]);
    assert_eq!(reopened.stages[&b], ["ASTRA"]);
    assert_eq!(reopened.stages[&c], ["Bryn"]);
    let saved = &campaigns::load(root)?[0];
    assert_eq!(saved.default_actor("Robin"), Some("ASTRA"));
    assert_eq!(saved.default_actor("Sam"), Some("Bryn"));
    assert_eq!(std::fs::read_to_string(feed)?, line);
    Ok(())
}

#[test]
fn rename_restores_both_files_if_defaults_cannot_be_saved() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let session = Some(Uuid::new_v4());
    state(dir.path(), session, None, "add", "Mira", "")?;
    assert!(rename(dir.path(), session, "Mira", "Astra", || Err(invalid(
        "write failed"
    )))
    .is_err());
    let cast = state(dir.path(), session, None, "", "", "")?;
    assert_eq!(cast.actors, ["Mira"]);
    assert_eq!(cast.current, ["Mira"]);
    Ok(())
}
