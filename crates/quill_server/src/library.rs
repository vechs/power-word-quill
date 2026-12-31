//! Atomically advance one session version and record the exact operation for replay.
mod foundry;
mod recovery;
use super::*;
use axum::{
    extract::{Path, Query},
    routing::{post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/workspaces/{wid}/catalog", get(catalog))
        .route(
            "/workspaces/{wid}/campaigns/{cid}/recovery",
            get(recovery::page),
        )
        .route(
            "/workspaces/{wid}/campaigns",
            get(campaigns).post(create_campaign),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}",
            get(session).delete(remove),
        )
        .route("/workspaces/{wid}/sessions/{cid}/{sid}/edit", post(edit))
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/edit/speech",
            post(edit_speech),
        )
        .route(
            "/workspaces/{wid}/publish",
            put(publish).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
}
type Key = (Uuid, Uuid, Uuid);
#[derive(Deserialize)]
struct View {
    #[serde(default)]
    view: bool,
    #[serde(default)]
    version_only: bool,
    #[serde(default)]
    recordings: bool,
    #[serde(default)]
    recovery: bool,
    revisions: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateCampaign {
    name: String,
}

async fn create_campaign(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Json(request): Json<CreateCampaign>,
) -> ApiResult<Json<Value>> {
    let name = request.name.trim();
    if name.is_empty() || name.len() > 160 || name.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let mut tx = user.owner(&state.pool, wid).await?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO campaigns(workspace_id,id,name) VALUES($1,$2,$3)")
        .bind(wid)
        .bind(id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    auth::admin::audit(&mut tx, wid, user.id, "Created campaign", None, None, None).await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"name":name})))
}

// List campaign identities without downloading every session, reference or track.
async fn campaigns(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    let rows = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',id,'name',name) FROM campaigns
         WHERE workspace_id=$1 AND ($2::uuid[] IS NULL OR id=ANY($2))
         AND NOT (id=ANY($3)) ORDER BY lower(name),id",
    )
    .bind(wid)
    .bind(m.visible_campaigns())
    .bind(&m.excluded)
    .fetch_all(&mut *tx)
    .await?;
    Ok(Json(rows))
}

