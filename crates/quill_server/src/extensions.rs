//! Campaign-scoped extension API. A full GM login authorises one fixed
//! announcement or reminder. The scheduler only consumes committed approvals.
use super::*;
use axum::{extract::Path, routing::delete};
use destinations::Destination;
use serde::Deserialize;
use std::sync::OnceLock;

mod destinations;
type Scope = (Uuid, Uuid);
const EVENTS: [&str; 4] = [
    "session_reminder",
    "session_start",
    "session_cancelled",
    "recap_ready",
];
static TARGETS: OnceLock<Vec<Destination>> = OnceLock::new();

pub(super) fn configure() -> Result<(), &'static str> {
    TARGETS
        .set(destinations::load()?)
        .map_err(|_| "Extensions already configured")
}

fn targets(scope: Scope) -> impl Iterator<Item = &'static Destination> {
    TARGETS
        .get()
        .into_iter()
        .flatten()
        .filter(move |d| d.scope == scope)
}

pub(super) fn routes() -> Router<AppState> {
    const ROOT: &str = "/workspaces/{wid}/campaigns/{cid}/extensions";
    Router::new()
        .route(ROOT, get(list).post(queue))
        .route(&format!("{ROOT}/{{id}}"), delete(cancel))
        .layer(DefaultBodyLimit::max(2048))
}

async fn authorise(pool: &PgPool, user: &User, (w, c): Scope) -> ApiResult<auth::Tx> {
    user.account()?;
    let (mut tx, member) = user.workspace(pool, w).await?;
    if member.check(c, false)? != "owner" {
        return Err(DENIED);
    }
    sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR NO KEY UPDATE")
        .bind(w)
        .bind(c)
        .fetch_one(&mut *tx)
        .await?;
    Ok(tx)
}

async fn list(
    State(state): State<AppState>,
    user: User,
    Path(scope): Path<Scope>,
) -> ApiResult<Json<Value>> {
    let mut tx = authorise(&state.pool, &user, scope).await?;
    let deliveries: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',id,'destination',destination,'event',event,'at',floor(extract(epoch FROM due))::bigint,
            'status',CASE WHEN status='queued' AND due < now()-interval '15 minutes' THEN 'expired' ELSE status END)
         FROM extension_deliveries WHERE workspace_id=$1 AND campaign_id=$2
         ORDER BY (status='queued' AND due >= now()-interval '15 minutes') DESC,created_at DESC LIMIT 100")
        .bind(scope.0).bind(scope.1).fetch_all(&mut *tx).await?;
    let destinations = targets(scope).map(Destination::view).collect::<Vec<_>>();
    Ok(Json(
        json!({"version":1,"destinations":destinations,"deliveries":deliveries}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    id: Uuid,
    destination: Uuid,
    event: String,
    at: Option<i64>,
    confirm: bool,
}

async fn queue(
    State(state): State<AppState>,
    user: User,
    Path(scope): Path<Scope>,
    Json(body): Json<Approval>,
) -> ApiResult<Json<Value>> {
    let mut tx = authorise(&state.pool, &user, scope).await?;
    if !body.confirm || body.id.is_nil() || !EVENTS.contains(&body.event.as_str()) {
        return Err(INVALID);
    }
    if !targets(scope).any(|d| d.id == body.destination) {
        return Err(MISSING);
    }
    let now: i64 =
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp()))::bigint")
            .fetch_one(&mut *tx)
            .await?;
    let due = body.at.unwrap_or(now);
    if !(now..=now + 31 * 86400).contains(&due) {
        return Err(INVALID);
    }
    let full: bool = sqlx::query_scalar(
        "SELECT count(*) FILTER (WHERE status='queued' AND due > now()-interval '15 minutes') >= 32
         OR count(*) FILTER (WHERE created_at >= now()-interval '1 day') >= 64
         FROM extension_deliveries WHERE workspace_id=$1 AND campaign_id=$2",
    )
    .bind(scope.0)
    .bind(scope.1)
    .fetch_one(&mut *tx)
    .await?;
    if full {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Announcement limit reached.",
        ));
    }
    sqlx::query("INSERT INTO extension_deliveries (workspace_id,campaign_id,issuer,id,destination,event,due)
        VALUES($1,$2,$3,$4,$5,$6,to_timestamp($7::bigint))")
        .bind(scope.0).bind(scope.1).bind(user.id).bind(body.id).bind(body.destination)
        .bind(body.event).bind(due).execute(&mut *tx).await?;
    changes::workspace(&mut tx, scope.0).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":body.id,"status":"queued","at":due})))
}

