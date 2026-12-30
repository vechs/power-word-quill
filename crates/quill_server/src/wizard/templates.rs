//! Optional operator-selected content. Never fetch from a GM-supplied URL.
//! Atomic index replacement avoids recompilation and parsing on every query.
use super::*;
use std::{io::Read, sync::Mutex, time::SystemTime};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filter {
    kind: String,
    q: String,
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
    let rows = search(&filter.kind, &filter.q).await?;
    tx.commit().await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct Index {
    system: String,
    revision: String,
    entries: Vec<Value>,
}
struct Cached {
    stamp: (SystemTime, u64),
    index: Arc<Index>,
}
static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
const MAX: u64 = 16 * 1024 * 1024;

fn read_index() -> Option<Arc<Index>> {
    let path = env::var_os("PWQ_PF2E_CACHE")?;
    let mut cache = CACHE.lock().ok()?;
    let file = std::fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX {
        return None;
    }
    let stamp = (metadata.modified().ok()?, metadata.len());
    if let Some(old) = cache.as_ref().filter(|v| v.stamp == stamp) {
        return Some(Arc::clone(&old.index));
    }
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX {
        return None;
    }
    let index: Index = serde_json::from_slice(&bytes).ok()?;
    if index.system != "pf2e" || index.entries.len() > 40000 || index.revision.len() > 100 {
        return None;
    }
    let index = Arc::new(index);
    *cache = Some(Cached {
        stamp,
        index: Arc::clone(&index),
    });
    Some(index)
}
fn project(index: &Index, kind: &str, query: &str) -> Value {
    let mut templates = vec![];
    for row in &index.entries {
        let (Some(pack), Some(title)) = (row["pack"].as_str(), row["title"].as_str()) else {
            continue;
        };
        if !pack.starts_with("pf2e.")
            || pack.len() > 150
            || title.len() > 320
            || !title.to_lowercase().contains(query)
        {
            continue;
        }
        if kind == "reference" && row["kind"] == "reference" {
            if let Some(summary) = row["summary"].as_str().filter(|s| s.len() <= 1280) {
                templates.push(json!({"title":title,"pack":pack,"summary":summary}));
            }
        } else {
            let source = &row["draft"];
            if source["system"] != "pf2e" || validate_draft(source).is_err() {
                continue;
            }
            let draft = if kind == "encounter" && source["kind"] == "monster" {
                let level = source["level"].as_i64().unwrap_or(1);
                json!({"system":"pf2e","kind":"encounter","name":title,"description":"","party_size":4,"party_level":level.clamp(1,20),"creatures":[{"name":title,"level":level,"count":2}]})
            } else if source["kind"] == kind {
                source.clone()
            } else {
                continue;
            };
            if validate_draft(&draft).is_ok() {
                templates.push(json!({"title":title,"pack":pack,"draft":draft}));
            }
        }
        if templates.len() == 20 {
            break;
        }
    }
    json!({"templates":templates,"revision":index.revision})
}
pub(crate) async fn search(kind: &str, q: &str) -> ApiResult<Value> {
    if q.chars().count() > 80 || !matches!(kind, "item" | "monster" | "encounter" | "reference") {
        return Err(INVALID);
    }
    let kind = kind.to_owned();
    let query = q.trim().to_lowercase();
    tokio::task::spawn_blocking(move || {
        read_index().map_or_else(|| json!({"templates":[]}), |i| project(&i, &kind, &query))
    })
    .await
    .map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inert_projection() {
        let mut draft = json!({"system":"pf2e","kind":"item","name":"Lens","level":1,"description":"","bulk":"L","price_gp":5,"rarity":"common"});
        let valid = json!({"pack":"pf2e.equipment","title":"Lens","draft":draft,"art":"hidden"});
        draft["script"] = json!("invalid");
        let index = Index {
            revision: "r1".into(),
            system: "pf2e".into(),
            entries: vec![
                valid,
                json!({"pack":"pf2e.equipment","title":"Lens","draft":draft}),
            ],
        };
        let result = project(&index, "item", "ens");
        assert_eq!(result["templates"].as_array().expect("array").len(), 1);
        assert!(!result.to_string().contains("hidden"));
        assert_eq!(project(&index, "item", "nope")["templates"], json!([]));
    }
}
