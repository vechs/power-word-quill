//! Optional operator-selected content. Never fetch from a GM-supplied URL.
//! Atomic index replacement avoids recompilation and parsing on every query.
use super::*;
use std::{io::Read, sync::Mutex, time::SystemTime};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filter {
    kind: String,
    q: String,
    page: usize,
    remaster: Option<bool>,
}

pub(super) async fn list(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Query(filter): Query<Filter>,
) -> ApiResult<Json<Value>> {
    let (mut tx, _) = design(&state.pool, &user, wid, cid).await?;
    if current(&mut tx, wid, cid).await?.0 != "pf2e" {
        return Err(STALE);
    }
    let rows = search(&filter.kind, &filter.q, filter.page, filter.remaster, false).await?;
    tx.commit().await?;
    Ok(Json(rows))
}

pub(super) async fn choices(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Query(filter): Query<Filter>,
) -> ApiResult<Json<Value>> {
    let (mut tx, _) = design(&state.pool, &user, wid, cid).await?;
    if current(&mut tx, wid, cid).await?.0 != "pf2e" {
        return Err(STALE);
    }
    if filter.page != 0 || filter.remaster.is_some() {
        return Err(INVALID);
    }
    let data = lookup(&filter.kind, &filter.q, false).await?;
    tx.commit().await?;
    Ok(Json(data))
}

fn choice(kind: &str, row: &Value) -> bool {
    if matches!(kind, "traits" | "languages") {
        return row.as_str().is_some_and(|s| pf2e::plain(s, false));
    }
    let Some(fields) = row.as_object() else {
        return false;
    };
    if !row["name"].as_str().is_some_and(|s| pf2e::plain(s, false)) {
        return false;
    }
    if kind == "attacks" {
        return pf2e::valid_attack(row);
    }
    fields.iter().all(|(k, v)| match k.as_str() {
        "name" => true,
        "kind" if kind == "skills" => v == "lore",
        "frequency" if kind == "actions" => {
            pf2e::mechanics::Frequency::deserialize(v).is_ok_and(|f| f.valid())
        }
        "cost" if kind == "actions" => pf2e::valid_action_cost(v),
        "rules" if kind != "skills" => pf2e::validate_rules(v),
        _ => false,
    })
}
pub(crate) async fn lookup(kind: &str, q: &str, ai: bool) -> ApiResult<Value> {
    if !matches!(
        kind,
        "actions"
            | "passives"
            | "effects"
            | "items"
            | "skills"
            | "attacks"
            | "traits"
            | "languages"
    ) || q.chars().count() > 80
    {
        return Err(INVALID);
    }
    let kind = kind.to_owned();
    let query = q.trim().to_lowercase();
    tokio::task::spawn_blocking(move || {
        let index = read_index();
        let rows = index
            .as_ref()
            .and_then(|i| i.choices.get(&kind))
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let source = index.as_ref()?.source(entry, ai)?;
                Some((&entry["value"], source))
            })
            .filter(|(row, _)| {
                row.as_str()
                    .or_else(|| row["name"].as_str())
                    .is_some_and(|s| s.to_lowercase().contains(&query))
                    && choice(&kind, row)
            })
            .take(20)
            .collect::<Vec<_>>();
        let mut data = json!({"choices":{(kind):rows.iter().map(|(v,_)| v).collect::<Vec<_>>() }});
        data["choice_sources"] = json!(
            rows.iter()
                .map(|(_, source)| json!({"game_sources":[source]}))
                .collect::<Vec<_>>()
        );
        data
    })
    .await
    .map_err(|_| INVALID)
}

#[derive(Deserialize, Default)]
pub(super) struct Index {
    #[serde(default)]
    pub(super) notices: std::collections::HashMap<String, String>,
    #[serde(default)]
    game_review: Value,
    format: usize,
    projection: String,
    pub(super) sources: std::collections::HashMap<String, Value>,
    system: String,
    revision: String,
    entries: Vec<Value>,
    #[serde(default)]
    choices: std::collections::HashMap<String, Vec<Value>>,
}
#[derive(PartialEq)]
struct Stamp {
    path: std::path::PathBuf,
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(not(unix))]
    created: Option<SystemTime>,
}

