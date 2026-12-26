//! Irreversible removal is intentionally separate from ordinary bin/restore.
//! Kept sessions still need their immutable journal as the basis for future
//! JSONL appends and manual anchors. Apply exclusions *after* replay.
use crate::{actors, archive::*, invalid, obsidian, StorageResult};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(crate) fn ids(path: &Path) -> StorageResult<HashSet<Uuid>> {
    Ok(serde_json::from_value::<Option<_>>(read_json(path)?)?.unwrap_or_default())
}

fn ordinary(path: &Path) -> StorageResult<()> {
    if path.is_symlink() {
        return Err(invalid(
            "Refusing to empty the Bin through a symbolic link.",
        ));
    }
    Ok(())
}

fn targets(folder: &Path) -> StorageResult<Vec<(Uuid, PathBuf)>> {
    if folder.file_name().and_then(|n| n.to_str()) != Some(".callnotes") {
        return Err(invalid(
            "Choose a campaign archive before emptying the Bin.",
        ));
    }
    let bin = folder.join("Bin");
    let shared = folder.join("SharedAudio");
    for dir in [folder, &bin, &shared] {
        ordinary(dir)?;
    }
    let mut targets = Vec::new();
    if bin.try_exists()? {
        for entry in fs::read_dir(&bin)? {
            let path = entry?.path();
            let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<Uuid>().ok())
            else {
                continue;
            };
            ordinary(&path)?;
            if !(path.is_dir() && path.extension().is_some_and(|ext| ext == "session")
                || path.is_file() && path.extension().is_some_and(|ext| ext == "jsonl"))
            {
                continue;
            }
            if package(folder, id).try_exists()?
                || folder
                    .join(format!("{}.jsonl", id.to_string().to_uppercase()))
                    .try_exists()?
            {
                return Err(invalid("A session is present in both history and the Bin."));
            }
            targets.push((id, path));
        }
    }
    Ok(targets)
}

/// List the identifiers of whole sessions in the campaign Bin.
///
/// # Errors
/// Returns an error if the Bin cannot be enumerated.
pub fn binned_sessions(folder: &Path) -> StorageResult<BTreeSet<Uuid>> {
    Ok(targets(folder)?.into_iter().map(|(id, _)| id).collect())
}

/// Permanently purge binned data while retaining audio needed by surviving sessions.
///
/// # Errors
/// Fails if the archive cannot be inspected or the requested purge cannot be completed
/// safely.
pub fn empty_bin(folder: &Path) -> StorageResult<()> {
    let _edits = preflight(folder)?;
    purge(folder, targets(folder)?)
}

/// Confirm the exact set of whole sessions again before touching either store.
/// Entry-only deletions have no corresponding vault action.
///
/// # Errors
/// Rejects stale selections and unsafe or ambiguous note paths. Moving notes or purging the
/// Bin can also fail.
pub fn empty_bin_with_notes(
    folder: &Path,
    vault: Option<&Path>,
    choices: &BTreeMap<Uuid, obsidian::NoteAction>,
) -> StorageResult<usize> {
    let targets = targets(folder)?;
    let ids: BTreeSet<_> = targets.iter().map(|(id, _)| *id).collect();
    if !ids.iter().eq(choices.keys()) {
        return Err(invalid(
            "The Bin changed. Reopen Empty Bin to review the sessions.",
        ));
    }
    let _edits = preflight(folder)?;
    obsidian::with_note_cleanup(vault, choices, || purge(folder, targets))
}

fn preflight(folder: &Path) -> StorageResult<SessionEdit> {
    let mut affected = Vec::new();
    for package in list_packages(folder)? {
        ordinary(&package)?;
        if !ids(&package.join("binned-entries.json"))?.is_empty() {
            let id = package
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| invalid("Invalid session package."))?;
            affected.push(id);
        }
    }
    session_edits(folder, affected)
}

