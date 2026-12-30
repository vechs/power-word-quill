//! A line number lives for one answer, including its tool calls. Keep the
//! authoritative inputs intact for fingerprinting and bookmark revalidation.
use super::*;

// Relay deduplication IDs and rendering preferences add no game evidence.
// Keep public dice faces and totals distinct, including discarded faces.
fn project_event(event: &mut Value) {
    if let Some(fields) = event.as_object_mut() {
        fields.retain(|key, _| {
            matches!(
                key.as_str(),
                "kind" | "text" | "user" | "token" | "total" | "d20" | "dice"
            )
        });
    }
}

#[derive(Default, Clone)]
pub(super) struct Lines {
    entries: Vec<(Uuid, Uuid)>,
    numbers: HashMap<(Uuid, Uuid), usize>,
}

impl Lines {
    fn number(&mut self, session: Uuid, id: Uuid) -> usize {
        let key = (session, id);
        *self.numbers.entry(key).or_insert_with(|| {
            self.entries.push(key);
            self.entries.len()
        })
    }

    pub(super) fn lookup(&self, number: usize) -> Option<(Uuid, Uuid)> {
        self.entries.get(number.checked_sub(1)?).copied()
    }

    fn project(&mut self, tool: &str, mut result: Value) -> StorageResult<Value> {
        let session = result["session"].clone();
        let shared = if matches!(tool, "read_passage" | "read_session" | "search_transcripts") {
            result["entries"].as_array().and_then(|rows| {
                let first = &rows.first()?["session"];
                (!first.is_null() && rows.iter().all(|row| row["session"] == *first))
                    .then(|| first.clone())
            })
        } else {
            None
        };
        for entry in result["entries"].as_array_mut().into_iter().flatten() {
            match tool {
                "read_dialogue" => {
                    let row: Row = serde_json::from_value(entry.take())?;
                    *entry = row.evidence(Some(self.number(row.session, row.id)));
                }
                "read_session" | "read_passage" | "search_transcripts" | "search_campaign"
                    if !entry["session"].is_null() && !entry["id"].is_null() =>
                {
                    if let Some(event) = entry.get_mut("foundry") {
                        project_event(event);
                    }
                    entry["id"] = json!(self.number(
                        serde_json::from_value(entry["session"].clone())?,
                        serde_json::from_value(entry["id"].clone())?,
                    ));
                    if shared.is_some() {
                        if let Some(fields) = entry.as_object_mut() {
                            fields.remove("session");
                        }
                    }
                }
                "list_markers" | "list_foundry_events" => {
                    if let Some(event) = entry.get_mut("event") {
                        project_event(event);
                    }
                    entry["line"] = json!(self.number(
                        serde_json::from_value(session.clone())?,
                        serde_json::from_value(entry["line"].clone())?,
                    ));
                }
                _ => {}
            }
        }
        if let Some(shared) = shared {
            result["session"] = shared;
        }
        if tool == "read_passage" {
            result["line"] = json!(self.number(
                serde_json::from_value(session)?,
                serde_json::from_value(result["line"].clone())?,
            ));
        }
        Ok(result)
    }
}

impl Receipt {
    pub(in crate::assistant) fn context(
        &mut self,
        mut body: Value,
        tools: bool,
    ) -> StorageResult<Value> {
        let mut sessions = review::Sessions::default();
        let mut events = Vec::new();
        for group in ["selectedExcerpts", "otherSessionExcerpts"] {
            let mut rows: Vec<Row> = serde_json::from_value(body[group].take())?;
            // Preserve the relevance-selected set, restoring conversational order.
            rows.sort_by(|a, b| a.time.total_cmp(&b.time));
            let mut entries = Vec::with_capacity(rows.len());
            for row in rows {
                let number = self.lines.number(row.session, row.id);
                entries.push(sessions.row(group, &row, Some(number)));
                if let Some(event) = row.foundry {
                    let mut projected = json!(event);
                    project_event(&mut projected);
                    events.push(json!({"line":number,"event":projected}));
                }
            }
            body[group] = Value::Array(entries);
        }
        if !events.is_empty() {
            body["foundryEvents"] = Value::Array(events);
        }
        if tools {
            if sessions.ids.len() > 1
                || sessions
                    .ids
                    .first()
                    .is_some_and(|id| json!(id) != body["selectedSession"])
            {
                body["sessionIds"] = json!(sessions.ids);
            }
        } else if let Some(object) = body.as_object_mut() {
            object.remove("selectedSession");
        }
        sessions.annotate(&mut body);
        body["campaign"]["timeUnit"] = json!("UTC Unix milliseconds");
        Ok(body)
    }

