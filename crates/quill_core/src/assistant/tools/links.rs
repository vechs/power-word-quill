//! Add local navigation only to already authorised external read results.
//! A link identifies an item for the desktop's private paste action. It
//! never contains a filesystem path, credentials, or a server destination.
use super::*;

impl Registry<'_> {
    pub(super) fn campaign_link(&self) -> StorageResult<Option<String>> {
        if !self.external || !self.folder.ends_with(".callnotes") {
            return Ok(None);
        }
        Ok(crate::assistant::party(self.folder)?
            .filter(|c| !c.id.is_nil())
            .map(|c| format!("pwq://campaign/{}", c.id)))
    }
}

fn id(value: &Value) -> Option<Uuid> {
    Uuid::parse_str(value.as_str()?)
        .ok()
        .filter(|i| !i.is_nil())
}

fn material(root: &str, row: &mut Value) {
    let Some(entry) = id(&row["id"]) else {
        return;
    };
    let kind = match row["kind"].as_str() {
        Some("knowledge") => "claim",
        Some("note" | "handout") => "note",
        _ => return,
    };
    row["materialLink"] = json!(format!("{root}/{kind}/{entry}"));
}

pub(super) fn attach(root: &str, name: &str, output: &mut Value) {
    match name {
        "read_material" => material(root, output),
        "list_sessions" => {
            for row in output.as_array_mut().into_iter().flatten() {
                if let Some(session) = id(&row["id"]) {
                    row["sessionLink"] = json!(format!("{root}/session/{session}"));
                }
            }
        }
        _ => {
            let session = id(&output["session"]);
            if let Some(s) = session {
                output["sessionLink"] = json!(format!("{root}/session/{s}"));
                if let Some(line) = id(&output["line"]) {
                    output["entryLink"] = json!(format!("{root}/session/{s}/entry/{line}"));
                }
            }
            for row in output
                .get_mut("entries")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if matches!(name, "search_materials" | "review_materials")
                    || (name == "search_campaign" && row["kind"] != "transcript")
                {
                    material(root, row);
                    if let Some(second) = row.get_mut("compare") {
                        material(root, second);
                    }
                } else if let (Some(session), Some(line)) = (
                    id(&row["session"]).or(session),
                    id(&row["line"]).or_else(|| id(&row["id"])),
                ) {
                    row["entryLink"] = json!(format!("{root}/session/{session}/entry/{line}"));
                }
            }
        }
    }
}

pub(super) fn sections(root: &str, library: &references::Library, output: &mut Value) {
    for row in output.as_array_mut().into_iter().flatten() {
        let Some(citation) = row["refId"]
            .as_str()
            .and_then(|key| crate::assistant::answers::reference_target(library, key))
        else {
            continue;
        };
        // Refreshed vault sections can move. The desktop intentionally does
        // not accept permanent links to those mutable section numbers.
        if library
            .get(&citation)
            .is_some_and(|(doc, _)| doc.replaceable())
        {
            row["sectionLink"] = json!(format!(
                "{root}/reference/{}/section/{}",
                citation.document, citation.section
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_identify_only_visible_external_results() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path().join("Game/.callnotes");
        let campaign = Uuid::new_v4();
        let session = Uuid::new_v4();
        let line = Uuid::new_v4();
        let doc = Uuid::new_v4();
        let note = Uuid::new_v4();
        let grant = crate::assistant::material_revision(note, "note", "Map", "Paths", "", "");
        archive::prepare_package(&folder, session)?;
        archive::write_json(
            &temp.path().join(".call-notes-campaigns.json"),
            &json!({"campaigns":[{"id":campaign,"name":"Game","serverName":"Demo"}]}),
        )?;
        archive::append_line(
            &folder,
            session,
            &json!({"session":session,"id":line,"speaker":"Robin","time":12,"text":"Ferry"}),
        )?;
        archive::write_json(
            &folder.join("References.json"),
            &json!([{"id":doc,"active":true,"title":"Guide","sections":[{"title":"Map","heading":"Map","body":"Paths","depth":1}]}]),
        )?;
        let mut book = json!({"items":[{"id":note,"title":"Map","kind":"note","text":"Paths","visibility":"private"}],"tool_access":{note.to_string():{"mcp":grant,"assistant":grant}}});
        let path = folder.join("Notebook.json");
        archive::write_json(&path, &book)?;
        let mcp = Registry::campaign(&folder);
        let assistant = Registry::assistant(&folder, &json!({"references":true}))?;
        let root = format!("pwq://campaign/{campaign}");
        let search = json!({"query":"Map"});
        let args = json!({"id":note});
        assert_eq!(
            mcp.call("read_material", &args)?["materialLink"],
            format!("{root}/note/{note}")
        );
        assert_eq!(
            mcp.call("search_materials", &search)?["entries"][0]["materialLink"],
            format!("{root}/note/{note}")
        );
        assert_eq!(
            mcp.call("search_references", &search)?[0]["sectionLink"],
            format!("{root}/reference/{doc}/section/0")
        );
        assert_eq!(
            mcp.call("search_transcripts", &json!({"query":"Ferry"}))?["entries"][0]["entryLink"],
            format!("{root}/session/{session}/entry/{line}")
        );
        let page = mcp.call("read_dialogue", &json!({"session":session}))?;
        let citation = mcp.call(
            "resolve_dialogue",
            &json!({
                "session":session,"positions":[1],"revision":page["revision"]
            }),
        )?;
        assert_eq!(
            citation["entries"][0]["entryLink"],
            format!("{root}/session/{session}/entry/{line}")
        );
        assert!(!citation.to_string().contains("Ferry"));
        for (name, request) in [
            ("read_material", &args),
            ("search_materials", &search),
            ("search_references", &search),
            ("list_sessions", &json!({})),
            ("read_session", &json!({"session":session})),
        ] {
            let value = assistant.call(name, request)?;
            assert!(!value.to_string().contains("pwq://campaign/"));
        }
        book["items"] = json!([book["items"][0], book["items"][0]]);
        archive::write_json(&path, &book)?;
        assert_eq!(mcp.call("search_materials", &search)?["entries"], json!([]));
        assert!(mcp.call("read_material", &args).is_err());
        Ok(())
    }
}
