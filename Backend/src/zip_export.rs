use serde::Deserialize;
use std::error::Error;
use std::ffi::{c_char, CStr, CString};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

#[derive(Deserialize)]
pub struct Manifest {
    pub destination: PathBuf,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    Text {
        name: String,
        text: String,
    },
    File {
        name: String,
        path: PathBuf,
    },
    Feed {
        name: String,
        path: Option<PathBuf>,
        fallback: String,
    },
}

fn complete_feed_length(file: &mut File) -> io::Result<u64> {
    let mut end = file.metadata()?.len();
    let mut buffer = [0; 8192];
    while end > 0 {
        let start = end.saturating_sub(buffer.len() as u64);
        let chunk = &mut buffer[..(end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(chunk)?;
        if let Some(last_newline) = chunk.iter().rposition(|&byte| byte == b'\n') {
            return Ok(start + last_newline as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

pub fn write_archive(manifest: Manifest) -> Result<(), Box<dyn Error>> {
    if manifest.entries.is_empty() {
        return Err("Choose a session with a transcript or recording.".into());
    }
    let directory = manifest
        .destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = NamedTempFile::new_in(directory)?;
    {
        let mut archive = ZipWriter::new(temporary.as_file_mut());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        // Recordings can cross the 4 GiB limit. Files are streamed into the archive.
        let recording_options = options.large_file(true);
        for entry in manifest.entries {
            let name = match &entry {
                Entry::Text { name, .. } | Entry::File { name, .. } | Entry::Feed { name, .. } => {
                    name
                }
            };
            if name.contains(['\\', ':'])
                || name.split('/').any(|part| matches!(part, "" | "." | ".."))
            {
                return Err("The ZIP contains an invalid relative filename.".into());
            }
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
                Entry::Feed {
                    name,
                    path,
                    fallback,
                } => {
                    archive.start_file(name, options)?;
                    let file = match path {
                        Some(path) => match File::open(path) {
                            Ok(file) => Some(file),
                            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                            Err(error) => return Err(error.into()),
                        },
                        None => None,
                    };
                    if let Some(mut file) = file {
                        let length = complete_feed_length(&mut file)?;
                        if length > 0 {
                            file.rewind()?;
                            io::copy(&mut file.take(length), &mut archive)?;
                            continue;
                        }
                    }
                    archive.write_all(fallback.as_bytes())?;
                }
            }
        }
        archive.finish()?;
    }
    temporary.as_file().sync_all()?;
    temporary.persist(manifest.destination)?;
    Ok(())
}

/// Writes the manifest's ZIP.
///
/// # Safety
/// The input must be a valid NUL-terminated string for the duration of this call.
/// Returns null on success or a string released with `call_notes_storage_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cn_zip_export(manifest: *const c_char) -> *mut c_char {
    let result = (|| {
        if manifest.is_null() {
            return Err("The ZIP manifest is missing.".into());
        }
        let contents = unsafe { CStr::from_ptr(manifest) }.to_str()?;
        write_archive(serde_json::from_str(contents)?)
    })();
    match result {
        Ok(()) => std::ptr::null_mut(),
        Err(error) => CString::new(error.to_string().replace('\0', "�"))
            .expect("interior NULs were replaced")
            .into_raw(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use zip::ZipArchive;

    #[test]
    fn completes_feed_records_and_falls_back_for_legacy_sessions() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("session.jsonl");
        let published = b"{\"seq\":1}\n{\"seq\":2}\n";
        let mut live_contents = published.to_vec();
        live_contents.extend_from_slice(&vec![b'{'; 10_000]);
        fs::write(&source, live_contents).unwrap();
        let wave = root.path().join("recording.wav");
        fs::write(&wave, b"audio bytes").unwrap();
        let destination = root.path().join("transcripts.zip");
        write_archive(Manifest {
            destination: destination.clone(),
            entries: vec![
                Entry::Text {
                    name: "current/transcript.md".into(),
                    text: "Avery: Hello".into(),
                },
                Entry::Feed {
                    name: "current/session.jsonl".into(),
                    path: Some(source),
                    fallback: "skip".into(),
                },
                Entry::File {
                    name: "current/recording.wav".into(),
                    path: wave,
                },
                Entry::Feed {
                    name: "legacy/session.jsonl".into(),
                    path: None,
                    fallback: "{\"seq\":1}\n".into(),
                },
            ],
        })
        .unwrap();
        let mut archive = ZipArchive::new(File::open(destination).unwrap()).unwrap();
        for (name, expected) in [
            ("current/transcript.md", b"Avery: Hello".as_slice()),
            ("current/session.jsonl", published.as_slice()),
            ("current/recording.wav", b"audio bytes".as_slice()),
            ("legacy/session.jsonl", b"{\"seq\":1}\n".as_slice()),
        ] {
            let mut content = Vec::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_end(&mut content)
                .unwrap();
            assert_eq!(content, expected);
        }
    }

    #[test]
    fn an_invalid_archive_cannot_replace_a_saved_file() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("transcripts.zip");
        fs::write(&destination, b"original").unwrap();
        let result = write_archive(Manifest {
            destination: destination.clone(),
            entries: vec![Entry::Text {
                name: "../escape".into(),
                text: "unsafe".into(),
            }],
        });
        assert!(result.is_err());
        assert_eq!(fs::read(destination).unwrap(), b"original");
    }
}
