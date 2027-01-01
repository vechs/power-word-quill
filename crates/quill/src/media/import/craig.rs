//! Offline Craig multitrack ZIPs. Match track numbers, never archive paths.
//! The first line of raw.dat is metadata. The remaining binary is never extracted.
use super::*;
use std::{fs::File, io::BufRead};
use zip::ZipArchive;

const INVALID_ZIP: &str =
    "Choose a Craig multitrack ZIP with numbered FLAC or WAV tracks and recording information.";
const MAX_METADATA: u64 = 256 * 1024;
const MAX_AUDIO: u64 = 16 << 30;

struct SourceFile {
    files: tempfile::TempDir,
    path: PathBuf,
    stamp: (u64, SystemTime),
    start: Option<jiff::Timestamp>,
}

#[derive(Clone)]
pub(crate) struct Hint {
    source: Arc<SourceFile>,
    pub(crate) display: String,
    pub(crate) id: Option<String>,
    suggest: bool,
}

impl Hint {
    pub(super) fn check(&self) -> io::Result<()> {
        if stamp(&self.source.path)? != self.source.stamp {
            return Err(io::Error::other(tr(CHANGED)));
        }
        Ok(())
    }

    pub(crate) fn start(&self) -> Option<jiff::ZonedDateTime> {
        self.source
            .start
            .map(|time| time.to_zoned_datetime(jiff::tz::TimeZone::system()))
    }

    pub(crate) fn binding<'a>(
        &'a self,
        assignment: &Assignment,
        campaign: &Campaign,
        settings: &Settings,
    ) -> Option<&'a str> {
        let Assignment::Speaker(speaker) = assignment else {
            return None;
        };
        let id = self.id.as_deref()?;
        (self.suggest && crate::identity::unbound(campaign, settings, speaker, &self.display, id))
            .then_some(id)
    }

    pub(crate) fn suggestion<'a>(
        &self,
        campaign: &'a Campaign,
        settings: &Settings,
    ) -> Option<&'a str> {
        if !self.suggest {
            return None;
        }
        let empty = Default::default();
        let name = crate::identity::resolve(
            &campaign.channel_members,
            settings
                .speaker_bindings
                .get(&campaign.id)
                .unwrap_or(&empty),
            self.id.as_deref(),
            &self.display,
        )?;
        if settings.ignored.iter().any(|n| {
            [name, self.display.as_str()]
                .iter()
                .any(|s| crate::identity::key(n) == crate::identity::key(s))
        }) {
            return None;
        }
        Some(name)
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct User {
    id: Option<String>,
    username: String,
    bot: bool,
    unknown: bool,
}

#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Info {
    start_time: Option<String>,
    #[serde(deserialize_with = "track_identities")]
    tracks: BTreeMap<String, User>,
}

// A normal map silently keeps the last duplicate JSON key. Never let a
// second identity replace the first one, even through JSON escape sequences.
fn track_identities<'de, D: serde::Deserializer<'de>>(
    source: D,
) -> Result<BTreeMap<String, User>, D::Error> {
    struct Tracks;

    impl<'de> serde::de::Visitor<'de> for Tracks {
        type Value = BTreeMap<String, User>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("unique numbered tracks")
        }

        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut entries: M,
        ) -> Result<Self::Value, M::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, user)) = entries.next_entry::<String, User>()? {
                if result.insert(key, user).is_some() {
                    return Err(serde::de::Error::custom("Repeated recording track"));
                }
            }
            Ok(result)
        }
    }
    source.deserialize_map(Tracks)
}

fn invalid() -> io::Error {
    io::Error::other(tr(INVALID_ZIP))
}

