//! Session-local accounting. Never walk through links or recursively delete.
use super::*;
use quill_core::{recording, storage::session_revision, transfer};
use std::{fs, path::Path};

pub(super) struct Usage {
    pub id: Uuid,
    pub label: String,
    pub size: u64,
    pub audio: u64,
    pub cache: u64,
    pub pending: bool,
    pub has_transcript: bool,
    pub parts: parts::Parts,
}

pub(super) struct Report {
    pub sessions: Vec<Usage>,
    pub index: u64,
    pub bin: u64,
    pub retained: u64,
}

fn regular_size(path: &Path) -> io::Result<u64> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(meta.len()),
        Ok(_) => Ok(0),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

fn preview(library: &Library, id: Uuid) -> Option<u64> {
    let dir = archive::package(&library.folder, id);
    if dir.is_symlink()
        || recording::pending(&dir)
        || regular_size(&dir.join("waveform.png")).ok()? == 0
    {
        return None;
    }
    let (source, _) = library.recording(id, false).ok()??;
    if source.parent() != Some(dir.as_path()) || source.is_symlink() {
        return None;
    }
    waveform::preview_bytes(&source).ok()
}

impl Report {
    pub(super) fn read(library: &Library, sessions: Vec<(Uuid, String)>) -> StorageResult<Self> {
        let folder = &library.folder;
        let mut sessions = sessions;
        let known: BTreeSet<Uuid> = sessions.iter().map(|(id, _)| *id).collect();
        // An interruption before the first spoken word can leave no transcript.
        for package in archive::list_packages(folder)? {
            if !package.is_symlink()
                && (recording::pending(&package)
                    || package.join("deferred").is_dir()
                    || package.join("rewhisper-drafts").is_dir())
                && let Some(id) = package
                    .file_stem()
                    .and_then(|s| s.to_str()?.parse::<Uuid>().ok())
                && !known.contains(&id)
            {
                sessions.push((
                    id,
                    format!("{} · {}", tr("Recording"), &id.simple().to_string()[..8]),
                ));
            }
        }
        let mut rows = Vec::new();
        for (id, label) in sessions {
            let dir = archive::package(folder, id);
            let mut parts = parts::Parts::read(&dir)?;
            let has_transcript = known.contains(&id);
            let pending = !dir.is_symlink() && recording::pending(&dir);
            if !has_transcript && !pending && parts.queued() == 0 {
                continue;
            }
            parts.add_feed(regular_size(&library.feed_path(id))?);
            parts.add_feed(regular_size(
                &folder.join(format!("{}.jsonl", id.to_string().to_uppercase())),
            )?);
            rows.push(Usage {
                id,
                label,
                size: parts.total(),
                audio: parts.audio(),
                parts,
                cache: preview(library, id).unwrap_or(0),
                pending,
                has_transcript,
            });
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.size));
        let mut index = 0;
        for name in [
            "campaign.sqlite3",
            "campaign.sqlite3-wal",
            "campaign.sqlite3-shm",
        ] {
            index += regular_size(&folder.join(name))?;
        }
        Ok(Self {
            sessions: rows,
            index,
            bin: parts::Parts::read(&folder.join("Bin"))?.total(),
            retained: parts::Parts::read(&folder.join("SharedAudio"))?.total(),
        })
    }
}

/// Recheck the exact list from the confirmation view. Keep stale or unknown files.
pub(super) fn clear(library: &Library, selected: &[(Uuid, u64)]) -> StorageResult<()> {
    if library.folder.is_symlink() {
        return Err(io::Error::other(tr("Refresh Storage Manager and try again.")).into());
    }
    for &(id, bytes) in selected {
        if bytes > 0 && preview(library, id) == Some(bytes) {
            fs::remove_file(archive::package(&library.folder, id).join("waveform.png"))?;
        }
    }
    Ok(())
}

pub(super) fn recover(library: &Library, id: Uuid) -> StorageResult<()> {
    if library.folder.is_symlink() {
        return Err(io::Error::other(tr("Refresh Storage Manager and try again.")).into());
    }
    let _guard = archive::session_edit(&library.folder, id)?;
    let dir = archive::package(&library.folder, id);
    if dir.is_symlink() || !recording::pending(&dir) || !recording::recover(&dir)? {
        return Err(io::Error::other(tr("Refresh Storage Manager and try again.")).into());
    }
    Ok(())
}

