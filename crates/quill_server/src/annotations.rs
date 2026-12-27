//! Shared markers and review flags. Transcript publication stays independent.
use super::*;
use axum::extract::{Path, Query};
use serde::Deserialize;
use std::collections::BTreeMap;

type Session = (Uuid, Uuid, Uuid);
const CHANGED: ApiError = ApiError(
    StatusCode::CONFLICT,
    "Session or annotation changed. Reload and try again.",
);

pub(super) fn routes() -> Router<AppState> {
    Router::new().route(
        "/workspaces/{wid}/sessions/{cid}/{sid}/annotations",
        get(list).put(save).layer(DefaultBodyLimit::max(4096)),
    )
}

#[derive(Deserialize, Default)]
struct View {
    #[serde(default)]
    view: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    base: i64,
    #[serde(deserialize_with = "Option::deserialize")]
    revision: Option<Uuid>,
    line: Uuid,
    kind: String,
    title: Option<String>,
    assignee: Option<Uuid>,
    #[serde(default)]
    resolved: bool,
    #[serde(default)]
    remove: bool,
}

// Keep the assignee picker and write-time check identical. A workspace-only
// invite, a departure or a session exclusion must never confer an assignment.
// User::session holds the workspace lock throughout this transaction.
async fn reviewers(
    tx: &mut auth::Tx,
    (wid, cid, sid): Session,
) -> ApiResult<BTreeMap<Uuid, String>> {
    let rows: Vec<(Uuid,String)> = sqlx::query_as(
        "SELECT m.user_id,coalesce(nullif(s.display_name,'') || ' (@' || u.username || ')',u.username)
         FROM memberships m JOIN users u ON u.id=m.user_id
         LEFT JOIN account_settings s ON s.user_id=m.user_id
         LEFT JOIN campaign_owners o ON (o.workspace_id,o.user_id,o.campaign_id)=($1,m.user_id,$2)
         LEFT JOIN campaign_departures d ON (d.workspace_id,d.user_id,d.campaign_id)=($1,m.user_id,$2)
         LEFT JOIN campaign_access p ON (p.workspace_id,p.user_id,p.campaign_id)=($1,m.user_id,$2)
         WHERE m.workspace_id=$1 AND (m.campaign_id IS NULL OR m.campaign_id=$2 OR d.rejoined_as IS NOT NULL)
         AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
         AND (o.user_id IS NOT NULL OR coalesce(d.rejoined_as,m.role) IN ('editor','owner','gm'))
         AND (p.user_id IS NULL OR (p.transcript AND p.edit AND (p.sessions IS NULL OR $3=ANY(p.sessions))))
         ORDER BY m.user_id FOR SHARE OF m"
    ).bind(wid).bind(cid).bind(sid).fetch_all(&mut **tx).await?;
    Ok(rows.into_iter().collect())
}

async fn list(
    State(state): State<AppState>,
    user: User,
    Path(key @ (wid, cid, sid)): Path<Session>,
    Query(view): Query<View>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&state.pool, wid, cid, sid, false).await?;
    if view.view {
        user.account()?;
    }
    if !policy.transcript || (!view.view && !policy.copy) {
        return Err(DENIED);
    }
    let version: i64 = sqlx::query_scalar(
        "SELECT version FROM sessions WHERE (workspace_id,campaign_id,id)=($1,$2,$3)",
    )
    .bind(wid)
    .bind(cid)
    .bind(sid)
    .fetch_one(&mut *tx)
    .await?;
    let mut rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('line',line_id,'kind',kind,'revision',revision,'title',title,'assignee',assignee,'resolved',resolved)
         FROM session_annotations WHERE (workspace_id,campaign_id,session_id)=($1,$2,$3) ORDER BY line_id,kind"
    ).bind(wid).bind(cid).bind(sid).fetch_all(&mut *tx).await?;
    let names = reviewers(&mut tx, key).await?;
    for row in &mut rows {
        if let Some(name) = row["assignee"]
            .as_str()
            .and_then(|v| Uuid::parse_str(v).ok())
            .and_then(|u| names.get(&u))
        {
            row["reviewer"] = json!(name);
        } else {
            row["assignee"] = Value::Null;
        }
    }
    let mut result = json!({"version":version,"annotations":rows});
    if names.contains_key(&user.id) {
        result["reviewers"] = json!(names);
    }
    Ok(Json(result))
}

async fn save(
    State(state): State<AppState>,
    user: User,
    Path(key @ (wid, cid, sid)): Path<Session>,
    Json(edit): Json<Edit>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&state.pool, wid, cid, sid, true).await?;
    if !policy.transcript || (!policy.copy && user.account().is_err()) {
        return Err(DENIED);
    }
    if !matches!(edit.kind.as_str(), "chapter" | "scene" | "flag")
        || (edit.kind != "flag" && (edit.assignee.is_some() || edit.resolved))
        || edit.base <= 0
    {
        return Err(INVALID);
    }
    let (version,found):(i64,bool)=sqlx::query_as(
        "SELECT version, EXISTS(SELECT FROM jsonb_array_elements(body->'lines') l WHERE (l->>'id')::uuid=$4)
         FROM sessions WHERE (workspace_id,campaign_id,id)=($1,$2,$3)"
    ).bind(wid).bind(cid).bind(sid).bind(edit.line).fetch_one(&mut *tx).await?;
    if edit.base != version {
        return Err(CHANGED);
    }
    if !found {
        return Err(MISSING);
    }
    let next = Uuid::new_v4();
    let updated = if edit.remove {
        let prior = edit.revision.ok_or(INVALID)?;
        sqlx::query(
            "DELETE FROM session_annotations WHERE
            (workspace_id,campaign_id,session_id,line_id,kind,revision)=($1,$2,$3,$4,$5,$6)",
        )
        .bind(wid)
        .bind(cid)
        .bind(sid)
        .bind(edit.line)
        .bind(&edit.kind)
        .bind(prior)
        .execute(&mut *tx)
        .await?
    } else {
        let title = edit.title.as_deref().ok_or(INVALID)?.trim();
        if title.is_empty() || title.chars().count() > 160 || title.chars().any(char::is_control) {
            return Err(INVALID);
        }
        if let Some(assignee) = edit.assignee
            && !reviewers(&mut tx, key).await?.contains_key(&assignee)
        {
            return Err(INVALID);
        }
        if let Some(prior) = edit.revision {
            sqlx::query(
                "UPDATE session_annotations SET revision=$7,title=$8,assignee=$9,resolved=$10 WHERE
                (workspace_id,campaign_id,session_id,line_id,kind,revision)=($1,$2,$3,$4,$5,$6)",
            )
            .bind(wid)
            .bind(cid)
            .bind(sid)
            .bind(edit.line)
            .bind(&edit.kind)
            .bind(prior)
            .bind(next)
            .bind(title)
            .bind(edit.assignee)
            .bind(edit.resolved)
            .execute(&mut *tx)
            .await?
        } else {
            sqlx::query("INSERT INTO session_annotations(workspace_id,campaign_id,session_id,line_id,kind,revision,title,assignee,resolved)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING")
                .bind(wid).bind(cid).bind(sid).bind(edit.line).bind(&edit.kind)
                .bind(next).bind(title).bind(edit.assignee).bind(edit.resolved).execute(&mut *tx).await?
        }
    };
    if updated.rows_affected() != 1 {
        return Err(CHANGED);
    }
    changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"revision":(!edit.remove).then_some(next)})))
}
