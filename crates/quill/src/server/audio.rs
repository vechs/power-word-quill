//! Optional resumable upload. Never discover arbitrary attachments by walking
//! the user's transcript root. Only send final, regular, known recording files.
use super::*;
use std::io::{Read, Seek, SeekFrom};

const CHUNK: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Upload {
    id: Uuid,
    #[serde(default)]
    base: Option<Uuid>,
    modified: std::time::SystemTime,
    size: u64,
    complete: bool,
}

#[derive(Deserialize)]
struct Progress {
    offset: u64,
    size: u64,
    complete: bool,
}

fn sources(package: &Path) -> StorageResult<Vec<(&'static str, &'static str, PathBuf)>> {
    if package.is_symlink() || quill_core::recording::pending(package) {
        return Ok(vec![]);
    }
    let mut tracks = Vec::new();
    for (name, track, typ) in [
        ("recording.microphone.wav", "microphone", "audio/wav"),
        ("recording.discord.wav", "speaker", "audio/wav"),
        ("recording.wav", "mixed", "audio/wav"),
        ("recording.m4a", "mixed", "audio/mp4"),
        ("recording.ogg", "mixed", "audio/ogg"),
        ("recording.mp3", "mixed", "audio/mpeg"),
        ("recording.flac", "mixed", "audio/flac"),
        ("recording.aiff", "mixed", "audio/aiff"),
    ] {
        if track == "mixed" && !tracks.is_empty() {
            break;
        }
        let path = package.join(name);
        if path.is_file() && !path.is_symlink() {
            tracks.push((track, typ, path));
        }
    }
    Ok(tracks)
}

pub(super) fn step(
    engine: &Engine,
    storage: &store::Library,
    sessions: &BTreeMap<Uuid, &Session>,
    versions: &HashMap<&str, u64>,
) -> StorageResult<Update> {
    let mut result = Update::Idle;
    let manifest = engine.dir.join("uploads.json");
    let mut uploads = store::read::<BTreeMap<String, Upload>>(&manifest)?.unwrap_or_default();
    let api = &engine.api;
    for (sid, session) in sessions {
        if session.live
            || !engine.profile.shares_recording(*sid)
            || !versions.contains_key(session.id.as_str())
        {
            continue;
        }
        let package = archive::package(&storage.folder, *sid);
        for (track, typ, path) in sources(&package)? {
            if !engine.profile.scope.track(track) {
                continue;
            }
            let metadata = path.metadata()?;
            let size = metadata.len();
            let modified = metadata.modified()?;
            let key = format!("{sid}-{track}");
            if size == 0 {
                continue;
            }
            if uploads
                .get(&key)
                .is_none_or(|u| u.modified != modified || u.size != size)
            {
                let base = uploads
                    .get(&key)
                    .and_then(|u| if u.complete { Some(u.id) } else { u.base });
                uploads.insert(
                    key.clone(),
                    Upload {
                        id: Uuid::new_v4(),
                        base,
                        modified,
                        size,
                        complete: false,
                    },
                );
                store::write(&manifest, &uploads)?;
            }
            let upload = uploads.get_mut(&key).ok_or_else(invalid)?;
            if upload.complete {
                continue;
            }
            let route = format!("{}/sessions/{}/audio/{track}", engine.workspace, session.id);
            let offset = match api.get::<Progress>(&format!("{route}/uploads/{}", upload.id)) {
                Ok(state) if state.size == size && state.complete && state.offset == size => {
                    upload.complete = true;
                    store::write(&manifest, &uploads)?;
                    return Ok(Update::Uploaded);
                }
                Ok(state) if state.size == size && state.offset < size => state.offset,
                Err(e)
                    if matches!(
                        e.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::StatusCode(404))
                    ) =>
                {
                    0
                }
                Err(e)
                    if matches!(
                        e.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::StatusCode(409))
                    ) =>
                {
                    result = Update::AudioConflict;
                    continue;
                }
                Err(e)
                    if matches!(
                        e.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::StatusCode(410))
                    ) =>
                {
                    // A retired upload cannot be revived, even after Bin restore.
                    upload.id = Uuid::new_v4();
                    store::write(&manifest, &uploads)?;
                    return Ok(Update::Uploaded);
                }
                Err(e) => return Err(e),
                Ok(_) => return Err(invalid().into()),
            };
            let mut file = std::fs::File::open(&path)?;
            if path.is_symlink() || package.is_symlink() || file.metadata()?.modified()? != modified
            {
                return Err(invalid().into());
            }
            file.seek(SeekFrom::Start(offset))?;
            let length = (size - offset).min(CHUNK);
            let mut bytes = vec![0; length as usize];
            file.read_exact(&mut bytes)?;
            let end = offset + length;
            let after = file.metadata()?;
            if after.modified()? != modified || after.len() != size {
                return Err(invalid().into());
            }
            let _write = api.activity.upload();
            let request = api
                .agent
                .put(api.request(&route)?)
                .header("Authorization", api.bearer()?)
                .header("Content-Type", typ)
                .header(
                    "Content-Range",
                    format!("bytes {offset}-{}/{size}", end - 1),
                )
                .header("Upload-Id", upload.id.to_string());
            let request = match upload.base {
                Some(id) => request.header("If-Match", format!("\"{id}\"")),
                None => request.header("If-None-Match", "*"),
            };
            api.check_active()?;
            let answer = match request.send(&bytes).inspect_err(|e| api.observe_error(e)) {
                Err(ureq::Error::StatusCode(409)) => {
                    result = Update::AudioConflict;
                    continue;
                }
                r => r?,
            };
            let state = Api::decode::<Progress>(answer)?;
            if state.offset != end || state.size != size || state.complete != (end == size) {
                return Err(invalid().into());
            }
            if state.complete {
                upload.complete = true;
                store::write(&manifest, &uploads)?;
            }
            return Ok(Update::Audio(track, end, size));
        }
    }
    Ok(result)
}
