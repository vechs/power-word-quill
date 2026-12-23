use crate::{
    media,
    store::{self, Feed, Library, MergeMetadata, Transcript},
};
use quill_core::{StorageResult, archive, recording};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::PathBuf,
};
use uuid::Uuid;

pub fn sessions(
    library: &Library,
    name: &str,
    selected: &BTreeSet<Uuid>,
    combine_audio: bool,
    codec: &str,
) -> StorageResult<Uuid> {
    if selected.len() < 2 || name.trim().is_empty() {
        return Err(io::Error::other(crate::i18n::tr(
            "Name a merged session and select at least two sessions.",
        ))
        .into());
    }
    let Transcript {
        lines,
        sessions,
        highlights,
        binned,
        ..
    } = library.load(false)?;
    let sessions: Vec<_> = sessions
        .into_iter()
        .filter(|session| selected.contains(&session.id))
        .collect();
    if sessions.len() != selected.len() {
        return Err(io::Error::other(crate::i18n::tr(
            "One or more selected sessions moved or were removed.",
        ))
        .into());
    }
    let start = sessions
        .iter()
        .map(|session| session.start)
        .min_by(f64::total_cmp)
        .expect("At least two selected sessions were loaded");
    let latest = sessions
        .iter()
        .map(|session| session.latest)
        .max_by(f64::total_cmp)
        .expect("At least two selected sessions were loaded");
    let id = Uuid::new_v4();
    let staging = tempfile::tempdir_in(&library.folder)?;
    let output = Library {
        folder: staging.path().join("archive"),
    };
    let package = output.package(id)?;
    let mut target: Vec<_> = lines
        .into_iter()
        .filter(|line| selected.contains(&line.session) && !binned.contains(&line.id))
        .collect();
    let mut sources = BTreeSet::new();
    sources.extend(sessions.iter().map(|session| session.id));
    sources.extend(
        target
            .iter()
            .map(|line| line.audio_session_id.unwrap_or(line.session)),
    );
    let mut recordings = Vec::new();
    if combine_audio {
        for source in sources {
            if recording::pending(&archive::package(&library.folder, source)) {
                return Err(io::Error::other(crate::i18n::tr(
                    "This recording is still being saved.",
                ))
                .into());
            }
            if let Some((audio, time)) = library
                .recording(source, false)?
                .or(library.recording(source, true)?)
            {
                recordings.push((time, source, audio));
            }
        }
    }
    recordings.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)));
    let mut offsets = BTreeMap::new();
    if !recordings.is_empty() {
        // Prefer the exact source sample count over a potentially padded
        // encoded mix. Legacy mixed-only input requires a mixed-only result.
        let mut parts = Vec::new();
        let mut total = 0u64;
        let mut isolated = true;
        for (time, source, audio) in recordings {
            let length = if let Some((_, bytes)) = recording::open_tracks(&audio)? {
                bytes
            } else if let Some(bytes) = recording::solo_bytes(&audio)? {
                bytes
            } else {
                isolated = false;
                let converted = staging.path().join(format!("{source}.raw"));
                media::run_ffmpeg([
                    PathBuf::from("-i"),
                    audio.clone(),
                    "-map".into(),
                    "0:a:0".into(),
                    "-f".into(),
                    "s16le".into(),
                    "-ar".into(),
                    "16000".into(),
                    "-ac".into(),
                    "1".into(),
                    converted.clone(),
                ])?;
                converted.metadata()?.len()
            };
            offsets.insert(source, (time, total as f64 / 32_000.));
            total += length;
            parts.push((audio, length, source));
        }
        let target = package.join(format!("recording.{codec}"));
        if isolated {
            let sources = parts
                .into_iter()
                .map(|(path, len, _)| (path, len))
                .collect::<Vec<_>>();
            if !recording::merge_tracks(&target, &sources)? {
                return Err(io::Error::other("Missing audio during merge").into());
            }
        } else {
            let raw = staging.path().join("merged.raw");
            let mut track = fs::File::create(&raw)?;
            for (audio, length, source) in parts {
                let converted = staging.path().join(format!("{source}.raw"));
                if converted.is_file() {
                    io::copy(&mut fs::File::open(converted)?, &mut track)?;
                } else if recording::solo_bytes(&audio)?.is_some() {
                    use std::io::{Seek, SeekFrom};
                    let mut file = fs::File::open(audio)?;
                    file.seek(SeekFrom::End(-(length as i64)))?;
                    io::copy(&mut file, &mut track)?;
                } else {
                    recording::mix_pcm(&audio, 0, length / 2, &mut track)?;
                }
            }
            track.flush()?;
            media::encode(&raw, &target, codec, true)?;
        }
        store::write(&package.join("recording-start.json"), &start)?;
        store::write(&package.join("recording-format.json"), &codec)?;
    }
    let mut remapped = BTreeMap::new();
    let mut feed = Feed::open(&output, id)?;
    for line in &mut target {
        let original_recording = line.audio_session_id.unwrap_or(line.session);
        if let Some((began, offset)) = offsets.get(&original_recording) {
            line.recording_offset = Some(
                *offset
                    + line
                        .recording_offset
                        .unwrap_or_else(|| (line.time - began).max(0.)),
            );
            line.audio_session_id = Some(id);
        } else {
            line.audio_session_id = Some(original_recording);
        }
        let previous = line.id;
        line.origin_line_id = Some(line.origin_line_id.unwrap_or(previous));
        line.session = id;
        line.id = Uuid::new_v4();
        line.session_start = start;
        remapped.insert(previous, line.id);
        feed.speech(line, store::now())?;
    }
    let highlights: Vec<_> = highlights
        .into_iter()
        .filter_map(|(_, mut highlight)| {
            highlight.line = *remapped.get(&highlight.line)?;
            highlight.id = Uuid::new_v4();
            Some(highlight)
        })
        .collect();
    store::write(&package.join("highlights.json"), &highlights)?;
    store::write(
        &package.join("merged-session.json"),
        &MergeMetadata {
            name: name.trim().into(),
            start,
            last_transcribed: latest,
        },
    )?;
    feed.publish_due(store::now())?;
    quill_core::chapters::inherit(
        &library.folder,
        &selected.iter().copied().collect::<Vec<_>>(),
        &output.folder,
        id,
        &remapped,
    )?;
    fs::rename(package, archive::package(&library.folder, id))?;
    let published = output.feed_path(id);
    if published.is_file() {
        fs::rename(published, library.feed_path(id))?;
    }
    Ok(id)
}
