//! Local completion marks belong to this archive, outside transferred content.
//! One short-lived OS lock prevents toggles partway through a batch write.
use super::*;

const LOCKED: &str = "This session is locked. Unlock it in the session menu before editing.";
const BUSY: &str = "Wait for session changes to finish and try again.";

fn barrier(folder: &Path) -> StorageResult<File> {
    directory(folder)?;
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(".session-edits"))?)
}

fn marker(folder: &Path, id: Uuid) -> PathBuf {
    package(folder, id).join("read-only.json")
}

/// Whether a completed local session has a read-only marker.
///
/// # Errors
/// Returns an error if the marker cannot be inspected.
pub fn session_locked(folder: &Path, id: Uuid) -> StorageResult<bool> {
    match marker(folder, id).symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Hold this guard through the last write. Nested edits share the barrier.
#[derive(Debug)]
#[must_use]
pub struct SessionEdit {
    guard: File,
}

impl Drop for SessionEdit {
    fn drop(&mut self) {
        // A duplicate descriptor (including one briefly inherited during
        // process creation) can keep a file lock alive past close. Release
        // our acquisition explicitly, then let File close as a fallback.
        let _ = self.guard.unlock();
    }
}

/// Reserve a local edit while preventing lock changes.
///
/// # Errors
/// Returns an error if the session is locked or the lock cannot be acquired.
pub fn session_edit(folder: &Path, id: Uuid) -> StorageResult<SessionEdit> {
    session_edits(folder, [id])
}

/// Check a batch before writing the first record.
///
/// # Errors
/// Fails if any session is locked or the archive cannot be checked.
pub fn session_edits(
    folder: &Path,
    ids: impl IntoIterator<Item = Uuid>,
) -> StorageResult<SessionEdit> {
    let guard = barrier(folder)?;
    guard.try_lock_shared().map_err(|_| invalid(BUSY))?;
    let edit = SessionEdit { guard };
    for id in ids {
        if session_locked(folder, id)? {
            return Err(invalid(LOCKED));
        }
    }
    Ok(edit)
}

/// Apply an explicit local lock or unlock. Never toggle from stale UI state.
///
/// # Errors
/// Rejects active writes, incomplete recordings, missing sessions and stale requests.
pub fn set_session_locked(folder: &Path, id: Uuid, locked: bool) -> StorageResult<()> {
    let guard = barrier(folder)?;
    guard.try_lock().map_err(|_| invalid(BUSY))?;
    let _exclusive = SessionEdit { guard };
    let dir = package(folder, id);
    if dir.is_symlink()
        || (!dir.is_dir() && !legacy_path(folder, id).is_file())
        || crate::recording::pending(&dir)
        || session_locked(folder, id)? == locked
    {
        return Err(invalid(BUSY));
    }
    if locked {
        prepare_package(folder, id)?;
        write_json(&marker(folder, id), &Value::Bool(true))?;
    } else {
        fs::remove_file(marker(folder, id))?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn dropping_a_completed_edit_releases_its_lock_even_with_a_duplicate_fd() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path();
        let id = Uuid::new_v4();
        prepare_package(folder, id)?;
        let first = session_edit(folder, id)?;
        let duplicate = first.guard.try_clone()?;
        let second = session_edit(folder, id)?;
        drop(first);
        assert!(set_session_locked(folder, id, true).is_err());
        drop(second);
        set_session_locked(folder, id, true)?;
        assert!(session_locked(folder, id)?);
        drop(duplicate);
        Ok(())
    }
}
