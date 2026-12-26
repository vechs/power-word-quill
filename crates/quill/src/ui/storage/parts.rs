//! Disjoint byte totals for a session package. Only inspect file metadata.
//! Data from linked or malformed tracks must never require opening the audio.
use super::*;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Microphone,
    Speaker,
    Isolated(Uuid),
    Legacy,
    Spatial,
    Checkpoints,
    Deferred,
    Proposals,
    Preview,
    Other,
}

impl Part {
    fn classify(path: &Path) -> Self {
        let Some(name) = path.iter().next().and_then(|s| s.to_str()) else {
            return Self::Other;
        };
        match name {
            "recording.microphone.wav" => Self::Microphone,
            "recording.discord.wav" | "recording.speaker.wav" => Self::Speaker,
            "recording.spatial" => Self::Spatial,
            "recording-segments" => Self::Checkpoints,
            "deferred" => Self::Deferred,
            "rewhisper-drafts" => Self::Proposals,
            "waveform.png" => Self::Preview,
            "recording.wav" | "recording.aiff" | "recording.m4a" | "recording.mp3"
            | "recording.flac" | "recording.ogg" | "recording.opus" | "recording.mp4"
            | "recording.webm" => Self::Legacy,
            _ => name
                .strip_prefix("recording.speaker-")
                .and_then(|s| s.strip_suffix(".wav"))
                .and_then(|s| s.parse().ok())
                .map_or(Self::Other, Self::Isolated),
        }
    }
    fn audio(&self) -> bool {
        matches!(
            self,
            Self::Microphone
                | Self::Speaker
                | Self::Isolated(_)
                | Self::Legacy
                | Self::Spatial
                | Self::Checkpoints
        )
    }

    pub(super) fn label(&self) -> String {
        match self {
            Self::Microphone => tr("Microphone"),
            Self::Speaker => tr("Speaker audio"),
            Self::Isolated(id) => {
                return format!(
                    "{} · {}",
                    tr("Isolated track"),
                    &id.simple().to_string()[..8]
                );
            }
            Self::Legacy => tr("Legacy mixed audio"),
            Self::Spatial => tr("Spatial audio"),
            Self::Checkpoints => tr("Recording checkpoints"),
            Self::Deferred => tr("Deferred"),
            Self::Proposals => tr("Rewhisper"),
            Self::Preview => tr("Preview"),
            Self::Other => tr("Other session files"),
        }
        .to_owned()
    }
}

#[derive(Default)]
pub(super) struct Parts(pub BTreeMap<Part, (u64, usize)>);

impl Parts {
    pub(super) fn read(root: &Path) -> io::Result<Self> {
        let mut parts = Self::default();
        if !root.is_symlink() && root.is_dir() {
            parts.walk(root, root, 0)?;
        }
        Ok(parts)
    }

    fn walk(&mut self, root: &Path, folder: &Path, depth: usize) -> io::Result<()> {
        if depth > 6 {
            return Ok(());
        }
        for file in fs::read_dir(folder)? {
            let path = file?.path();
            let meta = path.symlink_metadata()?;
            if meta.is_file() {
                let part = Part::classify(path.strip_prefix(root).map_err(io::Error::other)?);
                let row = self.0.entry(part).or_default();
                row.0 += meta.len();
                row.1 += 1;
            } else if meta.is_dir() {
                self.walk(root, &path, depth + 1)?;
            }
        }
        Ok(())
    }

    pub(super) fn add_feed(&mut self, bytes: u64) {
        if bytes > 0 {
            let row = self.0.entry(Part::Other).or_default();
            row.0 += bytes;
            row.1 += 1;
        }
    }
    pub(super) fn total(&self) -> u64 {
        self.0.values().map(|v| v.0).sum()
    }
    pub(super) fn audio(&self) -> u64 {
        self.0
            .iter()
            .filter(|(p, _)| p.audio())
            .map(|(_, v)| v.0)
            .sum()
    }
    pub(super) fn queued(&self) -> u64 {
        self.0
            .iter()
            .filter(|(p, _)| matches!(p, Part::Deferred | Part::Proposals))
            .map(|(_, v)| v.0)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_tracks_buffers_and_review_files_are_not_counted_twice() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let id = Uuid::new_v4();
        for folder in ["rewhisper-drafts", "deferred", "recording-segments"] {
            fs::create_dir(root.join(folder))?;
        }
        for (name, bytes) in [
            ("recording.microphone.wav", 3),
            ("recording.discord.wav", 5),
            ("recording.spatial", 8),
            ("recording-segments/000001.pcm", 13),
            ("recording.speakers.json", 21),
            ("rewhisper-drafts/a.json", 34),
            ("deferred/1.packet", 55),
            ("deferred/2.packet", 89),
            ("waveform.png", 144),
        ] {
            fs::write(root.join(name), vec![0; bytes])?;
        }
        fs::write(root.join(format!("recording.speaker-{id}.wav")), [0; 7])?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(root, root.join("recursive"))?;
        let mut parts = Parts::read(root)?;
        parts.add_feed(10);
        assert_eq!(parts.0.get(&Part::Isolated(id)), Some(&(7, 1)));
        assert_eq!(parts.0.get(&Part::Deferred), Some(&(144, 2)));
        assert_eq!(parts.queued(), 178);
        assert_eq!(parts.audio(), 36);
        assert_eq!(parts.total(), 389);
        Ok(())
    }
}
