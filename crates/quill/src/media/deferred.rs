//! A private file per completed phrase. Its UUID is also the journal line ID.
//! A retry after publication but before deletion is therefore idempotent.
use super::*;
use quill_core::{archive, campaigns::Campaign, speech::Metadata};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
};

pub(crate) type Roles = Arc<Mutex<Vec<(f64, Option<String>)>>>;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Key {
    pub id: Uuid,
    pub actor: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Header {
    version: u8,
    campaign: Uuid,
    session: Uuid,
    key: Key,
    sequence: usize,
    started: f64,
    paused: f64,
    microphone: bool,
    time: f64,
    voiced_at: f64,
    speaker: String,
    speaker_counts: BTreeMap<String, usize>,
    samples: usize,
}

fn folder(package: &Path) -> io::Result<PathBuf> {
    let path = package.join("deferred");
    if package.is_symlink() || !package.is_dir() || path.is_symlink() {
        return Err(io::Error::other("Invalid Deferred folder"));
    }
    Ok(path)
}

fn file(package: &Path, id: Uuid) -> io::Result<PathBuf> {
    let path = folder(package)?.join(format!("{id}.packet"));
    if path.is_symlink() {
        return Err(io::Error::other("Invalid Deferred file"));
    }
    Ok(path)
}

pub(super) fn save(plan: &Plan, sequence: usize, job: DecodeJob) -> StorageResult<Key> {
    let (source, packet, started, paused) = job;
    let Metadata {
        time,
        voiced_at,
        speaker,
        speaker_counts,
    } = packet.metadata;
    let winner = speaker_counts
        .iter()
        .max_by(|(a, x), (b, y)| x.cmp(y).then_with(|| b.cmp(a)))
        .map_or(speaker.as_str(), |(name, _)| name);
    let roles = plan
        .roles
        .lock()
        .map_err(|_| io::Error::other("GM history unavailable"))?;
    let selected = roles
        .iter()
        .rev()
        .find(|(start, _)| *start <= voiced_at)
        .and_then(|(_, actor)| actor.as_deref());
    let campaign = plan
        .campaign
        .as_ref()
        .ok_or_else(|| io::Error::other("Missing campaign"))?;
    let actor = campaign
        .speech_actor(winner, selected, plan.room.is_some() || !source.mic())
        .map(str::to_owned);
    drop(roles);
    let key = Key {
        id: Uuid::new_v4(),
        actor,
    };
    let header = Header {
        version: 1,
        campaign: campaign.id,
        session: plan.id,
        key: key.clone(),
        sequence,
        started,
        paused,
        microphone: source.mic(),
        time,
        voiced_at,
        speaker,
        speaker_counts,
        samples: packet.samples.len(),
    };
    let package = archive::package(&plan.library.folder, plan.id);
    let dir = folder(&package)?;
    fs::create_dir_all(&dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut bytes = serde_json::to_vec(&header)?;
    bytes.push(b'\n');
    bytes.extend(
        packet
            .samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes()),
    );
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(file(&package, key.id)?)?;
    Ok(key)
}

fn read_header(
    package: &Path,
    session: Uuid,
    campaign: Uuid,
    id: Uuid,
    start: f64,
) -> StorageResult<(Header, BufReader<fs::File>)> {
    let path = file(package, id)?;
    let meta = path.metadata()?;
    let invalid = || io::Error::other("Invalid Deferred packet");
    if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
        return Err(invalid().into());
    }
    let mut reader = BufReader::new(fs::File::open(path)?);
    let mut bytes = Vec::new();
    reader.read_until(b'\n', &mut bytes)?;
    let header: Header = serde_json::from_slice(&bytes)?;
    if header.version != 1
        || header.session != session
        || header.campaign != campaign
        || header.key.id != id
        || (header.started - start).abs() > 0.0001
        || header.paused < 0.
        || header.voiced_at < header.paused
        || header.samples == 0
        || header.samples.checked_mul(4) != Some((meta.len() as usize).saturating_sub(bytes.len()))
    {
        return Err(invalid().into());
    }
    Ok((header, reader))
}

fn read_job(plan: &Plan, package: &Path, id: Uuid, start: f64) -> StorageResult<DecodeJob> {
    let campaign = plan
        .campaign
        .as_ref()
        .ok_or_else(|| io::Error::other("Missing campaign"))?;
    let (h, mut reader) = read_header(package, plan.id, campaign.id, id, start)?;
    let mut bytes = vec![0; h.samples * 4];
    reader.read_exact(&mut bytes)?;
    let samples: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect();
    if samples.iter().any(|v| !v.is_finite()) {
        return Err(io::Error::other("Invalid Deferred samples").into());
    }
    let metadata = Metadata {
        time: h.time,
        voiced_at: h.voiced_at,
        speaker: h.speaker,
        speaker_counts: h.speaker_counts,
    };
    Ok((
        if h.microphone {
            Source::Microphone
        } else {
            Source::Discord
        },
        SpeechPacket { samples, metadata },
        h.started,
        h.paused,
    ))
}

