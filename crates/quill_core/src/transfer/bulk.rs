//! Stage an entire new transcript root alongside the final destination.
//! Never merge a migration into an existing library or follow ZIP paths.
use super::*;

const MAX_ARCHIVES: usize = 64;

/// Both modes perform the same validation and staging.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MigrationMode {
    /// Remove all staged data after verifying the batch.
    Check,
    /// Install the complete batch under a previously unused name.
    Install,
}

/// Content-free summary. Does not expose archive paths, titles or dialogue.
#[derive(Default, Debug, Eq, PartialEq)]
pub struct Migration {
    /// Number of separate campaigns staged.
    pub campaigns: usize,
    /// Number of sessions restored across all archives.
    pub sessions: usize,
    /// Archives with inferred timestamps and generated campaign IDs.
    pub legacy: usize,
    /// Total uncompressed member bytes, including data not restored.
    pub expanded_bytes: u64,
}

#[derive(Default)]
pub(super) struct Batch {
    files: usize,
    campaigns: BTreeSet<Uuid>,
    sessions: BTreeSet<Uuid>,
    summary: Migration,
}

impl Batch {
    pub(super) fn reserve(&mut self, zip: &mut ZipArchive<File>) -> StorageResult<()> {
        self.files += zip.len();
        if self.files > MAX_FILES {
            return Err(invalid("Too many ZIP members in the batch."));
        }
        for i in 0..zip.len() {
            let file = zip.by_index_raw(i)?;
            self.summary.expanded_bytes = self
                .summary
                .expanded_bytes
                .checked_add(file.size())
                .filter(|&n| n <= MAX_TOTAL)
                .ok_or_else(|| invalid("The batch exceeds 128 GiB."))?;
        }
        Ok(())
    }

    pub(super) fn register(&mut self, index: &Index) -> StorageResult<()> {
        if index.campaign.id.is_nil()
            || !self.campaigns.insert(index.campaign.id)
            || index
                .sessions
                .keys()
                .any(|&id| id.is_nil() || !self.sessions.insert(id))
        {
            return Err(invalid(
                "Campaign and session IDs must be present and unique across the batch.",
            ));
        }
        Ok(())
    }
}

fn source(path: &Path) -> StorageResult<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(invalid("Select regular ZIP files only."));
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_TOTAL {
        return Err(invalid("Invalid ZIP file."));
    }
    Ok(file)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn publish(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

#[cfg(windows)]
fn publish(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let (source, destination) = (wide(from), wide(to));
    // SAFETY: Both paths have already passed filesystem validation and both
    // NUL-terminated buffers live through this synchronous no-replace rename.
    #[expect(unsafe_code)]
    let moved = unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) };
    if moved == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn publish(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Check or migrate one to 64 explicitly chosen transfer ZIPs to a new root.
/// Each ZIP is a distinct campaign. Keep v1 campaign identities and normal
/// transfer validation, including legacy recovery and audio space checks.
///
/// # Errors
/// Rejects an existing destination, malformed or linked inputs, excessive
/// batches, ambiguous identities, insufficient space and storage failures.
pub fn migrate_zips(
    root: &Path,
    paths: &[PathBuf],
    mode: MigrationMode,
) -> StorageResult<Migration> {
    if paths.is_empty() || paths.len() > MAX_ARCHIVES {
        return Err(invalid("Select between one and 64 transfer ZIPs."));
    }
    let name = root
        .file_name()
        .ok_or_else(|| invalid("Choose a new transcript folder."))?;
    let parent = root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    let destination = parent.join(name);
    match fs::symlink_metadata(&destination) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => {
            return Err(invalid(
                "The destination already exists. Choose a new folder.",
            ))
        }
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix(".pwq-migration-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let staged = builder.tempdir_in(&parent)?;
    let mut batch = Batch::default();
    for (i, path) in paths.iter().enumerate() {
        require_space(available_space(staged.path()), 0)?;
        let result = source(path)
            .and_then(|file| import_file(staged.path(), file, available_space, Some(&mut batch)))
            .map_err(|error| {
                // Parser diagnostics can include data from a private archive.
                let detail = if let Some(e) = error.downcast_ref::<io::Error>() {
                    if e.kind() == io::ErrorKind::InvalidInput || e.kind() == io::ErrorKind::Other {
                        e.to_string()
                    } else {
                        e.kind().to_string()
                    }
                } else {
                    "Invalid or unsupported transfer archive.".into()
                };
                invalid(format!("Archive {} failed. {detail}", i + 1))
            })?;
        batch.summary.campaigns += 1;
        batch.summary.sessions += result.sessions;
        batch.summary.legacy += usize::from(result.legacy);
    }
    require_space(available_space(staged.path()), 0)?;
    match mode {
        MigrationMode::Check => staged.close()?,
        MigrationMode::Install => {
            publish(staged.path(), &destination)?;
            drop(staged.keep());
        }
    }
    Ok(batch.summary)
}
