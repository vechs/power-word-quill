//! Logical recording reservations. A retry never pays for an upload twice.
use super::*;
use crate::{INVALID, auth::admin};
use serde::Deserialize;
use sqlx::PgPool;

pub(crate) const MAX_LIMIT: i64 = 9_007_199_254_740_991;

async fn lock(tx: &mut Tx, wid: Uuid) -> ApiResult<()> {
    // Independent of the upload-ID lock. Hold this only through the first
    // chunk's reservation transaction, never during external storage I/O.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,2))")
        .bind(wid.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn check(tx: &mut Tx, wid: Uuid) -> ApiResult<()> {
    lock(tx, wid).await?;
    let limit: Option<i64> = sqlx::query_scalar(
        "SELECT least(owner_limit,operator_limit) FROM recording_limits WHERE workspace_id=$1",
    )
    .bind(wid)
    .fetch_optional(&mut **tx)
    .await?
    .flatten();
    if let Some(limit) = limit {
        // READ COMMITTED now sees every prior reservation and our new row.
        let over: bool = sqlx::query_scalar(
            "SELECT sum(CASE WHEN retired THEN received ELSE size END)>$2::bigint
             FROM audio_uploads WHERE workspace_id=$1",
        )
        .bind(wid)
        .bind(limit)
        .fetch_one(&mut **tx)
        .await?;
        if over {
            return Err(ApiError(
                StatusCode::INSUFFICIENT_STORAGE,
                "Workspace recording quota exceeded",
            ));
        }
    }
    Ok(())
}

pub(crate) async fn usage(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let mut tx = user.owner(&state.pool, wid).await?;
    let data = sqlx::query_scalar(
        "SELECT jsonb_build_object(
           'members',(SELECT count(*) FROM memberships WHERE workspace_id=$1),
           'sessions',(SELECT count(*) FROM sessions WHERE workspace_id=$1 AND NOT deleted),
           'tracks',(SELECT count(*) FROM audio_tracks WHERE workspace_id=$1),
           'received',coalesce(sum(received),0),
           'reserved',coalesce(sum(CASE WHEN retired THEN received ELSE size END),0),
           'pending',count(*) FILTER (WHERE NOT retired AND received<size),
           'operator_limit',(SELECT operator_limit FROM recording_limits WHERE workspace_id=$1),
           'owner_limit',(SELECT owner_limit FROM recording_limits WHERE workspace_id=$1))
         FROM audio_uploads WHERE workspace_id=$1",
    )
    .bind(wid)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Json(data))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Limit {
    // Required, explicitly nullable to distinguish 'unlimited' from typos.
    expected: Value,
    bytes: Value,
}

fn limit(value: &Value) -> ApiResult<Option<i64>> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_i64()
        .filter(|v| (0..=MAX_LIMIT).contains(v))
        .map(Some)
        .ok_or(INVALID)
}

pub(crate) async fn set(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Json(body): Json<Limit>,
) -> ApiResult<StatusCode> {
    let expected = limit(&body.expected)?;
    let next = limit(&body.bytes)?;
    let mut tx = user.owner(&state.pool, wid).await?;
    lock(&mut tx, wid).await?;
    let prior: Option<i64> =
        sqlx::query_scalar("SELECT owner_limit FROM recording_limits WHERE workspace_id=$1")
            .bind(wid)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    if prior != expected {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Recording limit changed. Refresh settings.",
        ));
    }
    sqlx::query(
        "INSERT INTO recording_limits(workspace_id,owner_limit) VALUES ($1,$2)
                 ON CONFLICT(workspace_id) DO UPDATE SET owner_limit=EXCLUDED.owner_limit",
    )
    .bind(wid)
    .bind(next)
    .execute(&mut *tx)
    .await?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Changed recording limit",
        None,
        None,
        None,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn operator(
    pool: &PgPool,
    workspace: &str,
    raw: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let wid = Uuid::parse_str(workspace)?;
    let cap = if raw == "unlimited" {
        None
    } else {
        let bytes = raw.parse::<i64>()?;
        if !(0..=MAX_LIMIT).contains(&bytes) {
            return Err("Invalid recording limit".into());
        }
        Some(bytes)
    };
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR SHARE")
        .bind(wid)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or("Unknown workspace")?;
    lock(&mut tx, wid).await.map_err(|e| e.1)?;
    sqlx::query(
        "INSERT INTO recording_limits(workspace_id,operator_limit) VALUES ($1,$2)
                 ON CONFLICT(workspace_id) DO UPDATE SET operator_limit=EXCLUDED.operator_limit",
    )
    .bind(wid)
    .bind(cap)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO workspace_audit(workspace_id,action) VALUES ($1,'Changed operator recording limit')")
        .bind(wid).execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    println!("Operator recording limit updated.");
    Ok(())
}
