use crate::media;
use call_notes_backend::{
    StorageResult,
    references::{Document, Library},
};
use std::{
    io,
    path::{Path, PathBuf},
};

pub fn import(folder: &Path, paths: Vec<PathBuf>) -> StorageResult<Library> {
    let mut documents = Vec::new();
    for path in paths {
        let pdf = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
        let pages = if pdf { Some(pdf_pages(&path)?) } else { None };
        documents.push(Document::import(&path, pages)?);
    }
    Library::append(folder, documents)
}

fn pdf_pages(path: &Path) -> StorageResult<Vec<String>> {
    #[cfg(target_os = "macos")]
    let result = media::command("power-word-quill-media")
        .arg("pdf")
        .arg(path)
        .output()?;
    #[cfg(not(target_os = "macos"))]
    let result = media::command("pdftotext")
        .args(["-layout"])
        .arg(path)
        .arg("-")
        .output()
        .map_err(|error| {
            io::Error::other(crate::i18n::tr_format!(
                "PDF import needs pdftotext from Poppler. {error}",
                [error]
            ))
        })?;
    if !result.status.success() {
        return Err(io::Error::other(crate::i18n::tr_format!(
            "Could not read {}.",
            [],
            path.display()
        ))
        .into());
    }
    Ok(String::from_utf8_lossy(&result.stdout)
        .split('\u{c}')
        .map(str::to_owned)
        .collect())
}

pub fn refresh(
    folder: &Path,
    vault: Option<&Path>,
    previous: Option<&str>,
) -> StorageResult<Option<(String, Vec<String>)>> {
    let scan = call_notes_backend::vault_refs::Inventory::scan(vault)?;
    let token = scan.token();
    if previous == Some(token.as_str()) {
        return Ok(None);
    }
    Ok(Some((token, scan.sync(folder, pdf_pages)?)))
}