fn purge(folder: &Path, targets: Vec<(Uuid, PathBuf)>) -> StorageResult<()> {
    let bin = folder.join("Bin");
    let shared = folder.join("SharedAudio");
    let sessions = targets.iter().map(|(id, _)| *id).collect();
    let mut deleted = HashSet::new();
    for dir in list_packages(folder)? {
        ordinary(&dir)?;
        let path = dir.join("binned-entries.json");
        let binned = ids(&path)?;
        if binned.is_empty() {
            continue;
        }
        let removed = dir.join("removed-entries.json");
        let mut excluded = ids(&removed)?;
        excluded.extend(&binned);
        if dir.join("chapters.json").try_exists()? {
            let mut notes = crate::chapters::Notes::read(&dir)?;
            notes.retain(|id| !excluded.contains(&id));
            notes.write(&dir)?;
        }
        let highlights = dir.join("highlights.json");
        let mut data = read_json(&highlights)?;
        if let Some(items) = data.as_array_mut() {
            items.retain(|item| line_id(item, "lineID").is_none_or(|id| !excluded.contains(&id)));
            write_json(&highlights, &data)?;
        }
        write_json(&removed, &json!(excluded))?;
        write_json(&path, &json!([]))?;
        deleted.extend(binned);
    }
    deleted.extend(load(&bin)?.iter().filter_map(|line| line_id(line, "id")));
    let reviewed = folder.join("ReviewedEntries.json");
    let mut data = read_json(&reviewed)?;
    if let Some(entries) = data.as_object_mut() {
        entries.retain(|key, _| {
            key.parse::<Uuid>()
                .map_or(true, |id| !deleted.contains(&id))
        });
        write_json(&reviewed, &data)?;
    }
    let needed: HashSet<_> = load(folder)?
        .iter()
        .filter_map(|line| line_id(line, "audioSessionID"))
        .collect();
    crate::review::learning::purge(folder, &sessions, &deleted)?;
    crate::assistant::discard(folder, &deleted);
    actors::forget(folder, &sessions)?;
    for (id, path) in targets {
        if needed.contains(&id) && path.is_dir() {
            // Preserve source audio for surviving text-only merges without
            // reintroducing the source session into either session picker.
            let dest = package(&shared, id);
            ordinary(&dest)?;
            directory(&dest)?;
            for file in fs::read_dir(&path)? {
                let file = file?;
                let name = file.file_name();
                let filename = name.to_string_lossy();
                if matches!(
                    filename.as_ref(),
                    "recording-format.json" | "recording-start.json"
                ) || filename.starts_with("recording.")
                {
                    ordinary(&file.path())?;
                    let to = dest.join(name);
                    if to.try_exists()? {
                        return Err(invalid("Conflicting shared recording."));
                    }
                    fs::rename(file.path(), to)?;
                }
            }
        }
        let feed = folder
            .parent()
            .ok_or_else(|| invalid("Missing campaign directory."))?
            .join(format!("{}.jsonl", id.to_string().to_uppercase()));
        // A newer file created at the same path is independent of the
        // withdrawn feed. Older bins left their only copy at the public path.
        if (!path.is_dir() || !path.join(WITHDRAWN).try_exists()?) && feed.try_exists()? {
            fs::remove_file(feed)?;
        }
        if path.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    for path in list_packages(&shared)? {
        if let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<Uuid>().ok())
        {
            if !needed.contains(&id) {
                ordinary(&path)?;
                fs::remove_dir_all(path)?;
            }
        }
    }
    crate::storage::after_purge(folder);
    Ok(())
}

#[test]
fn purge_keeps_shared_audio_and_public_history() -> StorageResult<()> {
    let root = tempfile::tempdir()?;
    let folder = root.path().join(".callnotes");
    let session = Uuid::new_v4();
    let source = Uuid::new_v4();
    let deleted = Uuid::new_v4();
    let package1 = prepare_package(&folder, session)?;
    let original = prepare_package(&folder, source)?;
    fs::write(original.join("recording.wav"), "samples")?;
    append_line(
        &folder,
        session,
        &json!({"id":deleted,"session":session,"time":1}),
    )?;
    append_line(
        &folder,
        session,
        &json!({"id":Uuid::new_v4(),"session":session,"time":2,"audioSessionID":source}),
    )?;
    let feed = root
        .path()
        .join(format!("{}.jsonl", session.to_string().to_uppercase()));
    fs::write(&feed, "original")?;
    write_json(&package1.join("binned-entries.json"), &json!([deleted]))?;
    move_session(&folder, source, true)?;
    empty_bin(&folder)?;
    empty_bin(&folder)?;
    assert_eq!(load(&folder)?.len(), 1);
    assert!(list_packages(&folder.join("Bin"))?.is_empty());
    assert_eq!(fs::read_to_string(feed)?, "original");
    assert!(package(&folder.join("SharedAudio"), source)
        .join("recording.wav")
        .is_file());
    Ok(())
}

#[test]
fn session_feed_follows_the_bin_and_restores_exact_bytes() -> StorageResult<()> {
    let root = tempfile::tempdir()?;
    let folder = root.path().join(".callnotes");
    let id = Uuid::new_v4();
    prepare_package(&folder, id)?;
    let feed = root
        .path()
        .join(format!("{}.jsonl", id.to_string().to_uppercase()));
    let bytes = b"{\"seq\":1}\n";
    fs::write(&feed, bytes)?;
    move_session(&folder, id, true)?;
    assert!(!feed.exists());
    fs::write(&feed, "unexpected")?;
    assert!(move_session(&folder, id, false).is_err());
    assert_eq!(fs::read(&feed)?, b"unexpected");
    fs::remove_file(&feed)?;
    move_session(&folder, id, false)?;
    assert_eq!(fs::read(&feed)?, bytes);
    move_session(&folder, id, true)?;
    empty_bin(&folder)?;
    assert!(!feed.exists());
    assert!(!package(&folder.join("Bin"), id).exists());
    Ok(())
}
