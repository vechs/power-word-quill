//! Secrets never enter a public text field. Filter before serializing, including
//! when the author lost their GM role. Related IDs have the same access boundary.
use super::*;
use std::collections::HashSet;

pub(super) fn project(rows: &mut [Value], role: &str) {
    let visible: HashSet<Uuid> = rows
        .iter()
        .filter_map(|v| v["id"].as_str()?.parse().ok())
        .collect();
    for row in rows {
        if role != "gm" {
            if let Some(Value::Array(secrets)) = row.get_mut("secrets") {
                secrets.retain(|b| b["revealed"] == true);
            } else if let Some(body) = row.as_object_mut() {
                body.remove("secrets");
            }
        }
        if let Some(Value::Array(ids)) = row.get_mut("related") {
            ids.retain(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<Uuid>().ok())
                    .is_some_and(|id| visible.contains(&id))
            });
        }
    }
}

pub(super) async fn prepare(
    tx: &mut auth::Tx,
    item: &Material,
    (wid, cid, id): (Uuid, Uuid, Uuid),
    user: &User,
    role: &str,
    body: &mut Value,
) -> ApiResult<()> {
    if item.kind == "knowledge"
        && (item.tags.is_some() || item.secrets.is_some() || item.related.is_some())
    {
        return Err(INVALID);
    }
    if let Some(tags) = &item.tags {
        if tags.len() > 32
            || tags
                .iter()
                .any(|t| t.trim().is_empty() || t.len() > 64 || t.contains(char::is_control))
        {
            return Err(INVALID);
        }
        body["tags"] = json!(tags);
    }
    if let Some(ids) = &item.related {
        if ids.len() > 64 || ids.contains(&id) {
            return Err(INVALID);
        }
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND id=ANY($3) AND (author=$4 OR visibility='campaign' OR (visibility='gm' AND $5='gm') OR (visibility='selected' AND $4=ANY(recipients)))")
            .bind(wid).bind(cid).bind(ids).bind(user.id).bind(role).fetch_one(&mut **tx).await?;
        if count as usize != ids.len() {
            return Err(INVALID);
        }
        body["related"] = json!(ids);
    }
    if let Some(secrets) = &item.secrets {
        if role != "gm" {
            return Err(DENIED);
        }
        let mut ids = HashSet::new();
        if secrets.len() > 32
            || secrets
                .iter()
                .any(|s| !ids.insert(s.id) || s.text.trim().is_empty() || s.text.len() > 16384)
        {
            return Err(INVALID);
        }
        let previous: Option<Value> = if item.base > 0 {
            sqlx::query_scalar("SELECT COALESCE(body->'secrets','[]'::jsonb) FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND author=$4 AND version=$5 FOR UPDATE")
                .bind(wid).bind(cid).bind(id).bind(user.id).bind(item.base).fetch_optional(&mut **tx).await?
        } else {
            None
        };
        let previous: Vec<SecretBlock> =
            serde_json::from_value(previous.unwrap_or_else(|| json!([]))).map_err(|_| INVALID)?;
        let mut updated = secrets.clone();
        // Edits always start hidden. Never trust a reveal bit in a general write.
        for block in &mut updated {
            block.revealed = previous
                .iter()
                .any(|old| old.id == block.id && old.text == block.text && old.revealed);
        }
        body["secrets"] = json!(updated);
    }
    Ok(())
}

#[derive(Deserialize)]
pub(super) struct Visibility {
    base: i64,
    revealed: bool,
}

pub(super) async fn visibility(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id, block)): Path<(Uuid, Uuid, Uuid, Uuid)>,
    Json(change): Json<Visibility>,
) -> ApiResult<Json<Value>> {
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    if role != "gm" {
        return Err(DENIED);
    }
    let version:Option<i64>=sqlx::query_scalar("UPDATE materials SET body=jsonb_set(body,'{secrets}',(
      SELECT jsonb_agg(CASE WHEN value->>'id'=$6 THEN value || jsonb_build_object('revealed',$7::boolean) ELSE value END ORDER BY ord)
      FROM jsonb_array_elements(body->'secrets') WITH ORDINALITY AS blocks(value,ord)
    )),version=version+1 WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND author=$4 AND version=$5
      AND EXISTS(SELECT 1 FROM jsonb_array_elements(body->'secrets') b WHERE b->>'id'=$6) RETURNING version")
        .bind(wid).bind(cid).bind(id).bind(user.id).bind(change.base).bind(block.to_string()).bind(change.revealed)
        .fetch_optional(&mut *tx).await?;
    let version = version.ok_or(ApiError(
        StatusCode::CONFLICT,
        "Secret changed or unavailable",
    ))?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"version":version})))
}
