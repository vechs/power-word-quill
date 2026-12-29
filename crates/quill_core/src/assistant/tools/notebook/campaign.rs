//! Read-only campaign tools. Apply the same revision grants as read_material
//! before matching, ranking, comparing or paginating anything.
use super::*;
use crate::{
    assistant::answers::reference_key,
    intelligence::{self, Evidence, Relation},
    search::{concept_cue, resolve_concept},
};

struct Page<'a> {
    item: &'a Entry,
    id: String,
    category: &'a str,
    status: &'a str,
    revision: String,
}

impl Notebook {
    fn permitted(&self, external: bool) -> Vec<Page<'_>> {
        let duplicates = duplicate_ids(&self.items);
        self.items
            .iter()
            .rev()
            .filter(|item| !duplicates.contains(&item.id))
            .filter_map(|item| {
                let (category, status, revision) = approved(item, &self.tool_access, external)?;
                Some(Page {
                    item,
                    id: item.id.to_string(),
                    category,
                    status,
                    revision,
                })
            })
            .collect()
    }
}

impl Page<'_> {
    fn result(&self, focus: &str, cap: usize) -> Value {
        let item = self.item;
        let quote = excerpt(&item.text, focus, cap);
        json!({"id":item.id,"title":item.title,"kind":item.kind,"category":self.category,
            "status":self.status,"excerpt":quote,"truncated":quote.len()!=item.text.len()})
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum View {
    Recap,
    Unresolved,
    Comparisons,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    view: View,
    offset: Option<usize>,
}

fn review(registry: &Registry<'_>, pages: &[Page<'_>], args: &Value) -> StorageResult<Value> {
    let request: Review = serde_json::from_value(args.clone())?;
    let claims: Vec<_> = pages
        .iter()
        .filter(|p| p.item.kind == "knowledge")
        .collect();
    let accounts: Vec<_> = claims
        .iter()
        .map(|page| Evidence {
            id: &page.id,
            title: &page.item.title,
            text: &page.item.text,
            category: page.category,
            status: page.status,
            aliases: &[],
        })
        .collect();
    let report = intelligence::review(&accounts);
    let offset = request.offset.unwrap_or_default();
    let indices = match request.view {
        View::Recap => &report.recap,
        View::Unresolved => &report.unresolved,
        View::Comparisons => {
            return paginate(registry, offset, report.suggestions.len(), |i, cap| {
                let suggestion = &report.suggestions[i];
                let mut row = claims[suggestion.first].result("", cap / 2);
                row["compare"] = claims[suggestion.second].result("", cap / 2);
                row["possibleRelation"] = json!(match suggestion.relation {
                    Relation::Duplicate => "duplicate",
                    Relation::Contradiction => "contradiction",
                    Relation::Progression => "progression",
                    Relation::Alias => "alias",
                });
                row
            })
        }
    };
    paginate(registry, offset, indices.len(), |i, cap| {
        claims[indices[i]].result("", cap)
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lookup {
    query: String,
    offset: Option<usize>,
}

struct Matcher {
    literal: String,
    words: Vec<String>,
    concept: Option<&'static [&'static str]>,
}

impl Matcher {
    fn new(query: &str) -> StorageResult<Self> {
        if query.trim().is_empty() || query.len() > 512 {
            return Err(invalid("Supply a campaign search phrase."));
        }
        let literal = query.trim().to_lowercase();
        let mut words: Vec<_> = literal.split_whitespace().map(str::to_owned).collect();
        words.sort_unstable();
        words.dedup();
        if words.len() > 16 {
            return Err(invalid("Use up to sixteen search terms."));
        }
        Ok(Self {
            concept: resolve_concept(&literal),
            literal,
            words,
        })
    }

    // A named subject or direct quotation outranks a looser match. Expand
    // only whole, unambiguous cues, using the same boundaries as Find.
    fn rank<'a>(&'a self, heading: &str, body: &str) -> Option<(u8, &'a str)> {
        let title = heading.to_lowercase();
        if title.trim() == self.literal {
            return Some((5, &self.literal));
        }
        if title.contains(&self.literal) {
            return Some((4, &self.literal));
        }
        let lower = body.to_lowercase();
        if lower.contains(&self.literal) {
            return Some((3, &self.literal));
        }
        if self.words.len() > 1
            && self
                .words
                .iter()
                .all(|w| title.contains(w) || lower.contains(w))
        {
            return Some((
                2,
                self.words
                    .iter()
                    .find(|w| lower.contains(*w))
                    .unwrap_or(&self.literal),
            ));
        }
        let terms = self.concept?;
        if concept_cue(body, terms).is_some() || concept_cue(heading, terms).is_some() {
            return Some((1, terms[0]));
        }
        None
    }
}

enum Source<'a> {
    Transcript(&'a crate::assistant::Row),
    Reference(&'a references::Document, usize),
    Material(&'a Page<'a>),
}

impl Source<'_> {
    fn fields(&self) -> (&str, &str) {
        match self {
            Self::Transcript(row) => (row.actor.as_deref().unwrap_or(&row.speaker), &row.text),
            Self::Reference(doc, i) => (&doc.sections[*i].heading, &doc.sections[*i].body),
            Self::Material(p) => (&p.item.title, &p.item.text),
        }
    }

    fn render(&self, focus: &str, cap: usize) -> Value {
        let quote = excerpt(self.fields().1, focus, cap);
        match self {
            Self::Transcript(row) => json!({"kind":"transcript","session":row.session,"id":row.id,
                "speaker":row.speaker,"actor":row.actor,"tag":row.tag,"time":row.time,
                "excerpt":quote,"truncated":quote.len()!=row.text.len()}),
            Self::Reference(doc, i) => json!({"kind":"reference","document":doc.title,
                "heading":doc.sections[*i].heading,"refId":reference_key(doc.id,*i),
                "excerpt":quote,"truncated":quote.len()!=doc.sections[*i].body.len()}),
            Self::Material(page) => page.result(focus, cap),
        }
    }
}

fn search(registry: &Registry<'_>, pages: &[Page<'_>], args: &Value) -> StorageResult<Value> {
    let request: Lookup = serde_json::from_value(args.clone())?;
    let matcher = Matcher::new(&request.query)?;
    let lines = rows(registry.folder, None)?;
    let library = if registry.references {
        references::Library::load(registry.folder)?
    } else {
        references::Library::default()
    };
    let mut seen = std::collections::HashSet::new();
    let duplicates: std::collections::HashSet<_> = library
        .documents
        .iter()
        .filter_map(|doc| (!seen.insert(doc.id)).then_some(doc.id))
        .collect();
    let references = library
        .documents
        .iter()
        .filter(|doc| {
            doc.active && !doc.archived() && !doc.id.is_nil() && !duplicates.contains(&doc.id)
        })
        .flat_map(|doc| (0..doc.sections.len()).map(move |i| Source::Reference(doc, i)));
    let sources = lines
        .iter()
        .filter(|line| line.foundry.is_none())
        .map(Source::Transcript)
        .chain(pages.iter().map(Source::Material))
        .chain(references);
    let mut hits = Vec::new();
    for source in sources {
        let (title, text) = source.fields();
        let secondary = match &source {
            Source::Reference(doc, _) => doc.title.as_str(),
            Source::Transcript(row) => row.speaker.as_str(),
            Source::Material(_) => "",
        };
        if let Some((rank, focus)) = matcher.rank(title, text).max(matcher.rank(secondary, "")) {
            hits.push((rank, focus, source));
        }
    }
    hits.sort_by_key(|(rank, _, _)| std::cmp::Reverse(*rank));
    let mut results = paginate(
        registry,
        request.offset.unwrap_or_default(),
        hits.len(),
        |i, cap| {
            let (rank, focus, source) = &hits[i];
            if *rank == 1 {
                let (title, text) = source.fields();
                let cue = matcher.concept.and_then(|terms| {
                    concept_cue(text, terms)
                        .map(|r| &text[r])
                        .or_else(|| concept_cue(title, terms).map(|r| &title[r]))
                });
                let mut row = source.render(&cue.unwrap_or(focus).to_lowercase(), cap);
                row["concept"] = json!(focus);
                row
            } else {
                source.render(focus, cap)
            }
        },
    )?;
    if let Some(root) = registry.campaign_link()? {
        links::sections(&root, &library, &mut results["entries"]);
    }
    Ok(results)
}

