//! One persisted, requester-private review per explicit operation. All clients
//! share the same queue. Never accept evidence or provider prompts from a client.
use super::*;
use crate::{DENIED, INVALID};
use quill_intelligence::{Batch, Claim};
use serde::{Deserialize, Serialize};
use sqlx::Row;
mod action_rules;
pub(super) mod dispatch;
mod funding;
mod reconcile;
type Key = (Uuid, Uuid, Uuid);
const MAX_BATCH: usize = 16384;
const MAX_STEPS: usize = 512;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .merge(action_rules::routes())
        .route(
            "/workspaces/{wid}/review-budget",
            axum::routing::put(funding::budget),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/intelligence",
            get(list).post(start),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/intelligence/{id}",
            post(decide),
        )
        .route(
            "/workspaces/{wid}/intelligence-sponsor",
            axum::routing::put(funding::sponsor),
        )
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    operation_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    version: i64,
    tags: Vec<String>,
    location: String,
    #[serde(default)]
    question: String,
    #[serde(default)]
    include_previous: bool,
}

fn changed() -> ApiError {
    ApiError(StatusCode::CONFLICT, "Review changed. Reload the session.")
}
fn too_large() -> ApiError {
    ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        "Narrow the selected transcript or question.",
    )
}
async fn models(tx: &mut Tx) -> ApiResult<Vec<String>> {
    if crate::entitlements::managed() {
        return Ok(sqlx::query_scalar(if crate::entitlements::policy() {
            "SELECT public.pwq_policy_aliases()"
        } else {
            "SELECT public.pwq_model_aliases()"
        })
        .fetch_one(&mut **tx)
        .await?);
    }
    Ok(configured_models())
}

fn configured_models() -> Vec<String> {
    env::var("PWQ_MANAGED_MODELS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 80
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
        })
        .take(24)
        .map(str::to_owned)
        .collect()
}
async fn access(s: &AppState, user: &User, (w, c, t): Key) -> ApiResult<Tx> {
    let (mut tx, p) = user.session(&s.pool, w, c, t, false).await?;
    let m = user.lock_workspace(&mut tx, w).await?;
    let role = m.check(c, false)?;
    if role == "viewer"
        || role == "player"
            && funding::balance(&mut tx, w, c, user.id, true, false)
                .await?
                .is_none()
    {
        return Err(DENIED);
    }
    p.job(None)?;
    Ok(tx)
}
// A replica can disappear after a lease has started. Clean up expired runs
// independently of browser activity, limiting each pass under high load.
pub(crate) fn schedule_reviews(
    pool: sqlx::PgPool,
    metrics: std::sync::Arc<crate::operations::Metrics>,
) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            metrics.review_pass(cleanup(&pool).await);
        }
    });
}

