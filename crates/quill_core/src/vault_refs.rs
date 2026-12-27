//! One-way import from the active campaign's managed References tree.
//! Keep local source identities out of portable archives and never write to the vault.
use crate::{
    invalid,
    references::{Document, Library},
    StorageResult,
};
use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub(crate) struct Source {
    key: String,
    stamp: String,
}

fn hash(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Snapshot of supported files in the managed vault reference tree.
#[derive(Default)]
pub struct Inventory {
    files: BTreeMap<PathBuf, Source>,
}

debug_summary!(Inventory, "files" => files.len());

impl Inventory {
    /// Collect local file identities and change stamps from an optional vault.
    ///
    /// # Errors
    /// Rejects inaccessible or linked reference directories and reports failures reading
    /// file metadata.
    pub fn scan(vault: Option<&Path>) -> StorageResult<Self> {
        let mut result = Inventory::default();
        let Some(vault) = vault else {
            return Ok(result);
        };
        if !vault.is_absolute() || !vault.is_dir() || vault.is_symlink() {
            return Err(invalid(
                "Obsidian vault unavailable. Check the folder in Campaign Settings.",
            ));
        }
        let mut root = vault.to_owned();
        for part in [crate::obsidian::layout(vault)?.folder, "References"] {
            root.push(part);
            if root.is_symlink() {
                return Err(invalid(
                    "The vault reference folder must not be a symbolic link.",
                ));
            }
            if !root.try_exists()? {
                return Ok(result);
            }
        }
        let mut stack = vec![root];
        let mut count = 0;
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                count += 1;
                if count > 50_000 {
                    return Err(invalid("Too many items in the vault reference folder."));
                }
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let kind = entry.file_type()?;
                let path = entry.path();
                if kind.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !kind.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !matches!(ext.as_str(), "md" | "markdown" | "docx" | "pdf") {
                    continue;
                }
                let meta = entry.metadata()?;
                let stamp = format!(
                    "{}-{}",
                    meta.len(),
                    meta.modified()?.duration_since(UNIX_EPOCH)?.as_nanos()
                );
                let key = hash(path.as_os_str().as_encoded_bytes());
                result.files.insert(path, Source { key, stamp });
            }
        }
        Ok(result)
    }

    /// Return a change detector for this snapshot.
    pub fn token(&self) -> String {
        let mut bytes = String::new();
        for source in self.files.values() {
            bytes.push_str(&source.key);
            bytes.push_str(&source.stamp);
        }
        hash(bytes.as_bytes())
    }

    // PDFKit must run on the Swift side. Ask only for new or changed PDFs.
    /// Find new or changed PDFs that require platform text extraction.
    ///
    /// # Errors
    /// Returns an error if the stored source inventory cannot be loaded.
    pub fn pending_pdfs(&self, folder: &Path) -> StorageResult<Vec<&Path>> {
        let mut pdfs: Vec<_> = self
            .files
            .iter()
            .filter(|(file, _)| {
                file.extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        if !pdfs.is_empty() {
            let old = Self::cached(folder)?;
            pdfs.retain(|(_, source)| !old.contains(*source));
        }
        Ok(pdfs.into_iter().map(|(p, _)| p.as_path()).collect())
    }

    fn cached(folder: &Path) -> StorageResult<HashSet<Source>> {
        #[derive(Deserialize)]
        struct Cached {
            vault: Option<Source>,
        }
        let path = folder.join("References.json");
        if !path.try_exists()? {
            return Ok(HashSet::new());
        }
        let cached: Vec<Cached> = serde_json::from_slice(&fs::read(path)?)?;
        Ok(cached.into_iter().filter_map(|item| item.vault).collect())
    }

    /// Reconcile the snapshot and extracted PDF pages with the campaign library.
    ///
    /// # Errors
    /// Fails if the library or inventory cannot be read or updated. Individual import
    /// failures are returned as warnings.
    pub fn sync(
        &self,
        folder: &Path,
        mut pdf: impl FnMut(&Path) -> StorageResult<Vec<String>>,
    ) -> StorageResult<Vec<String>> {
        let old = Self::cached(folder)?;
        let mut updated = HashMap::new();
        let mut warnings = vec![];
        let mut live = HashSet::new();
        for (path, source) in &self.files {
            live.insert(&source.key);
            if old.contains(source) {
                continue;
            }
            let parsed = (|| {
                let pages = if path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
                {
                    Some(pdf(path)?)
                } else {
                    None
                };
                Document::import(path, pages)
            })();
            match parsed {
                Ok(mut doc) => {
                    doc.vault = Some(source.clone());
                    updated.insert(source.key.clone(), doc);
                }
                Err(error) => warnings.push(format!(
                    "{}: {error}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        if updated.is_empty() && old.iter().all(|s| live.contains(&s.key)) {
            return Ok(warnings);
        }
        // Parse off the UI thread. Re-read before committing to keep concurrent
        // manual imports, activation choices and display-name edits.
        let _guard = crate::references::writer()?;
        if !folder.is_dir() {
            return Err(invalid("Campaign folder no longer available."));
        }
        let mut docs = Library::load(folder)?.documents;
        let count = docs.len();
        docs.retain(|doc| doc.vault.as_ref().is_none_or(|src| live.contains(&src.key)));
        if docs.len() != count || !updated.is_empty() {
            for doc in &mut docs {
                if let Some(mut replacement) =
                    doc.vault.as_ref().and_then(|src| updated.remove(&src.key))
                {
                    replacement.id = doc.id;
                    replacement.active = doc.active;
                    replacement.title = doc.title.clone();
                    *doc = replacement;
                }
            }
            Library::extend_unique(
                &mut docs,
                self.files
                    .values()
                    .filter_map(|src| updated.remove(&src.key)),
            );
            Library::save(folder, &docs)?;
        }
        Ok(warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{archive, obsidian};

    #[test]
    fn nested_references_refresh_without_touching_manual_imports() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join(".callnotes");
        let vault = root.path().join("Vault");
        archive::directory(&vault.join(".obsidian"))?;
        obsidian::initialize(&vault)?;
        let refs = vault.join("Power Word Quill/References");
        let sub = refs.join("Rules");
        archive::directory(&sub)?;
        let path = sub.join("Trade.md");
        fs::write(
            &path,
            "---\nalias: metadata\n---\n# Trade Routes\nUse permits.",
        )?;
        fs::write(refs.join("Trade.markdown"), "# Other routes\nClosed.")?;
        fs::write(refs.join("Notice.PDF"), "fixture")?;
        fs::write(refs.join(".hidden.md"), "# Private")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, refs.join("Linked.md"))?;
        let manual = vault.join("Player Notes/Manual.md");
        fs::write(&manual, "# Private notes")?;
        Library::append(&folder, vec![Document::import(&manual, None)?])?;
        let scan = Inventory::scan(Some(&vault))?;
        assert_eq!(scan.pending_pdfs(&folder)?.len(), 1);
        assert!(scan
            .sync(&folder, |_| Ok(vec![
                "Article 23: Notice\nGive written notice.".into()
            ]))?
            .is_empty());
        let lib = Library::load(&folder)?;
        assert_eq!(lib.documents.len(), 4);
        assert_eq!(lib.documents[2].title, "Trade");
        assert_eq!(lib.documents[3].title, "Trade (2)");
        assert_eq!(lib.matches("See Article 23.").len(), 1);
        let item = lib
            .documents
            .iter()
            .find(|d| d.sections[0].heading == "Trade Routes")
            .expect("imported Trade Routes section");
        let id = item.id;
        Library::rename(&folder, id, "Guild Rules")?;
        Library::toggle(&folder, id)?;
        fs::write(&path, "# Trade Routes\nUpdated permit conditions.")?;
        let next = Inventory::scan(Some(&vault))?;
        assert_ne!(scan.token(), next.token());
        assert!(next.pending_pdfs(&folder)?.is_empty());
        next.sync(&folder, |_| panic!("unchanged PDF"))?;
        let current = Library::load(&folder)?;
        let edited = current
            .documents
            .iter()
            .find(|doc| doc.id == id)
            .expect("synchronized document");
        assert_eq!(edited.title, "Guild Rules");
        assert!(!edited.active);
        assert!(edited.sections[0].body.contains("Updated"));
        fs::remove_file(&path)?;
        Inventory::scan(Some(&vault))?.sync(&folder, |_| unreachable!())?;
        assert_eq!(Library::load(&folder)?.documents.len(), 3);
        Inventory::scan(None)?.sync(&folder, |_| unreachable!())?;
        let remaining = Library::load(&folder)?;
        assert_eq!(remaining.documents.len(), 1);
        assert_eq!(remaining.documents[0].title, "Manual");
        assert!(manual.is_file());
        Ok(())
    }
}