/// Stage a transfer ZIP beside the destination, verify every checksum and
/// recheck the local revision before publishing without replacing any file.
pub(super) fn backup(
    library: &Library,
    id: Uuid,
    campaign: Campaign,
    destination: &Path,
) -> StorageResult<()> {
    let revision = session_revision(&library.folder, id)?;
    let folder = destination
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let path = tempfile::NamedTempFile::new_in(folder)?.into_temp_path();
    let data = library.load_session_view(id)?;
    let refs = quill_core::references::Library::load(&library.folder)?;
    library.export_zip(path.to_path_buf(), &data, Some(id), campaign, &refs)?;
    transfer::verify_session_copy(&path, id)?;
    if session_revision(&library.folder, id)? != revision {
        return Err(io::Error::other(tr("Refresh Storage Manager and try again.")).into());
    }
    path.persist_noclobber(destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferred_audio_before_first_word_has_no_misleading_zip_action() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let lib = Library {
            folder: root.path().join(".callnotes"),
        };
        let dir = lib.package(Uuid::new_v4())?.join("deferred");
        fs::create_dir(&dir)?;
        fs::write(dir.join("a.packet"), [0; 64])?;
        let report = Report::read(&lib, vec![])?;
        assert_eq!(report.sessions.len(), 1);
        let row = &report.sessions[0];
        assert!(!row.has_transcript && !row.pending);
        assert_eq!(row.parts.queued(), 64);
        Ok(())
    }

    #[test]
    fn report_counts_sources_once_and_keeps_unknown_previews() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let lib = Library {
            folder: root.path().join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let dir = lib.package(id)?;
        fs::write(dir.join("recording.wav"), [0; 8])?;
        fs::write(dir.join("waveform.png"), [0; 4])?;
        fs::write(lib.feed_path(id), [0; 3])?;
        fs::write(lib.folder.join("campaign.sqlite3"), [0; 2])?;
        let unfinished = lib.package(Uuid::new_v4())?;
        fs::create_dir(unfinished.join("recording-segments"))?;
        let report = Report::read(&lib, vec![(id, "Synthetic".into())])?;
        assert_eq!(report.index, 2);
        assert_eq!(report.sessions.len(), 2);
        assert!(report.sessions[1].pending);
        let item = &report.sessions[0];
        assert_eq!((item.size, item.audio, item.cache), (15, 8, 0));
        clear(&lib, &[(id, 4)])?;
        assert!(dir.join("waveform.png").exists());
        assert!(dir.join("recording.wav").exists());
        #[cfg(unix)]
        {
            fs::remove_file(dir.join("waveform.png"))?;
            std::os::unix::fs::symlink(dir.join("recording.wav"), dir.join("waveform.png"))?;
            clear(&lib, &[(id, 8)])?;
            assert!(dir.join("waveform.png").is_symlink());
            assert_eq!(fs::read(dir.join("recording.wav"))?, [0; 8]);
        }
        Ok(())
    }

    #[test]
    fn verified_copy_restores_privately_without_overwriting_an_existing_file() -> StorageResult<()>
    {
        let root = tempfile::tempdir()?;
        let campaign = campaigns::create(root.path(), "Synthetic", "Server")?;
        let lib = Library {
            folder: root.path().join(&campaign.name).join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let dir = lib.package(id)?;
        store::write(&dir.join("recording-start.json"), &100.)?;
        let mut recorder = recording::Recorder::start(dir.join("recording.wav"), 0., true)?;
        recorder.ingest(&[0.25; 3200], true, 0.);
        assert!(recorder.finish()?);
        let row: Line = serde_json::from_value(json!({
            "id":Uuid::new_v4(),"session":id,"sessionStart":100.,"time":100.,
            "speaker":"Taylor","source":"Microphone","text":"The harbour."
        }))?;
        {
            let mut feed = Feed::open(&lib, id)?;
            feed.speech(&row, 0.)?;
            feed.publish_due(store::now())?;
        }
        archive::set_session_locked(&lib.folder, id, true)?;
        let (source, _) = lib.recording(id, false)?.expect("saved audio");
        let original = fs::read(&source)?;
        waveform::generate_test_preview(&source)?;
        let bytes = preview(&lib, id).expect("known preview");
        let png = dir.join("waveform.png");
        clear(&lib, &[(id, bytes + 1)])?;
        assert!(png.exists());
        clear(&lib, &[(id, bytes)])?;
        assert!(!png.exists());
        assert_eq!(fs::read(&source)?, original);
        let destination = root.path().join("copy.zip");
        backup(&lib, id, campaign.clone(), &destination)?;
        let before = fs::read(&destination)?;
        assert!(backup(&lib, id, campaign, &destination).is_err());
        assert_eq!(before, fs::read(&destination)?);
        assert!(transfer::verify_session_copy(&destination, Uuid::new_v4()).is_err());
        let restore = tempfile::tempdir()?;
        let imported = transfer::import(restore.path(), &destination)?;
        let copy = Library {
            folder: restore
                .path()
                .join(imported.campaign.name)
                .join(".callnotes"),
        };
        assert_eq!(copy.load_session_view(id)?.lines[0].text, "The harbour.");
        assert!(copy.recording(id, false)?.is_some());
        assert!(!archive::session_locked(&copy.folder, id)?);
        fs::write(&destination, &before[..before.len() / 2])?;
        assert!(transfer::verify_session_copy(&destination, id).is_err());
        Ok(())
    }
}
