//! Attributed handouts, private notes and optionally sourced knowledge claims.
mod citations;
mod discussion;
mod emojis;
pub(crate) mod gallery;
mod notebook;
mod presence;
mod preview;
pub(crate) mod public;
mod review;
pub(crate) mod story;
use super::*;
use crate::material_protocol::SecretBlock;
use axum::{
    extract::{Path, Query},
    routing::put,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .merge(discussion::routes())
        .merge(emojis::routes())
        .merge(review::routes())
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/review/presence",
            put(presence::update),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/secrets/{block}",
            put(notebook::visibility),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/reader-citation",
            get(preview::citation),
        )
        .route("/workspaces/{wid}/campaigns/{cid}/materials", get(list))
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}",
            put(save)
                .layer(DefaultBodyLimit::max(5 * 1024 * 1024))
                .delete(remove),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/private-sync",
            put(notebook::sync).layer(DefaultBodyLimit::max(5 * 1024 * 1024)),
        )
        .route(
            // Fail explicitly on older servers that silently ignore new JSON fields.
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/illustrated",
            put(save).layer(DefaultBodyLimit::max(5 * 1024 * 1024)),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/images/{image}",
            get(gallery::read),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/image",
            get(image),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/unshare",
            put(unshare),
        )
}
async fn allowed(
    state: &AppState,
    user: &User,
    wid: Uuid,
    cid: Uuid,
) -> ApiResult<(auth::Tx, String)> {
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    let role = m.check(cid, false)?;
    sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR SHARE")
        .bind(wid)
        .bind(cid)
        .fetch_one(&mut *tx)
        .await?;
    Ok((tx, role.to_owned()))
}
async fn list(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    let mut rows: Vec<Value> = sqlx::query_scalar("SELECT (body - 'png' - 'image_data') || jsonb_build_object(
        'private_relations', CASE WHEN author=$3 AND visibility='private' THEN private_relations ELSE '{}'::jsonb END,
        'private_sync', author=$3 AND visibility='private' AND NOT (body ? 'session')
            AND coalesce(body->'secrets','[]')='[]',
        'private_pull',author=$3 AND visibility='private' AND allow_clone,
        'has_source', body ? 'session',
        'missing_source', body ? 'session' AND NOT EXISTS(SELECT FROM sessions s WHERE
          (s.workspace_id,s.campaign_id,s.id)=(materials.workspace_id,materials.campaign_id,(materials.body->>'session')::uuid)
          AND NOT s.deleted),
        'unread',coalesce(inbox.total,0),'alerts',coalesce(inbox.alerts,'[]'::jsonb),
        'mentions',coalesce(inbox.mentions,0),
        'first_mention',(SELECT jsonb_build_object('id',m.id,'seq',m.seq,'mention',true)
          FROM material_comments m WHERE inbox.first_mention IS NOT NULL
          AND (m.workspace_id,m.campaign_id,m.material_id,m.seq)=(materials.workspace_id,materials.campaign_id,materials.id,inbox.first_mention)
          AND m.mention=$3),
        'pending_edits',CASE WHEN author=$3 AND $4<>'viewer' THEN (SELECT count(*) FROM material_proposals p
          WHERE (p.workspace_id,p.campaign_id,p.material_id)=(materials.workspace_id,materials.campaign_id,materials.id)) ELSE 0 END,
        'changed_at',changed_at,'has_image',body ? 'png','id',id,'author',author,'version',version,'kind',kind,'visibility',visibility,'recipients',CASE WHEN author=$3 THEN recipients ELSE ARRAY[]::uuid[] END) FROM materials
        LEFT JOIN LATERAL (
            SELECT max(page.total) AS total,jsonb_agg(page.alert ORDER BY page.seq) AS alerts,
                   max(page.mentions) AS mentions,max(page.first_mention) AS first_mention
            FROM (
                SELECT count(*) OVER () AS total,c.seq,
                       count(*) FILTER (WHERE c.mention=$3) OVER () AS mentions,
                       min(c.seq) FILTER (WHERE c.mention=$3) OVER () AS first_mention,
                       jsonb_build_object('id',c.id,'seq',c.seq,'mention',c.mention IS NOT DISTINCT FROM $3) AS alert
                FROM material_alerts a JOIN material_comments c
                  ON (a.workspace_id,a.campaign_id,a.material_id,a.comment_id)=(c.workspace_id,c.campaign_id,c.material_id,c.id)
                WHERE (a.workspace_id,a.campaign_id,a.material_id,a.user_id)=(materials.workspace_id,materials.campaign_id,materials.id,$3)
                ORDER BY c.seq LIMIT 12
            ) page
        ) inbox ON true
        WHERE workspace_id=$1 AND campaign_id=$2 AND (author=$3 OR visibility='campaign' OR (visibility='gm' AND $4='owner') OR (visibility='selected' AND $3=ANY(recipients))) ORDER BY body->>'title',id")
        .bind(wid).bind(cid).bind(user.id).bind(&role).fetch_all(&mut *tx).await?;
    let policy = auth::access::Policy::load(&mut tx, wid, cid, user.id).await?;
    for item in &mut rows {
        if !policy.copy {
            item["private_pull"] = json!(false);
        }
        let missing = item
            .as_object_mut()
            .and_then(|body| body.remove("missing_source"))
            == Some(Value::Bool(true));
        if let Some(sid) = item["session"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            && (missing || !policy.can_cite(sid))
            && let Some(body) = item.as_object_mut()
        {
            for field in ["session", "line", "source_version", "time", "citations"] {
                body.remove(field);
            }
        }
    }
    notebook::project(&mut rows, &role);
    Ok(Json(rows))
}

// Keep image payloads out of the list, and check both current access and
// the exact revision again when a reader opens a handout.
async fn image(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Query(q): Query<Base>,
) -> ApiResult<Json<String>> {
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    Ok(Json(sqlx::query_scalar("SELECT body->>'png' FROM materials
        WHERE workspace_id=$1 AND campaign_id=$2 AND (author=$3 OR visibility='campaign' OR (visibility='gm' AND $4='owner') OR (visibility='selected' AND $3=ANY(recipients)))
        AND id=$5 AND version=$6 AND body ? 'png' FOR SHARE")
        .bind(wid).bind(cid).bind(user.id).bind(role).bind(id).bind(q.base).fetch_one(&mut *tx).await?))
}

// Withdrawing access must still work after the cited line was changed or
// removed. This never changes attribution, status or transcript references.
async fn unshare(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Json(q): Json<Base>,
) -> ApiResult<Json<Value>> {
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    if role == "viewer" {
        return Err(DENIED);
    }
    let version:i64 = sqlx::query_scalar("UPDATE materials SET visibility='private', recipients='{}',inherit_access=false,allow_clone=false, version=version+1 WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND author=$4 AND version=$5 RETURNING version")
        .bind(wid).bind(cid).bind(id).bind(user.id).bind(q.base).fetch_one(&mut *tx).await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"version":version})))
}