impl Stamp {
    fn current(path: &std::path::Path, meta: &std::fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        if !meta.is_file() || meta.len() > MAX {
            return None;
        }
        Some(Self {
            path: path.to_owned(),
            modified: meta.modified().ok()?,
            len: meta.len(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
            #[cfg(not(unix))]
            created: meta.created().ok(),
        })
    }
}

struct Cached {
    stamp: Stamp,
    index: std::sync::OnceLock<Option<Arc<Index>>>,
}
static CACHE: Mutex<Option<Arc<Cached>>> = Mutex::new(None);
// v14 NPC public notes and embedded text increase the source index beyond 32 MiB.
const MAX: u64 = 48 * 1024 * 1024;

// Reject incompatible fields even if an older generator or manual edit
// labels its output as a mechanics-only catalogue.
fn mechanics_only(value: &Value) -> bool {
    match value {
        Value::Array(rows) => rows.iter().all(mechanics_only),
        Value::Object(fields) => fields.iter().all(|(key, v)| match key.as_str() {
            "preserved" | "template_origin" => false,
            "description" => v == "",
            _ => mechanics_only(v),
        }),
        _ => true,
    }
}

pub(super) fn read_index() -> Option<Arc<Index>> {
    let path = env::var_os("PWQ_PF2E_CACHE")?;
    load(std::path::Path::new(&path), &CACHE)
}

fn load(path: &std::path::Path, cache: &Mutex<Option<Arc<Cached>>>) -> Option<Arc<Index>> {
    let file = std::fs::File::open(path).ok()?;
    let stamp = Stamp::current(path, &file.metadata().ok()?)?;
    // Single flight per revision. A replacement never waits for an old parse.
    let entry = {
        let mut slot = cache.lock().ok()?;
        if let Some(hit) = slot.as_ref().filter(|old| old.stamp == stamp) {
            Arc::clone(hit)
        } else {
            let next = Arc::new(Cached {
                stamp,
                index: std::sync::OnceLock::new(),
            });
            let previous = slot.replace(Arc::clone(&next));
            drop(slot);
            drop(previous);
            next
        }
    };
    let index = entry.index.get_or_init(|| parse(file));
    if index.is_none() {
        // A transient read error must not permanently disable this revision.
        let mut slot = cache.lock().ok()?;
        if slot.as_ref().is_some_and(|v| Arc::ptr_eq(v, &entry)) {
            *slot = None;
        }
        return None;
    }
    if entry.stamp != Stamp::current(path, &std::fs::metadata(path).ok()?)? {
        return None;
    }
    index.as_ref().map(Arc::clone)
}

fn parse(file: std::fs::File) -> Option<Arc<Index>> {
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX {
        return None;
    }
    let mut index: Index = serde_json::from_slice(&bytes).ok()?;
    if index.system != "pf2e" || index.entries.len() > 40000 || index.revision.len() > 100 {
        return None;
    }
    // Validate each inert source once per atomic cache change. A later page
    // must not deserialize every preceding monster and its components.
    let registry = match (index.format, index.projection.as_str()) {
        (6, "reviewed-content-v1") if index.notices.is_empty() => None,
        (7, "policy-mechanics-v1")
            if index.entries.iter().all(mechanics_only)
                && index.choices.values().flatten().all(mechanics_only)
                && index
                    .notices
                    .iter()
                    .all(|(id, body)| rights::verified(id, body)) =>
        {
            Some(&index.notices)
        }
        _ => return None,
    };
    if index
        .sources
        .iter()
        .any(|(id, s)| !rights::valid(&index.system, s, id, &index.revision, registry))
    {
        return None;
    }
    index.entries.retain(|row| {
        row["source"]
            .as_str()
            .and_then(|id| index.sources.get(id))
            .is_some_and(|s| {
                s["publication"] == row["publication"] && s["license"] == row["license"]
            })
    });
    index.retain_templates();
    Some(Arc::new(index))
}

// Only aggregate licence decisions and publication labels enter the local
// operator console. Do not expose source records, credits or filesystem paths.
pub(crate) fn review_queue() -> Value {
    let Some(index) = read_index() else {
        return json!({"status":"unavailable"});
    };
    if index.format != 7 {
        return json!({"status":"manual"});
    }
    let report = &index.game_review;
    let mut pending = Vec::new();
    for row in report["pending"]
        .as_array()
        .into_iter()
        .flatten()
        .take(2000)
    {
        let Some(title) = publication(row) else {
            continue;
        };
        let Some(license @ ("ORC" | "OGL" | "unknown")) = row["license"].as_str() else {
            continue;
        };
        for reason in [
            "publication",
            "notice",
            "credit",
            "reserved",
            "labels",
            "embedded",
            "metadata",
            "unique",
        ] {
            if let Some(n) = row["reasons"][reason].as_u64().filter(|n| *n > 0) {
                pending
                    .push(json!({"publication":title,"license":license,"reason":reason,"count":n}));
            }
        }
    }
    let mut counts = json!({});
    for name in ["new", "changed", "removed", "unchanged"] {
        counts[name] = json!(report["changes"][name].as_u64().unwrap_or_default());
    }
    json!({"status":"reviewed","pending":pending,"changes":counts,"approved":report["approved"].as_u64().unwrap_or_default()})
}
pub(crate) fn notices() -> Vec<Value> {
    let indexes = SYSTEMS
        .iter()
        .filter_map(|r| (r.catalogue?)())
        .collect::<Vec<_>>();
    let mut rows = Vec::new();
    for index in indexes {
        let mut grouped = std::collections::BTreeMap::new();
        for source in index.sources.values() {
            let id = source["notice_id"]
                .as_str()
                .unwrap_or_else(|| source["id"].as_str().unwrap_or_default());
            let text = index.notices.get(id).map_or_else(
                || source["notice"].as_str().unwrap_or_default(),
                String::as_str,
            );
            let row = grouped
                .entry(id)
                .or_insert_with(|| (source["license"].clone(), text, Vec::new()));
            row.2
                .push(source["publication"].as_str().unwrap_or_default());
        }
        for (_, (license, text, mut titles)) in grouped {
            titles.sort_unstable();
            titles.dedup();
            rows.push(json!({"name":format!("Game content · {}",titles.join(", ")),"license":license,"role":"","text":text}));
        }
    }
    rows.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    rows
}
impl Index {
    fn source(&self, row: &Value, ai: bool) -> Option<&Value> {
        self.sources
            .get(row["source"].as_str()?)
            .filter(|s| !ai || s["ai"] == true)
    }
    fn retain_templates(&mut self) {
        self.entries.retain(|row| {
            let pack = row["pack"].as_str().unwrap_or_default();
            pack.starts_with("pf2e.")
                && pack.len() <= 150
                && row["title"].as_str().is_some_and(|t| pf2e::plain(t, false))
                && if row["kind"] == "reference" {
                    row.get("draft").is_none()
                        && row["summary"].as_str().is_some_and(|s| s.len() <= 1280)
                } else {
                    pf2e::valid_template(&row["draft"])
                }
        });
    }
}

pub(super) const PAGE_SIZE: usize = 20;
// Source books may be longer than draft labels. Treat optional metadata
// from older caches or unknown editions as absent, never as Remaster.
fn publication(row: &Value) -> Option<&str> {
    row["publication"].as_str().filter(|s| {
        !s.is_empty()
            && s.trim() == *s
            && !s.contains(['\n', '\u{2028}', '\u{2029}'])
            && s.chars().count() <= 160
            && pf2e::plain(s, true)
    })
}

fn matches_template(row: &Value, kind: &str, query: &str, remaster_only: bool) -> bool {
    let source_kind = match kind {
        "reference" => &row["kind"],
        _ => &row["draft"]["kind"],
    };
    let target = if kind == "encounter" { "monster" } else { kind };
    source_kind == target
        && (!remaster_only || row["remaster"] == true)
        && (query.is_empty()
            || row["title"]
                .as_str()
                .is_some_and(|s| s.to_lowercase().contains(query)))
}

fn add_source(result: &mut Value, row: &Value) {
    if let Some(book) = publication(row) {
        result["publication"] = json!(book);
    }
    if let Some(remaster) = row["remaster"].as_bool() {
        result["remaster"] = json!(remaster);
    }
}

/// Offset may start midway through a pack page after authorised custom
/// results. Never clone whole NPCs, archived mechanics or source IDs here.
pub(super) async fn roster(
    query: &str,
    remaster: bool,
    offset: usize,
    limit: usize,
    ai: bool,
) -> ApiResult<Vec<Value>> {
    let query = query.to_lowercase();
    tokio::task::spawn_blocking(move || {
        let index = read_index();
        index
            .iter()
            .flat_map(|i| &i.entries)
            .filter(|row| index.as_ref().and_then(|i| i.source(row, ai)).is_some())
            .filter(|row| matches_template(row, "monster", &query, remaster))
            .skip(offset)
            .take(limit)
            .map(|row| {
                let mut item = json!({"scope":"index","pack":row["pack"],"name":row["title"]});
                add_source(&mut item, row);
                item["game_sources"] = json!([index.as_ref().and_then(|i| i.source(row, ai))]);
                monsters::add_level(&mut item, &row["draft"])?;
                Ok(item)
            })
            .collect()
    })
    .await
    .map_err(|_| INVALID)?
}

#[cfg(test)]
fn project(index: &Index, kind: &str, query: &str, page: usize, remaster_only: bool) -> Value {
    project_for(index, kind, query, page, remaster_only, false)
}
fn project_for(
    index: &Index,
    kind: &str,
    query: &str,
    page: usize,
    remaster_only: bool,
    ai: bool,
) -> Value {
    let mut matches = index
        .entries
        .iter()
        .filter(|row| !ai || index.source(row, true).is_some())
        .filter(|row| matches_template(row, kind, query, remaster_only))
        .skip(page * PAGE_SIZE);
    let mut templates = Vec::new();
    for row in matches.by_ref().take(PAGE_SIZE) {
        let title = &row["title"];
        let mut result = json!({"title": title, "pack": row["pack"]});
        if let Some(source) = index.source(row, ai) {
            result["game_sources"] = json!([source]);
        }
        let source = &row["draft"];
        if kind == "monster" {
            add_source(&mut result, row);
        }
        match kind {
            "reference" => result["summary"] = row["summary"].clone(),
            "encounter" => {
                let level = source["level"].as_i64().unwrap_or(1);
                result["draft"] = json!({"system":"pf2e","kind":"encounter","name":title,"description":"","party_size":4,"party_level":level.clamp(1,20),"creatures":[{"name":title,"level":level,"count":2}]});
            }
            _ => {
                result["draft"] = source.clone();
                if let Some(names) = row["omitted"].as_array() {
                    result["omitted"] = Value::Array(
                        names
                            .iter()
                            .filter(|v| v.as_str().is_some_and(|n| pf2e::plain(n, false)))
                            .take(16)
                            .cloned()
                            .collect(),
                    );
                }
            }
        }
        templates.push(result);
    }
    json!({"templates":templates,"revision":index.revision,"page":page,"more":matches.next().is_some()})
}
pub(crate) async fn search(
    kind: &str,
    q: &str,
    page: usize,
    remaster: Option<bool>,
    ai: bool,
) -> ApiResult<Value> {
    if page >= 40000 / PAGE_SIZE
        || (remaster.is_some() && kind != "monster")
        || q.chars().count() > 80
        || !matches!(kind, "item" | "monster" | "encounter" | "reference")
    {
        return Err(INVALID);
    }
    let kind = kind.to_owned();
    let query = q.trim().to_lowercase();
    tokio::task::spawn_blocking(move || {
        read_index().map_or_else(
            || json!({"templates":[]}),
            |i| project_for(&i, &kind, &query, page, remaster == Some(true), ai),
        )
    })
    .await
    .map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_with_equal_mtime_and_length_invalidates_the_catalogue() {
        let dir = tempfile::tempdir().expect("temporary index");
        let path = dir.path().join("index");
        let tmp = dir.path().join("new");
        let slot = Mutex::new(None);
        let install = |revision: &str| {
            let row = json!({"system":"pf2e","revision":revision,"entries":[],"sources":{},
                "format":6,"projection":"reviewed-content-v1"});
            std::fs::write(&tmp, row.to_string()).expect("write");
            std::fs::File::options()
                .write(true)
                .open(&tmp)
                .expect("open")
                .set_modified(
                    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000),
                )
                .expect("mtime");
            std::fs::rename(&tmp, &path).expect("publish");
        };
        install("a");
        let old = load(&path, &slot).expect("first");
        assert!(Arc::ptr_eq(&old, &load(&path, &slot).expect("reuse")));
        install("b");
        assert_eq!(load(&path, &slot).expect("second").revision, "b");
        std::fs::write(&path, "invalid").expect("damage");
        assert!(load(&path, &slot).is_none());
        install("c");
        assert_eq!(load(&path, &slot).expect("restored").revision, "c");
    }

