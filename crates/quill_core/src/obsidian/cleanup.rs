//! Reversible staging for explicitly selected Obsidian note pairs. No filenames
//! are accepted from the UI and no player Markdown is regenerated.
use super::{check_root, directory, CURRENT, LEGACY, WRITER};
use crate::{invalid, StorageResult};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Vault note policy for a permanently purged session.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NoteAction {
    /// Leave both notes in place.
    #[default]
    Keep,
    /// Move matching notes into the vault archive.
    Archive,
    /// Remove the notes once the session purge succeeds.
    Delete,
}

// Obsidian can reorder properties, change quoting or normalize line endings.
// Only accept a single top-level UUID in a closed frontmatter block. A link,
// filename, copied embed or mention in the body is never evidence of ownership.
fn owner(path: &Path) -> StorageResult<Option<Uuid>> {
    let mut lines = BufReader::new(fs::File::open(path)?.take(64 * 1024)).lines();
    let Some(first) = lines.next().transpose()? else {
        return Ok(None);
    };
    if first.trim_start_matches('\u{feff}') != "---" {
        return Ok(None);
    }
    let mut id = None;
    for line in lines {
        let line = line?;
        if line == "---" {
            return Ok(id);
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key != CURRENT.session_key && key != LEGACY.session_key {
            continue;
        }
        let value = value.trim();
        let value = ['"', '\'']
            .into_iter()
            .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
            .unwrap_or(value);
        if id.is_some() {
            return Ok(None);
        }
        let Ok(uuid) = value.parse() else {
            return Ok(None);
        };
        id = Some(uuid);
    }
    Ok(None)
}

struct Note {
    id: Uuid,
    source: PathBuf,
    destination: PathBuf,
    delete: bool,
}

// Unlike rename on Unix, a hard link fails if the target already exists.
// Both paths stay on the same vault volume. Never replace a conflicting note.
fn move_note(from: &Path, to: &Path) -> StorageResult<()> {
    fs::hard_link(from, to).map_err(|e| {
        invalid(format!(
            "Could not move {} to {}. {e}",
            from.display(),
            to.display()
        ))
    })?;
    if let Err(error) = fs::remove_file(from) {
        fs::remove_file(to)?;
        return Err(error.into());
    }
    Ok(())
}

fn check_directory(path: &Path) -> StorageResult<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(invalid(format!(
            "Expected a regular vault folder at {}",
            path.display()
        ))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn discover(vault: &Path, choices: &BTreeMap<Uuid, NoteAction>) -> StorageResult<Vec<Note>> {
    let mut found = BTreeMap::new();
    for (folder, role) in [
        (CURRENT.folder, "generated"),
        (LEGACY.folder, "generated"),
        ("Player Notes", "player"),
    ] {
        let root = vault.join(folder);
        let sessions = root.join("Sessions");
        if !check_directory(&root)? || !check_directory(&sessions)? {
            continue;
        }
        for entry in fs::read_dir(&sessions)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file()
                || entry.file_name().to_string_lossy().starts_with('.')
                || !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            let Some(id) = owner(&path)? else { continue };
            let Some(&action) = choices.get(&id) else {
                continue;
            };
            if action == NoteAction::Keep {
                continue;
            }
            if found.insert((id, role), (path, action)).is_some() {
                return Err(invalid(format!(
                    "Multiple {role} notes identify session {id}. Choose Keep or resolve the duplicate first."
                )));
            }
        }
    }
    let mut notes = Vec::new();
    for ((id, role), (source, action)) in found {
        let delete = action == NoteAction::Delete;
        // Pending deletes remain recoverable until the campaign purge succeeds.
        let destination = if delete {
            vault.join(format!(".pwq-pending-{}-{role}-{id}.md", Uuid::new_v4()))
        } else {
            directory(vault, "Archived")?.join(format!("{role}-{id}.md"))
        };
        if destination.is_symlink() || destination.try_exists()? {
            return Err(invalid(format!(
                "A note already exists at {}. Choose Keep or move it before retrying.",
                destination.display()
            )));
        }
        notes.push(Note {
            id,
            source,
            destination,
            delete,
        });
    }
    Ok(notes)
}

pub(crate) fn with_note_cleanup(
    vault: Option<&Path>,
    choices: &BTreeMap<Uuid, NoteAction>,
    purge: impl FnOnce() -> StorageResult<()>,
) -> StorageResult<usize> {
    if choices.values().all(|action| *action == NoteAction::Keep) {
        purge()?;
        return Ok(0);
    }
    let vault = vault.ok_or_else(|| invalid("The campaign vault was disconnected."))?;
    check_root(vault)?;
    let _guard = WRITER
        .lock()
        .map_err(|_| invalid("Unable to update vault."))?;
    let notes = discover(vault, choices)?;
    let mut moved = 0;
    let result = (|| -> StorageResult<()> {
        for note in &notes {
            let dir = note
                .source
                .parent()
                .ok_or_else(|| invalid("Missing vault note directory."))?;
            if !check_directory(vault)?
                || !check_directory(
                    note.destination
                        .parent()
                        .ok_or_else(|| invalid("Missing vault note directory."))?,
                )?
                || !check_directory(
                    dir.parent()
                        .ok_or_else(|| invalid("Missing vault note directory."))?,
                )?
                || !check_directory(dir)?
                || !fs::symlink_metadata(&note.source)?.is_file()
                || owner(&note.source)? != Some(note.id)
            {
                return Err(invalid(
                    "A session note changed. Review the vault before retrying.",
                ));
            }
            move_note(&note.source, &note.destination)?;
            moved += 1;
        }
        purge()
    })();
    if let Err(error) = result {
        let mut conflicts = Vec::new();
        for note in notes[..moved].iter().rev() {
            if move_note(&note.destination, &note.source).is_err() {
                conflicts.push(note.destination.display().to_string());
            }
        }
        if !conflicts.is_empty() {
            return Err(invalid(format!(
                "{error} Recover the original notes from {}",
                conflicts.join(", ")
            )));
        }
        return Err(error);
    }
    let mut failed = Vec::new();
    for note in notes.iter().filter(|n| n.delete) {
        if let Err(err) = fs::remove_file(&note.destination) {
            failed.push(format!("{} ({err})", note.destination.display()));
        }
    }
    if !failed.is_empty() {
        return Err(invalid(format!(
            "Bin emptied. Could not delete staged notes at {}",
            failed.join(", ")
        )));
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{archive, chapters};
    use serde_json::json;

    #[test]
    fn purge_scopes_actions_to_whole_sessions_and_preserves_note_bytes() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let vault = temp.path().join("Vault");
        let folder = temp.path().join("Game/.callnotes");
        let player = vault.join("Player Notes/Sessions");
        let generated = vault.join(CURRENT.folder).join("Sessions");
        let [archive_id, delete, keep, live] = [(); 4].map(|_| Uuid::new_v4());
        fs::create_dir(&vault)?;
        for (number, id) in [archive_id, delete, keep, live].into_iter().enumerate() {
            let _ = archive::prepare_package(&folder, id)?;
            let _ = chapters::request(json!({"action":"live","folder":folder,"session":id,
                "vault":vault,"campaign":"Game","number":number+1,"start":3.0,"date":"2026-12-03"}))?;
            if id != live {
                archive::move_session(&folder, id, true)?;
            }
        }
        let name = |n| format!("Session {n:03} - 2026-12-03.md");
        let edited = format!(
            "---\r\ncustom: true\r\npower_word_quill_session: '{archive_id}'\r\n---\r\n私のメモ"
        );
        fs::write(player.join(name(1)), &edited)?;
        let body = fs::read(generated.join(name(1)))?;
        archive::move_session(&folder, archive_id, false)?;
        assert_eq!(fs::read_to_string(player.join(name(1)))?, edited);
        let choices = BTreeMap::from([
            (archive_id, NoteAction::Archive),
            (delete, NoteAction::Delete),
            (keep, NoteAction::Keep),
        ]);
        assert!(archive::empty_bin_with_notes(&folder, Some(&vault), &choices).is_err());
        assert!(generated.join(name(2)).exists());
        archive::move_session(&folder, archive_id, true)?;
        assert_eq!(
            archive::empty_bin_with_notes(&folder, Some(&vault), &choices)?,
            4
        );
        assert_eq!(
            fs::read(vault.join(format!("Archived/generated-{archive_id}.md")))?,
            body
        );
        assert_eq!(
            fs::read_to_string(vault.join(format!("Archived/player-{archive_id}.md")))?,
            edited
        );
        for root in [player, generated] {
            assert!(!root.join(name(1)).exists());
            assert!(!root.join(name(2)).exists());
            assert!(root.join(name(3)).exists());
            assert!(root.join(name(4)).exists());
        }
        assert!(archive::binned_sessions(&folder)?.is_empty());
        assert!(archive::package(&folder, live).exists());
        Ok(())
    }

    #[test]
    fn legacy_and_renamed_notes_ignore_unrelated_frontmatter_and_rollback() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let vault = temp.path();
        let generated = directory(vault, "Call Notes/Sessions")?.join("Renamed.md");
        let player = directory(vault, "Player Notes/Sessions")?.join("Renamed.md");
        let id = Uuid::new_v4();
        let header = format!("---\ncall_notes_session: \"{id}\"\n---\n");
        fs::write(&generated, &header)?;
        fs::write(&player, format!("---\nproperty: text\n---\n{header}"))?;
        let choices = BTreeMap::from([(id, NoteAction::Archive)]);
        let archive = directory(vault, "Archived")?.join(format!("generated-{id}.md"));
        fs::write(&archive, "other")?;
        assert!(with_note_cleanup(Some(vault), &choices, || panic!()).is_err());
        assert_eq!(fs::read_to_string(&archive)?, "other");
        fs::remove_file(&archive)?;
        let duplicate = generated.with_file_name("Copy.md");
        fs::write(&duplicate, &header)?;
        assert!(with_note_cleanup(Some(vault), &choices, || panic!()).is_err());
        fs::remove_file(duplicate)?;
        for action in [NoteAction::Archive, NoteAction::Delete] {
            assert!(
                with_note_cleanup(Some(vault), &BTreeMap::from([(id, action)]), || {
                    assert!(!generated.exists());
                    Err(invalid("forced purge error"))
                })
                .is_err()
            );
            assert_eq!(fs::read_to_string(&generated)?, header);
            assert!(!archive.exists());
        }
        assert_eq!(with_note_cleanup(Some(vault), &choices, || Ok(()))?, 1);
        assert!(player.exists());
        assert_eq!(fs::read_to_string(archive)?, header);
        Ok(())
    }

    #[test]
    fn entry_only_bin_never_needs_a_vault_or_touches_notes() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Campaign/.callnotes");
        let vault = tmp.path().join("Vault");
        let id = Uuid::new_v4();
        let row = Uuid::new_v4();
        let package = archive::prepare_package(&folder, id)?;
        archive::append_line(&folder, id, &json!({"id": row, "session": id, "time": 4}))?;
        archive::write_json(&package.join("binned-entries.json"), &json!([row]))?;
        assert!(archive::binned_sessions(&folder)?.is_empty());
        assert!(archive::empty_bin_with_notes(
            &folder,
            Some(&vault),
            &BTreeMap::from([(id, NoteAction::Delete)])
        )
        .is_err());
        assert_eq!(
            archive::empty_bin_with_notes(&folder, Some(&vault), &BTreeMap::new())?,
            0
        );
        assert!(archive::load(&folder)?.is_empty());
        assert!(package.is_dir());
        assert!(!vault.exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_and_keep_does_not_require_vault_access() -> StorageResult<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let vault = temp.path().join("vault");
        let elsewhere = temp.path().join("other");
        fs::create_dir(&vault)?;
        fs::create_dir(&elsewhere)?;
        let id = Uuid::new_v4();
        let choices = BTreeMap::from([(id, NoteAction::Archive)]);
        let file = directory(&vault, "Player Notes/Sessions")?.join("Mine.md");
        fs::write(&file, format!("---\npower_word_quill_session: {id}\n---\n"))?;
        symlink(&elsewhere, vault.join("Archived"))?;
        assert!(with_note_cleanup(Some(&vault), &choices, || panic!()).is_err());
        assert!(file.exists());
        assert!(fs::read_dir(&elsewhere)?.next().is_none());
        symlink(&elsewhere, vault.join(LEGACY.folder))?;
        assert!(with_note_cleanup(Some(&vault), &choices, || panic!()).is_err());
        assert_eq!(
            with_note_cleanup(None, &BTreeMap::from([(id, NoteAction::Keep)]), || Ok(()))?,
            0
        );
        Ok(())
    }
}