#[derive(Deserialize)]
struct Material {
    #[serde(default)]
    create_only: bool,
    #[serde(skip)]
    private_relations: Option<Value>,
    inherit_epoch: Option<i64>,
    base: i64,
    kind: String,
    visibility: String,
    #[serde(default)]
    recipients: Vec<Uuid>,
    title: String,
    text: String,
    status: Option<String>,
    session: Option<Uuid>,
    line: Option<Uuid>,
    source_version: Option<i64>,
    citation_lines: Option<Vec<Uuid>>,
    category: Option<String>,
    #[serde(default, deserialize_with = "story::optional")]
    event_date: Option<String>,
    #[serde(default, deserialize_with = "story::optional")]
    event_end: Option<String>,
    #[serde(default, deserialize_with = "story::optional")]
    progress: Option<String>,
    // Older clients omit this, preserving the current attachment. Send
    // an empty string to explicitly clear it.
    png: Option<String>,
    // Older clients did not display Knowledge covers or review them at share time.
    #[serde(default)]
    reviewed_cover: bool,
    images: Option<Vec<gallery::Illustration>>,
    tags: Option<Vec<String>>,
    related: Option<Vec<Uuid>>,
    secrets: Option<Vec<SecretBlock>>,
}
async fn save(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Json(item): Json<Material>,
) -> ApiResult<Json<Value>> {
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    let version = write_material(&mut tx, &user, (wid, cid, id), role, item).await?;
    tx.commit().await?;
    Ok(Json(json!({"version":version})))
}

pub(crate) async fn save_review(
    tx: &mut auth::Tx,
    user: &User,
    key: (Uuid, Uuid, Uuid),
    body: Value,
) -> ApiResult<()> {
    let member = user.lock_workspace(tx, key.0).await?;
    let role = member.check(key.1, true)?.to_owned();
    write_material(
        tx,
        user,
        key,
        role,
        serde_json::from_value(body).map_err(|_| INVALID)?,
    )
    .await?;
    Ok(())
}