fn info_text(text: &str) -> Info {
    let mut info = Info::default();
    let mut lines = text.lines();
    for line in lines.by_ref() {
        if let Some(start) = line.strip_prefix("Start time:") {
            info.start_time = Some(start.trim().to_owned());
        }
        if line.trim() == "Tracks:" {
            break;
        }
    }
    for (index, line) in lines.take(MAX_TRACKS).enumerate() {
        let Some(label) = line.strip_prefix('\t') else {
            break;
        };
        let username = label
            .rsplit_once('#')
            .filter(|(_, suffix)| {
                *suffix == "0" || (suffix.len() == 4 && suffix.bytes().all(|b| b.is_ascii_digit()))
            })
            .map_or(label, |(name, _)| name)
            .trim()
            .to_owned();
        info.tracks.insert(
            (index + 1).to_string(),
            User {
                username,
                ..Default::default()
            },
        );
    }
    info
}

fn metadata(
    zip: &mut ZipArchive<File>,
    raw: Option<usize>,
    text: Option<usize>,
) -> StorageResult<Info> {
    if let Some(index) = raw {
        let mut bytes = Vec::new();
        BufReader::new(zip.by_index(index)?.take(MAX_METADATA)).read_until(b'\n', &mut bytes)?;
        if bytes.last() != Some(&b'\n') {
            return Err(invalid().into());
        }
        return Ok(serde_json::from_slice(&bytes).map_err(|_| invalid())?);
    }
    let mut body = String::new();
    zip.by_index(text.ok_or_else(invalid)?)?
        .take(MAX_METADATA + 1)
        .read_to_string(&mut body)?;
    if body.len() > MAX_METADATA as usize {
        return Err(invalid().into());
    }
    Ok(info_text(&body))
}

