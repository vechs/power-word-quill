//! Public game-content notices are distinct from user-selected evidence.
//! Decisions come exclusively from the operator's reviewed catalogue.
use super::*;

pub(super) fn valid(source: &Value, key: &str, revision: &str) -> bool {
    let Some(notice) = source["notice"].as_str() else {
        return false;
    };
    key.len() == 64
        && key.bytes().all(|c| c.is_ascii_hexdigit())
        && source["id"] == key
        && source["revision"] == revision
        && !revision.is_empty()
        && source["system"] == "pf2e"
        && source["publication"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 640 && !s.contains(['\n', '\r', '<', '>']))
        && source["ai"].is_boolean()
        && source["export"].is_boolean()
        && source.as_object().is_some_and(|o| o.len() == 8)
        && notice.len() <= 21000
        && !notice.contains('\0')
        && match source["license"].as_str() {
            Some("ORC") => {
                notice.contains("TX 9-307-067")
                    && notice.contains("Attribution Notice")
                    && notice.contains("Reserved Material")
            }
            Some("OGL") => {
                notice.contains("OPEN GAME LICENSE Version 1.0a")
                    && notice.contains("15. COPYRIGHT NOTICE")
                    && notice.contains("Open Game Content")
            }
            _ => false,
        }
}

pub(super) async fn merge(existing: Value, keys: Vec<String>) -> ApiResult<Value> {
    let Value::Array(mut rows) = existing else {
        return Err(INVALID);
    };
    if keys.len() > 32 {
        return Err(INVALID);
    }
    if keys.iter().all(|key| rows.iter().any(|r| r["id"] == *key)) {
        return Ok(Value::Array(rows));
    }
    let index = tokio::task::spawn_blocking(templates::read_index)
        .await
        .map_err(|_| INVALID)?
        .ok_or(STALE)?;
    for key in keys {
        if rows.iter().any(|r| r["id"] == key) {
            continue;
        }
        let row = index.sources.get(&key).ok_or(STALE)?;
        add(&mut rows, row)?;
    }
    Ok(Value::Array(rows))
}

// Only server-projected publication records may enter this union.
pub(crate) fn add(rows: &mut Vec<Value>, row: &Value) -> ApiResult<()> {
    if rows.iter().any(|r| r["id"] == row["id"]) {
        return Ok(());
    }
    if rows.len() >= 32 || rows.first().is_some_and(|r| r["license"] != row["license"]) {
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
