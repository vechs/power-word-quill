//! Worker tokens are scoped to leased inputs, never the session catalogue.
use super::*;
use crate::auth::Tx;
use serde::Deserialize;
use sqlx::Row;
mod plan;
mod speech;

fn allowed(kind: &str) -> bool {
    matches!(kind, "whisper" | "rewhisper" | "llm")
}
fn denied() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, "Worker access denied")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Worker {
    name: String,
    capabilities: Vec<String>,
}
pub(super) async fn register(
    State(s): State<AppState>,
    user: User,
    Path(w): Path<Uuid>,
    Json(spec): Json<Worker>,
) -> ApiResult<Json<Value>> {
    let mut tx = user.owner(&s.pool, w).await?;
    if spec.name.trim().is_empty()
        || spec.name.len() > 100
        || !(1..=3).contains(&spec.capabilities.len())
        || !spec.capabilities.iter().all(|v| allowed(v))
    {
        return Err(bad());
    }
    let token = format!(
        "worker_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO inference_workers(id,workspace_id,name,capabilities,token_hash) VALUES($1,$2,$3,$4,$5)")
        .bind(id).bind(w).bind(spec.name.trim()).bind(&spec.capabilities).bind(Sha256::digest(token.as_bytes()).to_vec()).execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"token":token})))
}
pub(super) async fn workers(
    State(s): State<AppState>,
    user: User,
    Path(w): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let mut tx = user.owner(&s.pool, w).await?;
    let items=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'name',name,'capabilities',capabilities,'last_seen',last_seen,'compute',compute,'models',models) FROM inference_workers WHERE workspace_id=$1 AND token_hash IS NOT NULL ORDER BY name")
        .bind(w).fetch_all(&mut *tx).await?;
    Ok(Json(Value::Array(items)))
}
pub(super) async fn revoke(
    State(s): State<AppState>,
    user: User,
    Path((w, id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = user.owner(&s.pool, w).await?;
    sqlx::query("UPDATE inference_workers SET token_hash=NULL WHERE workspace_id=$1 AND id=$2")
        .bind(w)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL WHERE workspace_id=$1 AND worker_id=$2 AND status='running'").bind(w).bind(id).execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    operation_id: Option<Uuid>,
    kind: String,
    track: Option<String>,
    upload_id: Option<Uuid>,
    version: Option<i64>,
    prompt: Option<String>,
    model: Option<String>,
    compute: Option<String>,
    start_ms: Option<u32>,
    end_ms: Option<u32>,
    not_before_ms: Option<i64>,
    #[serde(default)]
    diarise: bool,
}
pub(super) async fn queue(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t)): Path<Session>,
    Json(spec): Json<Job>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&s.pool, w, c, t, true).await?;
    policy.job(spec.track.as_deref())?;
    if !allowed(&spec.kind)
        || !spec.valid_options()
        || spec
            .prompt
            .as_ref()
            .is_some_and(|p| p.len() > 131072 || p.trim().is_empty() || p.contains('\0'))
    {
        return Err(bad());
    }
    let upload:Option<Uuid>=match (&spec.kind[..],&spec.track) {
        ("llm",None) if spec.prompt.is_some()=>None,
        ("whisper"|"rewhisper",Some(track)) if valid_track(track) && spec.prompt.is_none() => {
            Some(sqlx::query_scalar("SELECT upload_id FROM audio_tracks WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND track=$4")
                .bind(w).bind(c).bind(t).bind(track).fetch_optional(&mut *tx).await?.ok_or_else(missing)?)
        }
        _=>return Err(bad())
    };
    if spec.upload_id.is_some() && spec.upload_id != upload {
        return Err(conflict());
    }
    let id = Uuid::new_v4();
    if let Some(operation) = spec.operation_id {
        // Existing unkeyed clients are unchanged. A keyed request must
        // identify the exact input even when its first transaction rolled back.
        if operation.is_nil() || spec.version.is_none() || spec.upload_id != upload {
            return Err(bad());
        }
        let reserved = sqlx::query(
            "INSERT INTO job_submissions(workspace_id,campaign_id,session_id,requester,operation_id,job_id)
             VALUES($1,$2,$3,$4,$5,$6)
             ON CONFLICT (workspace_id,campaign_id,session_id,requester,operation_id) DO NOTHING",
        )
        .bind(w).bind(c).bind(t).bind(user.id).bind(operation).bind(id)
        .execute(&mut *tx).await?;
        if reserved.rows_affected() == 0 {
            // A worker can already have consumed and erased a prompt. Never
            // infer that a new payload is identical or expose a past result.
            return Err(ApiError(StatusCode::CONFLICT, "Job operation already used"));
        }
    }
    let version:i64=sqlx::query_scalar("INSERT INTO inference_jobs(id,workspace_id,campaign_id,session_id,requester,kind,track,upload_id,prompt,version,model,compute,start_ms,end_ms,not_before,diarise)
        SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,version,$10,$11,$12,$13,to_timestamp($14::bigint/1000.0),$15 FROM sessions WHERE workspace_id=$2 AND campaign_id=$3 AND id=$4 AND NOT deleted RETURNING version")
        .bind(id).bind(w).bind(c).bind(t).bind(user.id).bind(spec.kind).bind(spec.track).bind(upload).bind(spec.prompt)
        .bind(spec.model).bind(spec.compute).bind(spec.start_ms.map(i64::from)).bind(spec.end_ms.map(i64::from)).bind(spec.not_before_ms).bind(spec.diarise)
        .fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    if spec.version.is_some_and(|v| v != version) {
        return Err(conflict());
    }
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"version":version,"status":"queued"})))
}
// Authorise the original track again, independently of any new request.
// This also works after the job has fallen outside the latest 25 results.
pub(super) async fn receipt(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, operation)): Path<(Uuid, Uuid, Uuid, Uuid)>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&s.pool, w, c, t, false).await?;
    policy.job(None)?;
    let receipt = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',j.id,'version',j.version,'status',j.status)
         FROM job_submissions r
         JOIN inference_jobs j ON (j.workspace_id,j.campaign_id,j.session_id,j.requester,j.id)
             =(r.workspace_id,r.campaign_id,r.session_id,r.requester,r.job_id)
         WHERE (r.workspace_id,r.campaign_id,r.session_id,r.requester,r.operation_id)=($1,$2,$3,$4,$5)
           AND pwq_job_access($1,$2,$4,$3,j.track)",
    )
    .bind(w).bind(c).bind(t).bind(user.id).bind(operation)
    .fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    Ok(Json(receipt))
}