    #[test]
    #[ignore = "requires a locally generated PWQ_PF2E_CACHE"]
    fn all_indexed_monsters_are_reachable() {
        let path = env::var_os("PWQ_PF2E_CACHE").expect("local v14 pack index");
        let original: Index =
            serde_json::from_reader(std::fs::File::open(path).expect("cache")).expect("index");
        let count = original
            .entries
            .iter()
            .filter(|row| row["draft"]["kind"] == "monster")
            .count();
        for (kind, rows) in &original.choices {
            for (i, row) in rows.iter().enumerate() {
                assert!(choice(kind, &row["value"]), "Rejected {kind} choice {i}");
            }
        }
        for row in &original.entries {
            if row["draft"]["kind"] == "monster" && row.get("publication").is_some() {
                assert!(publication(row).is_some(), "Rejected source book");
            }
        }
        let index = read_index().expect("loaded");
        if index.entries.len() != original.entries.len() {
            for (i, row) in original.entries.iter().enumerate() {
                if row["kind"] != "reference" && !pf2e::valid_template(&row["draft"]) {
                    eprintln!("Rejected template {i}");
                }
            }
            assert_eq!(index.entries.len(), original.entries.len());
        }
        assert!(count > 0);
        let mut total = 0;
        for page in 0..count.div_ceil(PAGE_SIZE) {
            let response = project(&index, "monster", "", page, false);
            total += response["templates"].as_array().expect("page").len();
        }
        assert_eq!(count, total);
        println!("Reached all {total} monsters");
    }