pub(crate) fn inspect(path: &Path) -> StorageResult<Vec<Track>> {
    let path = fs::canonicalize(path)?;
    let initial = stamp(&path)?;
    let mut zip = ZipArchive::new(File::open(&path)?).map_err(|_| invalid())?;
    if zip.len() > 64 {
        return Err(invalid().into());
    }
    let mut seen = BTreeSet::new();
    let mut audio = BTreeMap::new();
    let (mut raw, mut text) = (None, None);
    let mut total = 0;
    for index in 0..zip.len() {
        let file = zip.by_index_raw(index)?;
        let name = file.name()?.to_lowercase();
        if file.is_symlink()
            || file.enclosed_name().is_none()
            || name.contains([':', '\\', '\0'])
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|s| matches!(s, "" | "." | ".."))
            || !seen.insert(name.clone())
        {
            return Err(invalid().into());
        }
        if file.is_dir() {
            continue;
        }
        let leaf = name.rsplit('/').next().ok_or_else(invalid)?;
        match leaf {
            "raw.dat" => {
                if raw.replace(index).is_some() {
                    return Err(invalid().into());
                }
                continue;
            }
            "info.txt" => {
                if text.replace(index).is_some() {
                    return Err(invalid().into());
                }
                continue;
            }
            "call-notes.json" => return Err(invalid().into()),
            _ => {}
        }
        let Some((stem, ext @ ("flac" | "wav"))) = leaf.rsplit_once('.') else {
            continue;
        };
        let number = stem
            .split('-')
            .next()
            .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|v| *v > 0)
            .ok_or_else(invalid)?;
        if file.size() == 0
            || file.size() > MAX_AUDIO - total
            || audio.len() >= MAX_TRACKS
            || audio
                .insert(number, (index, ext.to_owned(), file.size()))
                .is_some()
        {
            return Err(invalid().into());
        }
        total += file.size();
    }
    if audio.is_empty() {
        return Err(invalid().into());
    }
    let mut info = metadata(&mut zip, raw, text)?;
    if !audio
        .keys()
        .all(|n| info.tracks.contains_key(&n.to_string()))
    {
        return Err(invalid().into());
    }
    let files = tempfile::tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(files.path(), fs::Permissions::from_mode(0o700))?;
    }
    if space::preflight(files.path(), false).is_some_and(|(free, _, _)| free < total + (64 << 20)) {
        return Err(io::Error::other(tr(
            "Not enough free space to finish importing this recording.",
        ))
        .into());
    }
    let source = Arc::new(SourceFile {
        path,
        stamp: initial,
        files,
        start: info
            .start_time
            .and_then(|s| s.parse::<jiff::Timestamp>().ok()),
    });
    let mut accounts = BTreeSet::new();
    let mut ambiguous = BTreeSet::new();
    for id in info.tracks.values().filter_map(|u| u.id.as_ref()) {
        if !accounts.insert(id.clone()) {
            ambiguous.insert(id.clone());
        }
    }
    let mut tracks = Vec::new();
    for (number, (index, ext, size)) in audio {
        let path = source.files.path().join(format!("{number}.{ext}"));
        let mut output = File::create_new(&path)?;
        if io::copy(&mut zip.by_index(index)?.take(size + 1), &mut output)? != size {
            return Err(invalid().into());
        }
        drop(output);
        let mut probed = probe(&path)?;
        if probed.len() != 1 {
            return Err(invalid().into());
        }
        let mut track = probed.remove(0);
        let user = info
            .tracks
            .remove(&number.to_string())
            .ok_or_else(invalid)?;
        let display: String = user
            .username
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(80)
            .collect();
        let suggest = !user.bot
            && !user.unknown
            && display == user.username
            && user
                .id
                .as_deref()
                .is_none_or(|id| crate::identity::discord_id(id) && !ambiguous.contains(id));
        let id = user.id.filter(|id| crate::identity::discord_id(id));
        track.description = format!(
            "Craig · {number} · {display} · {} · {ext}",
            id.as_deref().unwrap_or("—")
        );
        track.craig = Some(Hint {
            source: Arc::clone(&source),
            display,
            id,
            suggest,
        });
        track.check()?;
        tracks.push(track);
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn archive(path: &Path, items: &[(&str, &[u8])]) -> StorageResult<()> {
        let mut writer = ZipWriter::new(File::create_new(path)?);
        for (name, bytes) in items {
            writer.start_file(*name, SimpleFileOptions::default())?;
            writer.write_all(bytes)?;
        }
        writer.finish()?;
        Ok(())
    }

    #[test]
    fn ambiguous_provider_metadata_never_silently_replaces_a_participant() {
        for header in [
            r#"{"tracks":{"1":{"username":"Fern"},"1":{"username":"Pine"}}}"#,
            r#"{"tracks":{"1":{},"\u0031":{}}}"#,
            r#"{"tracks":{"1":{"id":"123456789012345678","id":"123456789012345679"}}}"#,
        ] {
            assert!(serde_json::from_str::<Info>(header).is_err());
        }
        let names = info_text("Tracks:\n\tRobin#Harbour\n\tRobin#23\n\tRobin#Harbour#1234");
        assert_eq!(names.tracks["1"].username, "Robin#Harbour");
        assert_eq!(names.tracks["2"].username, "Robin#23");
        assert_eq!(names.tracks["3"].username, "Robin#Harbour");
    }

    #[test]
    fn metadata_skips_notes_and_rejects_unsafe_paths_numbers_and_unterminated_raw()
    -> StorageResult<()> {
        let info = info_text(
            "Recording 1\r\nStart time:\t2026-01-12T06:30:00Z\r\nTracks:\r\n\tReed#0\r\n\tFinch#0001\r\n\r\nNotes:\r\n\tMore",
        );
        assert_eq!(info.tracks.len(), 2);
        assert_eq!(info.tracks["1"].username, "Reed");
        assert_eq!(info.tracks["2"].username, "Finch");
        let root = tempfile::tempdir()?;
        for (index, name) in ["../1.wav", "sub/../../2.wav", "1-other.wav", "2.wav"]
            .iter()
            .enumerate()
        {
            let path = root.path().join(format!("{index}.zip"));
            let header = if index == 3 {
                &b"{}"[..]
            } else {
                &b"{\"tracks\":{\"1\":{},\"2\":{}}}\n"[..]
            };
            archive(
                &path,
                &[("01.wav", b"data"), (name, b"data"), ("raw.dat", header)],
            )?;
            assert!(inspect(&path).is_err());
        }
        assert!(!root.path().join("1.wav").exists());
        Ok(())
    }

    #[test]
    #[ignore = "requires FFprobe"]
    fn numbered_wav_tracks_match_raw_header_not_filename_and_release_staging() -> StorageResult<()>
    {
        let root = tempfile::tempdir()?;
        let path = root.path().join("example.zip");
        let mut audio = quill_core::recording::wav_header(32000);
        audio.extend(350i16.to_le_bytes().repeat(16000));
        let raw=br#"{"startTime":"2026-01-12T06:30:26.875Z","tracks":{"1":{"username":"Harbour","id":"123456789012345678"},"2":{"username":"Guide","bot":true}}}
binary"#;
        archive(
            &path,
            &[
                ("02-wrong.wav", &audio),
                ("01-other.wav", &audio),
                ("raw.dat", raw),
            ],
        )?;
        let tracks = inspect(&path)?;
        assert_eq!(tracks.len(), 2);
        let first = tracks[0].craig.as_ref().expect("Craig hint");
        assert_eq!(first.display, "Harbour");
        assert_eq!(
            first
                .start()
                .expect("original time")
                .timestamp()
                .as_millisecond()
                % 60_000,
            26_875
        );
        let mut settings = Settings::default();
        let campaign = Campaign {
            id: Uuid::new_v4(),
            name: "Test".into(),
            server_name: "Game".into(),
            channel_members: vec!["Guide".into()],
            gm: None,
            default_actors: Default::default(),
            character_levels: Default::default(),
        };
        assert!(
            first
                .binding(&Assignment::Skip, &campaign, &settings)
                .is_none()
        );
        assert!(
            first
                .binding(&Assignment::Guest("Visitor".into()), &campaign, &settings)
                .is_none()
        );
        let assignment = Assignment::Speaker("Guide".into());
        assert_eq!(
            first.binding(&assignment, &campaign, &settings),
            Some("123456789012345678")
        );
        settings.speaker_bindings.insert(
            campaign.id,
            [("Guide".into(), vec!["discord:123456789012345678".into()])].into(),
        );
        assert_eq!(first.suggestion(&campaign, &settings), Some("Guide"));
        assert!(first.binding(&assignment, &campaign, &settings).is_none());
        assert_eq!(
            tracks[1]
                .craig
                .as_ref()
                .expect("second hint")
                .suggestion(&campaign, &settings),
            None
        );
        settings.ignored.push("Guide".into());
        assert_eq!(first.suggestion(&campaign, &settings), None);
        settings.ignored.clear();
        settings.speaker_bindings.clear();
        let repeated = root.path().join("repeated.zip");
        let header = br#"{"tracks":{"1":{"username":"Harbour","id":"123456789012345678"},"2":{"username":"Guide","id":"123456789012345678"}}}
"#;
        archive(
            &repeated,
            &[("01.wav", &audio), ("02.wav", &audio), ("raw.dat", header)],
        )?;
        for duplicate in inspect(&repeated)? {
            let hint = duplicate.craig.expect("repeated account");
            assert!(hint.binding(&assignment, &campaign, &settings).is_none());
            assert!(hint.suggestion(&campaign, &settings).is_none());
        }
        let staged = tracks[0].path.clone();
        assert!(staged.is_file());
        assert_eq!(fs::read(&staged)?, audio);
        assert!(!staged.with_file_name("raw.dat").exists());
        fs::write(&path, b"changed")?;
        assert!(tracks[0].check().is_err());
        drop(tracks);
        assert!(!staged.exists());
        Ok(())
    }
}
