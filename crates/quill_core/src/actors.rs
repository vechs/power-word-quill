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
    /// Return actors present in every requested cast.
    pub fn shared_actors(&self, sessions: impl IntoIterator<Item = Uuid>) -> Vec<String> {
        let mut sessions = sessions.into_iter();
        let Some(first) = sessions.next().and_then(|id| self.stages.get(&id)) else {
            return Vec::new();
        };
        let mut choices = first.clone();
        for id in sessions {
            let Some(cast) = self.stages.get(&id) else {
                return Vec::new();
            };
            let names: std::collections::HashSet<_> = cast.iter().collect();
            choices.retain(|actor| names.contains(actor));
            if choices.is_empty() {
                break;
            }
        }
        choices.sort_by_cached_key(|name| name.to_lowercase());
        choices.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        choices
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
    Ok(State {
        actors,
        groups: cast.groups,
        current: session
            .and_then(|id| cast.stages.get(&id).cloned())
            .unwrap_or_default(),
        stages: cast.stages,
    })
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
