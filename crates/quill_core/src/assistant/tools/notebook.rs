//! Explicit per-revision disclosure. Never serialize the private document itself.
pub(super) mod campaign;
use super::*;
use serde::Deserialize;
use std::io;

#[derive(Deserialize, Default)]
struct Notebook {
    #[serde(default)]
    items: Vec<Entry>,
    #[serde(default)]
    tool_access: BTreeMap<Uuid, Grants>,
}

#[derive(Deserialize)]
struct Grants {
    assistant: Option<String>,
    mcp: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    id: Uuid,
    title: String,
    text: String,
    kind: String,
    category: Option<String>,
    status: Option<String>,
    author: Option<Uuid>,
    visibility: String,
}

fn load(folder: &Path) -> StorageResult<Notebook> {
    let file = match std::fs::File::open(folder.join("Notebook.json")) {
        Ok(f) => Some(f),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    Ok(file
        .map(|f| serde_json::from_reader(io::BufReader::new(f)))
        .transpose()?
        .unwrap_or_default())
}

fn duplicate_ids(items: &[Entry]) -> std::collections::HashSet<Uuid> {
    let mut seen = std::collections::HashSet::new();
    items
        .iter()
        .filter_map(|e| (!seen.insert(e.id)).then_some(e.id))
        .collect()
}

fn approved<'a>(
    item: &'a Entry,
    grants: &BTreeMap<Uuid, Grants>,
    external: bool,
) -> Option<(&'a str, &'a str, String)> {
    if item.id.is_nil() || item.author.is_some() || item.visibility != "private" {
        return None;
    }
    let access = grants.get(&item.id)?;
    let grant = if external {
        access.mcp.as_ref()?
    } else {
        access.assistant.as_ref()?
    };
    let (category, status) = match item.kind.as_str() {
        "knowledge" => (
            item.category.as_deref().unwrap_or("Lore"),
            item.status.as_deref().unwrap_or("unverified"),
        ),
        "note" | "handout" => ("", ""),
        _ => return None,
    };
    let version = crate::assistant::material_revision(
        item.id,
        &item.kind,
        &item.title,
        &item.text,
        category,
        status,
    );
    (grant == &version).then_some((category, status, version))
}

// A local question has a small shared result budget. Leave room for a
// follow-on read and its citation after a search. Count encoded bytes, since
// quotes and Markdown line breaks grow during serialisation.
const LOCAL_SEARCH_BYTES: usize = 1000;
const LOCAL_READ_BYTES: usize = super::super::LOCAL_TOOL_BYTES - LOCAL_SEARCH_BYTES;

// Page only the text represented by the current grant. Pin the continuation
// to this exact body even if the author edits and re-approves between reads.
pub(super) fn read(registry: &Registry<'_>, args: &Value) -> StorageResult<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        id: Uuid,
        cursor: Option<String>,
    }
    let request: Request = serde_json::from_value(args.clone())?;
    let data = load(registry.folder)?;
    let missing = || invalid("Approved entry unavailable or changed.");
    let mut matching = data.items.iter().filter(|item| item.id == request.id);
    let item = matching.next().ok_or_else(missing)?;
    if matching.next().is_some() {
        return Err(missing());
    }
    let (category, status, revision) =
        approved(item, &data.tool_access, registry.external).ok_or_else(missing)?;
    let start = if let Some(cursor) = request.cursor {
        let (version, offset) = cursor.split_once('.').ok_or_else(missing)?;
        if version != revision {
            return Err(missing());
        }
        offset
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0 && n < item.text.len() && item.text.is_char_boundary(n))
            .ok_or_else(missing)?
    } else {
        0
    };
    let size = if registry.local { 650 } else { 4000 };
    let mut end = item
        .text
        .floor_char_boundary(start.saturating_add(size).min(item.text.len()));
    loop {
        let next = (end < item.text.len()).then(|| format!("{revision}.{end}"));
        let page = json!({"id":item.id,"title":item.title,"kind":item.kind,"category":category,"status":status,
            "text":&item.text[start..end],"revision":revision,"nextCursor":next});
        if !registry.local || page.to_string().len() <= LOCAL_READ_BYTES {
            return Ok(page);
        }
        end = item.text.floor_char_boundary(start + (end - start) / 2);
        if end == start {
            return Err(invalid("The material title exceeds the local tool budget."));
        }
    }
}

