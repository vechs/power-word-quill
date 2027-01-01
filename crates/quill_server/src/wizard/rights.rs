//! Public game-content notices are distinct from user-selected evidence.
//! Decisions come exclusively from the operator's reviewed catalogue.
use super::*;

pub(super) type Catalogue = fn() -> Option<Arc<templates::Index>>;

pub(super) fn valid(
    system: &str,
    source: &Value,
    key: &str,
    revision: &str,
    registry: Option<&std::collections::HashMap<String, String>>,
) -> bool {
    let text = match registry {
        Some(entries) => source["notice_id"]
            .as_str()
            .and_then(|k| entries.get(k))
            .map(String::as_str),
        None => source["notice"].as_str(),
    };
    let Some(notice) = text else {
        return false;
    };
    key.len() == 64
        && key.bytes().all(|c| c.is_ascii_hexdigit())
        && source["id"] == key
        && source["revision"] == revision
        && !revision.is_empty()
        && source["system"] == system
        && source["publication"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 640 && !s.contains(['\n', '\r', '<', '>']))
        && source["ai"].is_boolean()
        && source["export"].is_boolean()
        && source.as_object().is_some_and(|o| o.len() == 8)
        && notice.len() <= if registry.is_some() { 131072 } else { 21000 }
        && !notice.contains('\0')
        && match source["license"].as_str() {
            Some("ORC") => {
                notice.contains("TX 9-307-067")
                    && notice.contains("Attribution Notice")
                    && (notice.contains("Reserved Material")
                        || notice.contains("RESERVED MATERIAL"))
            }
            Some("OGL") => {
                notice.contains("OPEN GAME LICENSE Version 1.0a")
                    && notice.contains("15. COPYRIGHT NOTICE")
                    && notice.contains("Open Game Content")
            }
            _ => false,
        }
}

pub(super) async fn merge(
    catalogue: Option<Catalogue>,
    existing: Value,
    keys: &[String],
) -> ApiResult<Value> {
    let Value::Array(mut rows) = existing else {
        return Err(INVALID);
    };
    if keys.len() > 32 {
        return Err(INVALID);
    }
    if keys.iter().all(|key| rows.iter().any(|r| r["id"] == *key)) {
        return Ok(Value::Array(rows));
    }
    let index = tokio::task::spawn_blocking(catalogue.ok_or(INVALID)?)
        .await
        .map_err(|_| INVALID)?
        .ok_or(STALE)?;
    for key in keys {
        if rows.iter().any(|r| r["id"] == *key) {
            continue;
        }
        let row = index.sources.get(key).ok_or(STALE)?;
        add(&mut rows, row)?;
    }
    Ok(Value::Array(rows))
}

// Only server-projected publication records may enter this union.
pub(crate) fn add(rows: &mut Vec<Value>, row: &Value) -> ApiResult<()> {
    if rows.iter().any(|r| r["id"] == row["id"]) {
        return Ok(());
    }
    if rows.len() >= 32
        || rows
            .first()
            .is_some_and(|r| r["license"] != row["license"] || r["system"] != row["system"])
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Use a separate creation for material under a different game license.",
        ));
    }
    rows.push(row.clone());
    if serde_json::to_vec(&rows).map_err(|_| INVALID)?.len() > 24000 {
        return Err(INVALID);
    }
    Ok(())
}

pub(super) fn export(rows: &Value) -> ApiResult<()> {
    if rows
        .as_array()
        .is_none_or(|a| a.iter().any(|r| r["export"] != true))
    {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "The source review does not permit this export.",
        ));
    }
    Ok(())
}

pub(super) fn verified(id: &str, body: &str) -> bool {
    use sha2::{Digest, Sha256};
    !body.is_empty()
        && body.len() <= 131072
        && Sha256::digest(body.as_bytes())
            .iter()
            .fold(String::with_capacity(64), |mut hex, b| {
                use std::fmt::Write as _;
                write!(&mut hex, "{b:02x}").expect("writing to String");
                hex
            })
            == id
}

fn keys<'a>(sources: impl Iterator<Item = &'a Value>) -> Vec<String> {
    sources
        .flat_map(|v| v.as_array().into_iter().flatten())
        .filter_map(|v| v["notice_id"].as_str().map(str::to_owned))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

// Retain public notices independently of catalogue rotation. A stale search
// must never attach a different notice after an atomic catalogue change.
pub(crate) async fn register(tx: &mut auth::Tx, sources: &Value) -> ApiResult<()> {
    let ids = keys(std::iter::once(sources));
    if ids.is_empty() {
        return Ok(());
    }
    let missing: Vec<String> = sqlx::query_scalar(
        "SELECT unnest($1::text[]) EXCEPT SELECT id FROM game_notices ORDER BY 1",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    if missing.is_empty() {
        return Ok(());
    }
    let system = sources[0]["system"].as_str().ok_or(INVALID)?;
    let get = ruleset(system)?.catalogue.ok_or(INVALID)?;
    let index = tokio::task::spawn_blocking(get)
        .await
        .map_err(|_| INVALID)?
        .ok_or(STALE)?;
    for id in missing {
        let text = index.notices.get(&id).ok_or(STALE)?;
        sqlx::query("INSERT INTO game_notices(id,body) VALUES($1,$2) ON CONFLICT DO NOTHING")
            .bind(id)
            .bind(text)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

pub(super) async fn resolve<'a>(
    tx: &mut auth::Tx,
    sources: impl Iterator<Item = &'a Value>,
) -> ApiResult<Value> {
    let ids = keys(sources);
    if ids.is_empty() {
        return Ok(json!({}));
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id,body FROM game_notices WHERE id=ANY($1)")
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await?;
    if rows.len() != ids.len() {
        return Err(STALE);
    }
    Ok(json!(
        rows.into_iter()
            .collect::<std::collections::BTreeMap<_, _>>()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_boundaries() {
        let key = "a".repeat(64);
        let source = json!({"id":key,"system":"pf2e","revision":"test","license":"OGL","publication":"Sample","notice":"OPEN GAME LICENSE Version 1.0a Open Game Content 15. COPYRIGHT NOTICE","export":false,"ai":false});
        assert!(valid("pf2e", &source, &key, "test", None));
        assert!(!valid("dnd5e", &source, &key, "test", None));
        assert!(ruleset("dnd5e").is_ok_and(|s| s.catalogue.is_none()));
        let mut held = vec![];
        assert!(add(&mut held, &source).is_ok());
        assert!(add(&mut held, &source).is_ok());
        assert_eq!(held.len(), 1);
        assert!(export(&json!(held)).is_err());
        let mut other = source;
        other["id"] = json!("b".repeat(64));
        other["license"] = json!("ORC");
        assert!(add(&mut held, &other).is_err());
    }
}
