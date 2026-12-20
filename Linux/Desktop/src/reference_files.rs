use crate::media;
use call_notes_backend::{
    StorageResult,
    references::{Document, Library},
};
use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};

pub fn import(folder: &Path, paths: Vec<PathBuf>) -> StorageResult<Library> {
    let mut documents = Vec::new();
    for path in paths {
        let pdf = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
        let pages = if pdf {
            let result = Command::new(media::tool("pdftotext"))
                .args(["-layout"])
                .arg(&path)
                .arg("-")
                .output()
                .map_err(|error| {
                    io::Error::other(format!("PDF import needs pdftotext from Poppler. {error}"))
                })?;
            if !result.status.success() {
                return Err(io::Error::other(format!("Could not read {}.", path.display())).into());
            }
            Some(
                String::from_utf8_lossy(&result.stdout)
                    .split('\u{c}')
                    .map(str::to_owned)
                    .collect(),
            )
        } else {
            None
        };
        documents.push(Document::import(&path, pages)?);
    }
    Library::load(folder)?.append(folder, documents)
}
