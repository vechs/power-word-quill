//! Read-only views over the same visible, replayed rows as transcript search.
use super::*;
use crate::{assistant::Row, chapters};
use serde::Serialize;
mod turns;
pub use turns::TurnStatistics;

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
    /// Turn estimates from positive durations with an explicit recording clock.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub turns: BTreeMap<String, TurnStatistics>,
    /// Speech entries with a fallback or empty speaker label.
    #[serde(rename = "unidentifiedEntries")]
    pub unidentified: usize,
    /// Entries excluded from the turn estimate for unavailable recording timing.
    #[serde(rename = "missingClockEntries")]
    pub no_clock: usize,
    /// Visible speech entry counts by classification code.
    pub tags: BTreeMap<String, usize>,
    /// Non-speech event counts by Foundry category.
    pub foundry: BTreeMap<String, usize>,
    /// Kept natural d20 counts by visible Foundry user. Index zero is a one.
    #[serde(rename = "d20FacesByUser", skip_serializing_if = "BTreeMap::is_empty")]
    pub d20_faces: BTreeMap<String, [usize; 20]>,
}

debug_summary!(SessionStatistics, "speech" => speech);

/// Measure a replayed session using the same visibility rules as tool retrieval.
///
/// # Errors
/// Returns an error when the session or its bin cannot be read.
pub fn session_statistics(folder: &Path, id: Uuid) -> StorageResult<SessionStatistics> {
    let mut report = SessionStatistics::default();
    let mut turns = turns::Timeline::default();
    for line in rows(folder, Some(id))? {
        if let Some(event) = line.foundry {
            report.count_faces(&event);
            *report.foundry.entry(event.kind).or_default() += 1;
            continue;
        }
        turns.observe(&line, &mut report);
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
    report.turns = turns.finish();
    Ok(report)
}

impl SessionStatistics {
    fn count_faces(&mut self, event: &crate::foundry::Event) {
        use crate::foundry::FaceState;
        if !event.valid() {
            return;
        }
        let mut count = |face: u8| {
            self.d20_faces.entry(event.user.clone()).or_default()[usize::from(face - 1)] += 1;
        };
        // A keep pair can carry both fields. Read a single representation.
        if let Some((dice, ..)) = event.breakdown() {
            for die in &dice.faces {
                if die.sides == 20 && die.state == FaceState::Kept {
                    count(die.value);
                }
            }
        } else if let Some((face, ..)) = event.roll() {
            count(face);
        }
    }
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

pub(super) fn passage(registry: &Registry<'_>, args: &Value) -> StorageResult<Value> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        session: Uuid,
        line: Uuid,
        context: Option<usize>,
    }
    let Request {
        session,
        line,
        context,
    } = serde_json::from_value(args.clone())?;
    let context = context.unwrap_or(1);
    if context > 5 {
        return Err(invalid("Use up to five neighbouring entries per side."));
    }
    let missing = || invalid("Passage unavailable.");
    let indexed = || -> StorageResult<Vec<Row>> {
        let index = crate::storage::Index::open_session(registry.folder, session)?;
        Ok(serde_json::from_value(Value::Array(
            index.passage(line, context)?,
        ))?)
    };
    let found = match indexed() {
        Ok(found) => found,
        Err(_) => {
            let all = rows(registry.folder, Some(session))?;
            let mut hits = all.iter().enumerate().filter(|(_, row)| row.id == line);
            let (pos, _) = hits.next().ok_or_else(missing)?;
            if hits.next().is_some() {
                return Err(missing());
            }
            all[pos.saturating_sub(context)..all.len().min(pos + context + 1)].to_vec()
        }
    };
    let hidden = crate::bin_cleanup::ids(
        &archive::package(registry.folder, session).join("binned-entries.json"),
    )?;
    if !found.iter().any(|r| r.id == line)
        || found
            .iter()
            .any(|r| r.session != session || hidden.contains(&r.id))
    {
        return Err(missing());
    }
    let mut result = json!({"session":session,"line":line,"entries":found});
    if registry.external {
        if let Some(campaign) = crate::assistant::party(registry.folder)?.filter(|c| !c.id.is_nil())
        {
            let link = format!("pwq://campaign/{}/session/{session}", campaign.id);
            result["entryLink"] = json!(format!("{link}/entry/{line}"));
            result["sessionLink"] = json!(link);
        }
    }
    Ok(result)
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
        report["measurement"] = json!("Words are whitespace-separated. Attributed durations sum timed speech entries and can overlap. Overlap indicates multiple recorded speaker labels. Turns combine touching intervals by speaker on each recording clock. Crossings start during another voice. Possible interruptions require a 250 ms lead, overlap and continuation after the earlier voice stops. Never infer intent or blame. d20FacesByUser counts recorded kept d20 faces 1 to 20 in order, excluding modifiers and totals-only rolls.");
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
    fn passage_is_exact_visible_scoped_and_excludes_all_sticky_metadata() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path().join("Game/.callnotes");
        let campaign = Uuid::new_v4();
        let session = Uuid::new_v4();
        let pkg = archive::prepare_package(&folder, session)?;
        archive::write_json(
            &temp.path().join(".call-notes-campaigns.json"),
            &json!({"campaigns":[{"id":campaign,"name":"Game","serverName":"Demo"}]}),
        )?;
        let ids = (0..5).map(|_| Uuid::new_v4()).collect::<Vec<_>>();
        for (time, id) in ids.iter().enumerate() {
            archive::append_line(
                &folder,
                session,
                &json!({"session":session,"id":id,"speaker":"Robin","time":time,"text":format!("Clue {time}")}),
            )?;
        }
        archive::write_json(&pkg.join("binned-entries.json"), &json!([ids[1]]))?;
        archive::write_json(
            &pkg.join("highlights.json"),
            &json!([{"lineID":ids[2],"localOnly":true,"colour":1,"quote":"Clue","note":"private"}]),
        )?;
        let index = crate::storage::Index::open_session(&folder, session)?;
        assert_eq!(index.passage(ids[2], 1)?.len(), 3);
        assert!(index.passage(ids[1], 1)?.is_empty());
        drop(index);
        let external = Registry::campaign(&folder);
        let scoped = Registry::assistant(&folder, &json!({"session":session}))?;
        let other = Registry::assistant(&folder, &json!({"session":Uuid::new_v4()}))?;
        let args = json!({"session":session,"line":ids[2]});
        let tool = "read_passage";
        assert!(other.call(tool, &args).is_err());
        let local = scoped.call(tool, &args)?;
        assert!(local.get("entryLink").is_none() && local.get("sessionLink").is_none());
        let output = external.call(tool, &args)?;
        assert_eq!(
            output["entryLink"],
            format!(
                "pwq://campaign/{campaign}/session/{session}/entry/{}",
                ids[2]
            )
        );
        assert_eq!(output["entries"][0]["id"], json!(ids[0]));
        assert_eq!(output["entries"][2]["id"], json!(ids[3]));
        assert_eq!(output["entries"].as_array().expect("entries").len(), 3);
        assert!(
            !output.to_string().contains("highlights") && !output.to_string().contains("private")
        );
        assert!(external
            .call(tool, &json!({"session":session,"line":ids[1]}))
            .is_err());
        assert!(external
            .call(tool, &json!({"session":session,"line":ids[2],"context":6}))
            .is_err());
        assert_eq!(
            external.call(tool, &json!({"session":session,"line":ids[2],"context":0}))?["entries"]
                .as_array()
                .expect("single")
                .len(),
            1
        );
        Ok(())
    }

    #[test]
    fn kept_faces_do_not_double_count_mixed_dice_or_infer_from_totals() -> StorageResult<()> {
        let mut report = SessionStatistics::default();
        let mut event = json!({"id":"x","kind":"check","user":"Reader","text":"Check","total":20});
        report.count_faces(&serde_json::from_value(event.clone())?);
        assert!(report.d20_faces.is_empty());
        event["d20"] = json!(17);
        event["dice"] = json!({"keep":"highest","faces":[{"value":1,"sides":20,"state":"dropped"},{"value":17,"sides":20,"state":"kept"}]});
        report.count_faces(&serde_json::from_value(event.clone())?);
        event["d20"] = Value::Null;
        event["dice"] = json!({"faces":[{"value":20,"sides":20,"state":"rerolled"},{"value":1,"sides":20,"state":"kept"},{"value":4,"sides":6,"state":"kept"},{"value":1,"sides":20,"state":"kept"}]});
        report.count_faces(&serde_json::from_value(event.clone())?);
        event["dice"]["faces"][1]["value"] = json!(0);
        report.count_faces(&serde_json::from_value(event)?);
        let counts = report.d20_faces["Reader"];
        assert_eq!(counts[0], 2);
        assert_eq!(counts[16], 1);
        assert_eq!(counts.iter().sum::<usize>(), 3);
        Ok(())
    }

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
        assert_eq!(stats["d20FacesByUser"]["Reader"][16], 1);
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