pub(super) const STATUSES: [&str; 5] = [
    "unverified",
    "theory",
    "statement",
    "contradiction",
    "confirmed",
];
pub(super) const KINDS: [&str; 3] = ["note", "handout", "knowledge"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    kind: Option<String>,
    category: Option<String>,
    status: Option<String>,
    concept: Option<String>,
    offset: Option<usize>,
}

impl Search {
    fn concept_filter(&self) -> StorageResult<Option<crate::search::Query>> {
        let Some(name) = &self.concept else {
            return Ok(None);
        };
        // Only schema names can enter the query grammar. The ordinary query
        // remains literal, even when it contains a colon or Boolean syntax.
        if !crate::search::CONCEPTS.iter().any(|group| group[0] == name) {
            return Err(invalid("Choose a listed concept."));
        }
        crate::search::Query::compile(&format!("concept:{name}"))
            .map(Some)
            .map_err(|_| invalid("Unknown search concept."))
    }

    fn accepts(&self, kind: &str, category: &str, status: &str) -> bool {
        self.kind.as_deref().is_none_or(|v| v == kind)
            && self
                .category
                .as_deref()
                .is_none_or(|v| v.eq_ignore_ascii_case(category))
            && self.status.as_deref().is_none_or(|v| v == status)
    }
}

pub(super) fn search(registry: &Registry<'_>, args: &Value) -> StorageResult<Value> {
    let filters: Search = serde_json::from_value(args.clone())
        .map_err(|_| invalid("Check the material search parameters."))?;
    if filters.query.len() > 1024
        || filters
            .category
            .as_ref()
            .is_some_and(|v| v.trim().is_empty() || v.len() > 128)
        || filters.kind.as_deref().is_some_and(|v| !KINDS.contains(&v))
        || filters
            .status
            .as_deref()
            .is_some_and(|v| !STATUSES.contains(&v))
    {
        return Err(invalid("Check the material search parameters."));
    }
    let query = filters.query.trim().to_lowercase();
    let offset = filters.offset.unwrap_or_default();
    let concept = filters.concept_filter()?;
    let data = load(registry.folder)?;
    let limit = if registry.local { 3 } else { 15 };
    let mut entries = Vec::new();
    let mut remaining = offset;
    // Reserve the envelope and the largest possible nextOffset value.
    let mut bytes = json!({"entries":[],"nextOffset":usize::MAX})
        .to_string()
        .len();
    let duplicates = duplicate_ids(&data.items);
    for item in data.items {
        if duplicates.contains(&item.id) {
            continue;
        }
        let Some((category, status, _)) = approved(&item, &data.tool_access, registry.external)
        else {
            continue;
        };
        if !filters.accepts(&item.kind, category, status)
            || ![&item.title[..], &item.text, category, status]
                .iter()
                .any(|s| s.to_lowercase().contains(&query))
        {
            continue;
        }
        let mut focus = query.as_str();
        if let Some(filter) = &concept {
            if let Some((_, range)) = filter.concept_cue(&item.text) {
                focus = &item.text[range];
            } else if filter.concept_cue(&item.title).is_none() {
                continue;
            }
        }
        if remaining > 0 {
            remaining -= 1;
            continue;
        }
        if entries.len() == limit {
            return Ok(json!({"entries":entries,"nextOffset":offset+limit}));
        }
        let focus = focus.to_lowercase();
        let mut cap = if registry.local { 200 } else { 4000 };
        let mut result;
        loop {
            let excerpt = excerpt(&item.text, &focus, cap);
            result = json!({"id":item.id,"kind":item.kind,"title":item.title,"category":category,"status":status,
                "excerpt":excerpt,"truncated":excerpt.len()!=item.text.len()});
            if !registry.local {
                break;
            }
            let encoded = result.to_string().len() + 1;
            if bytes + encoded <= LOCAL_SEARCH_BYTES {
                bytes += encoded;
                break;
            }
            if !entries.is_empty() {
                return Ok(json!({"entries":entries,"nextOffset":offset+entries.len()}));
            }
            if cap == 0 {
                return Err(invalid("The material title exceeds the local tool budget."));
            }
            cap /= 2;
        }
        entries.push(result);
    }
    Ok(json!({"entries":entries,"nextOffset":null}))
}