    // Translate only known argument fields. Never rewrite quoted text, notes,
    // material UUIDs or provider history. The registry rechecks the live scope.
    pub(in crate::assistant) fn arguments(
        &self,
        tool: &str,
        mut args: Value,
    ) -> StorageResult<Value> {
        let session = args["session"].clone();
        let restore = |value: &mut Value| -> StorageResult<()> {
            let number: usize = serde_json::from_value(value["line"].clone())?;
            let (_, id) = self
                .lines
                .lookup(number)
                .filter(|(owner, id)| {
                    session == json!(owner) && self.supplied.session(*id) == Some(*owner)
                })
                .ok_or_else(|| invalid("Unknown line in this session."))?;
            value["line"] = json!(id);
            Ok(())
        };
        match tool {
            "read_passage" => restore(&mut args)?,
            "suggest_corrections" | "suggest_highlights" => {
                for item in args["suggestions"].as_array_mut().into_iter().flatten() {
                    restore(item)?;
                }
            }
            _ => {}
        }
        Ok(args)
    }

    pub(in crate::assistant) fn output(
        &mut self,
        tool: &str,
        args: &Value,
        value: &Value,
        remaining: &mut usize,
    ) -> Result<String, &'static str> {
        let mut next = self.lines.clone();
        let text = next
            .project(tool, value.clone())
            .map_err(|_| "Invalid evidence.")?
            .to_string();
        *remaining = remaining
            .checked_sub(text.len())
            .ok_or("Result too large. Use a narrower query.")?;
        // Never register or cite evidence omitted by the output budget.
        self.lines = next;
        self.record(tool, args, value);
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_rows_keep_exact_citations_and_session_boundaries() -> StorageResult<()> {
        let fixture_id = |n: u32| {
            let hash = ring::digest::digest(&ring::digest::SHA256, &n.to_be_bytes());
            Uuid::from_slice(&hash.as_ref()[..16]).expect("16 bytes")
        };
        let s1 = fixture_id(351);
        let s2 = fixture_id(352);
        let rows: Vec<_> = (0..350).rev().map(|n| {
            json!({"session":if n<200 {s1} else {s2},"id":fixture_id(n),"time": f64::from(n) + 0.125,
                "speaker":"Robin","actor":"Nettle","tag":"ic","text":"The lantern at the pier flashed twice."})
        }).collect();
        let body = json!({"campaign":{"name":"Synthetic"},"selectedSession":null,
            "selectedExcerpts":rows,"otherSessionExcerpts":[]});
        let mut receipt = Receipt::default();
        receipt.supplied.context(&body);
        let wire = receipt.context(body.clone(), false)?;
        eprintln!(
            "350-line synthetic Ask evidence, JSON bytes, raw {} compact {}",
            body.to_string().len(),
            wire.to_string().len()
        );
        if std::env::var_os("PWQ_MEASURE_SYNTHETIC_ASK").is_some() {
            println!("PWQ_SYNTHETIC_RAW {body}");
            println!("PWQ_SYNTHETIC_COMPACT {wire}");
        }
        assert!(wire.to_string().len() * 2 < body.to_string().len());
        assert!(!wire.to_string().contains(&s1.to_string()));
        for (i, row) in rows.iter().rev().enumerate() {
            let (session, id) = receipt.lines.lookup(i + 1).expect("backlink");
            assert_eq!(row["session"], json!(session));
            assert_eq!(row["id"], json!(id));
            assert_eq!(
                wire["sessionIndices"]["selectedExcerpts"][i],
                json!(usize::from(i >= 200))
            );
            assert_eq!(
                wire["selectedExcerpts"][i],
                json!([
                    i + 1,
                    978307200125u64 + i as u64 * 1000,
                    "Robin",
                    "Nettle",
                    "ic",
                    "The lantern at the pier flashed twice."
                ])
            );
        }
        for args in [
            json!({"session":s1,"line":0}),
            json!({"session":s2,"line":1}),
            json!({"session":s1,"line":351}),
        ] {
            assert!(receipt.arguments("read_passage", args).is_err());
        }
        Ok(())
    }

