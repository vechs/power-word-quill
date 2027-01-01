//! Secrets never enter a public text field. Filter before serializing, including
//! when the author lost their GM role. Related IDs have the same access boundary.
use super::*;
use std::collections::HashSet;

pub(super) fn project(rows: &mut [Value], role: &str) {
    let visible: HashSet<Uuid> = rows
        .iter()
        .filter_map(|v| v["id"].as_str()?.parse().ok())
        .collect();
    let own: HashSet<Uuid> = rows
        .iter()
        .filter(|row| row["private_sync"] == true)
        .filter_map(|row| row["id"].as_str()?.parse().ok())
        .collect();
    for row in rows {
        // Decide before redaction. A hidden target cannot disappear from a
        // replacement simply because it was filtered out of the review.
        if row["related"].as_array().is_some_and(|ids| {
            ids.iter().any(|id| {
                id.as_str()
                    .and_then(|s| s.parse::<Uuid>().ok())
                    .is_none_or(|id| !own.contains(&id))
            })
        }) {
            row["private_sync"] = json!(false);
        }
        if row["private_sync"] != true
            && let Some(body) = row.as_object_mut()
        {
            body.remove("private_relations");
        }
        if role != "owner" {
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

#[derive(Deserialize)]
pub(super) struct Sync {
    expected_related: Vec<Uuid>,
    private_relations: std::collections::BTreeMap<Uuid, String>,
    #[serde(flatten)]
    item: Material,
}

// Use a distinct route so that older servers cannot silently ignore the
// create-only, relationship or attachment guards on a mirror operation.
pub(super) async fn sync(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Json(Sync {
        mut item,
        expected_related,
        private_relations,
    }): Json<Sync>,
) -> ApiResult<Json<Value>> {
    let links = item.related.as_ref().ok_or(INVALID)?;
    if item.visibility != "private"
        || item.create_only != (item.base == 0)
        || item.session.is_some()
        || item.line.is_some()
        || item.citation_lines.is_some()
        || item.secrets.is_some()
        || item.inherit_epoch.is_some()
        || item.images.is_none()
        || item.png.is_none()
        || item.tags.is_none()
        || links.len() > 64
        || expected_related.len() > 64
        || private_relations.len() > links.len()
        || private_relations.iter().any(|(id, kind)| {
            !links.contains(id)
                || !matches!(
                    kind.as_str(),
                    "memberOf" | "leads" | "owns" | "appearsIn" | "investigates" | "dependsOn"
                )
        })
        || (item.base == 0 && !expected_related.is_empty())
    {
        return Err(INVALID);
    }
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    let conflict = ApiError(StatusCode::CONFLICT, "Material changed or unavailable");
    let prerequisites: Vec<Uuid> = private_relations
        .iter()
        .filter_map(|(id, kind)| (kind == "dependsOn").then_some(*id))
        .collect();
    if !prerequisites.is_empty() {
        // Serialize introductions of prerequisite edges, including concurrent
        // edits to disjoint endpoints of an otherwise connected chain.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 53))")
            .bind(format!("relations/{wid}/{cid}/{}", user.id))
            .execute(&mut *tx)
            .await?;
    }
    // Lock in a stable order. Check both the previous and next targets,
    // including links removed by this edit. Never return hidden IDs.
    let mut ids: HashSet<Uuid> = links.iter().chain(&expected_related).copied().collect();
    if item.base > 0 {
        ids.insert(id);
    }
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND author=$3
         AND id=ANY($4) AND visibility='private' AND NOT (body ? 'session')
         AND coalesce(body->'secrets','[]')='[]'
         AND (id<>$5 OR (version=$6 AND coalesce(body->'related','[]')=$7
             AND NOT EXISTS(SELECT FROM material_proposals
                 WHERE (workspace_id,campaign_id,material_id)=($1,$2,$5))))
         ORDER BY id FOR UPDATE",
    )
    .bind(wid)
    .bind(cid)
    .bind(user.id)
    .bind(ids.iter().copied().collect::<Vec<_>>())
    .bind(id)
    .bind(item.base)
    .bind(json!(expected_related))
    .fetch_all(&mut *tx)
    .await?;
    if rows.len() != ids.len() {
        return Err(conflict);
    }
    if !prerequisites.is_empty() {
        let invalid:bool=sqlx::query_scalar(
            "WITH RECURSIVE path(id) AS (
              SELECT unnest($4::uuid[]) UNION
              SELECT edge.key::uuid FROM path JOIN materials m ON m.id=path.id
              CROSS JOIN LATERAL jsonb_each_text(m.private_relations) edge
              WHERE m.workspace_id=$1 AND m.campaign_id=$2 AND m.author=$3 AND edge.value='dependsOn'
            )
            SELECT EXISTS(SELECT FROM path WHERE id=$5)
              OR EXISTS(SELECT FROM materials WHERE workspace_id=$1 AND campaign_id=$2
                    AND id=ANY($4) AND kind<>'knowledge')")
            .bind(wid).bind(cid).bind(user.id).bind(prerequisites).bind(id).fetch_one(&mut *tx).await?;
        if invalid {
            return Err(INVALID);
        }
    }
    item.private_relations = Some(json!(private_relations));
    let version = write_material(&mut tx, &user, (wid, cid, id), role, item).await?;
    tx.commit().await?;
    Ok(Json(json!({"version":version})))
}

pub(super) async fn prepare(
    tx: &mut auth::Tx,
    item: &Material,
    (wid, cid, id): (Uuid, Uuid, Uuid),
    user: &User,
    role: &str,
    body: &mut Value,
) -> ApiResult<()> {
    if item.kind == "knowledge" && item.secrets.is_some() {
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
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND id=ANY($3) AND (author=$4 OR visibility='campaign' OR (visibility='gm' AND $5='owner') OR (visibility='selected' AND $4=ANY(recipients)))")
            .bind(wid).bind(cid).bind(ids).bind(user.id).bind(role).fetch_one(&mut **tx).await?;
        if count as usize != ids.len() {
            return Err(INVALID);
        }
        body["related"] = json!(ids);
    }
    if let Some(secrets) = &item.secrets {
        if role != "owner" {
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
    if role != "owner" {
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