fn excerpt<'a>(text: &'a str, query: &str, cap: usize) -> &'a str {
    if text.len() <= cap {
        return text;
    }
    let lower = text.to_lowercase();
    let index = lower.find(query).unwrap_or_default();
    // Case conversion can expand one character to several. Map a match in
    // the folded text back to the byte index in the original UTF-8 body.
    let index = if index == 0 || text.is_ascii() {
        index
    } else {
        let mut remaining = index;
        text.char_indices()
            .find_map(|(byte, c)| {
                let folded = c.to_lowercase().map(char::len_utf8).sum::<usize>();
                if remaining < folded {
                    Some(byte)
                } else {
                    remaining -= folded;
                    None
                }
            })
            .unwrap_or(0)
    };
    let start = text.floor_char_boundary(index.saturating_sub(cap / 4));
    &text[start..text.floor_char_boundary((start + cap).min(text.len()))]
}

use std::sync::Mutex;

// Match transcript proposals: volatile, no background writes. Bounded across
// all campaigns, with one proposal ID per review and no echo of other calls.
static QUEUE: Mutex<Vec<(std::path::PathBuf, MaterialProposal)>> = Mutex::new(Vec::new());

/// A suggested relationship between two individually authorised revisions.
#[derive(Clone, PartialEq, Eq, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct MaterialChange {
    /// Private entry to review.
    pub target: Uuid,
    /// Private entry supplying the evidence.
    pub evidence: Uuid,
    /// Exact excerpt from the target.
    #[serde(rename = "targetQuote")]
    pub target_quote: String,
    /// Exact excerpt from the evidence.
    #[serde(rename = "evidenceQuote")]
    pub evidence_quote: String,
    /// Proposed treatment of this evidence.
    pub action: MaterialAction,
    /// Untrusted explanation, or suggested text for an addition.
    pub reason: String,
}

/// An action requires explicit human review in the desktop editor.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum MaterialAction {
    /// Cross-reference the cited record.
    Link,
    /// Draft a distinct disputed claim without modifying either source.
    Contradiction,
    /// Suggest a paragraph with an evidence link.
    Append,
}

/// In-memory review request. The authorisation snapshots are local only.
#[derive(Clone, Debug)]
pub struct MaterialProposal {
    /// One-use review identity.
    pub id: Uuid,
    /// User-reviewable proposal.
    pub change: MaterialChange,
    /// Whether this came from MCP instead of the Assistant.
    pub external: bool,
    /// Target disclosure fingerprint.
    pub target_revision: String,
    /// Evidence disclosure fingerprint.
    pub evidence_revision: String,
}

impl MaterialProposal {
    /// Count pending changes by target in this campaign without returning quotes.
    pub fn counts(folder: &Path) -> BTreeMap<Uuid, usize> {
        let mut counts = BTreeMap::new();
        if let Ok(list) = QUEUE.lock() {
            for (_, proposal) in list.iter().filter(|(p, _)| p == folder) {
                *counts.entry(proposal.change.target).or_default() += 1;
            }
        }
        counts
    }

    /// Drop proposals referring to a deleted entry in this campaign.
    pub fn forget(folder: &Path, id: Uuid) {
        if let Ok(mut list) = QUEUE.lock() {
            list.retain(|(p, c)| p != folder || (c.change.target != id && c.change.evidence != id));
        }
    }

    /// Look up the first proposal for a private item in this campaign.
    pub fn first(folder: &Path, target: Uuid) -> Option<Self> {
        let list = QUEUE.lock().ok()?;
        list.iter()
            .find(|(p, c)| p == folder && c.change.target == target)
            .map(|(_, c)| c.clone())
    }

    /// Forget this request on rejection or after opening a reviewed draft.
    pub fn dismiss(&self, folder: &Path) {
        if let Ok(mut list) = QUEUE.lock() {
            list.retain(|(p, c)| p != folder || c.id != self.id);
        }
    }
}