async fn cancel(
    State(state): State<AppState>,
    user: User,
    Path((w, c, id)): Path<(Uuid, Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = authorise(&state.pool, &user, (w, c)).await?;
    sqlx::query(
        "UPDATE extension_deliveries SET status='cancelled'
        WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND status='queued' RETURNING id",
    )
    .bind(w)
    .bind(c)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn dispatch(pool: &PgPool, draining: &watch::Receiver<bool>) -> ApiResult<()> {
    let Some((w, c, id, issuer, destination, event)) =
        sqlx::query_as::<_, (Uuid, Uuid, Uuid, Uuid, Uuid, String)>(
            "SELECT workspace_id,campaign_id,id,issuer,destination,event FROM extension_deliveries
         WHERE status='queued' AND due BETWEEN now()-interval '15 minutes' AND now() ORDER BY due,id LIMIT 1",
        )
        .fetch_optional(pool)
        .await?
    else {
        return Ok(());
    };
    let target = targets((w, c)).find(|d| d.id == destination);
    // Resolve before checking authority so neither DNS nor delivery holds
    // database locks, and cancellations during resolution are respected.
    let client = match target {
        Some(d) => d.client().await,
        None => None,
    };
    let mut tx = pool.begin().await?;
    let allowed = match auth::Membership::lock(&mut tx, w, issuer).await {
        Ok(member) => matches!(member.check(c, false), Ok("owner")),
        Err(ApiError(StatusCode::NOT_FOUND, _)) => false,
        Err(error) => return Err(error),
    };
    if *draining.borrow() {
        return Ok(());
    }
    // Commit a terminal, unconfirmed receipt BEFORE any outbound request.
    // Competing replicas, ambiguous responses and crashes never cause replay.
    let attempt = allowed && client.is_some();
    let status: Option<String> = sqlx::query_scalar(
        "UPDATE extension_deliveries SET status=CASE
          WHEN due < clock_timestamp()-interval '15 minutes' THEN 'expired'
          WHEN $7 THEN 'unconfirmed' ELSE 'cancelled' END
         WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND issuer=$4 AND destination=$5
           AND event=$6 AND status='queued' AND due<=clock_timestamp() RETURNING status",
    )
    .bind(w)
    .bind(c)
    .bind(id)
    .bind(issuer)
    .bind(destination)
    .bind(&event)
    .bind(attempt)
    .fetch_optional(&mut *tx)
    .await?;
    if status.is_none() {
        return Ok(());
    }
    changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    if status.as_deref() == Some("unconfirmed")
        && let (Some(target), Some(client)) = (target, client)
        && target.deliver(client, &event).await
    {
        let mut tx = pool.begin().await?;
        sqlx::query(
            "UPDATE extension_deliveries SET status='delivered'
            WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND status='unconfirmed'",
        )
        .bind(w)
        .bind(c)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        changes::workspace(&mut tx, w).await?;
        tx.commit().await?;
    }
    Ok(())
}

pub(super) fn start(
    pool: PgPool,
    mut draining: watch::Receiver<bool>,
) -> Option<tokio::task::JoinHandle<()>> {
    if TARGETS.get().is_none_or(Vec::is_empty) {
        return None;
    }
    Some(tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        let mut reap = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tokio::select! {
                _=draining.changed()=>break,
                _=tick.tick()=>{let _=dispatch(&pool,&draining).await;},
                _=reap.tick()=>{
                    let _=sqlx::query("DELETE FROM extension_deliveries WHERE due < now()-interval '31 days'")
                        .execute(&pool).await;
                }
            }
        }
    }))
}