pub(crate) fn acknowledge(library: &Library, session: Uuid, id: Uuid) -> StorageResult<()> {
    let _edit = archive::session_edit(&library.folder, session)?;
    let path = file(&archive::package(&library.folder, session), id)?;
    if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub(super) fn decode(
    plan: &Plan,
    events: &UnboundedSender<Event>,
    keys: &[Key],
    start: f64,
) -> StorageResult<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let package = archive::package(&plan.library.folder, plan.id);
    let _ = events.send(Event::Deferred(0, keys.len()));
    let (tx, worker) = decoder(plan, events, Some(keys.to_vec()))?;
    let result = keys.iter().try_for_each(|key| -> StorageResult<()> {
        if events.is_closed() {
            return Err(io::Error::other("Deferred cancelled").into());
        }
        let job = read_job(plan, &package, key.id, start)?;
        tx.send(job)
            .map_err(|_| io::Error::other("Whisper worker stopped unexpectedly"))?;
        Ok(())
    });
    drop(tx);
    worker
        .join()
        .map_err(|_| io::Error::other("Whisper worker stopped unexpectedly"))?;
    result
}

fn pending(package: &Path, session: Uuid, campaign: Uuid, start: f64) -> StorageResult<Vec<Key>> {
    let dir = folder(package)?;
    let mut todo = Vec::new();
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "packet") {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse().ok())
            else {
                continue;
            };
            let (header, _) = read_header(package, session, campaign, id, start)?;
            todo.push((header.sequence, header.key));
        }
    }
    todo.sort_by_key(|(n, _)| *n);
    Ok(todo.into_iter().map(|(_, key)| key).collect())
}

pub(crate) fn resume(
    library: &Library,
    campaign: &Campaign,
    settings: &Settings,
    events: &UnboundedSender<Event>,
) -> StorageResult<()> {
    for package in archive::list_packages(&library.folder)? {
        if package.is_symlink() || !package.join("deferred").is_dir() {
            continue;
        }
        let Some(id) = package
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse().ok())
        else {
            continue;
        };
        if archive::package(&library.folder, id) != package
            || archive::session_locked(&library.folder, id)?
        {
            continue;
        }
        let Some((_, start)) = library.recording(id, false)? else {
            continue;
        };
        let keys = pending(&package, id, campaign.id, start)?;
        let plan = Plan {
            id,
            library: library.clone(),
            campaign: Some(campaign.clone()),
            roles: Default::default(),
            settings: settings.clone(),
            activity: Default::default(),
            microphone_only: false,
            room: None,
            #[cfg(target_os = "macos")]
            discord_share: None,
            vault: settings.whisper_vaults.get(&campaign.id).cloned(),
        };
        decode(&plan, events, &keys, start)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_queue_preserves_identity_order_roles_and_pause_clock() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let campaign = Uuid::new_v4();
        let plan = Plan {
            id: Uuid::new_v4(),
            library: Library {
                folder: dir.path().join(".callnotes"),
            },
            campaign: Some(serde_json::from_value(
                serde_json::json!({"id":campaign,"name":"Test","serverName":"Synthetic","gm":"Guide"}),
            )?),
            settings: Default::default(),
            roles: Default::default(),
            activity: Default::default(),
            microphone_only: false,
            room: None,
            vault: None,
            #[cfg(target_os = "macos")]
            discord_share: None,
        };
        let package = plan.library.package(plan.id)?;
        let phrase = || SpeechPacket {
            metadata: Metadata {
                time: 10.,
                voiced_at: 10.2,
                speaker: "Group".into(),
                speaker_counts: [("Guide".into(), 320), ("Other".into(), 160)].into(),
            },
            samples: vec![0.25; 480],
        };
        plan.roles
            .lock()
            .expect("GM change timeline")
            .extend([(2., Some("Robin".into())), (11., None)]);
        let later = save(&plan, 1, (Source::Microphone, phrase(), 100., 4.))?;
        let first = save(&plan, 0, (Source::Discord, phrase(), 100., 4.))?;
        let keys = pending(&package, plan.id, campaign, 100.)?;
        assert_eq!(keys[0].id, first.id);
        assert_eq!(keys[0].actor.as_deref(), Some("Robin"));
        assert_eq!(keys[1].id, later.id);
        assert!(pending(&package, plan.id, Uuid::new_v4(), 100.).is_err());
        assert!(pending(&package, plan.id, campaign, 101.).is_err());
        let (source, packet, start, paused) = read_job(&plan, &package, first.id, 100.)?;
        assert_eq!(source, Source::Discord);
        assert_eq!(packet.samples, phrase().samples);
        assert_eq!(packet.metadata.voiced_at, 10.2);
        let (mut line, dominant) = phrase_line(
            plan.id,
            start,
            paused,
            &source,
            packet,
            "Sample".into(),
            Vec::new(),
        );
        line.id = first.id;
        line.actor = keys[0].actor.clone();
        assert_eq!(line.recording_offset, Some(6.));
        assert_eq!(dominant.as_deref(), Some("Guide"));
        // Crash once before automatic attribution, once after journal publication.
        store::Feed::open(&plan.library, plan.id)?.speech(&line, 0.)?;
        for _ in 0..2 {
            let mut feed = store::Feed::open(&plan.library, plan.id)?;
            feed.resume_speech(&line, dominant.as_deref())?;
            feed.publish_due(store::now() + 1.)?;
        }
        let output = archive::read_complete_lines(&plan.library.feed_path(plan.id))?;
        assert_eq!(output.len(), 2);
        assert!(output[0].contains("\"recording_offset_ms\":6000"));
        assert!(output[1].contains("\"speaker\":\"Guide\""));
        acknowledge(&plan.library, plan.id, first.id)?;
        assert_eq!(pending(&package, plan.id, campaign, 100.)?.len(), 1);
        fs::write(file(&package, later.id)?, b"truncated")?;
        assert!(pending(&package, plan.id, campaign, 100.).is_err());
        Ok(())
    }
}