pub(super) fn suggest(registry: &Registry<'_>, args: &Value) -> StorageResult<Value> {
    let change: MaterialChange = serde_json::from_value(args.clone())
        .map_err(|_| invalid("Invalid material suggestion."))?;
    let valid = |s: &str, limit| {
        !s.trim().is_empty()
            && s.len() <= limit
            && !s
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    };
    if change.target == change.evidence
        || !valid(&change.target_quote, 500)
        || !valid(&change.evidence_quote, 500)
        || !valid(&change.reason, 1500)
    {
        return Err(invalid(
            "Use two distinct entries, brief quotes and a reason.",
        ));
    }
    let data = load(registry.folder)?;
    let duplicates = duplicate_ids(&data.items);
    if duplicates.contains(&change.target) || duplicates.contains(&change.evidence) {
        return Err(invalid("Both approved excerpts are required."));
    }
    let revision = |id, quote: &str| {
        data.items
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| {
                approved(e, &data.tool_access, registry.external).filter(|_| e.text.contains(quote))
            })
            .map(|(_, _, hash)| hash)
            .ok_or_else(|| invalid("Both approved excerpts are required."))
    };
    let proposal = MaterialProposal {
        id: Uuid::new_v4(),
        external: registry.external,
        target_revision: revision(change.target, &change.target_quote)?,
        evidence_revision: revision(change.evidence, &change.evidence_quote)?,
        change,
    };
    let mut list = QUEUE.lock().map_err(|_| invalid("Review unavailable."))?;
    if list.len() >= 128 {
        return Err(invalid("Review pending changes first."));
    }
    if !list.iter().any(|(folder, p)| {
        folder == registry.folder
            && p.external == proposal.external
            && p.change == proposal.change
            && p.target_revision == proposal.target_revision
            && p.evidence_revision == proposal.evidence_revision
    }) {
        list.push((registry.folder.into(), proposal));
    }
    Ok(json!({"pending":true,"review":"Open Tool access on the target entry."}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_changes_require_two_approved_revisions_and_exact_quotes() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path();
        let file = folder.join("Notebook.json");
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let entry = |id, text: &str| json!({"id":id,"kind":"note","title":"Note","text":text,"visibility":"private"});
        let grant =
            |id, text| crate::assistant::material_revision(id, "note", "Note", text, "", "");
        let mut book = json!({"items":[entry(a,"One light"),entry(b,"Two lights")],"tool_access":{
            a.to_string():{"mcp":grant(a,"One light")},b.to_string():{"assistant":grant(b,"Two lights")}}});
        let request = json!({"target":a,"evidence":b,"targetQuote":"One","evidenceQuote":"Two",
            "action":"contradiction","reason":"The counts differ."});
        let tool = "suggest_material_change";
        let registry = Registry::campaign(folder);
        let scoped = Registry::assistant(folder, &json!({"session":Uuid::new_v4()}))?;
        archive::write_json(&file, &book)?;
        assert!(registry.call(tool, &request).is_err());
        book["tool_access"][b.to_string()]["mcp"] = json!(grant(b, "Two lights"));
        archive::write_json(&file, &book)?;
        let original = std::fs::read(&file)?;
        assert!(scoped.call(tool, &request).is_err());
        assert!(Registry::assistant(folder, &json!({}))?
            .call(tool, &request)
            .is_err());
        for (key, value) in [
            ("targetQuote", json!("absent")),
            ("evidenceQuote", json!("")),
            ("evidence", json!(a)),
            ("action", json!("publish")),
            ("secret", json!("hidden")),
        ] {
            let mut invalid = request.clone();
            invalid[key] = value;
            assert!(registry.call(tool, &invalid).is_err());
        }
        for _ in 0..2 {
            assert_eq!(registry.call(tool, &request)?["pending"], true);
        }
        assert_eq!(std::fs::read(&file)?, original);
        assert_eq!(MaterialProposal::counts(folder).get(&a), Some(&1));
        assert!(MaterialProposal::counts(&folder.join("other")).is_empty());
        MaterialProposal::forget(&folder.join("other"), b);
        let item = MaterialProposal::first(folder, a).expect("queued");
        assert!(item.external);
        assert_eq!(item.change.action, MaterialAction::Contradiction);
        assert!(MaterialProposal::first(folder, b).is_none());
        item.dismiss(folder);
        assert!(MaterialProposal::first(folder, a).is_none());
        registry.call(tool, &request)?;
        MaterialProposal::forget(folder, b);
        assert!(MaterialProposal::counts(folder).is_empty());
        book["items"][1]["text"] = json!("Two lights revised");
        archive::write_json(&file, &book)?;
        assert!(registry.call(tool, &request).is_err());
        Ok(())
    }

    #[test]
    fn read_material_rechecks_each_page_and_never_exposes_private_metadata() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("Notebook.json");
        let id = Uuid::new_v4();
        let body = "🌊".repeat(1002);
        let book = |body: &str| {
            let grant = crate::assistant::material_revision(id, "handout", "Harbour", body, "", "");
            json!({"items":[{"id":id,"kind":"handout","title":"Harbour","text":body,"visibility":"private","secrets":["hidden"],"tags":["hidden"],"links":["hidden"],"sources":["hidden"]}],"tool_access":{id.to_string():{"mcp":grant}}})
        };
        archive::write_json(&path, &book(&body))?;
        let ext = Registry::campaign(tmp.path());
        let ask = Registry::assistant(tmp.path(), &json!({}))?;
        let one = Registry::assistant(tmp.path(), &json!({"session":Uuid::new_v4()}))?;
        let tool = "read_material";
        let args = json!({"id":id});
        assert!(!one.definitions().iter().any(|d| d["name"] == tool));
        assert!(one.call(tool, &args).is_err() && ask.call(tool, &args).is_err());
        let first = ext.call(tool, &args)?;
        assert!(!first.to_string().contains("hidden"));
        let next = json!({"id":id,"cursor":first["nextCursor"]});
        let last = ext.call(tool, &next)?;
        assert!(last["nextCursor"].is_null());
        assert_eq!(
            format!(
                "{}{}",
                first["text"].as_str().expect("text"),
                last["text"].as_str().expect("text")
            ),
            body
        );
        archive::write_json(&path, &book(&(body.clone() + "!")))?;
        assert!(ext.call(tool, &next).is_err());
        assert!(ext.call(tool, &args).is_ok());
        let mut revoked = book(&body);
        revoked["tool_access"] = json!({});
        archive::write_json(&path, &revoked)?;
        assert!(ext.call(tool, &next).is_err());
        Ok(())
    }

    #[test]
    fn local_search_and_cited_read_fit_one_question_and_page_without_skips() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let mut book = json!({"items":[],"tool_access":{}});
        let body = format!("{} pier {}", "İ".repeat(2000), "\n".repeat(2000));
        let title = "A".repeat(240);
        let mut ids = vec![];
        for _ in 0..5 {
            let id = Uuid::new_v4();
            ids.push(id);
            book["items"].as_array_mut().expect("array").push(
                json!({"id":id,"title":title,"text":body,"kind":"note","visibility":"private"}),
            );
            book["tool_access"][id.to_string()] = json!({"assistant":crate::assistant::material_revision(id,"note",&title,&body,"","")});
        }
        archive::write_json(&root.path().join("Notebook.json"), &book)?;
        let registry = Registry::assistant(root.path(), &json!({"provider":"ollama"}))?;
        let mut found = vec![];
        let mut offset = json!(0);
        loop {
            let result =
                registry.call("search_materials", &json!({"query":"PIER","offset":offset}))?;
            for entry in result["entries"].as_array().expect("entries") {
                assert!(entry["excerpt"].as_str().expect("text").contains("pier"));
                let id = entry["id"].clone();
                found.push(serde_json::from_value::<Uuid>(id.clone())?);
                let page = registry.call("read_material", &json!({"id":id}))?;
                assert!(
                    result.to_string().len() + page.to_string().len()
                        <= crate::assistant::LOCAL_TOOL_BYTES
                );
                assert!(page["nextCursor"].is_string());
            }
            offset = result["nextOffset"].clone();
            if offset.is_null() {
                break;
            }
            assert_eq!(offset, found.len());
            assert!(found.len() < ids.len());
        }
        assert_eq!(found, ids);
        Ok(())
    }

    #[test]
    fn filters_apply_only_to_authorised_claim_fields_and_keep_the_visible_cue() -> StorageResult<()>
    {
        let root = tempfile::tempdir()?;
        let path = root.path().join("Notebook.json");
        let body = format!("{} We SET SAIL today.", "İ".repeat(4000));
        let id = Uuid::new_v4();
        let grant = crate::assistant::material_revision(
            id,
            "knowledge",
            "Beacon",
            &body,
            "Event",
            "theory",
        );
        let mut book = json!({
            "items":[{"id":id,"kind":"knowledge","title":"Beacon","text":body,
                "category":"Event","status":"theory","visibility":"private",
                "secrets":[{"text":"ambush"}],"tags":["combat"]}],
            "tool_access":{id.to_string():{"assistant":grant,"mcp":grant}}
        });
        archive::write_json(&path, &book)?;
        let input = json!({"query":"beacon", "kind":"knowledge", "category":"event", "status":"theory", "concept":"travel"});
        for registry in [
            Registry::assistant(root.path(), &json!({"provider":"ollama"}))?,
            Registry::campaign(root.path()),
        ] {
            let result = registry.call("search_materials", &input)?;
            assert_eq!(result["entries"][0]["id"], id.to_string());
            assert!(result["entries"][0]["excerpt"]
                .as_str()
                .expect("excerpt")
                .contains("SET SAIL"));
            for (field, value) in [
                ("query", "Beacon OR theory"),
                ("kind", "note"),
                ("category", "Lore"),
                ("status", "confirmed"),
                ("concept", "danger"),
                ("concept", "combat"),
            ] {
                let mut args = input.clone();
                args[field] = json!(value);
                assert_eq!(
                    registry.call("search_materials", &args)?["entries"],
                    json!([])
                );
            }
            for (field, value) in [
                ("concept", "travel OR danger"),
                ("status", "false"),
                ("kind", "draft"),
                ("category", ""),
            ] {
                let mut args = input.clone();
                args[field] = json!(value);
                assert!(registry.call("search_materials", &args).is_err());
            }
        }
        book["items"][0]["status"] = json!("confirmed");
        archive::write_json(&path, &book)?;
        let args = json!({"query":"", "status":"confirmed","concept":"travel"});
        assert_eq!(
            Registry::campaign(root.path()).call("search_materials", &args)?["entries"],
            json!([])
        );
        Ok(())
    }

    #[test]
    fn disclosures_are_opt_in_per_revision_and_client() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("Notebook.json");
        let id = Uuid::new_v4();
        let grant = crate::assistant::material_revision(
            id,
            "knowledge",
            "Dawn",
            "Visible",
            "Event",
            "theory",
        );
        let mut book = json!({"items":[{"id":id,"kind":"knowledge","title":"Dawn","text":"Visible","category":"Event","status":"theory","visibility":"private","secrets":[{"text":"REDACTED"}],"tags":["REDACTED"],"png":"REDACTED"}],"drafts":[{"text":"REDACTED"}],"discussions":{"other":"REDACTED"}});
        let input = json!({"query":"dawn"});
        let ask = Registry::assistant(tmp.path(), &json!({}))?;
        let ext = Registry::campaign(tmp.path());
        let search = |r: &Registry<'_>| r.call("search_materials", &input);
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ask)?["entries"], json!([]));
        book["tool_access"] = json!({id.to_string():{"assistant":grant}});
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ext)?["entries"], json!([]));
        let result = search(&ask)?;
        assert_eq!(result["entries"][0]["excerpt"], "Visible");
        assert!(!result.to_string().contains("REDACTED"));
        let limited = Registry::assistant(tmp.path(), &json!({"session":Uuid::new_v4()}))?;
        assert!(search(&limited).is_err());
        assert!(!limited
            .definitions()
            .iter()
            .any(|d| d["name"] == "search_materials"));
        book["tool_access"] = json!({id.to_string():{"mcp":grant}});
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ask)?["entries"], json!([]));
        assert_eq!(search(&ext)?["entries"][0]["status"], "theory");
        book["items"][0]["text"] = json!("Changed");
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ext)?["entries"], json!([]));
        Ok(())
    }
}
