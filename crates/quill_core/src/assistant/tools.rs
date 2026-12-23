//! A capability bound to a campaign by the caller, never by tool arguments.
use super::{campaign, excerpts, propose, rows};
use crate::{archive, invalid, references, StorageResult};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use uuid::Uuid;

pub(super) struct Registry<'a> {
    folder: &'a Path,
    only: Option<Uuid>,
    references: bool,
    local: bool,
}

impl<'a> Registry<'a> {
    // External clients already authenticate against a campaign-wide token.
    pub fn campaign(folder: &'a Path) -> Self {
        Self {
            folder,
            only: None,
            references: true,
            local: false,
        }
    }

    pub fn assistant(folder: &'a Path, input: &Value) -> StorageResult<Self> {
        let session = serde_json::from_value::<Option<Uuid>>(input["session"].clone())?;
        Ok(Self {
            folder,
            only: session.filter(|_| input["history"] != true),
            references: input["references"] == true,
            local: input["provider"] == "ollama",
        })
    }

    pub fn definitions(&self) -> Vec<Value> {
        let id = json!({"type":"string","format":"uuid"});
        let suggestion = json!({"type":"object","required":["line","before","after","reason"],
            "additionalProperties":false,
            "properties":{"line":id,"before":{"type":"string"},"after":{"type":"string"},"reason":{"type":"string"}}});
        let schema = |name, description, properties: Value, required: Value| {
            json!({"name":name,"description":description,
                "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}})
        };
        let mut tools = vec![
            schema("list_sessions","List available sessions in this campaign and their UUIDs.",json!({}),json!([])),
            schema("read_session","Read a page of chronological entries. Follow nextOffset until null. Times are seconds since 2001-01-01 UTC.",json!({"session":id,"offset":{"type":"integer","minimum":0}}),json!(["session"])),
            schema("campaign_context","Get the campaign roster, actors and optional session cast.",json!({"session":id}),json!([])),
            schema("suggest_corrections","Queue text proposals for human approval. Use the entry id as line and its exact current text as before. Never edits directly.",
                json!({"session":id,"suggestions":{"type":"array","items":suggestion,"maxItems":150}}),json!(["session","suggestions"])),
        ];
        if self.references {
            tools.push(schema(
                "search_references",
                "Find relevant excerpts in active campaign references.",
                json!({"query":{"type":"string"}}),
                json!(["query"]),
            ));
        }
        tools
    }

    pub fn call(&self, name: &str, args: &Value) -> StorageResult<Value> {
        let session: Option<Uuid> = serde_json::from_value(args["session"].clone())?;
        if self.only.is_some() && session.is_some() && session != self.only {
            return Err(invalid("Session outside the selected scope."));
        }
        match name {
            "list_sessions" => self.sessions(),
            "campaign_context" => campaign(self.folder, session.or(self.only)),
            "search_references" if self.references => {
                let query = args["query"]
                    .as_str()
                    .ok_or_else(|| invalid("Missing query."))?;
                let mut results = json!(excerpts(&references::Library::load(self.folder)?, query));
                if self.local {
                    super::ollama::limit_references(&mut results);
                }
                Ok(results)
            }
            "read_session" | "suggest_corrections" => {
                let id = session.ok_or_else(|| invalid("Select a session ID."))?;
                let lines = rows(self.folder, Some(id))?;
                if name == "read_session" {
                    let offset: Option<usize> = serde_json::from_value(args["offset"].clone())?;
                    let start = offset.unwrap_or(0).min(lines.len());
                    let page = if self.local { 4 } else { 150 };
                    let end = (start + page).min(lines.len());
                    Ok(
                        json!({"entries":lines[start..end],"nextOffset":(end<lines.len()).then_some(end)}),
                    )
                } else {
                    if args["suggestions"].as_array().is_none_or(|s| s.len() > 150) {
                        return Err(invalid("Send at most 150 proposals per call."));
                    }
                    Ok(json!({"queued":propose(self.folder,&lines,&args["suggestions"],true)?}))
                }
            }
            _ => Err(invalid("Tool unavailable.")),
        }
    }

    fn sessions(&self) -> StorageResult<Value> {
        let mut sessions = BTreeMap::new();
        for r in rows(self.folder, self.only)?
            .into_iter()
            .filter(|r| r.origin.is_none())
        {
            let _ = sessions
                .entry(r.session)
                .or_insert_with(|| json!({"id":r.session,"first":r.time}));
        }
        for dir in archive::list_packages(self.folder)? {
            let Some(id) = dir
                .file_stem()
                .and_then(|s| s.to_str()?.parse::<Uuid>().ok())
            else {
                continue;
            };
            if self.only.is_some_and(|selected| selected != id) {
                continue;
            }
            let merged = archive::read_json(&dir.join("merged-session.json"))?;
            if !merged.is_null() {
                let _ = sessions.insert(
                    id,
                    json!({"id":id,"merged":{"name":merged["name"],
                    "start":merged["start"],"lastTranscribed":merged["lastTranscribed"]}}),
                );
            }
        }
        Ok(json!(sessions.into_values().collect::<Vec<_>>()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assistant_scope_is_enforced_at_discovery_and_execution() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("Game/.callnotes");
        archive::directory(&folder)?;
        let first = Uuid::new_v4();
        let other = Uuid::new_v4();
        let line = Uuid::new_v4();
        for (session, id, text) in [(first, Uuid::new_v4(), "Here"), (other, line, "Private")] {
            archive::append_line(
                &folder,
                session,
                &json!({"id":id,"session":session,"speaker":"A","time":0,"text":text}),
            )?;
        }
        let registry = Registry::assistant(&folder, &json!({"session":first}))?;
        let defs = registry.definitions();
        assert_eq!(defs.len(), 4);
        assert!(!defs.iter().any(|d| d["name"] == "search_references"));
        assert!(registry
            .call("search_references", &json!({"query":"secret"}))
            .is_err());
        assert_eq!(
            registry.call("list_sessions", &json!({}))?,
            json!([{"id":first,"first":0.0}])
        );
        for name in ["read_session", "suggest_corrections", "campaign_context"] {
            assert!(registry.call(name, &json!({"session":other})).is_err());
        }

        let all = Registry::assistant(
            &folder,
            &json!({"session":first,"history":true,"references":true}),
        )?;
        assert_eq!(all.definitions(), Registry::campaign(&folder).definitions());
        let read = |registry: &Registry| registry.call("read_session", &json!({"session":other}));
        assert_eq!(read(&all)?["entries"][0]["text"], "Private");
        let propose = |before: &str| {
            all.call(
                "suggest_corrections",
                &json!({"session":other,
            "suggestions":[{"line":line,"before":before,"after":"Pirate","reason":"context"}]}),
            )
        };
        assert_eq!(propose("Wrong")?["queued"], 0);
        assert_eq!(propose("Private")?["queued"], 1);
        assert_eq!(read(&all)?["entries"][0]["text"], "Private");
        archive::write_json(
            &archive::package(&folder, other).join("binned-entries.json"),
            &json!([line]),
        )?;
        assert!(read(&all)?["entries"]
            .as_array()
            .expect("JSON array")
            .is_empty());
        let doc = |active, title| {
            json!({"id":Uuid::new_v4(),"active":active,"title":title,
            "sections":[{"title":title,"heading":title,"body":"Story","depth":0}]})
        };
        archive::write_json(
            &folder.join("References.json"),
            &json!([doc(false, "Secret"), doc(true, "Public")]),
        )?;
        let result = all.call("search_references", &json!({"query":"Secret"}))?;
        assert_eq!(result.as_array().expect("JSON array").len(), 1);
        assert_eq!(result[0]["document"], "Public");
        Ok(())
    }
}