#[derive(Deserialize)]
pub(super) struct History {
    #[serde(default)]
    speech: bool,
    #[serde(default)]
    summary: bool,
    #[serde(default)]
    availability: bool,
    #[serde(default)]
    preflight: bool,
    #[serde(default)]
    campaign: bool,
}

pub(super) async fn list(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t)): Path<Session>,
    Query(history): Query<History>,
) -> ApiResult<Json<Value>> {
    let queue = history.campaign
        && history.summary
        && history.availability
        && !history.speech
        && !history.preflight;
    // Require current editor grants for the campaign-wide queue even on
    // a browser that still has a local session snapshot from before a demotion.
    let (mut tx, policy) = user.session(&s.pool, w, c, t, queue).await?;
    policy.job(None)?;
    if history.preflight && history.availability && history.summary && !history.speech {
        // Project distinct capabilities, never worker identifiers or load.
        // A preflight must not read result bodies or compute queue estimates.
        let offers: Vec<Value> = sqlx::query_scalar(include_str!("jobs/offers.sql"))
            .bind(w)
            .fetch_all(&mut *tx)
            .await?;
        return Ok(Json(json!({"offers":offers})));
    }
    let query = if history.speech {
        include_str!("jobs/speech_history.sql")
    } else {
        include_str!("jobs/history.sql")
    };
    let rows = sqlx::query_scalar(query)
        .bind(w)
        .bind(c)
        .bind(t)
        .bind(user.id);
    let rows = if history.speech {
        rows
    } else {
        rows.bind(history.summary)
    };
    let jobs: Vec<Value> = rows.fetch_all(&mut *tx).await?;
    if history.availability && history.summary && !history.speech {
        // Authorised job submitters only need a recent signal for each task.
        // Keep worker registration details and other users' queues private.
        let recent: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT unnest(capabilities) FROM inference_workers
             WHERE workspace_id=$1 AND token_hash IS NOT NULL
               AND last_seen >= now() - interval '2 minutes'",
        )
        .bind(w)
        .fetch_all(&mut *tx)
        .await?;
        // Run the same anonymised preflight for delayed work only. A busy or
        // mismatched worker cannot be diagnosed from task names alone.
        let mut panel = json!({"jobs":jobs,"recent":recent});
        if queue {
            let sessions: Vec<Value> = sqlx::query_scalar(include_str!("jobs/campaign_queue.sql"))
                .bind(w)
                .bind(c)
                .bind(t)
                .bind(user.id)
                .fetch_all(&mut *tx)
                .await?;
            panel["other_sessions"] = Value::Array(sessions);
        }
        if jobs.iter().any(|job| job["queue_state"] == "waiting") {
            let offers: Vec<Value> = sqlx::query_scalar(include_str!("jobs/offers.sql"))
                .bind(w)
                .fetch_all(&mut *tx)
                .await?;
            panel["offers"] = Value::Array(offers);
        }
        return Ok(Json(panel));
    }
    Ok(Json(Value::Array(jobs)))
}
#[derive(Deserialize)]
pub(super) struct Detail {
    #[serde(default)]
    result: bool,
}
pub(super) async fn details(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, id)): Path<(Uuid, Uuid, Uuid, Uuid)>,
    Query(detail): Query<Detail>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&s.pool, w, c, t, false).await?;
    policy.job(None)?;
    // Retrieve one result only on explicit request. The grant applies to
    // the original track even if the active upload has since changed.
    let item = sqlx::query_scalar(if detail.result {
        "SELECT jsonb_build_object(
        'id',j.id,'version',j.version,'track',j.track,'upload_id',j.upload_id,'result',j.result)
        FROM inference_jobs j WHERE j.workspace_id=$1 AND j.campaign_id=$2 AND j.session_id=$3
        AND j.requester=$4 AND j.id=$5 AND j.status='completed' AND j.result IS NOT NULL
        AND pwq_job_access($1,$2,$4,$3,j.track)"
    } else {
        "SELECT jsonb_build_object(
        'id',j.id,'version',j.version,'track',j.track,'upload_id',j.upload_id,'segments',j.speech,'diarise',j.diarise,
        'current_audio',EXISTS(SELECT FROM audio_tracks a WHERE
        (a.workspace_id,a.campaign_id,a.session_id,a.track,a.upload_id)=
        (j.workspace_id,j.campaign_id,j.session_id,j.track,j.upload_id)))
        FROM inference_jobs j WHERE j.workspace_id=$1 AND j.campaign_id=$2 AND j.session_id=$3
        AND j.requester=$4 AND j.id=$5 AND j.speech IS NOT NULL AND pwq_job_access($1,$2,$4,$3,j.track)"
    })
    .bind(w)
    .bind(c)
    .bind(t)
    .bind(user.id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(missing)?;
    Ok(Json(item))
}
pub(super) async fn cancel(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, id)): Path<(Uuid, Uuid, Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let (mut tx, policy) = user.session(&s.pool, w, c, t, false).await?;
    policy.job(None)?;
    sqlx::query("DELETE FROM inference_jobs WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND requester=$4 AND id=$5 AND pwq_job_access($1,$2,$4,$3,track)")
        .bind(w).bind(c).bind(t).bind(user.id).bind(id).execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn hash(headers: &HeaderMap) -> ApiResult<Vec<u8>> {
    let token = header(headers, "authorization")
        .map_err(|_| denied())?
        .strip_prefix("Bearer ")
        .ok_or_else(denied)?;
    Ok(Sha256::digest(token.as_bytes()).to_vec())
}
pub(super) async fn claim(State(s): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let mut tx = s.pool.begin().await?;
    if let Some(reply) = intelligence::dispatch::claim(&mut tx, &headers, &hash(&headers)?).await? {
        tx.commit().await?;
        return Ok(Json(reply));
    }
    let offer = plan::Offer::parse(&headers)?;
    let (worker,w,caps):(Uuid,Uuid,Vec<String>)=sqlx::query_as("UPDATE inference_workers SET last_seen=now(),compute=$2,models=$3 WHERE token_hash=$1 RETURNING id,workspace_id,capabilities")
        .bind(hash(&headers)?).bind(offer.compute).bind(&offer.models).fetch_optional(&mut *tx).await?.ok_or_else(denied)?;
    // Requeue a stalled speech lease at most twice. An old lease can never commit.
    let failed = sqlx::query("UPDATE inference_jobs SET status='failed',lease=NULL,prompt=NULL WHERE workspace_id=$1 AND status='running' AND expires<now() AND (attempts>=3 OR kind='llm')")
        .bind(w).execute(&mut *tx).await?;
    let lease = Uuid::new_v4();
    // All changes to the source, requester or worker cancel pending jobs
    // in the same transaction. Claim only a current job under its row lock.
    let row = sqlx::query(include_str!("jobs/claim.sql"))
        .bind(worker)
        .bind(lease)
        .bind(w)
        .bind(caps)
        .bind(offer.compute)
        .bind(&offer.models)
        .fetch_optional(&mut *tx)
        .await?;
    if row.is_some() || failed.rows_affected() > 0 {
        crate::changes::workspace(&mut tx, w).await?;
    }
    tx.commit().await?;
    let Some(row) = row else {
        return Ok(Json(Value::Null));
    };
    let id: Uuid = row.try_get("id")?;
    Ok(Json(json!({"id":id,"lease":lease,"speech_version":1,
            "diarise":row.try_get::<bool,_>("diarise")?,
            "model":row.try_get::<Option<String>,_>("model")?,
            "compute":row.try_get::<Option<String>,_>("compute")?,
            "start_ms":row.try_get::<Option<i64>,_>("start_ms")?,
            "end_ms":row.try_get::<Option<i64>,_>("end_ms")?,
            "kind":row.try_get::<String,_>("kind")?,"prompt":row.try_get::<Option<String>,_>("prompt")?})))
}

// Pin all inputs through heartbeat/completion. Replacement takes the
// session's exclusive lock. Cancellation and reassignment clear the lease.
pub(super) async fn leased(
    s: &AppState,
    id: Uuid,
    headers: &HeaderMap,
) -> ApiResult<(Tx, Uuid, Uuid, Input)> {
    let lease: Uuid = header(headers, "job-lease")?
        .parse()
        .map_err(|_| denied())?;
    let mut tx = s.pool.begin().await?;
    let row=sqlx::query(
        "SELECT j.workspace_id,j.upload_id,j.start_ms,j.end_ms FROM inference_jobs j
         JOIN inference_workers w ON (w.id,w.workspace_id)=(j.worker_id,j.workspace_id)
         JOIN memberships m ON (m.user_id,m.workspace_id)=(j.requester,j.workspace_id)
         JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id)=(j.workspace_id,j.campaign_id,j.session_id)
         LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(j.workspace_id,j.campaign_id,j.requester)
         WHERE j.id=$1 AND w.token_hash=$2 AND j.lease=$3 AND j.status='running' AND j.expires>clock_timestamp()
         AND (COALESCE(d.rejoined_as,m.role) IN ('owner','editor') OR EXISTS (SELECT FROM campaign_owners o
                 WHERE (o.workspace_id,o.campaign_id,o.user_id)=(j.workspace_id,j.campaign_id,j.requester)))
             AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
             AND (m.campaign_id IS NULL OR m.campaign_id=j.campaign_id OR d.rejoined_as IS NOT NULL)
             AND pwq_job_access(j.workspace_id,j.campaign_id,j.requester,j.session_id,j.track)
         AND s.version=j.version AND NOT s.deleted
         AND (j.upload_id IS NULL OR EXISTS(SELECT FROM audio_tracks a WHERE a.upload_id=j.upload_id))
         FOR SHARE OF w,m,s")
        .bind(id).bind(hash(headers)?).bind(lease).fetch_optional(&mut *tx).await?.ok_or_else(denied)?;
    let input = Input {
        upload: row.try_get("upload_id")?,
        window: match (
            row.try_get::<Option<i64>, _>("start_ms")?,
            row.try_get::<Option<i64>, _>("end_ms")?,
        ) {
            (None, None) => None,
            (Some(start), Some(end)) if start >= 0 && end > start && end <= i64::from(u32::MAX) => {
                Some((start, end))
            }
            _ => return Err(denied()),
        },
    };
    Ok((tx, lease, row.try_get("workspace_id")?, input))
}
pub(super) async fn input(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (_, _, _, input) = leased(&s, id, &headers).await?;
    download(
        s,
        input.upload.ok_or_else(missing)?,
        &method,
        headers,
        Grant::Job(id, input),
    )
    .await
}
pub(super) async fn heartbeat(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    if intelligence::dispatch::update(&s, id, &headers, &hash(&headers)?, None).await? {
        return Ok(StatusCode::NO_CONTENT);
    }
    let (mut tx, lease, _, _) = leased(&s, id, &headers).await?;
    let phase = match headers.get("Job-Phase") {
        None => None,
        Some(value) => match value.to_str().map_err(|_| bad())? {
            phase @ ("preparing" | "transcribing") => Some(phase),
            _ => return Err(bad()),
        },
    };
    let requester: Uuid = sqlx::query_scalar(
        "UPDATE inference_jobs SET expires=clock_timestamp()+interval '2 minutes',
            phase=COALESCE($3,phase)
            WHERE id=$1 AND lease=$2 AND status='running' AND expires>clock_timestamp()
            AND ($3::text IS NULL OR kind IN ('whisper','rewhisper')) RETURNING requester",
    )
    .bind(id)
    .bind(lease)
    .bind(phase)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(conflict)?;
    if phase.is_some() {
        crate::changes::account(&mut tx, requester).await?;
    }
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Completion {
    usage: Option<intelligence::dispatch::Usage>,
    result: Option<String>,
    speech: Option<speech::Speech>,
}
pub(super) async fn complete(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<Completion>,
) -> ApiResult<StatusCode> {
    if intelligence::dispatch::update(
        &s,
        id,
        &headers,
        &hash(&headers)?,
        Some((body.result.as_deref(), body.usage.as_ref())),
    )
    .await?
    {
        return Ok(StatusCode::NO_CONTENT);
    }
    let (mut tx, lease, w, Input { upload, .. }) = leased(&s, id, &headers).await?;
    if body
        .result
        .as_ref()
        .is_some_and(|text| text.len() > 524288 || text.contains('\0'))
    {
        return Err(bad());
    }
    let speech = if let Some(detail) = body.speech {
        let (start, end, diarise): (Option<i64>, Option<i64>, bool) = sqlx::query_as(
            "SELECT start_ms,end_ms,diarise FROM inference_jobs WHERE id=$1 AND lease=$2",
        )
        .bind(id)
        .bind(lease)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(conflict)?;
        if !detail.in_window((start, end)) || (!diarise && detail.has_speakers()) {
            return Err(bad());
        }
        Some(detail.checked(upload, body.result.as_deref())?)
    } else {
        None
    };
    let status = if body.result.is_some() {
        "completed"
    } else {
        "failed"
    };
    let result=sqlx::query("UPDATE inference_jobs SET result=$1,status=$2,speech=$5,finished_at=clock_timestamp(),lease=NULL,prompt=NULL WHERE id=$3 AND lease=$4 AND status='running' AND expires>clock_timestamp()")
        .bind(body.result).bind(status).bind(id).bind(lease).bind(speech).execute(&mut *tx).await?;
    if result.rows_affected() == 0 {
        return Err(conflict());
    }
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// Cancelling preserves the entry but immediately retires its lease. Never
// retain prompts to support retries. A retry requires fresh editor access and
// the original recording and transcript version, locked through the update.
pub(super) async fn control(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, id, action)): Path<(Uuid, Uuid, Uuid, Uuid, String)>,
) -> ApiResult<StatusCode> {
    let retry = match action.as_str() {
        "cancel" => false,
        "retry" => true,
        _ => return Err(missing()),
    };
    let (mut tx, policy) = user.session(&s.pool, w, c, t, retry).await?;
    policy.job(None)?;
    let statement = if retry {
        "UPDATE inference_jobs j SET status='queued',attempts=0,lease=NULL,worker_id=NULL,
            expires=NULL,created_at=clock_timestamp(),not_before=NULL,started_at=NULL,finished_at=NULL,phase=NULL
         FROM sessions s, audio_tracks a
         WHERE (j.workspace_id,j.campaign_id,j.session_id,j.id,j.requester)=($1,$2,$3,$4,$5)
         AND pwq_job_access($1,$2,$5,$3,j.track) AND j.status IN ('failed','cancelled') AND j.kind IN ('whisper','rewhisper')
         AND (s.workspace_id,s.campaign_id,s.id,s.version)=($1,$2,$3,j.version) AND NOT s.deleted
         AND (a.workspace_id,a.campaign_id,a.session_id,a.track,a.upload_id)=($1,$2,$3,j.track,j.upload_id)"
    } else {
        "UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL,phase=NULL
         WHERE (workspace_id,campaign_id,session_id,id,requester)=($1,$2,$3,$4,$5) AND pwq_job_access($1,$2,$5,$3,track)
         AND status IN ('queued','running')"
    };
    let result = sqlx::query(statement)
        .bind(w)
        .bind(c)
        .bind(t)
        .bind(id)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() != 1 {
        return Err(conflict());
    }
    crate::changes::account(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
