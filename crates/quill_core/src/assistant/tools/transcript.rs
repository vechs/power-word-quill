//! The session reader and search tool share scoping, visibility and pagination.
use crate::{
    actors, archive,
    assistant::{matching_rows, party, Row},
    chapters, invalid, search, StorageResult,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};
use uuid::Uuid;

// Deliberately omit the sticky-note body. The only text a mark can expose
// is an excerpt still present in this visible version of the transcript.
#[derive(Deserialize)]
struct Mark {
    #[serde(rename = "lineID")]
    line: Uuid,
    quote: Option<String>,
    location: usize,
    length: usize,
    colour: Option<u8>,
}

impl Mark {
    fn excerpt(&self, row: &Row) -> Option<String> {
        if let Some(quote) = &self.quote {
            return (!quote.is_empty() && row.text.contains(quote)).then(|| quote.clone());
        }
        let text: Vec<_> = row.text.encode_utf16().collect();
        String::from_utf16(text.get(self.location..self.location.checked_add(self.length)?)?).ok()
    }
}

fn read_page(folder: &Path, session: Uuid, offset: usize, limit: usize) -> StorageResult<Vec<Row>> {
    let index = crate::storage::Index::open_session(folder, session)?;
    let data = index.visible_page(offset, limit + 1)?;
    let rows: Vec<Row> = serde_json::from_value(Value::Array(data))?;
    let hidden =
        crate::bin_cleanup::ids(&archive::package(folder, session).join("binned-entries.json"))?;
    if rows
        .iter()
        .any(|row| row.session != session || hidden.contains(&row.id))
    {
        return Err(invalid("Session changed while reading."));
    }
    Ok(rows)
}

pub(super) fn page(
    folder: &Path,
    session: Option<Uuid>,
    query: Option<&str>,
    offset: usize,
    limit: usize,
) -> StorageResult<Value> {
    let filter = search::Query::compile(query.unwrap_or_default())
        .map_err(|_| invalid("Invalid search syntax."))?;
    let page = session
        .filter(|_| query.is_none())
        .and_then(|id| read_page(folder, id, offset, limit).ok());
    let (lines, mut skip) = match page {
        Some(lines) => (lines, 0),
        None => (
            matching_rows(folder, session, query.map(|_| &filter))?,
            offset,
        ),
    };
    let sessions: BTreeSet<_> = lines.iter().map(|r| r.session).collect();
    let lists = if filter.uses_lists() {
        let cast = actors::state(folder, None, None, "", "", "")?;
        party(folder)?.map(|c| search::Lists::new(&c, &cast))
    } else {
        None
    };
    // Load chapter and scene names together so returned matches include their context.
    let index = filter
        .needs()
        .map(|needs| search::Index::load(folder, &[], needs))
        .transpose()?
        .unwrap_or_default();
    let mut markers = HashMap::<_, Vec<_>>::new();
    let mut marks = HashMap::<_, Vec<_>>::new();
    for id in sessions {
        let package = archive::package(folder, id);
        for marker in chapters::Notes::read(&package)?.markers {
            markers.entry((id, marker.line)).or_default().push(marker);
        }
        let stored: Option<Vec<Mark>> =
            serde_json::from_value(archive::read_json(&package.join("highlights.json"))?)?;
        for mark in stored.into_iter().flatten() {
            marks.entry((id, mark.line)).or_default().push(mark);
        }
    }
    let mut titles = HashMap::<Uuid, (Option<String>, Option<String>)>::new();
    let mut entries = Vec::new();

    for row in lines {
        let (chapter, scene) = titles.entry(row.session).or_default();
        for id in std::iter::once(&row.id).chain(&row.absorbed) {
            for marker in markers.remove(&(row.session, *id)).into_iter().flatten() {
                if marker.kind == "chapter" {
                    *chapter = Some(marker.title);
                    *scene = None;
                } else if marker.kind == "scene" {
                    *scene = Some(marker.title);
                }
            }
        }
        let marked: Vec<_> = marks
            .remove(&(row.session, row.id))
            .into_iter()
            .flatten()
            .filter_map(|mark| mark.excerpt(&row).map(|quote| (quote, mark.colour)))
            .collect();
        if query.is_some() {
            let day = chrono::DateTime::from_timestamp_millis(
                ((row.time + 978_307_200.) * 1000.).round() as i64,
            )
            .ok_or_else(|| invalid("Invalid transcript date."))?
            .date_naive();
            let title = chapter.as_deref().map(str::to_lowercase);
            let fields = search::Row {
                session: row.session,
                lists: lists.as_ref(),
                speaker: &row.speaker,
                actor: row.actor.as_deref(),
                tag: row.foundry.is_none().then_some(&row.tag),
                day,
                chapter: title.as_deref(),
                reviewed: row
                    .foundry
                    .is_none()
                    .then(|| index.reviewed(row.id, &row.speaker, row.actor.as_deref(), &row.text)),
                words: &row.words,
                indexed_confidence: row.indexed_confidence,
            };
            if !filter.matches(
                &fields,
                |needle| {
                    [
                        &row.text,
                        &row.speaker,
                        row.actor.as_deref().unwrap_or_default(),
                    ]
                    .iter()
                    .any(|s| s.to_lowercase().contains(needle))
                },
                &marked.iter().map(|(_, c)| *c),
            ) {
                continue;
            }
        }
        if skip > 0 {
            skip -= 1;
            continue;
        }
        if entries.len() == limit {
            return Ok(json!({"entries":entries,"nextOffset":offset+limit}));
        }
        let mut entry = json!(row);
        if let Some(title) = chapter {
            entry["chapter"] = json!(title);
        }
        if let Some(title) = scene {
            entry["scene"] = json!(title);
        }
        if !marked.is_empty() {
            entry["highlights"] = Value::Array(
                marked
                    .into_iter()
                    .map(|(quote, colour)| {
                        let name = colour
                            .and_then(|i| search::COLOURS.get(usize::from(i)).copied())
                            .unwrap_or("theme");
                        json!({"quote":quote,"colour":name})
                    })
                    .collect(),
            );
        }
        entries.push(entry);
    }
    Ok(json!({"entries":entries,"nextOffset":null}))
}
