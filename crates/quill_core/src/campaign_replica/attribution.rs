//! Only stable track IDs and user-visible names cross the private link.
use super::*;
use crate::{recording, review};
use std::fs;

#[derive(Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
struct Labels {
    guests: Vec<String>,
    tracks: BTreeMap<Uuid, String>,
}

fn validate(labels: &Labels) -> StorageResult<()> {
    let mut seen = BTreeSet::new();
    let bad = |s: &str| {
        s.is_empty()
            || s.trim() != s
            || s.chars().any(char::is_control)
            || s.to_lowercase().starts_with("discord:")
    };
    if labels.guests.len() > 1024
        || labels.tracks.len() > 1024
        || labels.guests.iter().any(|g| {
            bad(g)
                || g.chars().count() > 80
                || matches!(
                    g.to_lowercase().as_str(),
                    "you" | "microphone" | "discord speaker"
                )
                || !seen.insert(g.to_lowercase())
        })
        || labels
            .tracks
            .iter()
            .any(|(id, s)| id.is_nil() || bad(s) || s.chars().count() > 160)
    {
        return Err(invalid("Invalid speaker labels"));
    }
    Ok(())
}

fn read(folder: &Path, sid: Uuid) -> StorageResult<Labels> {
    let dir = archive::package(folder, sid);
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(invalid("Invalid session package"));
    }
    let guests = review::session_guests(folder, sid);
    let path = dir.join("session-guests.json");
    match fs::symlink_metadata(&path) {
        Ok(m)
            if m.is_file()
                && m.len() <= 256 * 1024
                && archive::read_json(&path)? == json!(guests) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err(invalid("Cannot read guest names")),
    }
    let tracks = recording::speaker_tracks(&dir.join("recording.microphone.wav"))?;
    let tracks = if tracks.is_empty() {
        // Recovery may include a mixed recording without any isolated WAVs.
        // Keep the reviewed names inert until matching tracks exist.
        let saved = dir.join("recovered-speaker-labels.json");
        match fs::symlink_metadata(&saved) {
            Ok(m) if m.is_file() && m.len() <= 1024 * 1024 => {
                serde_json::from_value(archive::read_json(&saved)?)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            _ => return Err(invalid("Invalid recovered speaker labels")),
        }
    } else {
        tracks.into_iter().map(|t| (t.id, t.speaker)).collect()
    };
    let labels = Labels { guests, tracks };
    validate(&labels)?;
    Ok(labels)
}

pub(super) fn snapshot(folder: &Path, ids: &BTreeSet<Uuid>) -> StorageResult<Value> {
    let mut out = json!({});
    for &sid in ids {
        let labels = read(folder, sid)?;
        if labels != Labels::default() {
            out[sid.to_string()] = serde_json::to_value(labels)?;
        }
    }
    Ok(out)
}

pub(super) fn apply(folder: &Path, ids: &BTreeSet<Uuid>, body: &Value) -> StorageResult<()> {
    let _guard = archive::session_edits(folder, ids.iter().copied())?;
    let mut changes = Vec::new();
    for &sid in ids {
        let dir = archive::package(folder, sid);
        let old = read(folder, sid)?;
        let labels: Labels = match body.get(sid.to_string()) {
            Some(raw) => serde_json::from_value(raw.clone())?,
            None => Labels::default(),
        };
        validate(&labels)?;
        if old.guests != labels.guests {
            let guests = json!(labels.guests);
            if serde_json::to_vec(&guests)?.len() > 256 * 1024 {
                return Err(invalid("Too many guests"));
            }
            changes.push((dir.join("session-guests.json"), guests));
        }
        if old.tracks != labels.tracks {
            let tracks = recording::speaker_tracks(&dir.join("recording.microphone.wav"))?;
            if tracks.is_empty() {
                changes.push((
                    dir.join("recovered-speaker-labels.json"),
                    json!(labels.tracks),
                ));
            } else {
                if old.tracks.keys().ne(labels.tracks.keys()) {
                    return Err(invalid("Speaker tracks do not match this recording"));
                }
                let speakers: Vec<_> = tracks
                    .iter()
                    .map(|t| json!({"id":t.id,"speaker":labels.tracks[&t.id]}))
                    .collect();
                changes.push((
                    dir.join("recording.speakers.json"),
                    json!({"version":1,"speakers":speakers}),
                ));
            }
        }
    }
    for (path, data) in changes {
        archive::write_json(&path, &data)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_scopes_guests_without_inventing_audio() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path();
        let sid = Uuid::new_v4();
        let other = Uuid::new_v4();
        archive::prepare_package(folder, sid)?;
        archive::prepare_package(folder, other)?;
        let ids = BTreeSet::from([sid]);
        let mut data = json!({sid.to_string():{"guests":["Robin"],"tracks":{Uuid::new_v4().to_string():"Casey"}}});
        apply(folder, &ids, &data)?;
        assert_eq!(snapshot(folder, &ids)?, data);
        assert!(review::session_guests(folder, other).is_empty());
        assert!(recording::speaker_tracks(
            &archive::package(folder, sid).join("recording.microphone.wav")
        )?
        .is_empty());
        data[sid.to_string()]["guests"] = json!(["discord:12345678901234567"]);
        assert!(apply(folder, &ids, &data).is_err());
        assert_eq!(review::session_guests(folder, sid), ["Robin"]);
        Ok(())
    }
    #[test]
    fn vocabulary_excludes_learning_history_and_keeps_consent_local() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let mut local = Memory::default();
        local.enabled = true;
        assert!(local.add_pronunciation("harbor", "Harbour"));
        local.set_paused("harbor", "Harbour", true);
        let body = local.approved()?;
        assert_eq!(body, json!({r#"["harbor","Harbour"]"#:true}));
        Memory::default().replace_approved(root.path(), &body)?;
        let copy = Memory::load(root.path())?;
        assert!(!copy.enabled);
        assert_eq!(copy.approved()?, body);
        assert!(copy
            .replace_approved(root.path(), &json!({"examples":[]}))
            .is_err());
        Ok(())
    }
}
