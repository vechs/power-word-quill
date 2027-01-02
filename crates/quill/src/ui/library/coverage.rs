//! Aggregate only. Cached authorisations cannot establish that the server still
//! has a document. Local changes are compared with the last text checkpoint.
use super::*;
use crate::server::Scope;

#[derive(Default, PartialEq, Debug)]
struct Coverage {
    unchanged: usize,
    changed: usize,
    review: usize,
    unlinked: usize,
    unmatched: usize,
    drafts: usize,
    images: usize,
    files: usize,
}

impl Coverage {
    fn count(book: &Book, scope: &Scope) -> Self {
        let mut result = Self {
            unmatched: scope.documents.len(),
            drafts: book.drafts.iter().flatten().count(),
            ..Self::default()
        };
        let mut seen = BTreeSet::new();
        for item in &book.items {
            result.images += item.images.len() + usize::from(item.has_image);
            result.files += item.local_files.len();
            if !seen.insert(item.id) {
                result.review += 1;
            } else if let Some(link) = scope.documents.get(&item.id) {
                result.unmatched -= 1;
                if link.kind != item.kind
                    || !document_sync::plain(item)
                    || book.drafts.iter().flatten().any(|d| d.id == item.id)
                {
                    result.review += 1;
                } else if link.digest == document_sync::content(item) {
                    result.unchanged += 1;
                } else {
                    result.changed += 1;
                }
            } else {
                result.unlinked += 1;
            }
        }
        result
    }
}

pub(in crate::ui) fn coverage(
    folder: &std::path::Path,
    scope: &Scope,
) -> StorageResult<Vec<String>> {
    let book = Book::read(&folder.join("Notebook.json"))?;
    let c = Coverage::count(&book, scope);
    Ok(vec![
        format!("{} · {} {} · {} {} · {} {}", tr("Linked text"), tr("Unchanged"), c.unchanged, tr("Changed locally"), c.changed, tr("Review"), c.review + c.unmatched),
        format!("{} {} · {} {} · {} {} · {} {}",tr("Outside text sync"),c.unlinked,tr("Drafts"),c.drafts,tr("Images"),c.images,tr("Local files"),c.files),
        tr("Compared with local checkpoints only. Images and local files are outside automatic text sync.").to_owned(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::DocumentLink;

    #[test]
    fn absent_records_do_not_count_as_deletions_or_confirmed_backups() {
        let mut book = Book::default();
        let mut scope = Scope::default();
        let private = Material::new(Kind::Note, "Note".into(), "Here".into());
        let mut changed = Material::new(Kind::Knowledge, "Harbour".into(), "Old".into());
        let link = DocumentLink {
            kind: changed.kind,
            version: 2,
            digest: document_sync::content(&changed),
        };
        scope.documents.insert(changed.id, link.clone());
        scope.documents.insert(Uuid::new_v4(), link);
        changed.text = "New".into();
        book.items = vec![private, changed];
        assert_eq!(
            Coverage::count(&book, &scope),
            Coverage {
                changed: 1,
                unlinked: 1,
                unmatched: 1,
                ..Default::default()
            }
        );
    }
}
