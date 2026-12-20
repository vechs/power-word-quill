use std::error::Error;
use std::ffi::{c_char, CStr, CString};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub struct Manifest {
    pub destination: PathBuf,
    pub entries: Vec<Entry>,
}

pub enum Entry {
    Text { name: String, text: String },
    File { name: String, path: PathBuf },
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
                Entry::Text { name, .. } | Entry::File { name, .. } => name,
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
        crate::transfer::export(serde_json::from_str(contents)?)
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
    use std::io::Read;
    use zip::ZipArchive;

    #[test]
    fn streams_audio_and_markdown_without_changing_bytes() {
        let root = tempfile::tempdir().unwrap();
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
                Entry::File {
                    name: "current/recording.wav".into(),
                    path: wave,
                },
            ],
        })
        .unwrap();
        let mut archive = ZipArchive::new(File::open(destination).unwrap()).unwrap();
        for (name, expected) in [
            ("current/transcript.md", b"Avery: Hello".as_slice()),
            ("current/recording.wav", b"audio bytes".as_slice()),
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