async fn write_material(
    tx: &mut auth::Tx,
    user: &User,
    (wid, cid, id): (Uuid, Uuid, Uuid),
    role: String,
    item: Material,
) -> ApiResult<i64> {
    let is_editor = matches!(role.as_str(), "editor" | "owner");
    if role == "viewer"
        || (item.kind == "handout" && !is_editor)
        || (item.visibility == "gm" && role != "owner")
    {
        return Err(DENIED);
    }
    if !matches!(item.kind.as_str(), "note" | "handout" | "knowledge")
        || !matches!(
            item.visibility.as_str(),
            "private" | "campaign" | "selected" | "gm"
        )
        || item.title.trim().is_empty()
        || item.title.len() > 240
        || item.text.trim().is_empty()
        || item.text.len() > 1_048_576
        || item.base < 0
        || (item.create_only && item.base != 0)
    {
        return Err(INVALID);
    }
    if item.visibility == "selected" {
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM (SELECT user_id FROM memberships WHERE workspace_id=$1 AND (guest_until IS NULL OR guest_until>clock_timestamp()) AND (campaign_id IS NULL OR campaign_id=$2 OR EXISTS(
          SELECT FROM campaign_departures d WHERE (d.workspace_id,d.user_id,d.campaign_id)=($1,memberships.user_id,$2) AND d.rejoined_as IS NOT NULL)) AND user_id=ANY($3)
          AND NOT EXISTS (SELECT FROM campaign_departures d WHERE d.rejoined_as IS NULL AND (d.workspace_id,d.user_id,d.campaign_id)=($1,memberships.user_id,$2))
          ORDER BY user_id FOR SHARE) AS recipients")
            .bind(wid).bind(cid).bind(&item.recipients).fetch_one(&mut **tx).await?;
        if count == 0 || count as usize != item.recipients.len() {
            return Err(INVALID);
        }
    } else if !item.recipients.is_empty() {
        return Err(INVALID);
    }
    let mut body = json!({"title":item.title,"text":item.text});
    if let Some(encoded) = item.png.as_deref().filter(|s| !s.is_empty()) {
        gallery::validate(encoded).await?;
        body["png"] = json!(encoded);
    }
    if item.kind == "knowledge" {
        if let Some(category) = &item.category {
            if !matches!(
                category.as_str(),
                "Character"
                    | "Session"
                    | "Location"
                    | "Faction"
                    | "Item"
                    | "Quest"
                    | "Event"
                    | "Lore"
                    | "Monster"
            ) {
                return Err(INVALID);
            }
            body["category"] = json!(category);
        }
        let status = item.status.as_deref().unwrap_or("unverified");
        if !matches!(
            status,
            "confirmed" | "unverified" | "theory" | "statement" | "contradiction"
        ) {
            return Err(INVALID);
        }
        if status == "confirmed" && !is_editor {
            return Err(DENIED);
        }
        body["status"] = json!(status);
    }
    citations::prepare(tx, (wid, cid, id), user.id, &item, &mut body).await?;
    story::prepare(tx, &item, (wid, cid, id), user.id, &mut body).await?;
    gallery::prepare(tx, &item, (wid, cid, id), user.id, &mut body).await?;
    notebook::prepare(tx, &item, (wid, cid, id), user, &role, &mut body).await?;
    let version: Option<i64> = if item.base == 0 {
        let cloning = match item.inherit_epoch {
            Some(epoch) => {
                collections::check_new(tx, user.id, wid, cid, epoch, &item.visibility).await?
            }
            None => false,
        };
        lock_material_id(tx, wid, cid, id).await?;
        if item.create_only && sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT FROM deleted_material_versions WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3)"
        ).bind(wid).bind(cid).bind(id).fetch_one(&mut **tx).await? {
            return Err(ApiError(StatusCode::CONFLICT,"Material changed or unavailable"));
        }
        let previous: Option<i64> = sqlx::query_scalar(
            "DELETE FROM deleted_material_versions WHERE workspace_id=$1 AND campaign_id=$2
             AND material_id=$3 RETURNING version",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
        sqlx::query_scalar(
            "INSERT INTO materials (workspace_id,campaign_id,id,author,kind,visibility,recipients,body,version,inherit_access,allow_clone,private_relations) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9+1,$10,$11,coalesce($12::jsonb,'{}'))
             ON CONFLICT DO NOTHING RETURNING version",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(user.id)
        .bind(&item.kind)
        .bind(item.visibility)
        .bind(item.recipients)
        .bind(body)
        .bind(previous.unwrap_or_default()).bind(item.inherit_epoch.is_some()).bind(cloning).bind(item.private_relations)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        // Match the discussion triggers. Audience membership is a set, and a
        // different client ordering must not revoke cloning or inheritance.
        // The original browser editor sends neither category nor image. Keep
        // these fields in the same revision-checked write, without retaining
        // a stale citation if the author explicitly removed it.
        sqlx::query_scalar(
            "UPDATE materials SET body =
                (CASE WHEN $10 AND body ? 'png' THEN jsonb_build_object('png',body->'png') ELSE '{}'::jsonb END)
                || (CASE WHEN $11 AND body ? 'images' THEN jsonb_build_object('images',body->'images','image_data',body->'image_data') ELSE '{}'::jsonb END)
                || (CASE WHEN body ? 'category' THEN jsonb_build_object('category',body->'category') ELSE '{}'::jsonb END)
                || (CASE WHEN body ? 'tags' THEN jsonb_build_object('tags',body->'tags') ELSE '{}'::jsonb END)
                || (CASE WHEN body ? 'related' THEN jsonb_build_object('related',body->'related') ELSE '{}'::jsonb END)
                || (CASE WHEN body ? 'secrets' THEN jsonb_build_object('secrets',body->'secrets') ELSE '{}'::jsonb END)
                || $8::jsonb, visibility=$6, recipients=$7, version=version+1,
             private_relations=CASE WHEN $15::jsonb IS NOT NULL THEN $15 WHEN $14 THEN
               coalesce((SELECT jsonb_object_agg(key,value) FROM jsonb_each(private_relations)
                         WHERE ($8::jsonb->'related') ? key),'{}')
               ELSE private_relations END,
             inherit_access=inherit_access AND visibility=$6 AND recipients @> $7 AND recipients <@ $7,
             allow_clone=allow_clone AND visibility=$6 AND recipients @> $7 AND recipients <@ $7
             WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND author=$4 AND kind=$5 AND version=$9
             AND (NOT $11 OR NOT (body ? 'images') OR (visibility=$6 AND recipients @> $7 AND recipients <@ $7))
             AND (kind<>'knowledge' OR (visibility=$6 AND recipients @> $7 AND recipients <@ $7) OR
                  ((NOT $10 OR NOT (body ? 'png') OR $12)
                   AND (coalesce(body->'tags','[]')='[]' OR $13)
                   AND (coalesce(body->'related','[]')='[]' OR $14)))
             AND NOT EXISTS (SELECT FROM campaign_access p WHERE (p.workspace_id,p.campaign_id,p.user_id)=($1,$2,$4)
                AND materials.body ? 'session' AND (NOT p.transcript OR NOT p.copy OR
                (p.sessions IS NOT NULL AND NOT (materials.body->>'session')::uuid=ANY(p.sessions))))
             RETURNING version",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(user.id)
        .bind(&item.kind)
        .bind(item.visibility)
        .bind(item.recipients)
        .bind(body)
        .bind(item.base)
        .bind(item.png.is_none())
        .bind(item.images.is_none())
        .bind(item.reviewed_cover)
        .bind(item.tags.is_some())
        .bind(item.related.is_some())
        .bind(item.private_relations)
        .fetch_optional(&mut **tx)
        .await?
    };
    let version = version.ok_or(ApiError(
        StatusCode::CONFLICT,
        "Material changed or unavailable",
    ))?;
    crate::changes::workspace(tx, wid).await?;
    Ok(version)
}

// A material row may not exist during a delete/recreate race. Serialise
// transitions between the active row and its last deleted revision.
async fn lock_material_id(tx: &mut auth::Tx, wid: Uuid, cid: Uuid, id: Uuid) -> ApiResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("material/{wid}/{cid}/{id}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
struct Base {
    base: i64,
}
async fn remove(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Query(q): Query<Base>,
) -> ApiResult<StatusCode> {
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    if role == "viewer" {
        return Err(DENIED);
    }
    lock_material_id(&mut tx, wid, cid, id).await?;
    sqlx::query(
        "WITH removed AS (
             DELETE FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3
             AND author=$4 AND version=$5 RETURNING workspace_id,campaign_id,id,version
         ) INSERT INTO deleted_material_versions SELECT * FROM removed RETURNING material_id",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .bind(q.base)
    .fetch_one(&mut *tx)
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
