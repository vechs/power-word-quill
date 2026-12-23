//! Public tabletop evidence can support a suggestion. Never rewrite speech
//! automatically or treat the result of a roll as a number someone said.
use super::{propose, Row};
use crate::{foundry::Event, review, StorageResult};
use regex::Regex;
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    sync::LazyLock,
};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Timeline<'a>(HashMap<Uuid, Vec<(f64, &'a Event)>>);

impl<'a> Timeline<'a> {
    pub fn new(rows: &'a [Row]) -> Self {
        let mut events = Self::default();
        for row in rows {
            if let Some(event) = &row.foundry {
                events
                    .0
                    .entry(row.session)
                    .or_default()
                    .push((row.time, event));
            }
        }
        for items in events.0.values_mut() {
            items.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        events
    }

    fn nearby(&self, row: &Row) -> Vec<(f64, &'a Event)> {
        let Some(items) = self.0.get(&row.session) else {
            return vec![];
        };
        let start = items.partition_point(|(time, _)| *time < row.time - 20.);
        let end = items.partition_point(|(time, _)| *time <= row.time + 20.);
        let mut nearby = items[start..end].to_vec();
        nearby.sort_by(|a, b| (a.0 - row.time).abs().total_cmp(&(b.0 - row.time).abs()));
        nearby.truncate(3);
        nearby
    }

    pub fn context(&self, row: &Row) -> Vec<Value> {
        self.nearby(row)
            .iter()
            .map(|(time, event)| {
                json!([
                    time,
                    event.kind,
                    event.user,
                    event.token,
                    event.text.chars().take(160).collect::<String>()
                ])
            })
            .collect()
    }
}

static HERO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:heroine|hiro|hearo|hear[o]?|hero's|heroes|heroe) point\b")
        .expect("Valid built-in Foundry vocabulary pattern")
});
static WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b\p{Lu}\p{L}{4,30}\b").expect("Valid built-in Foundry vocabulary pattern")
});

fn suggest(row: &Row, nearby: &[(f64, &Event)]) -> Option<(String, String)> {
    if nearby.is_empty() {
        return None;
    }
    if nearby.iter().any(|(_, ev)| ev.kind == "hero_point") && HERO.is_match(&row.text) {
        return Some((
            HERO.replace(&row.text, "Hero Point").into_owned(),
            "Foundry recorded a nearby Hero Point reroll.".into(),
        ));
    }
    let names: BTreeSet<_> = nearby
        .iter()
        .filter(|(_, ev)| !ev.is_boundary())
        .flat_map(|(_, ev)| ev.token.iter().chain(std::iter::once(&ev.user)))
        .flat_map(|name| WORD.find_iter(name).map(|m| m.as_str()))
        .collect();
    for word in WORD.find_iter(&row.text) {
        let spoken = word.as_str().to_lowercase();
        if names.iter().any(|name| name.to_lowercase() == spoken) {
            continue;
        }
        let mut matches = names
            .iter()
            .filter(|name| review::distance(&spoken, &name.to_lowercase()) == 1);
        let Some(name) = matches.next() else { continue };
        if matches.next().is_some() {
            continue;
        }
        let mut after = row.text.clone();
        after.replace_range(word.range(), name);
        return Some((
            after,
            format!("A nearby public Foundry event names {name}. Check the spelling."),
        ));
    }
    None
}

/// Reuse the Assistant's accept/reject flow even without an AI provider.
/// Work only from the already filtered snapshot at finalization.
pub(crate) fn queue(folder: &Path, visible: &[Value]) -> StorageResult<usize> {
    if !visible.iter().any(|r| r["source"] == "Foundry") {
        return Ok(0);
    }
    let rows: Vec<Row> = visible
        .iter()
        .map(|r| serde_json::from_value(r.clone()))
        .collect::<Result<_, _>>()?;
    let timeline = Timeline::new(&rows);
    let reviewed = review::reviewed(folder)?;
    let mut changes = vec![];
    for (row, raw) in rows.iter().zip(visible) {
        if row.foundry.is_some() || !raw["originalText"].is_null() || reviewed.contains_key(&row.id)
        {
            continue;
        }
        if let Some((after, reason)) = suggest(row, &timeline.nearby(row)) {
            changes.push(json!({"line":row.id,"before":row.text,"after":after,"reason":reason}));
        }
    }
    propose(folder, &rows, &Value::Array(changes), true)
}

#[test]
fn nearby_events_support_speech_only_and_never_apply_changes() -> StorageResult<()> {
    use crate::{archive, assistant};
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path().join("Table/.callnotes");
    let session = Uuid::new_v4();
    let _ = archive::prepare_package(&folder, session)?;
    let event_id = Uuid::new_v4();
    let speech = Uuid::new_v4();
    let other = Uuid::new_v4();
    let text = "I will use a Hiro Point.";
    let mut visible = vec![];
    for (id, time, phrase) in [
        (speech, 100., text),
        (other, 150., text),
        (Uuid::new_v4(), 102., "Marigald will help."),
    ] {
        visible.push(json!({"id":id,"session":session,"sessionStart":0,"time":time,"speaker":"Taylor","text":phrase,"source":"Discord"}));
    }
    visible.push(json!({"id":event_id,"session":session,"sessionStart":0,"time":103.,"speaker":"Taylor","text":"Reroll with Hero Point · 17","source":"Foundry","actor":"Marigold",
        "foundry":{"id":"abc","kind":"hero_point","user":"Taylor","text":"Reroll with Hero Point · 17","token":"Marigold","total":17}}));
    for row in &visible {
        archive::append_line(&folder, session, row)?;
    }
    let _ =
        crate::chapters::request(json!({"action":"generate","folder":folder,"session":session}))?;
    let suggestions = assistant::request(json!({"action":"suggestions","folder":folder}))?;
    assert_eq!(suggestions.as_array().expect("JSON array").len(), 2);
    assert_eq!(suggestions[0]["after"], "I will use a Hero Point.");
    assert_eq!(suggestions[1]["after"], "Marigold will help.");
    assert_eq!(archive::load(&folder)?[0]["text"], text);
    let rows = assistant::rows(&folder, Some(session))?;
    assert_eq!(
        propose(
            &folder,
            &rows,
            &json!([{"line":event_id,"before":"Reroll with Hero Point · 17","after":"fake"}]),
            true
        )?,
        0
    );
    let mut called = false;
    let _ = assistant::ask(
        &folder,
        &json!({"review":true,"reviewIds":[event_id,speech],"session":session}),
        |_, body| {
            assert_eq!(body["entries"].as_array().expect("JSON array").len(), 1);
            assert_eq!(body["foundryEvents"][0][2], "hero_point");
            assert!(!body.to_string().contains(&event_id.to_string()));
            called = true;
            Ok(json!({"suggestions":[]}).to_string())
        },
    )?;
    assert!(called);
    Ok(())
}