fn paginate(
    registry: &Registry<'_>,
    offset: usize,
    count: usize,
    render: impl Fn(usize, usize) -> Value,
) -> StorageResult<Value> {
    let budget = if registry.local {
        LOCAL_SEARCH_BYTES
    } else {
        64 * 1024
    };
    let mut bytes = json!({"entries":[],"nextOffset":usize::MAX})
        .to_string()
        .len();
    let mut entries = Vec::new();
    'page: for i in (offset..count).take(12) {
        let mut cap = if registry.local { 240 } else { 1200 };
        loop {
            let row = render(i, cap);
            let size = row.to_string().len() + 1;
            if bytes + size <= budget {
                bytes += size;
                entries.push(row);
                break;
            }
            if !entries.is_empty() {
                break 'page;
            }
            if cap <= 16 {
                return Err(invalid("This entry exceeds the tool budget."));
            }
            cap /= 2;
        }
    }
    let next = offset + entries.len();
    Ok(json!({"entries":entries,"nextOffset":(next<count).then_some(next)}))
}

pub(in crate::assistant::tools) fn call(
    registry: &Registry<'_>,
    name: &str,
    args: &Value,
) -> StorageResult<Value> {
    let book = load(registry.folder)?;
    let pages = book.permitted(registry.external);
    let result = match name {
        "review_materials" => review(registry, &pages, args)?,
        "search_campaign" => search(registry, &pages, args)?,
        _ => return Err(invalid("Tool unavailable.")),
    };
    // Recheck the exact set used for comparisons and ranking after a slow
    // archive scan. Fresh calls also rebuild the set before applying offsets.
    let fresh = load(registry.folder)?;
    if !pages.iter().map(|p| &p.revision).eq(fresh
        .permitted(registry.external)
        .iter()
        .map(|p| &p.revision))
    {
        return Err(invalid("Approved entries changed. Repeat the search."));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{ask_with_receipt, material_revision, Answer};

    fn claim(book: &mut Value, title: &str, text: &str, client: &str) -> Uuid {
        let id = Uuid::new_v4();
        let revision = material_revision(id, "knowledge", title, text, "Lore", "statement");
        book["items"].as_array_mut().expect("items").insert(
            0,
            json!({
                "id": id, "title": title,"text":text,"kind":"knowledge","status":"statement",
                "category":"Lore","visibility":"private","secrets":["hidden"],"aliases":["hidden"],
                "links":["hidden"],"tags":["hidden"],"sources":["hidden"]
            }),
        );
        book["tool_access"][id.to_string()][client] = json!(revision);
        id
    }

    #[test]
    fn mixed_evidence_ranking_and_grants_precede_links_and_paging() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        archive::prepare_package(&folder, session)?;
        archive::write_json(
            &tmp.path().join(".call-notes-campaigns.json"),
            &json!({"campaigns":[{"id":campaign,"name":"Game","serverName":"Demo"}]}),
        )?;
        let visible = Uuid::new_v4();
        let hidden = Uuid::new_v4();
        for (id, text) in [(visible, "They set sail."), (hidden, "Travel hidden")] {
            archive::append_line(
                &folder,
                session,
                &json!({"session":session,"id":id,
                "time":12,"text":text,"speaker":"A"}),
            )?;
        }
        archive::write_json(
            &archive::package(&folder, session).join("binned-entries.json"),
            &json!([hidden]),
        )?;
        let active = Uuid::new_v4();
        let doc = |id, active, text| {
            json!({"id":id,"title":"Guide","active":active,
            "sections":[{"title":"Route","heading":"Route","body":text,"depth":1}]})
        };
        archive::write_json(
            &folder.join("References.json"),
            &json!([
                doc(active, true, "Rules for travel."),
                doc(Uuid::new_v4(), false, "Travel hidden")
            ]),
        )?;
        let mut book = json!({"items":[]});
        let grant = claim(&mut book, "Travel", "Crossing due", "mcp");
        claim(&mut book, "Travel", "hidden", "assistant");
        let path = folder.join("Notebook.json");
        archive::write_json(&path, &book)?;
        let mcp = Registry::campaign(&folder);
        let ask = Registry::assistant(&folder, &json!({}))?;
        let scoped = Registry::assistant(&folder, &json!({"session":session}))?;
        let q = json!({"query":"travel"});
        let tool = "search_campaign";
        let response = mcp.call(tool, &q)?;
        let rows = response["entries"].as_array().expect("entries");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["id"], grant.to_string());
        assert_eq!(
            rows[0]["materialLink"],
            format!("pwq://campaign/{campaign}/claim/{grant}")
        );
        assert_eq!(
            rows[1]["sectionLink"],
            format!("pwq://campaign/{campaign}/reference/{active}/section/0")
        );
        assert_eq!(
            rows[2]["entryLink"],
            format!("pwq://campaign/{campaign}/session/{session}/entry/{visible}")
        );
        assert_eq!(rows[2]["concept"], "travel");
        assert!(!response.to_string().contains("hidden"));
        let result = ask.call(tool, &q)?;
        assert_eq!(result["entries"].as_array().expect("entries").len(), 2);
        assert!(!result.to_string().contains("pwq://"));
        assert!(result["entries"][0]["id"] != grant.to_string());
        assert!(mcp.call(tool, &json!({"query":"  "})).is_err());
        assert!(mcp
            .call(tool, &json!({"query":"travel","session":session}))
            .is_err());
        for (name, args) in [
            (tool, q.clone()),
            ("review_materials", json!({"view":"recap"})),
        ] {
            assert!(scoped.call(name, &args).is_err());
            assert!(!scoped.definitions().iter().any(|d| d["name"] == name));
        }
        book["items"][1]["text"] = json!("Travel changed");
        archive::write_json(&path, &book)?;
        assert_eq!(mcp.call(tool, &q)?["entries"][0]["kind"], "reference");
        Ok(())
    }

    #[test]
    fn comparisons_never_borrow_another_grant_or_confirm_a_claim() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("Notebook.json");
        let mut book = json!({"items":[]});
        let first = claim(&mut book, "Gate", "The gate is open.", "assistant");
        let second = claim(&mut book, "Gate", "The gate is closed.", "mcp");
        let registry = Registry::assistant(tmp.path(), &json!({"provider":"ollama"}))?;
        let tool = "review_materials";
        let compare = json!({"view":"comparisons"});
        archive::write_json(&path, &book)?;
        assert_eq!(registry.call(tool, &compare)?["entries"], json!([]));
        let key = second.to_string();
        book["tool_access"][&key]["assistant"] = book["tool_access"][&key]["mcp"].clone();
        archive::write_json(&path, &book)?;
        let before = std::fs::read(&path)?;
        let response = registry.call(tool, &compare)?;
        assert!(response.to_string().len() <= LOCAL_SEARCH_BYTES);
        assert!(!response.to_string().contains("hidden"));
        let row = &response["entries"][0];
        assert_eq!(row["id"], first.to_string());
        assert_eq!(row["possibleRelation"], "contradiction");
        assert_eq!(row["compare"]["id"], key);
        assert_eq!(row["compare"]["status"], "statement");
        assert_eq!(
            registry.call(tool, &json!({"view":"unresolved"}))?["entries"][0]["id"],
            key
        );
        assert_eq!(std::fs::read(&path)?, before);
        assert!(registry.call(tool, &json!({"view":"publish"})).is_err());
        book["items"] = json!([book["items"][0], book["items"][1], book["items"][1]]);
        archive::write_json(&path, &book)?;
        assert_eq!(registry.call(tool, &compare)?["entries"], json!([]));
        let recap = registry.call(tool, &json!({"view":"recap"}))?;
        assert_eq!(recap["entries"].as_array().expect("entries").len(), 1);
        assert_eq!(recap["entries"][0]["id"], key);
        Ok(())
    }

    #[test]
    fn mixed_receipts_require_material_read_and_recheck_grants() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        archive::directory(&folder)?;
        let path = folder.join("Notebook.json");
        let mut book = json!({"items":[]});
        let id = claim(&mut book, "Ferry", "Where did the ferry go?", "assistant");
        archive::write_json(&path, &book)?;
        let input = json!({"prompt":"Summarise the mystery","bookmarkable":true});
        let result = ask_with_receipt(&folder, &input, |_, _, receipt| {
            let registry = Registry::assistant(&folder, &input)?;
            for (name, args) in [
                ("review_materials", json!({"view":"recap"})),
                ("search_campaign", json!({"query":"ferry"})),
            ] {
                let response = registry.call(name, &args)?;
                assert_eq!(response["entries"][0]["id"], id.to_string());
                receipt.record(name, &args, &response);
            }
            Ok(format!("Where? [[material:{id}]]"))
        })?;
        let answer: Answer = serde_json::from_value(result["bookmark"].clone())?;
        assert!(answer.material_citations.is_empty());
        answer.check(&folder, &input)?;
        book["tool_access"] = json!({});
        archive::write_json(&path, &book)?;
        assert!(answer.check(&folder, &input).is_err());
        Ok(())
    }

    #[test]
    fn ambiguous_concepts_stay_literal_and_unicode_pages_fit() -> StorageResult<()> {
        let gold = Matcher::new("gold")?;
        assert!(gold.rank("", "The treasure chest").is_none());
        assert_eq!(gold.rank("Gold", "").expect("title").0, 5);
        let words = Matcher::new("tide key")?;
        assert_eq!(words.rank("Key", "Tide and fog").expect("both").0, 2);
        let tmp = tempfile::tempdir()?;
        let registry = Registry::assistant(tmp.path(), &json!({"provider":"ollama"}))?;
        let mut book = json!({"items":[]});
        let mut ids = Vec::new();
        for i in 0..10 {
            ids.push(
                claim(
                    &mut book,
                    &format!("港{i}"),
                    &format!("{} sailed at noon", "🌊".repeat(600)),
                    "assistant",
                )
                .to_string(),
            );
        }
        archive::write_json(&tmp.path().join("Notebook.json"), &book)?;
        let mut offset = Some(0);
        let mut found = Vec::new();
        while let Some(n) = offset {
            let page = registry.call("search_campaign", &json!({"query":"travel","offset":n}))?;
            assert!(page.to_string().len() <= LOCAL_SEARCH_BYTES);
            for row in page["entries"].as_array().expect("entries") {
                assert!(row["excerpt"].as_str().expect("excerpt").contains("sailed"));
                found.push(row["id"].as_str().expect("id").to_owned());
            }
            offset = page["nextOffset"].as_u64();
            assert!(offset.is_none_or(|v| v > n));
        }
        assert_eq!(ids, found);
        Ok(())
    }
}