async fn catalog(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Query(view): Query<View>,
) -> ApiResult<Json<Value>> {
    if view.view {
        user.account()?;
        if view.recordings {
            return Err(INVALID);
        }
    }
    let (mut tx, m) = if view.recovery {
        if view.revisions.is_some() || view.view {
            return Err(INVALID);
        }
        recovery::snapshot(&state, &user, wid).await?
    } else {
        user.workspace(&state.pool, wid).await?
    };
    // A publisher needs only the version of each copyable session. Apply
    // the same access predicate as a full catalogue, including session lists.
    if let Some(cid) = view.revisions {
        if view.view || view.recordings {
            return Err(INVALID);
        }
        m.check(cid, false)?;
    }
    // Remove inaccessible sessions before selecting the newest references.
    // A browser can also display audio-only or view-only sessions. Do not
    // offer those sessions to clients that persist a transcript locally.
    // Recovery needs a consistent, permission-filtered manifest. Do not list
    // objects at the storage provider or add work to routine catalog polling.
    let rows:Vec<(Value,Option<Value>,Option<Value>)>=sqlx::query_as(
        "SELECT (CASE WHEN $7 THEN jsonb_build_object(
            'id',s.campaign_id::text || '/' || s.id::text,
            'campaign_id',s.campaign_id,'revision',s.version::text)
            WHEN p.user_id IS NULL THEN s.summary ELSE s.summary || jsonb_build_object(
            'access',to_jsonb(p)-'workspace_id'-'campaign_id'-'user_id'-'sessions') END)
             || CASE WHEN $5 THEN jsonb_build_object('updated_at',s.updated) ELSE '{}'::jsonb END,
            CASE WHEN NOT $7 AND coalesce(p.transcript,true) AND row_number() OVER (PARTITION BY s.campaign_id ORDER BY s.updated DESC,s.id)=1 THEN s.refs END,
            CASE WHEN $6 AND s.summary->>'live'='false' THEN COALESCE((
                SELECT jsonb_agg(jsonb_strip_nulls(jsonb_build_object(
                   'track',a.track,'size',u.size,'content_type',u.content_type,'upload_id',u.id,
                   'room',m.room,'opened_ms',m.opened_ms,
                   'room_rolls',CASE WHEN $8 AND m.room IS NOT NULL THEN nullif((
                       SELECT count(*) FROM room_rolls roll
                       WHERE (roll.workspace_id,roll.campaign_id,roll.session_id,roll.room,roll.opened_ms)=
                             (s.workspace_id,s.campaign_id,s.id,m.room,m.opened_ms)),0) END)) ORDER BY a.track)
                FROM audio_tracks a JOIN audio_uploads u ON a.upload_id=u.id
                LEFT JOIN microphone_clocks m ON m.upload_id=u.id
                WHERE (a.workspace_id,a.campaign_id,a.session_id)=(s.workspace_id,s.campaign_id,s.id)
                  AND (p.user_id IS NULL OR (p.audio AND (p.tracks IS NULL OR a.track=ANY(p.tracks))))
            ),'[]'::jsonb) END
         FROM sessions s LEFT JOIN campaign_access p ON (p.workspace_id,p.campaign_id,p.user_id)=(s.workspace_id,s.campaign_id,$4)
         WHERE s.workspace_id=$1 AND NOT s.deleted AND ($2::uuid[] IS NULL OR s.campaign_id=ANY($2))
         AND NOT (s.campaign_id=ANY($3)) AND (p.sessions IS NULL OR s.id=ANY(p.sessions))
         AND ($5 OR p.user_id IS NULL OR (p.copy AND p.transcript))
         ORDER BY s.updated DESC,s.id").bind(wid).bind(view.revisions.map(|id|vec![id]).or_else(|| m.visible_campaigns())).bind(&m.excluded).bind(user.id).bind(view.view).bind(view.recordings).bind(view.revisions.is_some()).bind(view.recovery).fetch_all(&mut *tx).await?;
    let mut sessions = vec![];
    let mut references = vec![];
    let mut recordings = serde_json::Map::new();
    for (s, r, tracks) in rows {
        if let Some(tracks) = tracks {
            recordings.insert(string(&s["id"])?.to_owned(), tracks);
        }
        sessions.push(s);
        if let Some(Value::Array(a)) = r {
            references.extend(a)
        }
    }
    if view.revisions.is_some() {
        return Ok(Json(json!({"sessions":sessions})));
    }
    let name: String = sqlx::query_scalar("SELECT name FROM workspaces WHERE id=$1")
        .bind(wid)
        .fetch_one(&mut *tx)
        .await?;
    let mut catalog = json!({"id":wid,"name":name,"role":m.role,"sessions":sessions,"references":references,"owned_campaigns":m.owned,"campaign_roles":m.roles,"owner_gm_campaigns":m.owner_gm});
    if view.recordings {
        catalog["recordings"] = Value::Object(recordings);
    }
    if view.recovery {
        catalog["recovery"] = recovery::manifest(&mut tx, wid, user.id, &m).await?;
    }
    if view.view {
        // Notebook audiences are separate. A member with no visible sessions
        // still needs a way to open shared notes or leave the campaign.
        let notebooks: Vec<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('campaign_id',c.id,'campaign',c.name,'revision',p.revision)
             FROM campaigns c LEFT JOIN campaign_access p
               ON (p.workspace_id,p.campaign_id,p.user_id)=(c.workspace_id,c.id,$2)
             WHERE c.workspace_id=$1 AND ($3::uuid[] IS NULL OR c.id=ANY($3))
             AND NOT (c.id=ANY($4)) AND NOT EXISTS(
                 SELECT FROM sessions s WHERE (s.workspace_id,s.campaign_id)=(c.workspace_id,c.id)
                 AND NOT s.deleted AND (p.sessions IS NULL OR s.id=ANY(p.sessions)))
             ORDER BY lower(c.name),c.id",
        )
        .bind(wid)
        .bind(user.id)
        .bind(m.visible_campaigns())
        .bind(&m.excluded)
        .fetch_all(&mut *tx)
        .await?;
        catalog["notebooks"] = Value::Array(notebooks);
    }
    Ok(Json(catalog))
}

