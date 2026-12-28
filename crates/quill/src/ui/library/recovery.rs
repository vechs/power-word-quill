//! Install reviewed writing into a *new* private notebook. This path has no
//! remote writer. The source IDs support local relationships and provenance.
use super::*;
use crate::server::recovery::Document;

pub(crate) fn recover_documents(
    folder: &std::path::Path,
    documents: Vec<Document>,
) -> StorageResult<()> {
    let mut book = Book::default();
    for doc in documents {
        let mut item = Material::new(doc.kind, doc.title, doc.text);
        item.id = doc.id;
        item.tags = doc.tags;
        item.links = doc.related;
        item.session = doc.session;
        item.line = doc.line;
        item.time = doc.time;
        if let Some(session) = item.session {
            for cite in doc.citations {
                if Some(cite.line) != item.line {
                    item.sources.push(Source {
                        label: cite.time,
                        target: SourceTarget::Passage {
                            session,
                            line: cite.line,
                            digest: None,
                        },
                    });
                }
            }
        }
        if item.kind == Kind::Knowledge {
            if let Some(category) = doc.category {
                if !CATEGORIES.contains(&category.as_str()) {
                    return Err(io::Error::from(io::ErrorKind::InvalidData).into());
                }
                item.category = category;
            }
            item.status = doc.status;
            item.event_date = doc.event_date;
            item.event_end = doc.event_end;
            item.progress = doc
                .progress
                .map(|value| serde_json::from_value(serde_json::Value::String(value)))
                .transpose()?;
        }
        if !item.valid() {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        book.items.push(item);
    }
    store::write(&folder.join("Notebook.json"), &book)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn restored_writing_keeps_links_and_calendar_but_stays_private() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        recover_documents(
            folder.path(),
            serde_json::from_value(json!([
                {"id":first,"version":2,"kind":"handout","title":"Map","text":"Head west.",
                 "related":[second],"author":first,"visibility":"campaign","secrets":[{"text":"Hidden"}],
                 "png":"ignored","local_files":["private"]},
                {"id":second,"version":1,"kind":"knowledge","title":"The key","text":"Not yet found.",
                 "category":"Quest","status":"theory","event_date":"2026-02-01","progress":"blocked"}
            ]))?,
        )?;
        let book = Book::read(&folder.path().join("Notebook.json"))?;
        assert_eq!(book.items.len(), 2);
        let map = &book.items[0];
        assert_eq!(map.links, vec![second]);
        assert!(map.author.is_none() && map.visibility == Audience::Private && map.version == 0);
        assert!(map.secrets.is_empty() && map.png.is_none() && map.local_files.is_empty());
        assert!(book.items[1].progress == Some(board::Progress::Blocked));
        assert_eq!(book.items[1].status, Status::Theory);
        assert_eq!(book.items[1].event_date.as_deref(), Some("2026-02-01"));
        Ok(())
    }
}
