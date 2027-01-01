//! Logical recording reservations. A retry never pays for an upload twice.
use super::*;
use crate::{INVALID, auth::admin};
use futures_util::TryStreamExt;
use serde::Deserialize;
use sqlx::PgPool;
use std::io::Write;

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

pub(crate) async fn check(tx: &mut Tx, wid: Uuid) -> ApiResult<()> {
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
            "SELECT coalesce(sum(CASE WHEN retired THEN received ELSE size END),0)>$2::bigint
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

// A single snapshot, including workspaces without a limit or any uploads.
// Only the offline operator command binds NULL. The HTTP route always binds
// a validated, locked workspace UUID. Never fetch tracks, prompts or names.
const USAGE: &str = "
SELECT w.id, jsonb_build_object(
    'members',(SELECT count(*) FROM memberships WHERE workspace_id=w.id AND (guest_until IS NULL OR guest_until>clock_timestamp())),
    'sessions',(SELECT count(*) FROM sessions WHERE workspace_id=w.id AND NOT deleted),
    'tracks',(SELECT count(*) FROM audio_tracks WHERE workspace_id=w.id),
    'received',a.received, 'reserved',a.reserved, 'retired_bytes',a.retired_bytes,
    'pending',a.pending, 'operator_limit',l.operator_limit, 'owner_limit',l.owner_limit,
    'effective_limit',l.cap,
    'available',CASE WHEN l.cap IS NOT NULL THEN greatest(l.cap-a.reserved,0) END,
    'pressure',CASE WHEN l.cap IS NULL THEN 'unlimited'
                    WHEN a.reserved>=l.cap THEN 'full'
                    WHEN 5*a.reserved>=4*l.cap THEN 'high' ELSE 'normal' END)
FROM workspaces w
LEFT JOIN (SELECT *, least(operator_limit,owner_limit) AS cap FROM recording_limits) l
    ON l.workspace_id=w.id
CROSS JOIN LATERAL (
    SELECT coalesce(sum(received),0) AS received,
           coalesce(sum(CASE WHEN retired THEN received ELSE size END),0) AS reserved,
           coalesce(sum(received) FILTER (WHERE retired),0) AS retired_bytes,
           count(*) FILTER (WHERE NOT retired AND received<size) AS pending
    FROM audio_uploads WHERE workspace_id=w.id
) a
WHERE ($1::uuid IS NULL OR w.id=$1) ORDER BY w.id";

pub(crate) async fn usage(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let mut tx = user.owner(&state.pool, wid).await?;
    let (_, data): (Uuid, Value) = sqlx::query_as(USAGE).bind(wid).fetch_one(&mut *tx).await?;
    Ok(Json(data))
}

pub(crate) async fn report(pool: &PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    crate::schema::current(&mut tx).await?;
    let (stamp, default): (i64, Option<i64>) = sqlx::query_as(
        "SELECT floor(extract(epoch FROM now()))::bigint,bytes FROM recording_default",
    )
    .fetch_one(&mut *tx)
    .await?;
    // Stream one row per workspace. The closing delimiter follows a successful
    // commit so interrupted output cannot be read as a complete report.
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    write!(
        out,
        r#"{{"version":1,"as_of_unix":{stamp},"default_recording_limit":{},"workspaces":["#,
        json!(default)
    )?;
    let mut rows = sqlx::query_as::<_, (Uuid, Value)>(USAGE)
        .bind(Option::<Uuid>::None)
        .fetch(&mut *tx);
    let mut separator = "";
    while let Some((id, mut values)) = rows.try_next().await? {
        values["workspace_id"] = json!(id);
        write!(out, "{separator}{values}")?;
        separator = ",";
    }
    drop(rows);
    tx.commit().await?;
    writeln!(out, "]}}")?;
    out.flush()?;
    Ok(())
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

fn parse_limit(raw: &str) -> Result<Option<i64>, Box<dyn std::error::Error>> {
    if raw == "unlimited" {
        return Ok(None);
    }
    let bytes = raw.parse::<i64>()?;
    if !(0..=MAX_LIMIT).contains(&bytes) {
        return Err("Invalid recording limit".into());
    }
    Ok(Some(bytes))
}

/// Snapshot the shared policy in the transaction that registers this
/// workspace. The restricted application role cannot supply an operator limit.
pub(crate) async fn initialise(tx: &mut Tx, wid: Uuid) -> ApiResult<Option<i64>> {
    Ok(sqlx::query_scalar(
        "INSERT INTO recording_limits(workspace_id) SELECT $1 FROM recording_default RETURNING operator_limit",
    )
    .bind(wid)
    .fetch_one(&mut **tx)
    .await?)
}

pub(crate) async fn set_default(
    pool: &PgPool,
    name: &str,
    raw: &str,
    prior: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let cap = parse_limit(raw)?;
    let expected = parse_limit(prior)?;
    let mut tx = pool.begin().await?;
    crate::schema::confirm(&mut tx, name).await?;
    crate::schema::current(&mut tx).await?;
    let actual: Option<i64> = sqlx::query_scalar("SELECT bytes FROM recording_default FOR UPDATE")
        .fetch_one(&mut *tx)
        .await?;
    let changed = actual != cap;
    if changed {
        if actual != expected {
            return Err("Default recording limit changed. Check the latest usage report.".into());
        }
        sqlx::query("UPDATE recording_default SET bytes=$1")
            .bind(cap)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    println!(
        "{}",
        json!({"changed":changed, "default_recording_limit":cap})
    );
    Ok(())
}

pub(crate) async fn operator(
    pool: &PgPool,
    workspace: &str,
    raw: &str,
    expected: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let wid = Uuid::parse_str(workspace)?;
    let cap = parse_limit(raw)?;
    let expected = expected.map(parse_limit).transpose()?;
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR SHARE")
        .bind(wid)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or("Unknown workspace")?;
    lock(&mut tx, wid).await.map_err(|e| e.1)?;
    let actual: Option<i64> =
        sqlx::query_scalar("SELECT operator_limit FROM recording_limits WHERE workspace_id=$1")
            .bind(wid)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    if actual == cap {
        tx.commit().await?;
        println!("Operator recording limit already set.");
        return Ok(());
    }
    if expected.is_some_and(|value| value != actual) {
        return Err("Operator recording limit changed. Check the latest usage report.".into());
    }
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
