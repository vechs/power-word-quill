//! Read-only views over the same visible, replayed rows as transcript search.
use super::*;
use crate::{assistant::Row, chapters};
use serde::Serialize;

/// Aggregate measurements for saved dialogue, excluding Foundry events.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Speech {
    /// Number of visible speech entries.
    pub entries: usize,
    /// Whitespace-separated words in the edited text.
    pub words: usize,
    /// Entries with a recorded duration.
    pub timed_entries: usize,
    /// Sum of available durations. Simultaneous voices may overlap.
    pub attributed_ms: u64,
    /// Entries with multiple speaker labels in the original timing evidence.
    pub overlap_entries: usize,
}

/// Counts in a single session, with no dialogue or audio.
#[derive(Default, Serialize)]
pub struct SessionStatistics {
    /// Totals for visible speech.
    pub speech: Speech,
    /// Totals grouped by recorded speaker label.
    pub speakers: BTreeMap<String, Speech>,
    /// Totals grouped by assigned actor, omitting unassigned entries.
    pub actors: BTreeMap<String, Speech>,
    /// Visible speech entry counts by classification code.
    pub tags: BTreeMap<String, usize>,
    /// Non-speech event counts by Foundry category.
    pub foundry: BTreeMap<String, usize>,
}

debug_summary!(SessionStatistics, "speech" => speech);

/// Measure a replayed session using the same visibility rules as tool retrieval.
///
/// # Errors
/// Returns an error when the session or its bin cannot be read.
pub fn session_statistics(folder: &Path, id: Uuid) -> StorageResult<SessionStatistics> {
    let mut report = SessionStatistics::default();
    for line in rows(folder, Some(id))? {
        if let Some(event) = line.foundry {
            *report.foundry.entry(event.kind).or_default() += 1;
            continue;
        }
        report.speech.add(&line);
        report
            .speakers
            .entry(line.speaker.clone())
            .or_default()
            .add(&line);
        if let Some(actor) = line.actor.as_ref().filter(|a| !a.trim().is_empty()) {
            report.actors.entry(actor.clone()).or_default().add(&line);
        }
        *report.tags.entry(line.tag).or_default() += 1;
    }
    Ok(report)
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

pub(super) fn call(
    registry: &Registry<'_>,
    name: &str,
    session: Option<Uuid>,
    args: &Value,
) -> StorageResult<Value> {
    let id = session.ok_or_else(|| invalid("Select a session ID."))?;
    if name == "session_statistics" {
        let mut report = serde_json::to_value(session_statistics(registry.folder, id)?)?;
        report["measurement"] = json!("Words are whitespace-separated. Attributed durations sum timed speech entries and can overlap. Overlap indicates multiple speaker labels, not proven interruptions.");
        return Ok(report);
    }
    let lines = rows(registry.folder, Some(id))?;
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
        let report = session_statistics(&folder, session)?;
        assert_eq!(report.speech.entries, 1);
        assert_eq!(report.speech.timed_entries, 1);
        assert_eq!(report.tags["unclassified"], 1);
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