    #[test]
    fn remaster_filter_precedes_pagination_and_keeps_metadata_out_of_drafts() {
        let draft = json!({"system":"pf2e","kind":"monster","name":"Warden","description":"",
            "level":2,"hp":28,"ac":16,"fortitude":8,"reflex":5,"will":7,"perception":7,"speed":25});
        let mut entries = vec![
            json!({"pack":"pf2e.coast","title":"Warden unknown","draft":draft}),
            json!({"pack":"pf2e.coast","title":"Warden malformed","draft":draft,"publication":"<script>","remaster":"true"}),
            json!({"pack":"pf2e.coast","title":"Warden legacy","draft":draft,"publication":"Previous edition","remaster":false}),
            json!({"pack":"pf2e.coast","title":"Other","draft":draft,"remaster":true}),
        ];
        let book = "W".repeat(88);
        entries.extend((0..=PAGE_SIZE).map(|i|json!({"pack":"pf2e.coast","title":format!("Warden {i}"),"draft":draft,"publication":book,"remaster":true})));
        let mut index = Index {
            revision: "r1".into(),
            system: "pf2e".into(),
            choices: Default::default(),
            format: 6,
            notices: Default::default(),
            game_review: Value::Null,
            projection: String::new(),
            sources: Default::default(),
            entries,
        };
        index.retain_templates();
        let all = project(&index, "monster", "ward", 0, false);
        for i in [0, 1] {
            assert!(all["templates"][i].get("publication").is_none());
            assert!(all["templates"][i].get("remaster").is_none());
        }
        assert_eq!(all["templates"][2]["remaster"], false);
        let first = project(&index, "monster", "ward", 0, true);
        let last = project(&index, "monster", "ward", 1, true);
        assert_eq!(first["more"], true);
        assert_eq!(first["templates"][0]["title"], "Warden 0");
        assert_eq!(first["templates"][0]["publication"], book);
        assert_eq!(first["templates"][0]["draft"], draft);
        assert_eq!(last["more"], false);
        assert_eq!(last["templates"].as_array().expect("templates").len(), 1);
        assert_eq!(last["templates"][0]["title"], format!("Warden {PAGE_SIZE}"));
        assert_eq!(last["templates"][0]["remaster"], true);
    }