async fn session(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, sid)): Path<Key>,
    Query(view): Query<View>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&state.pool, wid, cid, sid, false).await?;
    if !policy.transcript || (!policy.copy && !view.view) {
        return Err(DENIED);
    }
    if view.view {
        user.account()?;
    }
    // Check the same copy/view grants before looking up just the revision.
    if view.version_only {
        let version: i64 = sqlx::query_scalar(
            "SELECT version FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted",
        )
        .bind(wid)
        .bind(cid)
        .bind(sid)
        .fetch_one(&mut *tx)
        .await?;
        return Ok(Json(json!({"version": version})));
    }
    let body=sqlx::query_scalar("SELECT body FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted")
        .bind(wid).bind(cid).bind(sid).fetch_one(&mut *tx).await?;
    Ok(Json(body))
}
fn uuid(value: &Value) -> ApiResult<Uuid> {
    value
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or(INVALID)
}
fn string(value: &Value) -> ApiResult<&str> {
    value.as_str().filter(|v| !v.contains('\0')).ok_or(INVALID)
}
fn list(value: &Value) -> ApiResult<&Vec<Value>> {
    value.as_array().ok_or(INVALID)
}
fn validate(body: &Value, cid: Uuid) -> ApiResult<()> {
    for name in ["campaign", "name", "revision"] {
        string(&body[name])?;
    }
    body["live"].as_bool().ok_or(INVALID)?;
    if !body["session_start"].is_null()
        && !body["session_start"]
            .as_f64()
            .is_some_and(|s| s.abs() <= 253_000_000_000.)
    {
        return Err(INVALID);
    }
    for r in list(&body["references"])? {
        if uuid(&r["campaign_id"])? != cid || !r["active"].is_boolean() {
            return Err(INVALID);
        }
        string(&r["campaign"])?;
        string(&r["name"])?;
        for title in list(&r["articles"])? {
            string(title)?;
        }
    }
    let mut ids = HashSet::new();
    let mut notes = HashSet::new();
    for line in list(&body["lines"])? {
        if !ids.insert(uuid(&line["id"])?)
            || !(line["actor"].is_null() || line["actor"].is_string())
            || !matches!(
                string(&line["tag"])?,
                "ic" | "ooc" | "narration" | "rules" | "table" | "unclassified"
            )
        {
            return Err(INVALID);
        }
        for k in ["speaker", "time", "text"] {
            string(&line[k])?;
        }
        if !line["utc_ms"].is_null()
            && !line["utc_ms"]
                .as_i64()
                .is_some_and(|ms| (-62_135_596_800_000..253_402_300_800_000).contains(&ms))
        {
            return Err(INVALID);
        }
        for k in ["start_ms", "duration_ms", "recording_offset_ms"] {
            if !line[k].is_null() && !line[k].is_u64() {
                return Err(INVALID);
            }
        }
        if !line["foundry"].is_null() && !line["foundry"].is_boolean() {
            return Err(INVALID);
        }
        foundry::validate(line)?;
        for n in list(&line["notes"])? {
            if !notes.insert(uuid(&n["id"])?) || n["colour"].as_u64().is_none_or(|c| c > 10) {
                return Err(INVALID);
            }
            string(&n["text"])?;
        }
    }
    Ok(())
}

