//! Install reviewed writing into a *new* private notebook. This path has no
//! remote writer. The source IDs support local relationships and provenance.
use super::*;
use crate::server::recovery::Document;

// A small compressed image can be much larger after metadata-free encoding.
// Budget the stored representation separately from the download.
pub(super) fn sanitise(png: &str, remaining: &mut usize) -> StorageResult<String> {
    let image = decode_image(png).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let clean = STANDARD.encode(&image.bytes);
    *remaining = remaining
        .checked_sub(clean.len())
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    Ok(clean)
}

pub(crate) fn recover_documents(
    folder: &std::path::Path,
    documents: Vec<Document>,
    check: impl Fn() -> StorageResult<()>,
) -> StorageResult<()> {
    let mut book = Book::default();
    let mut remaining = 64 * 1024 * 1024;
    for doc in documents {
        check()?;
        let mut item = Material::new(doc.kind, doc.title, doc.text);
        item.id = doc.id;
        if let Some(attachments) = doc.attachments {
            if let Some(png) = attachments.cover {
                item.png = Some(sanitise(&png, &mut remaining)?);
                item.has_image = true;
            }
            for image in attachments.images {
                check()?;
                item.images.push(gallery::Illustration {
                    id: image.id,
                    alt: image.alt,
                    png: Some(sanitise(&image.png, &mut remaining)?.into()),
                });
            }
        }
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
    fn attachments_are_sanitised_and_remain_private() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 1, 1);
        encoder.add_text_chunk("Description".into(), "private annotation".into())?;
        encoder.write_header()?.write_image_data(&[0])?;
        let encoded = STANDARD.encode(png);
        let mut too_small = 1;
        assert!(sanitise(&encoded, &mut too_small).is_err());
        let id = Uuid::new_v4();
        let marker = format!("![[image:{id}]]");
        let mut response = json!([{"id":Uuid::new_v4(),"version":4,"kind":"handout",
            "title":"Map","text":marker,
            "attachments":{"cover":encoded,"images":[{"id":id,"alt":"Ferry","png":encoded}]}}]);
        let file = folder.path().join("Notebook.json");
        response[0]["attachments"]["images"][0]["png"] = json!("malformed");
        assert!(
            recover_documents(
                folder.path(),
                serde_json::from_value(response.clone())?,
                || Ok(())
            )
            .is_err()
        );
        assert!(!file.exists());
        response[0]["attachments"]["images"][0]["png"] = json!(encoded);
        recover_documents(folder.path(), serde_json::from_value(response)?, || Ok(()))?;
        let book = Book::read(&file)?;
        let item = &book.items[0];
        assert!(item.author.is_none() && item.visibility == Audience::Private && item.has_image);
        assert_eq!(item.text, marker);
        assert_eq!(item.images[0].id, id);
        assert_eq!(item.images[0].alt, "Ferry");
        assert_eq!(item.images[0].png.as_deref(), item.png.as_deref());
        let bytes = STANDARD.decode(item.png.as_deref().expect("cover"))?;
        assert!(!bytes.windows(7).any(|w| w == b"private"));
        Ok(())
    }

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
            || Ok(()),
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
