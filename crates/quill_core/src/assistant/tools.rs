//! A capability bound to a campaign by the caller, never by tool arguments.
mod links;
mod notebook;
pub use notebook::{MaterialAction, MaterialProposal};
mod session;
pub use session::{session_statistics, SessionStatistics, Speech, TurnStatistics};
mod transcript;
use super::{campaign, excerpts, proposals::propose_highlights, propose, rows};
use crate::{archive, classification, invalid, references, search::COLOURS, StorageResult};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use uuid::Uuid;

pub(super) struct Registry<'a> {
    folder: &'a Path,
    only: Option<Uuid>,
    references: bool,
    local: bool,
    external: bool,
}

impl<'a> Registry<'a> {
    // External clients already authenticate against a campaign-wide token.
    pub fn campaign(folder: &'a Path) -> Self {
        Self {
            folder,
            only: None,
            references: true,
            local: false,
            external: true,
        }
    }

    pub fn assistant(folder: &'a Path, input: &Value) -> StorageResult<Self> {
        let session = serde_json::from_value::<Option<Uuid>>(input["session"].clone())?;
        Ok(Self {
            folder,
            only: session.filter(|_| input["history"] != true),
            references: input["references"] == true,
            local: super::local_request(input),
            external: false,
        })
    }

    pub fn definitions(&self) -> Vec<Value> {
        let id = json!({"type":"string","format":"uuid"});
        let line = if self.external {
            id.clone()
        } else {
            json!({"type":"integer","minimum":1,"description":"Line number supplied this turn in this session."})
        };
        let suggestion = json!({"type":"object","required":["line","before","reason"],
            "additionalProperties":false,
            "properties":{"line":line,"before":{"type":"string"},"after":{"type":"string"},
                "tag":{"type":"string","enum":classification::TAGS},
                "actor":{"type":"string","description":"Only fill a missing in-character actor. Use this session's current cast or a campaign default."},
                "reason":{"type":"string"}}});
        let mut colours = vec!["theme".to_string()];
        colours.extend(COLOURS.iter().map(|c| (*c).to_owned()));
        colours.extend((1..=COLOURS.len()).map(|n| n.to_string()));
        let highlight = json!({"type":"object","required":["line","before","quote","colour","reason"],
            "additionalProperties":false,
            "properties":{"line":line,"before":{"type":"string"},"quote":{"type":"string"},
                "occurrence":{"type":"integer","minimum":1,"description":"One-based position among repeated exact matches."},
                "colour":{"type":"string","enum":colours},
                "note":{"type":"string","description":"Optional sticky note text requested by the user."},
                "reason":{"type":"string"}}});
        let schema = |name, description, properties: Value, required: Value| {
            json!({"name":name,"description":description,
                "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}})
        };
        let mut search_help = String::from("Find visible entries. Use plain words, quotes, AND/OR/NOT, parentheses, speaker: (including @gm), concept: (English cue group, e.g. travel), actor:, -actor:*, source:microphone or source:speaker, tag:(ic ooc), has:highlight, has:tag, has:actor, colour:, session:, chapter:, scene:, confidence:<0.65, is:flagged, is:unreviewed, after: or before:YYYY-MM-DD (UTC). Follow nextOffset.");
        if self.references {
            search_help.push_str(" Use has:reference or reference: for active citations.");
        }
        let mut tools = vec![
            schema("list_sessions","List available sessions in this campaign and their UUIDs.",json!({}),json!([])),
            schema("read_dialogue",if self.external {"Prefer for transcript review without metadata. Visible speech only as [one-based visible position, UTC Unix milliseconds or null, speaker, actor, classification, text]. Follow nextOffset even for empty pages. Use resolve_dialogue for selected backlinks. Positions are never IDs."}else{"Read visible speech as compact rows. Use the first field for citations and proposals. Follow nextOffset even for empty pages."},json!({"session":id,"offset":{"type":"integer","minimum":0}}),json!(["session"])),
            schema("read_session","Read a page of chronological entries. Follow nextOffset until null. Times are seconds since 2001-01-01 UTC.",json!({"session":id,"offset":{"type":"integer","minimum":0}}),json!(["session"])),
            schema("read_passage","Read a visible transcript line by its session and entry id, with zero to five neighbours on each side. Default one. Omit all highlight metadata. External callers also get private session and line links when available.",json!({"session":id,"line":line,"context":{"type":"integer","minimum":0,"maximum":5}}),json!(["session","line"])),
            schema("session_statistics","Count visible speaker and actor entries, approximate word counts, attributed durations, overlaps, estimated speaker turns, tags and recorded Foundry event types and kept d20 faces by Foundry user in face order (1 through 20). Excludes binned rows. Durations can overlap.",json!({"session":id}),json!(["session"])),
            schema("list_markers","List visible chapter and scene starts in transcript order. Use transcriptOffset with read_session for evidence. Follow nextOffset.",json!({"session":id,"offset":{"type":"integer","minimum":0}}),json!(["session"])),
            schema("list_foundry_events","List public Foundry events recorded in a session. Use transcriptOffset with read_session for the surrounding conversation. Follow nextOffset.",json!({"session":id,"offset":{"type":"integer","minimum":0}}),json!(["session"])),
            schema("campaign_context","Get the campaign roster, actors and optional session cast.",json!({"session":id}),json!([])),
            schema("suggest_corrections","Queue one proposal per speech entry for approval. Use its id as line and exact text as before. Combine changed fields only: after (full text), tag (ic, ooc, GM narration, rules, table talk, unclassified) and missing actor. Never edits directly.",
                json!({"session":id,"suggestions":{"type":"array","items":suggestion,"maxItems":150}}),json!(["session","suggestions"])),
            schema("suggest_highlights","Queue exact passages for approval. Use speech id as line, entire exact text as before, and the exact substring as quote. Supply occurrence if repeated. Use the requested colour per topic, or theme.",
                json!({"session":id,"suggestions":{"type":"array","items":highlight,"maxItems":150}}),json!(["session","suggestions"])),
            schema("search_transcripts",search_help.as_str(),
                json!({"query":{"type":"string"},"session":id,"offset":{"type":"integer","minimum":0}}),json!(["query"])),
        ];
        if self.references {
            tools.push(schema(
                "search_references",
                "Find relevant excerpts in active campaign references.",
                json!({"query":{"type":"string"}}),
                json!(["query"]),
            ));
        }
        if self.only.is_none() {
            tools.push(schema("search_campaign","Rank visible dialogue, approved materials and enabled references by title, phrase, words and related English concepts. Pass up to 16 words. Follow nextOffset. Use read_material before citing materials.",
                json!({"query":{"type":"string","minLength":1,"maxLength":512},"offset":{"type":"integer","minimum":0}}),json!(["query"])));
            tools.push(schema("review_materials","Find approved Knowledge excerpts for a campaign recap, unresolved leads or possible comparisons. Journal order is not story chronology. Preserve claim status. Use read_material to verify and cite each account. Follow nextOffset.",
                json!({"view":{"type":"string","enum":["recap","unresolved","comparisons"]},"offset":{"type":"integer","minimum":0}}),json!(["view"])));
            tools.push(schema("suggest_material_change","Propose a link, a separate disputed claim, or an addition between two approved private entries. Copy exact body quotes from search_materials. For append, reason is the proposed paragraph. Requires human review. Never saves changes.",
                json!({"target":id,"evidence":id,"targetQuote":{"type":"string","maxLength":500},"evidenceQuote":{"type":"string","maxLength":500},"reason":{"type":"string","maxLength":1500},"action":{"type":"string","enum":["link","contradiction","append"]}}),
                json!(["target","evidence","targetQuote","evidenceQuote","reason","action"])));
            tools.push(schema("read_material","Read an approved note, handout or Knowledge entry from search_materials. Pass its id. Pass nextCursor as cursor to continue the same revision until null. Never includes separate secrets, images or discussions.",
                json!({"id":id,"cursor":{"type":"string","maxLength":90}}),json!(["id"])));
            let concepts = crate::search::CONCEPTS
                .iter()
                .map(|group| group[0])
                .collect::<Vec<_>>();
            tools.push(schema("search_materials","Find approved private notes, handouts and Knowledge. Literal query matches title, body, category or status. Empty query browses. Combine exact filters with an optional English concept in title or body. Follow nextOffset with the same filters. Missing results do not prove absence.",
                json!({
                    "query":{"type":"string","maxLength":1024},
                    "kind":{"type":"string","enum":notebook::KINDS},
                    "category":{"type":"string","minLength":1,"maxLength":128,"description":"Knowledge collection in the singular, e.g. Event, Quest or Location."},
                    "status":{"type":"string","enum":notebook::STATUSES},
                    "concept":{"type":"string","enum":concepts},
                    "offset":{"type":"integer","minimum":0}
                }),json!(["query"])));
        }
        if self.external {
            tools.push(schema("resolve_dialogue","Resolve up to 40 positions from one read_dialogue page to line IDs and available local links. Supply the same session and offset (default 0) and the page revision. Read again on change.",
                json!({"session":id,"offset":{"type":"integer","minimum":0},"revision":{"type":"string","pattern":"^[a-f0-9]{64}$"},
                    "positions":{"type":"array","items":{"type":"integer","minimum":1},"minItems":1,"maxItems":40,"uniqueItems":true}}),
                json!(["session","revision","positions"])));
        }
        tools
    }

    pub fn call(&self, name: &str, args: &Value) -> StorageResult<Value> {
        let session: Option<Uuid> = serde_json::from_value(args["session"].clone())?;
        if self.only.is_some() && session.is_some() && session != self.only {
            return Err(invalid("Session outside the selected scope."));
        }
        let mut output = match name {
            "list_sessions" => self.sessions(),
            "review_materials" | "search_campaign" if self.only.is_none() && session.is_none() => {
                notebook::campaign::call(self, name, args)
            }
            "suggest_material_change" if self.only.is_none() && session.is_none() => {
                notebook::suggest(self, args)
            }
            "read_material" if self.only.is_none() && session.is_none() => {
                notebook::read(self, args)
            }
            "search_materials" if self.only.is_none() && session.is_none() => {
                notebook::search(self, args)
            }
            "read_passage" => session::passage(self, args),
            "read_dialogue" | "resolve_dialogue" if name == "read_dialogue" || self.external => {
                transcript::dialogue(
                    self.folder,
                    session.ok_or_else(|| invalid("Select a session ID."))?,
                    serde_json::from_value::<Option<usize>>(args["offset"].clone())?
                        .unwrap_or_default(),
                    if self.local { 4 } else { 128 },
                    self.external,
                    (name == "resolve_dialogue").then_some(args),
                )
            }
            "session_statistics" | "list_markers" | "list_foundry_events" => {
                session::call(self, name, session, args)
            }
            "campaign_context" => campaign(self.folder, session.or(self.only)),
            "search_references" if self.references => {
                let query = args["query"]
                    .as_str()
                    .ok_or_else(|| invalid("Missing query."))?;
                let library = references::Library::load(self.folder)?;
                let mut results = json!(excerpts(&library, query));
                if let Some(root) = self.campaign_link()? {
                    links::sections(&root, &library, &mut results);
                }
                if self.local {
                    super::ollama::limit_references(&mut results);
                }
                Ok(results)
            }
            "read_session" | "search_transcripts" => {
                let query = if name == "search_transcripts" {
                    Some(
                        args["query"]
                            .as_str()
                            .filter(|q| !q.trim().is_empty() && q.len() <= 4096)
                            .ok_or_else(|| invalid("Missing or invalid search query."))?,
                    )
                } else {
                    session.ok_or_else(|| invalid("Select a session ID."))?;
                    None
                };
                let offset: Option<usize> = serde_json::from_value(args["offset"].clone())?;
                transcript::page(
                    self.folder,
                    session.or(self.only),
                    query,
                    offset.unwrap_or_default(),
                    if self.local { 4 } else { 150 },
                    self.references,
                )
            }
            "suggest_corrections" | "suggest_highlights" => {
                let id = session.ok_or_else(|| invalid("Select a session ID."))?;
                if args["suggestions"].as_array().is_none_or(|s| s.len() > 150) {
                    return Err(invalid("Send at most 150 proposals per call."));
                }
                let lines = rows(self.folder, Some(id))?;
                let queued = if name == "suggest_highlights" {
                    propose_highlights(self.folder, &lines, &args["suggestions"], true)?
                } else {
                    propose(self.folder, &lines, &args["suggestions"], true)?
                };
                Ok(json!({"queued":queued}))
            }
            _ => Err(invalid("Tool unavailable.")),
        }?;
        if matches!(
            name,
            "read_session"
                | "resolve_dialogue"
                | "search_transcripts"
                | "list_markers"
                | "list_foundry_events"
                | "read_passage"
                | "read_material"
                | "search_materials"
                | "review_materials"
                | "search_campaign"
                | "list_sessions"
        ) {
            if let Some(root) = self.campaign_link()? {
                links::attach(&root, name, &mut output);
            }
        }
        Ok(output)
    }

    fn sessions(&self) -> StorageResult<Value> {
        use crate::storage::Index;
        let index = match self.only {
            Some(id) => Index::open_session(self.folder, id),
            None => Index::open(self.folder),
        };
        if let Ok(packages) = index.and_then(|index| index.first_visible()) {
            let mut result = Vec::new();
            for (id, first, meta) in packages {
                let merged = &meta["merged"];
                let mut item = if !merged.is_null() {
                    json!({"id":id,"merged":{"name":merged["name"],
                    "start":merged["start"],"lastTranscribed":merged["lastTranscribed"]}})
                } else if let Some(time) = first {
                    json!({"id":id,"first":time})
                } else {
                    continue;
                };
                if let Some(name) = meta["name"].as_str() {
                    item["name"] = json!(name);
                }
                result.push(item);
            }
            return Ok(Value::Array(result));
        }
        let mut sessions = BTreeMap::new();
        for r in rows(self.folder, self.only)?
            .into_iter()
            .filter(|r| r.origin.is_none())
        {
            sessions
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
            let name = archive::read_json(&dir.join("session-name.json"))?;
            let merged = archive::read_json(&dir.join("merged-session.json"))?;
            if !merged.is_null() {
                sessions.insert(
                    id,
                    json!({"id":id,"merged":{"name":merged["name"],
                    "start":merged["start"],"lastTranscribed":merged["lastTranscribed"]}}),
                );
            }
            if let Some((label, session)) = name.as_str().zip(sessions.get_mut(&id)) {
                session["name"] = json!(label);
            }
        }
        Ok(json!(sessions.into_values().collect::<Vec<_>>()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    mod compact;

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
        assert_eq!(defs.len(), 11);
        assert!(!defs.iter().any(|d| d["name"] == "search_references"));
        assert!(registry
            .call("search_references", &json!({"query":"secret"}))
            .is_err());
        assert_eq!(
            registry.call("list_sessions", &json!({}))?,
            json!([{"id":first,"first":0.0}])
        );
        for name in [
            "read_session",
            "read_dialogue",
            "suggest_corrections",
            "suggest_highlights",
            "search_transcripts",
            "campaign_context",
        ] {
            assert!(registry.call(name, &json!({"session":other})).is_err());
        }

        let all = Registry::assistant(
            &folder,
            &json!({"session":first,"history":true,"references":true}),
        )?;
        let native = all.definitions();
        let mut external = Registry::campaign(&folder).definitions();
        assert_eq!(
            external.pop().expect("external resolver")["name"],
            "resolve_dialogue"
        );
        assert!(all
            .call("resolve_dialogue", &json!({"session":first}))
            .is_err());
        assert_eq!(native.len(), external.len());
        for (a, b) in native.iter().zip(external.iter()) {
            assert_eq!(a["name"], b["name"]);
            match a["name"].as_str() {
                Some("read_dialogue") => assert_eq!(a["inputSchema"], b["inputSchema"]),
                Some("read_passage" | "suggest_corrections" | "suggest_highlights") => {
                    let path = if a["name"] == "read_passage" {
                        "/inputSchema/properties/line"
                    } else {
                        "/inputSchema/properties/suggestions/items/properties/line"
                    };
                    assert_eq!(a.pointer(path).expect("line")["type"], "integer");
                    assert_eq!(b.pointer(path).expect("line")["format"], "uuid");
                }
                _ => assert_eq!(a, b),
            }
        }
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
    #[test]
    fn proposed_edits_and_marks_stay_scoped_and_unapplied() -> StorageResult<()> {
        use crate::assistant::{request, Suggestion};
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let package = archive::prepare_package(&folder, session)?;
        let id = Uuid::new_v4();
        let other = Uuid::new_v4();
        let text = "🌙 Gate, gate, gate!";
        archive::append_line(
            &folder,
            session,
            &json!({"id":id,"session":session,"speaker":"Robin","time":10,"text":text}),
        )?;
        archive::append_line(
            &folder,
            session,
            &json!({"id":other,"session":session,"speaker":"Taylor","time":20,"text":"First bell","tag":"ic","actor":"Mira"}),
        )?;
        archive::write_json(
            &folder.join("Cast.json"),
            &json!({"groups":{},"stages":{(session.to_string()):["Mira"], (Uuid::new_v4().to_string()):["Other"]}}),
        )?;
        archive::write_json(
            &dir.path().join(".call-notes-campaigns.json"),
            &json!({"campaigns":[{"id":Uuid::new_v4(),"name":"Game","serverName":"Table","defaultActors":{"Robin":"Wren"}}]}),
        )?;
        let registry = Registry::campaign(&folder);
        let bad = json!({"session":session, "suggestions":[
            {"line":id,"before":text,"actor":"Mira"},
            {"line":id,"before":text,"tag":"ic","actor":"Other"},
            {"line":id,"before":text,"tag":"nonsense","after":"Bad"},
            {"line":other,"before":"First bell","tag":"ic","actor":"Wren"}
        ]});
        assert_eq!(registry.call("suggest_corrections", &bad)?["queued"], 0);
        let edits = json!({"session":session,"suggestions":[
            {"line":id,"before":text,"tag":"ic","actor":"wren","after":"Gate!","reason":"Warning"},
            {"line":id,"before":text,"tag":"ic","actor":"Mira","reason":"Role"}]});
        assert_eq!(registry.call("suggest_corrections", &edits)?["queued"], 2);
        assert_eq!(registry.call("suggest_corrections", &edits)?["queued"], 0);
        let marks = json!({"session":session,"suggestions":[
            {"line":id,"before":text,"quote":"gate","colour":"red"},
            {"line":id,"before":text,"quote":"gate","occurrence":3,"colour":"red"},
            {"line":id,"before":text,"quote":"Gate","colour":"unknown"},
            {"line":id,"before":text,"quote":"fabricated","colour":"blue"},
            {"line":id,"before":"Changed","quote":"Changed","colour":"green"},
            {"line":id,"before":text,"quote":"gate","colour":"red","occurrence":2,"note":"Check it"},
            {"line":id,"before":text,"quote":"Gate","colour":"10"}
        ]});
        assert_eq!(registry.call("suggest_highlights", &marks)?["queued"], 2);
        let pending: Vec<Suggestion> =
            serde_json::from_value(request(&json!({"action":"suggestions","folder":folder}))?)?;
        assert_eq!(
            pending[0].patch(),
            json!({"tag":"ic","actor":"Wren","text":"Gate!","edit_source":"Assistant"})
        );
        assert_eq!(
            pending[1].patch(),
            json!({"tag":"ic","actor":"Mira","edit_source":"Assistant"})
        );
        let mark = pending[2].highlight.as_ref().expect("second match");
        assert_eq!(mark.location, "🌙 Gate, gate, ".encode_utf16().count());
        assert_eq!(
            (mark.colour, mark.note.as_deref()),
            (Some(2), Some("Check it"))
        );
        assert_eq!(
            pending[3].highlight.as_ref().expect("numbered mark").colour,
            Some(9)
        );
        assert!(!package.join("highlights.json").exists());
        let first = &rows(&folder, Some(session))?[0];
        assert_eq!(first.text, text);
        assert!(first.actor.is_none());
        assert_eq!(first.tag, "unclassified");
        Ok(())
    }

    #[test]
    fn indexed_pages_skip_hidden_rows_and_keep_marker_context() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("Demo/.callnotes");
        let session = Uuid::new_v4();
        let package = archive::prepare_package(&folder, session)?;
        let ids: Vec<_> = (0..7).map(|_| Uuid::new_v4()).collect();
        for (i, id) in ids.iter().enumerate() {
            archive::append_line(
                &folder,
                session,
                &json!({"id":id,"session":session,
                "time":i,"speaker":"Alex","text":format!("Line {i}")}),
            )?;
        }
        archive::write_json(&package.join("binned-entries.json"), &json!([ids[1]]))?;
        let body =
            Registry::campaign(&folder).call("read_dialogue", &json!({"session":session}))?;
        assert_eq!(
            body["entries"][1],
            json!([
                2,
                978_307_202_000_i64,
                "Alex",
                null,
                "unclassified",
                "Line 2"
            ])
        );
        assert!(!body.to_string().contains(&session.to_string()));
        assert!(!body.to_string().contains("Line 1"));
        assert!(!body.to_string().contains("pwq:"));
        let resolve = |positions: Value, offset: usize| {
            Registry::campaign(&folder).call(
                "resolve_dialogue",
                &json!({"session":session,
                "revision":body["revision"],"offset":offset,"positions":positions}),
            )
        };
        let selected = resolve(json!([2, 1]), 0)?;
        assert_eq!(
            selected["entries"],
            json!([{"position":2,"id":ids[2]},{"position":1,"id":ids[0]}])
        );
        assert!(!selected.to_string().contains("Line 2"));
        for bad in [json!([1, 1]), json!([]), json!([0]), json!([1, 7])] {
            assert!(resolve(bad, 0).is_err());
        }
        assert!(resolve(json!([2]), 1).is_err());
        archive::write_json(&package.join("binned-entries.json"), &json!([ids[0]]))?;
        assert!(resolve(json!([1]), 0).is_err());
        archive::write_json(&package.join("binned-entries.json"), &json!([ids[1]]))?;
        let partial = transcript::dialogue(&folder, session, 2, 2, true, None)?;
        assert_eq!(partial["nextOffset"], 4);
        assert_eq!(partial["entries"][0][0], 3);
        assert_eq!(partial["entries"][0][5], "Line 3");
        assert!(transcript::dialogue(&folder, session, usize::MAX, 2, true, None).is_err());
        let page = |offset| transcript::page(&folder, Some(session), None, offset, 4, true);
        let first = page(0)?;
        assert_eq!(first["nextOffset"], 4);
        assert_eq!(first["entries"][1]["id"], json!(ids[2]));
        let last = page(4)?;
        assert!(last["nextOffset"].is_null());
        assert_eq!(last["entries"][0]["id"], json!(ids[5]));
        archive::write_json(
            &package.join("chapters.json"),
            &json!({"markers":[
            {"lineID":ids[0],"id":Uuid::new_v4(),"title":"Crossing","kind":"chapter"}]}),
        )?;
        let last = page(4)?;
        assert_eq!(last["entries"][0]["chapter"], "Crossing");
        assert_eq!(last["entries"][0]["id"], json!(ids[5]));
        Ok(())
    }

    #[test]
    fn search_exposes_scoped_visible_marks_and_scene_context_only() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let package = archive::prepare_package(&folder, session)?;
        let id = Uuid::new_v4();
        let hidden = Uuid::new_v4();
        for (s, line, text) in [
            (session, id, "Harbour"),
            (session, hidden, "Deleted"),
            (Uuid::new_v4(), Uuid::new_v4(), "Private"),
        ] {
            archive::append_line(
                &folder,
                s,
                &json!({"id":line,"session":s,"time":11,"text":text,"tag":"ic","speaker":"Robin"}),
            )?;
        }
        archive::write_json(&package.join("binned-entries.json"), &json!([hidden]))?;
        archive::write_json(
            &package.join("chapters.json"),
            &json!({"markers":[
            {"lineID":id,"id":Uuid::new_v4(),"title":"Crossing","kind":"chapter"},
            {"lineID":id,"id":Uuid::new_v4(),"title":"Docks","kind":"scene"}]}),
        )?;
        archive::write_json(
            &package.join("highlights.json"),
            &json!([
            {"lineID":id,"location":0,"length":7,"quote":"Harbour","colour":2,"note":"Not shared"},
            {"lineID":id,"location":0,"length":4,"quote":"Harb","colour":7,"localOnly":true},
            {"lineID":id,"location":0,"length":9,"quote":"Old quote"}]),
        )?;
        let registry = Registry::assistant(&folder, &json!({"session":session}))?;
        let search = |q: &str| registry.call("search_transcripts", &json!({"query":q}));
        let found = search("tag:ic AND -actor:*")?;
        assert_eq!(found["entries"].as_array().expect("entries").len(), 1);
        assert_eq!(found, search("chapter:crossing has:highlight colour:3")?);
        assert_eq!(search("colour:8")?["entries"], json!([]));
        assert_eq!(found, search("scene:(beach docks) has:tag")?);
        assert_eq!(
            crate::search::marker_names(&folder, &[session], "scene")?,
            ["Docks"]
        );
        assert_eq!(found, search("arb")?);
        assert_eq!(search("Deleted OR Private")?["entries"], json!([]));
        assert_eq!(search("NOT colour:theme")?, found);
        assert!(!found.to_string().contains("indexedConfidence"));
        assert_eq!(
            found["entries"][0]["highlights"],
            json!([{"quote":"Harbour","colour":"red"}])
        );
        assert_eq!(found["entries"][0]["scene"], "Docks");
        assert!(search("tag:invalid").is_err());
        assert_eq!(search("colour:theme")?["entries"], json!([]));
        Ok(())
    }

    #[test]
    fn search_obeys_visibility_gm_flags_and_grouped_fields() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let package = archive::prepare_package(&folder, session)?;
        let id = Uuid::new_v4();
        archive::write_json(
            &dir.path().join(".call-notes-campaigns.json"),
            &json!({"campaigns":[{"id":Uuid::new_v4(),"name":"Game","serverName":"Server",
                "channelMembers":["Mira","Sam"],"gm":"Mira"}]}),
        )?;
        archive::write_json(&package.join("session-name.json"), &json!("Low Tide"))?;
        archive::append_line(
            &folder,
            session,
            &json!({
                "id":id,"session":session,"time":6,"speaker":"Mira","source":"Microphone",
                "speakerDurationsMs":{"Mira":300,"Sam":250},"text":"Beyond the lighthouse"
            }),
        )?;
        let doc = |active, title| {
            json!({"id":Uuid::new_v4(),"active":active,"title":title,
            "sections":[{"title":"Lighthouse","heading":"Lighthouse","body":"Story","depth":0}]})
        };
        archive::write_json(
            &folder.join("References.json"),
            &json!([doc(false, "Hidden"), doc(true, "Map")]),
        )?;
        let tool = Registry::campaign(&folder);
        let search = |q: &str| tool.call("search_transcripts", &json!({"query":q}));
        let found = search(r#"speaker:(@gm Sam) source:microphone is:flagged session:"low tide""#)?;
        assert_eq!(found["entries"][0]["id"], json!(id));
        assert_eq!(found, search("has:reference reference:(map legend)")?);
        assert!(!found.to_string().contains("speakerDurationsMs"));
        for q in [
            "reference:hidden",
            "source:speaker",
            "has:actor",
            "has:tag",
            r#"speaker:"@gm""#,
        ] {
            assert_eq!(search(q)?["entries"], json!([]), "{q}");
        }
        let disabled = Registry::assistant(&folder, &json!({"session":session}))?;
        for q in ["has:reference", "speaker:Sam OR -reference:Map"] {
            assert!(disabled
                .call("search_transcripts", &json!({"query":q}))
                .is_err());
        }
        Ok(())
    }

    #[test]
    fn review_combines_attribution_and_rejects_out_of_batch_highlights() -> StorageResult<()> {
        use crate::assistant::{ask, request, Suggestion};
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        archive::prepare_package(&folder, session)?;
        archive::append_line(
            &folder,
            session,
            &json!({"id":id,"session":session,"speaker":"Robin","text":"A storm!","time":3,"tag":"ooc"}),
        )?;
        archive::write_json(
            &folder.join("Cast.json"),
            &json!({"groups":{},"stages":{(session.to_string()):["Mira"]}}),
        )?;
        ask(
            &folder,
            &json!({"review":true,"reviewIds":[id],"prompt":"Tag and highlight weather"}),
            |_, body| {
                assert_eq!(body["entries"][0][4], "ooc");
                assert_eq!(body["sessionCasts"][0], json!(["Mira"]));
                Ok(
                    json!({"suggestions":[{"line":1,"actor":"Mira","tag":"ic"}],"highlights":[
                         {"line":id,"quote":"A storm!","colour":"red"},
                         {"line":2,"quote":"A storm!","colour":"red"},
                         {"line":1,"quote":"storm","colour":"blue"}
                    ]})
                    .to_string(),
                )
            },
        )?;
        let pending: Vec<Suggestion> =
            serde_json::from_value(request(&json!({"action":"suggestions","folder":folder}))?)?;
        assert_eq!(pending.len(), 2);
        assert_eq!(
            pending[0].patch(),
            json!({"tag":"ic","actor":"Mira","edit_source":"Assistant"})
        );
        assert_eq!(
            pending[1].highlight.as_ref().expect("weather mark").colour,
            Some(6)
        );
        Ok(())
    }
}