fn is_splice(body: &Value) -> bool {
    body.get("prefix").is_some() || body.get("suffix").is_some()
}

fn splice(mut body: Value, old: &mut Value) -> ApiResult<Value> {
    if is_splice(&body) {
        let count = |k: &str| {
            body[k]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(INVALID)
        };
        let (p, s) = (count("prefix")?, count("suffix")?);
        let lines = old["lines"].as_array_mut().ok_or(INVALID)?;
        if p.checked_add(s).is_none_or(|v| v > lines.len()) {
            return Err(INVALID);
        }
        let replacement = body["lines"].as_array_mut().ok_or(INVALID)?;
        lines.splice(p..lines.len() - s, replacement.drain(..));
        body["lines"] = old["lines"].take();
    }
    body.as_object_mut().ok_or(INVALID)?.retain(|k, _| {
        matches!(
            k.as_str(),
            "campaign_id"
                | "campaign"
                | "name"
                | "id"
                | "live"
                | "session_start"
                | "references"
                | "lines"
                | "revision"
        )
    });
    Ok(body)
}
fn apply(old: &mut Value, changes: &Value) -> ApiResult<()> {
    let changes = list(changes)?;
    if changes.is_empty() {
        return Err(INVALID);
    }
    let mut by_id = HashMap::new();
    for c in changes {
        if by_id.insert(uuid(&c["id"])?, c).is_some() {
            return Err(INVALID);
        }
    }
    for line in old["lines"].as_array_mut().ok_or(INVALID)? {
        let Some(c) = by_id.remove(&uuid(&line["id"])?) else {
            continue;
        };
        if line["foundry"] == true || line["source"] == "Foundry" {
            return Err(DENIED);
        }
        if c.get("text").is_some_and(|text| text != &line["text"]) {
            // Scores and word alignments belong to the exact spoken text.
            let row = line.as_object_mut().ok_or(INVALID)?;
            row.remove("words");
            row.remove("confidence");
        }
        for (k, v) in c.as_object().ok_or(INVALID)? {
            match k.as_str() {
                "id" => continue,
                "text" | "speaker" | "actor" | "notes" | "tag" => line[k] = v.clone(),
                _ => return Err(INVALID),
            }
        }
    }
    if !by_id.is_empty() {
        return Err(INVALID);
    }
    Ok(())
}

#[derive(Deserialize)]
struct Base {
    base: i64,
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Publish,
    Edit,
    Speech,
    Remove,
}
async fn publish(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Json(body): Json<Value>,
) -> ApiResult<Response> {
    mutate(
        state,
        user,
        (wid, uuid(&body["campaign_id"])?, uuid(&body["id"])?),
        body,
        Action::Publish,
    )
    .await
}
async fn edit(
    State(state): State<AppState>,
    user: User,
    Path(key): Path<Key>,
    Json(body): Json<Value>,
) -> ApiResult<Response> {
    mutate(state, user, key, body, Action::Edit).await
}
async fn edit_speech(
    State(state): State<AppState>,
    user: User,
    Path(key): Path<Key>,
    Json(body): Json<Value>,
) -> ApiResult<Response> {
    mutate(state, user, key, body, Action::Speech).await
}
async fn remove(
    State(state): State<AppState>,
    user: User,
    Path(key): Path<Key>,
    Query(base): Query<Base>,
) -> ApiResult<Response> {
    mutate(
        state,
        user,
        key,
        json!({"base":base.base,"operation_id":Uuid::new_v4()}),
        Action::Remove,
    )
    .await
}
fn success(version: i64) -> Response {
    Json(json!({"version":version})).into_response()
}
// Preserve the original {"kind":...,"payload":...} byte order for operation
// retries across upgrades. Store the exact bytes hashed, even when splice later
// modifies the request in place. This avoids a second full JSON tree and encode.
fn revision(kind: &str, payload: &Value) -> ApiResult<Box<RawValue>> {
    #[derive(Serialize)]
    struct Operation<'a> {
        kind: &'a str,
        payload: &'a Value,
    }
    to_raw_value(&Operation { kind, payload }).map_err(|_| INVALID)
}

