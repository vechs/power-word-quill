//! Read-only views over the same visible, replayed rows as transcript search.
use super::*;
use crate::{assistant::Row, chapters};
use serde::Serialize;

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Speech {
    entries: usize,
    words: usize,
    timed_entries: usize,
    attributed_ms: u64,
    overlap_entries: usize,
}

impl Speech {
    fn add(&mut self, row: &Row) {
        self.entries += 1;
        self.words += row.text.split_whitespace().count();
        self.overlap_entries += usize::from(row.overlap);
        if let Some(duration) = row.duration_ms {
            self.timed_entries += 1;
            self.attributed_ms = self.attributed_ms.saturating_add(duration);
        }
    }
}

fn statistics(lines: &[Row]) -> Value {
    let mut speech = Speech::default();
    let mut speakers = BTreeMap::<_, Speech>::new();
    let mut actors = BTreeMap::<_, Speech>::new();
    let mut tags = BTreeMap::<_, usize>::new();
    let mut events = BTreeMap::<_, usize>::new();
    for line in lines {
        if let Some(event) = &line.foundry {
            *events.entry(&event.kind).or_default() += 1;
            continue;
        }
        speech.add(line);
        speakers.entry(&line.speaker).or_default().add(line);
        if let Some(actor) = line.actor.as_ref().filter(|a| !a.trim().is_empty()) {
            actors.entry(actor).or_default().add(line);
        }
        *tags.entry(&line.tag).or_default() += 1;
    }
    json!({"speech":speech,"speakers":speakers,"actors":actors,"tags":tags,"foundry":events,
        "measurement":"Words are whitespace-separated. Attributed durations sum timed speech entries and can overlap. Overlap indicates multiple speaker labels, not proven interruptions."})
}

pub(super) fn call(
    registry: &Registry<'_>,
    name: &str,
    session: Option<Uuid>,
    args: &Value,
) -> StorageResult<Value> {
    let id = session.ok_or_else(|| invalid("Select a session ID."))?;
    let lines = rows(registry.folder, Some(id))?;
    if name == "session_statistics" {
        return Ok(statistics(&lines));
    }
    let offset =
        serde_json::from_value::<Option<usize>>(args["offset"].clone())?.unwrap_or_default();
    let limit = if registry.local { 8 } else { 80 };
    let mut entries = Vec::new();
    if name == "list_foundry_events" {
        for (index, row) in lines
            .iter()
            .enumerate()
            .filter(|(_, r)| r.foundry.is_some())
            .skip(offset)
            .take(limit + 1)
        {
            entries.push(
                json!({"line":row.id,"time":row.time,"transcriptOffset":index,"event":row.foundry}),
            );
        }
    } else {
        let mut notes = chapters::Notes::read(&archive::package(registry.folder, id))?;
        let anchors: Vec<_> = lines
            .iter()
            .map(|r| json!({"id":r.id,"absorbedIDs":r.absorbed}))
            .collect();
        notes.project(&anchors);
        let positions: std::collections::HashMap<_, _> = lines
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id, (i, r.time)))
            .collect();
        for marker in notes.markers.iter().skip(offset).take(limit + 1) {
            if let Some((index, time)) = positions.get(&marker.line) {
                entries.push(json!({"line":marker.line,"time":time,"transcriptOffset":index,"kind":marker.kind,"title":marker.title}));
            }
        }
    }
    let next = (entries.len() > limit).then(|| offset + limit);
    entries.truncate(limit);
    Ok(json!({"session":id,"entries":entries,"nextOffset":next}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_views_match_visible_speech_and_reject_other_sessions() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Demo/.callnotes");
        archive::directory(&folder)?;
        let session = Uuid::new_v4();
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        for (i, id) in ids.iter().enumerate() {
            let mut line = json!({"session":session,"id":id,"time":i as f64,"text":"Two words","speaker":"Reader","actor":"Guide","durationMs":240});
            if i == 2 {
                line["foundry"] = json!({"id":"roll1","kind":"roll","user":"Reader","text":"Roll","total":23,"d20":17});
            }
            archive::append_line(&folder, session, &line)?;
        }
        let pkg = archive::package(&folder, session);
        archive::write_json(&pkg.join("binned-entries.json"), &json!([ids[0]]))?;
        archive::write_json(
            &pkg.join("chapters.json"),
            &json!({"markers":[
            {"id":Uuid::new_v4(),"lineID":ids[0],"kind":"chapter","title":"Hidden"},
            {"id":Uuid::new_v4(),"lineID":ids[1],"kind":"scene","title":"Visible"}]}),
        )?;
        let registry = Registry::assistant(&folder, &json!({"session":session}))?;
        let args = json!({"session":session});
        for name in ["session_statistics", "list_foundry_events", "list_markers"] {
            assert!(registry
                .call(name, &json!({"session":Uuid::new_v4()}))
                .is_err());
            assert!(registry.call(name, &json!({})).is_err());
        }
        let stats = registry.call("session_statistics", &args)?;
        assert_eq!(stats["speech"]["words"], 2);
        assert_eq!(stats["speakers"]["Reader"]["attributedMs"], 240);
        assert_eq!(stats["actors"]["Guide"]["entries"], 1);
        assert_eq!(stats["foundry"]["roll"], 1);
        let markers = registry.call("list_markers", &args)?;
        assert_eq!(markers["entries"][0]["title"], "Visible");
        assert_eq!(markers["entries"][0]["transcriptOffset"], 0);
        let events = registry.call("list_foundry_events", &args)?;
        assert_eq!(events["entries"][0]["event"]["d20"], 17);
        assert_eq!(events["entries"][0]["transcriptOffset"], 1);
        assert_eq!(
            registry.call(
                "list_foundry_events",
                &json!({"session":session,"offset":1})
            )?["entries"],
            json!([])
        );
        Ok(())
    }
}