async fn cleanup(pool: &sqlx::PgPool) -> Result<u64, crate::operations::ReviewFailure> {
    use crate::operations::ReviewFailure;
    let mut tx = pool.begin().await.map_err(|_| ReviewFailure::Begin)?;
    expire(&mut tx, None)
        .await
        .map_err(|_| ReviewFailure::Expire)?;
    tx.commit().await.map_err(|_| ReviewFailure::Commit)?;
    // Measure outstanding expired leases only after releasing the cleanup locks.
    let age: i64 = sqlx::query_scalar(
        "SELECT COALESCE(EXTRACT(EPOCH FROM now() - min(expires)), 0)::bigint
        FROM intelligence_runs WHERE status='running' AND expires <= now()",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| ReviewFailure::Observe)?;
    Ok(age.unsigned_abs())
}
async fn expire(tx: &mut Tx, requester: Option<Uuid>) -> ApiResult<()> {
    sqlx::query(
        "WITH retiring AS (
    SELECT id,deadline<=now() OR NOT pwq_run_current(r) OR NOT pwq_run_funded(r) AS discard
    FROM intelligence_runs r WHERE ($1::uuid IS NULL OR requester=$1) AND status IN ('queued','running','failed') AND
    (deadline<=now() OR (status='running' AND expires<=now()) OR
     (status<>'failed' AND (NOT pwq_run_current(r) OR NOT pwq_run_funded(r))))
    LIMIT 256 FOR UPDATE SKIP LOCKED)
    UPDATE intelligence_runs r SET status=CASE WHEN discard THEN 'cancelled' ELSE 'failed' END,
    batches=CASE WHEN discard THEN '[]'::jsonb ELSE batches END,
    drafts=CASE WHEN discard THEN '[]'::jsonb ELSE drafts END,lease=NULL,worker_hash=NULL
    FROM retiring t WHERE r.id=t.id",
    )
    .bind(requester).execute(&mut **tx)
    .await?;
    Ok(())
}
async fn history(tx: &mut Tx, (w, c, t): Key, u: Uuid, id: Option<Uuid>) -> ApiResult<Vec<Value>> {
    let rows:Vec<Value>=sqlx::query_scalar(
    "SELECT jsonb_build_object('id',id,'version',version,'location',location,'question',question,
     'tags',tags,'status',status,'completed',completed,'total',total,'bytes',bytes,'drafts',
     CASE WHEN status='completed' THEN drafts ELSE '[]'::jsonb END,
     'source_sessions',CASE WHEN status='completed' THEN source_sessions ELSE '{}'::jsonb END,
     'prior_excerpts',CASE WHEN status='completed' AND source_sessions<>'{}'::jsonb THEN
        coalesce((SELECT jsonb_object_agg(t.entry->>'id',left(t.entry->>'text',512))
        FROM (SELECT DISTINCT line, (r.source_sessions->>line)::uuid AS sid
              FROM jsonb_array_elements(r.drafts) d,
                   jsonb_array_elements_text(d->'sources') AS ids(line)
              WHERE r.source_sessions ? line) AS cited
        JOIN transcript_search t ON (t.workspace_id,t.campaign_id,t.session_id)=($1,$2,cited.sid)
                                AND t.entry->>'id'=cited.line),'{}'::jsonb)
        ELSE '{}'::jsonb END,
     'anchors',CASE WHEN status='stale' THEN '{}'::jsonb ELSE anchors END,'input_tokens',input_tokens,'output_tokens',output_tokens,'model',model)
     FROM intelligence_runs r WHERE (workspace_id,campaign_id,session_id,requester)=($1,$2,$3,$4)
     AND ($5::uuid IS NULL OR id=$5) AND (status='stale' OR pwq_run_current(r)) ORDER BY created DESC LIMIT 12")
     .bind(w).bind(c).bind(t).bind(u).bind(id).fetch_all(&mut **tx).await?;
    Ok(rows)
}
async fn finish(mut tx: Tx, key: Key, u: Uuid, id: Uuid) -> ApiResult<Json<Value>> {
    let run = history(&mut tx, key, u, Some(id))
        .await?
        .pop()
        .ok_or_else(changed)?;
    crate::changes::account(&mut tx, u).await?;
    tx.commit().await?;
    Ok(Json(run))
}
async fn list(
    State(s): State<AppState>,
    user: User,
    Path(key @ (w, c, t)): Path<Key>,
) -> ApiResult<Json<Value>> {
    let mut tx = access(&s, &user, key).await?;
    expire(&mut tx, Some(user.id)).await?;
    let version: i64 = sqlx::query_scalar(
        "SELECT version FROM sessions WHERE (workspace_id,campaign_id,id)=($1,$2,$3)",
    )
    .bind(w)
    .bind(c)
    .bind(t)
    .fetch_one(&mut *tx)
    .await?;
    let runs = history(&mut tx, key, user.id, None).await?;
    let own = funding::balance(&mut tx, w, c, user.id, false, false).await?;
    let sponsor = funding::balance(&mut tx, w, c, user.id, true, false).await?;
    let roles: Option<Vec<String>> = sqlx::query_scalar(
        "SELECT roles FROM intelligence_sponsors WHERE workspace_id=$1 AND account=$2",
    )
    .bind(w)
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?;
    let members: Vec<Value> = if own.is_some()
        && user.lock_workspace(&mut tx, w).await?.role == "owner"
    {
        sqlx::query_scalar("SELECT jsonb_build_object('id',u.id,'name',u.username,'workspace',b.monthly_bytes,'campaign',a.monthly_bytes)
        FROM memberships m JOIN users u ON m.user_id=u.id
        LEFT JOIN review_budgets b ON b.workspace_id=m.workspace_id AND b.recipient=m.user_id AND b.campaign_id IS NULL
        LEFT JOIN review_budgets a ON a.workspace_id=m.workspace_id AND a.recipient=m.user_id AND a.campaign_id=$2
        WHERE m.workspace_id=$1 AND m.guest_until IS NULL AND m.user_id<>$3 ORDER BY u.username")
        .bind(w).bind(c).bind(user.id).fetch_all(&mut *tx).await?
    } else {
        vec![]
    };
    let aliases = models(&mut tx).await?;
    let available = !crate::entitlements::managed() || !aliases.is_empty();
    tx.commit().await?;
    Ok(Json(
        json!({"members":members,"models":aliases,"version":version,"runs":runs,"managed":available && own.is_some(),"sponsored":available && sponsor.is_some(),
 "remaining_bytes":own.map(|v|v.remaining),"sponsored_remaining_bytes":sponsor.map(|v|v.remaining),"sponsor_roles":roles}),
    ))
}

fn dialogue(lines: &Value, spec: &Spec) -> ApiResult<Vec<Value>> {
    let mut rows = Vec::new();
    for line in quill_intelligence::selected_dialogue(lines.as_array().ok_or(INVALID)?, &spec.tags)
    {
        let text = line["text"].as_str().unwrap_or_default();
        let tag = line["tag"].as_str().unwrap_or("unclassified");
        rows.push(json!({"id":line["id"],"utc_ms":line["utc_ms"].as_i64(),"speaker":line["speaker"],"actor":line["actor"],"text":text,"tag":tag}));
    }
    Ok(rows)
}

async fn start(
    State(s): State<AppState>,
    user: User,
    Path(key @ (w, c, t)): Path<Key>,
    Json(mut spec): Json<Spec>,
) -> ApiResult<Json<Value>> {
    spec.question = spec.question.trim().to_owned();
    if spec.operation_id.is_nil()
        || spec.question.len() > 4096
        || spec.question.contains('\0')
        || spec.include_previous && spec.question.is_empty()
        || !matches!(
            spec.location.as_str(),
            "workspace" | "managed" | "sponsored"
        )
        || !(1..=6).contains(&spec.tags.len())
        || spec.tags.iter().any(|v| {
            !matches!(
                v.as_str(),
                "ic" | "ooc" | "narration" | "rules" | "table" | "unclassified"
            )
        })
    {
        return Err(INVALID);
    }
    let mut tx = access(&s, &user, key).await?;
    expire(&mut tx, Some(user.id)).await?;
    if spec.location != "sponsored" {
        user.lock_workspace(&mut tx, w).await?.check(c, true)?;
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("review/{}", user.id))
        .execute(&mut *tx)
        .await?;
    let fingerprint =
        Sha256::digest(serde_json::to_vec(&(key, &spec)).map_err(|_| INVALID)?).to_vec();
    if let Some((id,prior))=sqlx::query_as::<_,(Uuid,Vec<u8>)>("SELECT id,fingerprint FROM intelligence_runs WHERE workspace_id=$1 AND requester=$2 AND operation_id=$3")
    .bind(w).bind(user.id).bind(spec.operation_id).fetch_optional(&mut *tx).await?{
    if prior!=fingerprint{return Err(changed())}
    return finish(tx,key,user.id,id).await
 }
    if spec.location != "workspace" {
        let aliases = models(&mut tx).await?;
        if crate::entitlements::managed() && aliases.is_empty() {
            return Err(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "Managed models are unavailable",
            ));
        }
        if spec.model.as_ref().is_some_and(|v| !aliases.contains(v)) {
            return Err(INVALID);
        }
    } else if spec.model.is_some() {
        return Err(INVALID);
    }
    check_capacity(&mut tx, user.id).await?;
    let lines:Value=sqlx::query_scalar("SELECT body->'lines' FROM sessions WHERE (workspace_id,campaign_id,id,version)=($1,$2,$3,$4) AND body->>'live'='false' AND NOT deleted")
  .bind(w).bind(c).bind(t).bind(spec.version).fetch_optional(&mut *tx).await?.ok_or_else(changed)?;
    let mut rows = dialogue(&lines, &spec)?;
    if rows.is_empty() {
        return Err(INVALID);
    }
    let mut anchors = json!({t.to_string():spec.version});
    let mut source_sessions = json!({});
    if spec.include_previous {
        // Search all eligible sessions, including older mentions of an actor.
        // Keep the historical dialogue budget independent of the campaign size.
        let terms: Vec<String> = spec
            .question
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|v| v.chars().count() >= 2 && v.len() <= 128)
            .take(64)
            .map(str::to_lowercase)
            .collect();
        if terms.is_empty() {
            return Err(INVALID);
        }
        let previous: Vec<(Uuid, i64, Value)> =
            sqlx::query_as(include_str!("intelligence/evidence.sql"))
                .bind(w)
                .bind(c)
                .bind(t)
                .bind(user.id)
                .bind(terms)
                .bind(&spec.tags)
                .fetch_all(&mut *tx)
                .await?;
        // Merged sessions may retain the same line ID as the original session.
        // Keep the current revision first and never give the model ambiguous citations.
        let mut seen: std::collections::HashSet<String> = rows
            .iter()
            .filter_map(|r| r["id"].as_str().map(str::to_owned))
            .collect();
        for (id, v, data) in previous {
            let before = rows.len();
            rows.extend(dialogue(&data, &spec)?.into_iter().filter(|r| {
                r["id"]
                    .as_str()
                    .is_some_and(|id| seen.insert(id.to_owned()))
            }));
            if rows.len() > before {
                anchors[id.to_string()] = json!(v);
                for row in &rows[before..] {
                    source_sessions[row["id"].as_str().ok_or(INVALID)?] = json!(id);
                }
            }
        }
    }
    let size = quill_intelligence::ReviewSize::measure(&rows, &spec.question);
    let bytes = size.bytes;
    if size.too_large() {
        return Err(too_large());
    }
    let batches =
        quill_intelligence::plan(&rows, &spec.question, MAX_BATCH).map_err(|_| too_large())?;
    if batches.is_empty() || batches.len() > MAX_STEPS {
        return Err(too_large());
    }
    let id = Uuid::new_v4();
    let region = funding::reserve(&mut tx, key, user.id, id, &spec.location, bytes as i64).await?;
    sqlx::query("INSERT INTO intelligence_runs(id,workspace_id,campaign_id,session_id,requester,version,operation_id,fingerprint,location,region,question,tags,anchors,batches,total,bytes,requested_model,source_sessions)
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)")
 .bind(id).bind(w).bind(c).bind(t).bind(user.id).bind(spec.version).bind(spec.operation_id).bind(fingerprint)
 .bind(spec.location).bind(region).bind(spec.question).bind(spec.tags).bind(anchors)
 .bind(sqlx::types::Json(&batches)).bind(batches.len() as i32).bind(bytes as i64).bind(spec.model).bind(source_sessions).execute(&mut *tx).await?;
    finish(tx, key, user.id, id).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    action: String,
    index: Option<usize>,
    title: Option<String>,
    text: Option<String>,
}
async fn decide(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, id)): Path<(Uuid, Uuid, Uuid, Uuid)>,
    Json(action): Json<Action>,
) -> ApiResult<Json<Value>> {
    let key = (w, c, t);
    let mut tx = access(&s, &user, key).await?;
    expire(&mut tx, Some(user.id)).await?;
    if action.action == "retry" {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("review/{}", user.id))
            .execute(&mut *tx)
            .await?;
        check_capacity(&mut tx, user.id).await?;
    }
    let row=sqlx::query("SELECT status,version,drafts,anchors,source_sessions,bytes,location,deadline>now() AS current FROM intelligence_runs r
     WHERE (id,workspace_id,campaign_id,session_id,requester)=($1,$2,$3,$4,$5) AND pwq_run_current(r) FOR UPDATE")
     .bind(id).bind(w).bind(c).bind(t).bind(user.id).fetch_one(&mut *tx).await?;
    let status: &str = row.try_get("status")?;
    match action.action.as_str() {
        "cancel" if matches!(status, "queued" | "running" | "failed") => {
            sqlx::query("UPDATE intelligence_runs SET status='cancelled',lease=NULL,worker_hash=NULL,batches='[]',drafts='[]' WHERE id=$1")
         .bind(id).execute(&mut *tx).await?;
        }
        "delete" if matches!(status, "completed" | "cancelled" | "failed") => {
            sqlx::query("DELETE FROM intelligence_runs WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Ok(Json(json!({"deleted":true})));
        }
        "retry" if status == "failed" && row.try_get::<bool, _>("current")? => {
            let region = funding::reserve(
                &mut tx,
                key,
                user.id,
                id,
                row.try_get("location")?,
                row.try_get("bytes")?,
            )
            .await?;
            sqlx::query(
                "UPDATE intelligence_runs SET status='queued',region=$2,updated=now() WHERE id=$1",
            )
            .bind(id)
            .bind(region)
            .execute(&mut *tx)
            .await?;
        }
        "approve" | "reject" if status == "completed" => {
            let mut drafts: Value = row.try_get("drafts")?;
            let draft = drafts
                .get_mut(action.index.ok_or(INVALID)?)
                .ok_or(INVALID)?;
            if draft["decision"] != "pending" && draft["decision"] != "reconcile" {
                return Err(changed());
            }
            if action.action == "reject" {
                draft["decision"] = json!("rejected")
            } else {
                if let Some(text) = action.text {
                    if text.len() > 4096 || text.contains('\0') {
                        return Err(INVALID);
                    }
                    draft["text"] = json!(text)
                }
                if let Some(title) = action.title {
                    if title.contains('\0') {
                        return Err(INVALID);
                    }
                    draft["title"] = json!(title)
                }
                let kind = draft["category"].as_str().ok_or(INVALID)?;
                let mut text = draft["text"].as_str().ok_or(INVALID)?.to_owned();
                if kind == "Correction" {
                    text = format!(
                        "{}\n{} {}",
                        text,
                        draft["tag"].as_str().unwrap_or_default(),
                        draft["actor"].as_str().unwrap_or_default()
                    );
                }

                let body = json!({"base":0,"kind":"knowledge","category":if matches!(kind,"Correction"|"Highlight"){"Session"}else{kind},
              "visibility":"private","title":draft["title"],"text":text,"status":if draft["status"]=="contradictory"{json!("contradiction")}else{draft["status"].clone()},
              "session":t,"source_version":row.try_get::<i64,_>("version")?,"line":draft["sources"][0],"citation_lines":draft["sources"]});
                let material = if draft["decision"] == "reconcile" {
                    reconcile::save(&mut tx, &user, key, &row, body).await?
                } else {
                    let id = Uuid::new_v4();
                    crate::materials::save_review(&mut tx, &user, (w, c, id), body).await?;
                    id
                };
                draft["decision"] = json!("approved");
                draft["material_id"] = json!(material);
            }
            sqlx::query("UPDATE intelligence_runs SET drafts=$2 WHERE id=$1")
                .bind(id)
                .bind(drafts)
                .execute(&mut *tx)
                .await?;
        }
        _ => return Err(changed()),
    }
    finish(tx, key, user.id, id).await
}

async fn check_capacity(tx: &mut Tx, user: Uuid) -> ApiResult<()> {
    let active:i64=sqlx::query_scalar("SELECT count(*) FROM intelligence_runs WHERE requester=$1 AND status IN ('queued','running')").bind(user).fetch_one(&mut **tx).await?;
    if active >= 3 {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Finish or cancel a review first.",
        ));
    }
    Ok(())
}