async fn mutate(
    state: AppState,
    user: User,
    (wid, cid, sid): Key,
    body: Value,
    action: Action,
) -> ApiResult<Response> {
    if cid.is_nil() {
        return Err(INVALID);
    }
    let op = uuid(&body["operation_id"])?;
    let base = body["base"].as_i64().ok_or(INVALID)?;
    let (mut tx, role) = user.workspace(&state.pool, wid).await?;
    role.check(cid, true)?;
    let access = auth::access::Policy::load(&mut tx, wid, cid, user.id).await?;
    access.session(sid, true)?;
    if !access.transcript
        || (!access.copy && user.account().is_err())
        || (!role.owns(cid)
            && (action == Action::Remove || (action == Action::Publish && !access.publish)))
    {
        return Err(DENIED);
    }
    let kind = match action {
        Action::Publish => "publish",
        Action::Remove => "remove",
        Action::Edit => "edit",
        Action::Speech => {
            access.job(Some(string(&body["track"])?))?;
            "speech"
        }
    };
    let operation = revision(kind, &body)?;
    let hash = Sha256::digest(operation.get().as_bytes()).to_vec();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("{wid}/{cid}/{sid}"))
        .execute(&mut *tx)
        .await?;
    let duplicate:Option<(Vec<u8>,i64)>=sqlx::query_as("SELECT request_hash,version FROM revisions WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND actor=$4 AND operation_id=$5")
        .bind(wid).bind(cid).bind(sid).bind(user.id).bind(op).fetch_optional(&mut *tx).await?;
    if let Some((previous, version)) = duplicate {
        if previous != hash {
            return Err(ApiError(StatusCode::CONFLICT, "Operation ID reused"));
        }
        return Ok(success(version));
    }
    // Keep the same row lock for every writer. Only valid edits and splices
    // need to transfer and decode the old, potentially large transcript.
    let needs_body = match action {
        Action::Publish => is_splice(&body),
        Action::Edit | Action::Speech => true,
        Action::Remove => false,
    };
    let current: Option<(i64, bool, Option<Value>)> = sqlx::query_as(
        "SELECT version,deleted,CASE WHEN version=$4 AND $5 THEN body END
         FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 FOR UPDATE",
    )
    .bind(wid)
    .bind(cid)
    .bind(sid)
    .bind(base)
    .bind(needs_body)
    .fetch_optional(&mut *tx)
    .await?;
    let (version, deleted, prior) = current.unwrap_or((0, true, None));
    if deleted && action == Action::Remove && version > 0 && base == version - 1 {
        return Ok(success(version));
    }
    if base != version {
        return Ok((
            StatusCode::CONFLICT,
            axum::Extension(security::PublicError),
            Json(
                json!({"version":version,"error":"Session changed. Reload and review your edits."}),
            ),
        )
            .into_response());
    }
    if action != Action::Publish && deleted {
        return Err(MISSING);
    }
    let mut prior = prior.unwrap_or(Value::Null);
    let mut updated = match action {
        Action::Publish => splice(body, &mut prior)?,
        Action::Edit | Action::Speech => {
            if action == Action::Speech {
                // Upload replacement and removal also lock this session.
                // Refuse a stale review instead of reinterpreting it as a manual edit.
                sqlx::query(
                    "SELECT 1 FROM inference_jobs j JOIN audio_tracks a
                    USING(workspace_id,campaign_id,session_id,track,upload_id)
                    WHERE (j.workspace_id,j.campaign_id,j.session_id) = ($1,$2,$3)
                    AND j.id=$4 AND j.requester=$5 AND j.version=$6 AND j.track=$7
                    AND j.upload_id=$8 AND j.status='completed' AND j.speech IS NOT NULL
                    FOR SHARE OF j,a",
                )
                .bind(wid)
                .bind(cid)
                .bind(sid)
                .bind(uuid(&body["job_id"])?)
                .bind(user.id)
                .bind(version)
                .bind(string(&body["track"])?)
                .bind(uuid(&body["upload_id"])?)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(ApiError(
                    StatusCode::PRECONDITION_FAILED,
                    "Review input unavailable",
                ))?;
            }
            apply(&mut prior, &body["changes"])?;
            prior
        }
        Action::Remove => json!({}),
    };
    let next = version + 1;
    let removed = action == Action::Remove;
    if !removed {
        validate(&updated, cid)?;
        updated["version"] = json!(next);
    }
    let summary = json!({"id":format!("{cid}/{sid}"),"campaign_id":cid,"campaign":updated["campaign"],"name":updated["name"],"live":updated["live"],"revision":next.to_string()});
    sqlx::query("INSERT INTO sessions(workspace_id,campaign_id,id,version,body,deleted,summary,refs)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
        ON CONFLICT (workspace_id,campaign_id,id) DO UPDATE SET version=$4,body=$5,deleted=$6,updated=now(),summary=$7,refs=$8")
        .bind(wid).bind(cid).bind(sid).bind(next).bind(&updated).bind(removed).bind(summary).bind(&updated["references"]).execute(&mut *tx).await?;
    // A new revision invalidates every pending result based on the old one.
    sqlx::query("UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL
        WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND status IN ('running','queued')")
        .bind(wid).bind(cid).bind(sid).execute(&mut *tx).await?;
    if removed {
        sqlx::query(
            "DELETE FROM room_rolls WHERE (workspace_id,campaign_id,session_id)=($1,$2,$3)",
        )
        .bind(wid)
        .bind(cid)
        .bind(sid)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM microphone_rooms WHERE (workspace_id,campaign_id,session_id)=($1,$2,$3)",
        )
        .bind(wid)
        .bind(cid)
        .bind(sid)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE audio_uploads SET retired=true WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND received<size")
            .bind(wid).bind(cid).bind(sid).execute(&mut *tx).await?;
    }
    sqlx::query("INSERT INTO revisions (workspace_id,campaign_id,session_id,version,actor,operation_id,request_hash,body) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(wid).bind(cid).bind(sid).bind(next).bind(user.id).bind(op).bind(hash).bind(operation.as_ref()).execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(success(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_preserves_existing_retry_hash_input() {
        let payload = json!({
            "prefix": 2, "suffix": 1, "session_start": 123.456,
            "lines": [{"speaker": "Zoë", "text": "A \"bell\"\n🛎", "actor": null,
                       "words": [{"text": "bell", "confidence": 0.99}]}],
            "base": 5, "live": false
        });
        for kind in ["publish", "edit", "speech", "remove"] {
            let before = json!({"kind":kind, "payload":payload});
            let encoded = revision(kind, &payload).expect("encode operation");
            assert_eq!(
                encoded.get().as_bytes(),
                serde_json::to_vec(&before).expect("encode legacy operation")
            );
        }
    }

    #[test]
    fn text_edits_invalidate_scores_without_losing_audio_or_label_edits() {
        let id = Uuid::new_v4();
        let mut session = json!({"lines":[{"id":id,"text":"Ferry","words":[{"text":"Ferry","confidence":0.3}],
            "confidence":0.3,"recording_offset_ms":250}]});
        apply(
            &mut session,
            &json!([{"id":id,"actor":"Guide","text":"Ferry"}]),
        )
        .expect("label edit");
        assert_eq!(session["lines"][0]["words"][0]["confidence"], 0.3);
        apply(&mut session, &json!([{"id":id,"text":"Fairy"}])).expect("correction");
        assert_eq!(
            session["lines"][0],
            json!({"id":id,"text":"Fairy","actor":"Guide","recording_offset_ms":250})
        );
    }
}
