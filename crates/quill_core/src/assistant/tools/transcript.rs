//! The session reader and search tool share scoping, visibility and pagination.
use crate::{
    actors, archive,
    assistant::{matching_rows, party, Row},
    chapters, invalid, references, review, search, StorageResult,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};
use uuid::Uuid;

// Deliberately omit the sticky-note body. The only text a mark can expose
// is an excerpt still present in this visible version of the transcript.
#[derive(Deserialize)]
struct Mark {
    #[serde(rename = "lineID")]
    line: Uuid,
    #[serde(default, rename = "localOnly")]
    local_only: bool,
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

// Keep offsets relative to the normal visible page, including gaps left by
// public events. An empty page can still have a nextOffset. Never fetch
// markers, marks or reference bodies for a dialogue-only read.
pub(super) fn dialogue(
    folder: &Path,
    session: Uuid,
    offset: usize,
    limit: usize,
    external: bool,
    selection: Option<&Value>,
) -> StorageResult<Value> {
    let end = offset
        .checked_add(limit)
        .ok_or_else(|| invalid("Invalid offset."))?;
    let rows = match read_page(folder, session, offset, limit) {
        Ok(rows) => rows,
        Err(_) => matching_rows(folder, Some(session), None)?
            .into_iter()
            .skip(offset)
            .take(limit + 1)
            .collect(),
    };
    let next = (rows.len() > limit).then_some(end);
    let speech = rows.iter().take(limit).enumerate().filter(|(_, row)| {
        row.foundry.is_none() && row.source != "Foundry" && !row.text.trim().is_empty()
    });
    if !external {
        // Native Assistant fingerprints original rows before assigning
        // question-local numbers. No page receipt leaves the process.
        let entries: Vec<_> = speech.map(|(_, row)| row).collect();
        return Ok(json!({"entries":entries,"nextOffset":next}));
    }
    // This is a page change detector, not an access grant. Always re-read
    // visible rows. Include private IDs so identical adjacent quotes cannot
    // silently redirect a citation after an edit, bin or merge.
    let (ids, entries): (Vec<_>, Vec<_>) = speech
        .map(|(i, row)| (row.id, row.evidence(Some(offset + i + 1))))
        .unzip();
    let bytes = serde_json::to_vec(&(session, offset, &ids, &entries))?;
    let revision = crate::assistant::revision(&bytes);
    let Some(args) = selection else {
        return Ok(json!({"entries":entries,"nextOffset":next,"revision":revision}));
    };
    let positions = args["positions"]
        .as_array()
        .filter(|v| (1..=40).contains(&v.len()) && args["revision"] == revision)
        .ok_or_else(|| {
            invalid("Check the requested positions and read the latest dialogue page.")
        })?;
    let mut seen = HashSet::new();
    let mut selected = Vec::with_capacity(positions.len());
    for position in positions {
        let Some(index) = entries.iter().position(|row| row[0] == *position) else {
            return Err(invalid("Position outside the dialogue page."));
        };
        let id = ids[index];
        if id.is_nil() || !seen.insert(id) {
            return Err(invalid("Ambiguous dialogue position."));
        }
        selected.push(json!({"position":position,"id":id}));
    }
    Ok(json!({"session":session,"entries":selected}))
}

pub(super) fn page(
    folder: &Path,
    session: Option<Uuid>,
    query: Option<&str>,
    offset: usize,
    limit: usize,
    allow_references: bool,
) -> StorageResult<Value> {
    let filter = search::Query::compile(query.unwrap_or_default())
        .map_err(|_| invalid("Invalid search syntax."))?;
    if filter.uses_references() && !allow_references {
        return Err(invalid("Reference access is disabled."));
    }
    let page = session
        .filter(|_| query.is_none())
        .and_then(|id| read_page(folder, id, offset, limit).ok());
    let (lines, mut skip) = match page {
        Some(lines) => (lines, 0),
        None => (
            // A review finding depends on surrounding dialogue and term frequency.
            // Keep all in-scope rows for this scan, even with other filters.
            matching_rows(
                folder,
                session,
                query.filter(|_| !filter.uses_flags()).map(|_| &filter),
            )?,
            offset,
        ),
    };
    let sessions: BTreeSet<_> = lines.iter().map(|r| r.session).collect();
    let refs = if allow_references && (filter.uses_references() || filter.uses_flags()) {
        references::Library::load(folder)?
    } else {
        references::Library::default()
    };
    let mut lists = None;
    let mut flagged = HashSet::new();
    if filter.uses_lists() || filter.uses_flags() {
        let cast = actors::state(folder, session, None, "", "", "")?;
        let campaign = party(folder)?;
        if filter.uses_lists() {
            lists = campaign.as_ref().map(|c| search::Lists::new(c, &cast));
        }
        if filter.uses_flags() {
            let mut names = cast.actors;
            let mut speakers = Vec::new();
            if let Some(campaign) = campaign {
                speakers = campaign.channel_members;
                names.extend(campaign.default_actors.into_values());
            }
            names.sort_by_key(|name| (!cast.current.contains(name), name.to_lowercase()));
            names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            let entries = lines
                .iter()
                .filter(|l| l.foundry.is_none())
                .map(|l| review::Entry {
                    id: l.id,
                    session: l.session,
                    time: l.time,
                    confidence: l
                        .indexed_confidence
                        .or_else(|| crate::timing::mean_confidence(&l.words)),
                    multiple_speakers: l.source != "Microphone" && l.overlap,
                    table_overlap: l.source == "Microphone" && l.overlap,
                    speaker: l.speaker.clone(),
                    actor: l.actor.clone(),
                    text: l.text.clone(),
                    duration_ms: l.duration_ms,
                })
                .collect::<Vec<_>>();
            flagged.extend(
                review::scan(folder, &entries, &speakers, &names, &refs)?
                    .into_iter()
                    .map(|f| f.id),
            );
        }
    }
    // Load chapter and scene names together so returned matches include their context.
    let index = filter
        .needs()
        .map(|needs| search::Index::load(folder, &[], needs))
        .transpose()?
        .unwrap_or_default();
    let mut session_names = HashMap::new();
    let mut markers = HashMap::<_, Vec<_>>::new();
    let mut marks = HashMap::<_, Vec<_>>::new();
    for id in sessions {
        let package = archive::package(folder, id);
        if filter.uses_sessions() {
            let name = archive::read_json(&package.join("session-name.json"))?;
            let merged = archive::read_json(&package.join("merged-session.json"))?;
            if let Some(name) = name.as_str().or_else(|| merged["name"].as_str()) {
                session_names.insert(id, name.to_owned());
            }
        }
        for marker in chapters::Notes::read(&package)?.markers {
            markers.entry((id, marker.line)).or_default().push(marker);
        }
        let stored: Option<Vec<Mark>> =
            serde_json::from_value(archive::read_json(&package.join("highlights.json"))?)?;
        for mark in stored.into_iter().flatten().filter(|m| !m.local_only) {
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
            let day = jiff::Timestamp::from_millisecond(
                ((row.time + 978_307_200.) * 1000.).round() as i64,
            )
            .map_err(|_| invalid("Invalid transcript date."))?
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .date();
            let title = chapter.as_deref().map(str::to_lowercase);
            let scene_title = scene.as_deref().map(str::to_lowercase);
            let fields = search::Row {
                body: &row.text,
                source: &row.source,
                session_name: session_names.get(&row.session).map_or("", String::as_str),
                scene: scene_title.as_deref(),
                flagged: flagged.contains(&row.id),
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
            if !filter.matches_with_references(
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
                |name| refs.matches_reference(&row.text, name),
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
