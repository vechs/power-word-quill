use std::error::Error;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Files and text to publish as one ZIP.
pub struct Manifest {
    /// Destination archive path.
    pub destination: PathBuf,
    /// Members in archive order.
    pub entries: Vec<Entry>,
}

debug_summary!(Manifest, "entries" => entries.len());

/// One member of the output ZIP.
pub enum Entry {
    /// Encode a text member as UTF-8.
    Text {
        /// Relative path inside the ZIP.
        name: String,
        /// Contents of the member.
        text: String,
    },
    /// Stream a file from disk.
    File {
        /// Relative path inside the ZIP.
        name: String,
        /// Local source file.
        path: PathBuf,
    },
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text { text, .. } => f
                .debug_struct("Text")
                .field("bytes", &text.len())
                .finish_non_exhaustive(),
            Self::File { .. } => f.debug_struct("File").finish_non_exhaustive(),
        }
    }
}

/// Write the archive to a temporary file before publishing it.
///
/// # Errors
/// Rejects an empty manifest or unsafe member names. Reading an input, writing the ZIP or
/// publishing the completed file can also fail.
pub fn write_archive(manifest: Manifest) -> Result<(), Box<dyn Error>> {
    write_zip(manifest, |_| Ok(()))
}

/// Append a private JSON index without building a second copy in memory.
pub(crate) fn write_indexed_archive(
    manifest: Manifest,
    name: &str,
    index: &impl serde::Serialize,
) -> crate::StorageResult<()> {
    validate_name(name)?;
    write_zip(manifest, |archive| {
        archive.start_file(
            name,
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )?;
        let mut writer = io::BufWriter::with_capacity(64 * 1024, archive);
        serde_json::to_writer(&mut writer, index)?;
        writer.flush()?;
        Ok(())
    })
}

fn validate_name(name: &str) -> crate::StorageResult<()> {
    if name.contains(['\\', ':', '\0'])
        || name.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err("The ZIP contains an invalid relative filename.".into());
    }
    Ok(())
}

fn write_zip(
    manifest: Manifest,
    append: impl FnOnce(&mut ZipWriter<&mut File>) -> crate::StorageResult<()>,
) -> crate::StorageResult<()> {
    if manifest.entries.is_empty() {
        return Err("Choose a session with a transcript or recording.".into());
    }
    let directory = manifest
        .destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = NamedTempFile::new_in(directory)?;
    {
        let mut archive = ZipWriter::new(temporary.as_file_mut());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        // Recordings can cross the 4 GiB limit. Files are streamed into the archive.
        let recording_options = options.large_file(true);
        for entry in manifest.entries {
            let name = match &entry {
                Entry::Text { name, .. } | Entry::File { name, .. } => name,
            };
            validate_name(name)?;
            match entry {
                Entry::Text { name, text } => {
                    archive.start_file(name, options)?;
                    archive.write_all(text.as_bytes())?;
                }
                Entry::File { name, path } => {
                    let mut file = File::open(path)?;
                    archive.start_file(name, recording_options)?;
                    io::copy(&mut file, &mut archive)?;
                }
            }
        }
        append(&mut archive)?;
        archive.finish()?;
    }
    temporary.as_file().sync_all()?;
    temporary.persist(manifest.destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Read;
    use zip::ZipArchive;

    #[test]
    fn index_write_failure_discards_the_staged_zip() -> crate::StorageResult<()> {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("previous.zip");
        fs::write(&destination, b"previous")?;
        let manifest = || Manifest {
            destination: destination.clone(),
            entries: vec![Entry::Text {
                name: "transcript.md".into(),
                text: "Hello".into(),
            }],
        };
        let invalid_keys = std::collections::BTreeMap::from([((1, 2), "value")]);
        assert!(write_indexed_archive(manifest(), "index.json", &invalid_keys).is_err());
        assert!(write_indexed_archive(manifest(), "../index.json", &true).is_err());
        assert_eq!(fs::read(&destination)?, b"previous");
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn streams_audio_and_markdown_without_changing_bytes() -> crate::StorageResult<()> {
        let root = tempfile::tempdir()?;
        let wave = root.path().join("recording.wav");
        fs::write(&wave, b"audio bytes")?;
        let destination = root.path().join("transcripts.zip");
        write_archive(Manifest {
            destination: destination.clone(),
            entries: vec![
                Entry::Text {
                    name: "current/transcript.md".into(),
                    text: "Avery: Hello".into(),
                },
                Entry::File {
                    name: "current/recording.wav".into(),
                    path: wave,
                },
            ],
        })?;
        let mut archive = ZipArchive::new(File::open(destination)?)?;
        for (name, expected) in [
            ("current/transcript.md", b"Avery: Hello".as_slice()),
            ("current/recording.wav", b"audio bytes".as_slice()),
        ] {
            let mut content = Vec::new();
            archive.by_name(name)?.read_to_end(&mut content)?;
            assert_eq!(content, expected);
        }
        Ok(())
    }

    #[test]
    fn an_invalid_archive_cannot_replace_a_saved_file() -> crate::StorageResult<()> {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("transcripts.zip");
        fs::write(&destination, b"original")?;
        let result = write_archive(Manifest {
            destination: destination.clone(),
            entries: vec![Entry::Text {
                name: "../escape".into(),
                text: "unsafe".into(),
            }],
        });
        assert!(result.is_err());
        assert_eq!(fs::read(destination)?, b"original");
        Ok(())
    }
}