    #[test]
    fn inert_projection() {
        let mut draft = json!({"system":"pf2e","kind":"item","name":"Lens","level":1,"description":"","bulk":"L","price_gp":5,"rarity":"common"});
        let valid = json!({"pack":"pf2e.equipment","title":"Lens","draft":draft,"art":"hidden"});
        draft["script"] = json!("invalid");
        let mut index = Index {
            revision: "r1".into(),
            system: "pf2e".into(),
            choices: Default::default(),
            format: 6,
            notices: Default::default(),
            game_review: Value::Null,
            projection: String::new(),
            sources: Default::default(),
            entries: vec![
                valid,
                json!({"pack":"pf2e.equipment","title":"Lens","draft":draft}),
            ],
        };
        index.retain_templates();
        let result = project(&index, "item", "ens", 0, false);
        assert_eq!(result["templates"].as_array().expect("array").len(), 1);
        assert!(!result.to_string().contains("hidden"));
        assert_eq!(
            project(&index, "item", "nope", 0, false)["templates"],
            json!([])
        );
    }

    #[test]
    fn later_pages_keep_numeric_components_but_never_approve_incomplete_actions() {
        let draft = json!({"system":"pf2e","kind":"monster","name":"Warden","description":"","level":2,"hp":28,"ac":16,"fortitude":8,"reflex":5,"will":7,"perception":7,"speed":25,"strike":"Claw","attack":10,"damage":"1d6+3","damage_type":"slashing","traits":["beast"],"actions":[{"name":"Flare","cost":2,"description":""}]});
        let mut index = Index {
            revision: "r2".into(), system: "pf2e".into(), choices:Default::default(),format:6,notices:Default::default(),game_review:Value::Null,projection:String::new(),sources:Default::default(),
            entries:(0..21).map(|i|json!({"pack":"pf2e.coast","title":format!("Warden {i}"),"draft":draft,"omitted":["Flash","<script>"],"id":"private"})).collect(),
        };
        index.entries[0]["draft"]["actions"][0]["cost"] = json!(4);
        index.entries.push(index.entries[1].clone());
        index.retain_templates();
        let first = project(&index, "monster", "ward", 0, false);
        let last = project(&index, "monster", "ward", 1, false);
        assert_eq!(first["more"], true);
        assert_eq!(first["templates"][0]["title"], "Warden 1");
        assert_eq!(last["more"], false);
        assert_eq!(last["templates"].as_array().expect("last").len(), 1);
        assert_eq!(last["templates"][0]["omitted"], json!(["Flash"]));
        assert!(!last.to_string().contains("private"));
        assert_eq!(last["templates"][0]["draft"], draft);
        assert!(validate_draft(&draft).is_err());
        assert!(
            validate_draft(
                &project(&index, "encounter", "ward", 1, false)["templates"][0]["draft"]
            )
            .is_ok()
        );
    }
}