    #[test]
    fn public_roll_evidence_excludes_relay_and_style_data() -> StorageResult<()> {
        let session = Uuid::new_v4();
        let line = Uuid::new_v4();
        let event = json!({"kind":"roll","text":"Roll","user":"Alex","d20":12,"total":24,"token":"Mara",
            "id":"relay-private","dieStyle":{"foreground":"red"}});
        let mut numbers = Lines::default();
        let page = numbers.project(
            "read_session",
            json!({"entries":[{"session":session,"id":line,"foundry":event}]}),
        )?;
        let events = numbers.project(
            "list_foundry_events",
            json!({"session":session,"entries":[{"line":line,"event":event}]}),
        )?;
        assert_eq!(page["session"], json!(session));
        assert_eq!(page["entries"][0]["id"], events["entries"][0]["line"]);
        assert!(page["entries"][0].get("session").is_none());
        assert_eq!(page["entries"][0]["foundry"], events["entries"][0]["event"]);
        assert_eq!(
            events["entries"][0]["event"],
            json!({"kind":"roll","text":"Roll","user":"Alex","d20":12,"total":24,"token":"Mara"})
        );
        Ok(())
    }

    #[test]
    fn dialogue_tools_pin_real_rows_and_refuse_stale_bookmarks() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let package = archive::prepare_package(&folder, session)?;
        let mut ids = Vec::new();
        for i in 0..25 {
            let id = Uuid::new_v4();
            ids.push(id);
            archive::append_line(
                &folder,
                session,
                &json!({"session":session,"id":id,"time":i,
                "speaker":"Alex","actor":"Mara","tag":"ic","text":"Read me"}),
            )?;
        }
        let edit = json!({"lineID":ids[0],"record":{"type":"correction",
            "speaker":"Robin","actor":"Nettle","tag":"ooc","text":"Revised."}});
        archive::append(
            &package.join("feed-journal.jsonl"),
            format!("{edit}\n").as_bytes(),
            true,
        )?;
        let input =
            json!({"session":session,"provider":"ollama","prompt":"Read","bookmarkable":true});
        let result = ask_with_receipt(&folder, &input, |_, body, receipt| {
            let wire = receipt.context(body, true)?;
            assert!(!wire.to_string().contains(&ids[0].to_string()));
            let args = json!({"session":session});
            let raw = tools::Registry::assistant(&folder, &input)?.call("read_dialogue", &args)?;
            let mut budget = 1;
            assert!(receipt
                .output("read_dialogue", &args, &raw, &mut budget)
                .is_err());
            assert_eq!(budget, 1);
            assert!(receipt.supplied.session(ids[0]).is_none());
            budget = LOCAL_TOOL_BYTES;
            let compact = receipt.output("read_dialogue", &args, &raw, &mut budget)?;
            assert!(!compact.contains(&ids[0].to_string()));
            let output: Value = serde_json::from_str(&compact)?;
            let n = &output["entries"][0][0];
            assert_ne!(n, 1);
            assert_eq!(
                output["entries"][0],
                json!([n, 978307200000_i64, "Robin", "Nettle", "ooc", "Revised."])
            );
            let restored =
                receipt.arguments("read_passage", json!({"session":session,"line":n}))?;
            assert_eq!(restored["line"], json!(ids[0]));
            Ok(format!(
                "First [[line:{n}]] again [[line:{n}]] invalid [[line:99999]]"
            ))
        })?;
        let answer: Answer = serde_json::from_value(result["bookmark"].clone())?;
        assert_eq!(answer.citations, [(session, ids[0])]);
        assert!(answer.answer.starts_with("First [1] again [1]"));
        answer.check(&folder, &input)?;
        archive::write_json(&package.join("binned-entries.json"), &json!([ids[0]]))?;
        assert!(answer.check(&folder, &input).is_err());
        Ok(())
    }
}
