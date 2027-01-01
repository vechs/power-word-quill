//! Immutable audio chunks behind authenticated recording and worker routes.
use crate::{ApiError, ApiResult, AppState, User, auth::Tx};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::{StreamExt, stream};
use quill_config as env;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{ops::Range, sync::OnceLock};
use uuid::Uuid;

mod clip;
mod intelligence;
pub(crate) use intelligence::schedule_reviews;
mod jobs;
mod maintenance;
mod overview;
pub(crate) mod probe;
pub(crate) mod quota;
mod rooms;
mod scan;
mod storage;
pub(crate) use maintenance::{maintain, request_purge, schedule_purge};

const CHUNK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);
const CHUNK: usize = 8 * 1024 * 1024;
const MAX_BYTES: i64 = 64 * 1024 * 1024 * 1024;
static STORAGE: OnceLock<storage::Storage> = OnceLock::new();

fn unavailable() -> ApiError {
    ApiError(StatusCode::SERVICE_UNAVAILABLE, "Media storage unavailable")
}

pub(crate) fn configure() -> ApiResult<()> {
    STORAGE
        .set(storage::Storage::open()?)
        .map_err(|_| unavailable())
}

fn checksum(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(digest, "{byte:02x}").expect("write to String");
    }
    digest
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .merge(rooms::routes())
        .merge(intelligence::routes())
        .route("/workspaces/{wid}/usage", get(quota::usage).put(quota::set))
        .route("/workspaces/{wid}/sessions/{cid}/{sid}/audio", get(tracks))
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/audio/{track}",
            get(play).put(upload).layer(DefaultBodyLimit::max(CHUNK)),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/audio/{track}/uploads/{uid}",
            get(progress),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/jobs",
            get(jobs::list).post(jobs::queue),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/job-receipts/{operation}",
            get(jobs::receipt),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/jobs/{id}",
            get(jobs::details).delete(jobs::cancel),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/jobs/{id}/{action}",
            post(jobs::control),
        )
        .route(
            "/workspaces/{wid}/workers",
            get(jobs::workers).post(jobs::register),
        )
        .route(
            "/workspaces/{wid}/workers/{id}",
            axum::routing::delete(jobs::revoke),
        )
        .route("/worker/claim", post(jobs::claim))
        .route("/worker/{job}/audio", get(jobs::input))
        .route("/worker/{job}/heartbeat", post(jobs::heartbeat))
        .route(
            "/worker/{job}/complete",
            post(jobs::complete).layer(DefaultBodyLimit::max(CHUNK)),
        )
}

fn bad() -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, "Invalid recording or job request")
}
fn conflict() -> ApiError {
    ApiError(StatusCode::CONFLICT, "Upload or job state changed")
}
fn missing() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "Not found")
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> ApiResult<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(bad)
}
pub(crate) fn valid_track(s: &str) -> bool {
    (1..=80).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn number(s: &str) -> Option<i64> {
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
}
fn parse_upload(value: &str, len: usize) -> Option<(i64, i64)> {
    let (bounds, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = bounds.split_once('-')?;
    let (start, end, total) = (number(start)?, number(end)?, number(total)?);
    (total <= MAX_BYTES
        && start <= end
        && end < total
        && len <= CHUNK
        && end - start + 1 == len as i64)
        .then_some((start, total))
}
fn parse_range(value: &str, size: i64) -> Option<Range<i64>> {
    let (left, right) = value.strip_prefix("bytes=")?.split_once('-')?;
    let bounds = if left.is_empty() {
        (size - number(right)?.min(size))..size
    } else {
        number(left)?..if right.is_empty() {
            size
        } else {
            number(right)?.saturating_add(1).min(size)
        }
    };
    (!bounds.is_empty()).then_some(bounds)
}
fn key(id: Uuid, offset: i64, digest: &str) -> String {
    format!("audio/{id}/{offset}-{digest}")
}

type Session = (Uuid, Uuid, Uuid);
type Track = (Uuid, Uuid, Uuid, String);

#[derive(serde::Deserialize)]
struct TrackOptions {
    overview: Option<bool>,
}

async fn tracks(
    Query(options): Query<TrackOptions>,
    State(s): State<AppState>,
    user: User,
    Path((w, c, t)): Path<Session>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&s.pool, w, c, t, false).await?;
    let mut items=sqlx::query_scalar::<_,Value>("SELECT jsonb_strip_nulls(jsonb_build_object(
        'track',a.track,'size',u.size,'content_type',u.content_type,'upload_id',u.id,
        'room',m.room,'opened_ms',m.opened_ms,
        'peaks',CASE WHEN $4 AND octet_length(u.peak_envelope)=1024 THEN encode(u.peak_envelope,'hex') END)) FROM audio_tracks a
        JOIN audio_uploads u ON a.upload_id=u.id LEFT JOIN microphone_clocks m ON m.upload_id=u.id WHERE a.workspace_id=$1 AND a.campaign_id=$2 AND a.session_id=$3 ORDER BY a.track")
        .bind(w).bind(c).bind(t).bind(options.overview.unwrap_or_default()).fetch_all(&mut *tx).await?;
    items.retain(|row| {
        row["track"]
            .as_str()
            .is_some_and(|name| policy.track(name).is_ok())
    });
    Ok(Json(Value::Array(items)))
}
fn status(offset: i64, size: i64) -> Json<Value> {
    Json(json!({"offset":offset,"size":size,"complete":size==offset}))
}
async fn progress(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, track, id)): Path<(Uuid, Uuid, Uuid, String, Uuid)>,
) -> ApiResult<Json<Value>> {
    let (mut tx, policy) = user.session(&s.pool, w, c, t, true).await?;
    policy.track(&track)?;
    rooms::guard(&mut tx, &user, (w, c, t), &track, id).await?;
    let (offset,size,retired,base):(i64,i64,bool,Option<Uuid>)=sqlx::query_as("SELECT received,size,retired,base_upload FROM audio_uploads WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND track=$4 AND id=$5 AND uploader=$6")
        .bind(w).bind(c).bind(t).bind(&track).bind(id).bind(user.id).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    if retired {
        return Err(ApiError(StatusCode::GONE, "Upload expired"));
    }
    if (if offset == size { Some(id) } else { base }) != current(&mut tx, (w, c, t), &track).await?
    {
        return Err(conflict());
    }
    Ok(status(offset, size))
}
// Publication, retry and the maintenance command share an upload lock.
// Keep it independent of session/member locks while the store is writing.
async fn upload_lock(pool: &sqlx::PgPool, id: Uuid) -> ApiResult<Tx> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,1))")
        .bind(id.to_string())
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

async fn current(tx: &mut Tx, (w, c, t): Session, track: &str) -> ApiResult<Option<Uuid>> {
    Ok(sqlx::query_scalar("SELECT upload_id FROM audio_tracks WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND track=$4")
        .bind(w).bind(c).bind(t).bind(track).fetch_optional(&mut **tx).await?)
}

fn expected_track(headers: &HeaderMap) -> ApiResult<Option<Uuid>> {
    if let Some(value) = headers.get(header::IF_MATCH) {
        if headers.contains_key(header::IF_NONE_MATCH) {
            return Err(bad());
        }
        let raw = value
            .to_str()
            .ok()
            .and_then(|s| s.strip_prefix('"'))
            .and_then(|s| s.strip_suffix('"'))
            .ok_or_else(bad)?;
        return Ok(Some(raw.parse().map_err(|_| bad())?));
    }
    if headers.get(header::IF_NONE_MATCH).is_some_and(|v| v != "*") {
        return Err(bad());
    }
    // Older clients can still create a track but cannot silently overwrite one.
    Ok(None)
}

async fn upload(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, track)): Path<Track>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    if !probe::ready() {
        return Err(unavailable());
    }
    let expected = expected_track(&headers)?;
    let id: Uuid = header(&headers, "upload-id")?.parse().map_err(|_| bad())?;
    let mime = header(&headers, "content-type")?;
    if !valid_track(&track)
        || !matches!(
            mime,
            "audio/ogg" | "audio/wav" | "audio/mpeg" | "audio/mp4" | "audio/flac" | "audio/aiff"
        )
    {
        return Err(bad());
    }
    let (start, total) =
        parse_upload(header(&headers, "content-range")?, body.len()).ok_or_else(bad)?;
    rooms::validate(&track, mime, start, total, &body)?;
    let digest = checksum(&body);
    let length = body.len() as i64;
    let mut tx = upload_lock(&s.pool, id).await?;
    user.lock_workspace(&mut tx, w).await?.check(c, true)?;
    let policy = crate::auth::access::Policy::load(&mut tx, w, c, user.id).await?;
    policy.session(t, true)?;
    policy.track(&track)?;
    sqlx::query("SELECT 1 FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted FOR SHARE")
        .bind(w).bind(c).bind(t).fetch_one(&mut *tx).await?;
    rooms::guard(&mut tx, &user, (w, c, t), &track, id).await?;
    let head = current(&mut tx, (w, c, t), &track).await?;
    if start == 0 {
        let inserted = sqlx::query("INSERT INTO audio_uploads(id,workspace_id,campaign_id,session_id,track,uploader,content_type,size,base_upload)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(id) DO NOTHING")
            .bind(id).bind(w).bind(c).bind(t).bind(&track).bind(user.id).bind(mime).bind(total).bind(expected).execute(&mut *tx).await?;
        if inserted.rows_affected() == 1 {
            quota::check(&mut tx, w).await?;
        }
    }
    let (received,count,base,prior):(i64,i32,Option<Uuid>,Option<Vec<u8>>)=sqlx::query_as(
        "SELECT received,parts,base_upload,peak_envelope FROM audio_uploads WHERE id=$1 AND workspace_id=$2 AND campaign_id=$3
         AND session_id=$4 AND track=$5 AND uploader=$6 AND content_type=$7 AND size=$8 AND NOT retired
         AND NOT EXISTS(SELECT FROM deleted_uploads WHERE id=$1) FOR UPDATE")
        .bind(id).bind(w).bind(c).bind(t).bind(&track).bind(user.id).bind(mime).bind(total)
        .fetch_optional(&mut *tx).await?.ok_or_else(conflict)?;
    if (start == 0 && base != expected) || head != if received == total { Some(id) } else { base } {
        return Err(conflict());
    }
    if received != start {
        let prior = sqlx::query_scalar::<_, String>(
            "SELECT digest FROM audio_chunks WHERE upload_id=$1 AND start_byte=$2",
        )
        .bind(id)
        .bind(start)
        .fetch_optional(&mut *tx)
        .await?;
        if prior.as_ref() == Some(&digest) {
            return Ok(status(received, total));
        }
        return Err(conflict());
    }
    if start == 0 {
        scan::validate(mime, &body, total)?;
    }
    if count >= 131072 {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Too many audio chunks",
        ));
    }
    // Commit ownership *before* touching external storage. A timeout, crash,
    // or lost SQL commit now leaves a durable, retryable intent.
    sqlx::query(
        "INSERT INTO audio_staging(upload_id,start_byte,digest) VALUES($1,$2,$3)
        ON CONFLICT(upload_id,start_byte,digest) DO UPDATE SET touched=clock_timestamp()",
    )
    .bind(id)
    .bind(start)
    .bind(&digest)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut tx = upload_lock(&s.pool, id).await?;
    let offset: i64 =
        sqlx::query_scalar("SELECT received FROM audio_uploads WHERE id=$1 AND NOT retired")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(conflict)?;
    if offset != start {
        // An overlapping request committed this chunk between the two phases.
        user.lock_workspace(&mut tx, w).await?.check(c, true)?;
        let policy = crate::auth::access::Policy::load(&mut tx, w, c, user.id).await?;
        policy.session(t, true)?;
        policy.track(&track)?;
        rooms::guard(&mut tx, &user, (w, c, t), &track, id).await?;
        let same:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM audio_chunks WHERE upload_id=$1 AND start_byte=$2 AND digest=$3)")
            .bind(id).bind(start).bind(&digest).fetch_one(&mut *tx).await?;
        if same
            && current(&mut tx, (w, c, t), &track).await?
                == if offset == total { Some(id) } else { base }
        {
            return Ok(status(offset, total));
        }
        return Err(conflict());
    }
    // The same advisory lock and received offset guard audio and its derivative.
    let peaks = if mime == "audio/wav" && (start == 0 || prior.is_some()) {
        let bytes = body.clone();
        tokio::task::spawn_blocking(move || {
            overview::append(prior, start as u64, total as u64, &bytes)
        })
        .await
        .map_err(|_| unavailable())?
    } else {
        None
    };
    let store = STORAGE.get().ok_or_else(unavailable)?;
    let written = tokio::time::timeout(CHUNK_TIMEOUT, store.write(id, start, &digest, body)).await;
    s.metrics.media_write(matches!(written, Ok(Ok(()))));
    written
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;

    // Re-check after external I/O, even if a session was deleted and restored.
    user.lock_workspace(&mut tx, w).await?.check(c, true)?;
    let policy = crate::auth::access::Policy::load(&mut tx, w, c, user.id).await?;
    policy.session(t, true)?;
    policy.track(&track)?;
    sqlx::query("SELECT 1 FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted FOR UPDATE")
        .bind(w).bind(c).bind(t).fetch_one(&mut *tx).await?;
    rooms::guard(&mut tx, &user, (w, c, t), &track, id).await?;
    if current(&mut tx, (w, c, t), &track).await? != base {
        return Err(conflict());
    }
    let updated = sqlx::query(
        "UPDATE audio_uploads SET received=$2,peak_envelope=$4,updated_at=clock_timestamp(),parts=parts+1
        WHERE id=$1 AND received=$3 AND NOT retired",
    )
    .bind(id)
    .bind(start + length)
    .bind(start)
    .bind(peaks)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict());
    }
    sqlx::query("DELETE FROM audio_staging WHERE upload_id=$1 AND start_byte=$2 AND digest=$3 RETURNING upload_id")
        .bind(id).bind(start).bind(&digest).fetch_one(&mut *tx).await?;
    sqlx::query("INSERT INTO audio_chunks(upload_id,start_byte,length,digest) VALUES($1,$2,$3,$4)")
        .bind(id)
        .bind(start)
        .bind(length)
        .bind(digest)
        .execute(&mut *tx)
        .await?;
    let end = start + length;
    if end == total {
        rooms::finish(&mut tx, &track, id).await?;
        if let Some(previous) = base {
            sqlx::query(
                "UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL
                WHERE upload_id=$1 AND status IN ('queued','running')",
            )
            .bind(previous)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("INSERT INTO audio_tracks(workspace_id,campaign_id,session_id,track,upload_id) VALUES($1,$2,$3,$4,$5) ON CONFLICT(workspace_id,campaign_id,session_id,track) DO UPDATE SET upload_id=EXCLUDED.upload_id")
            .bind(w).bind(c).bind(t).bind(track).bind(id).execute(&mut *tx).await?;
        crate::changes::workspace(&mut tx, w).await?;
    }
    tx.commit().await?;
    Ok(status(end, total))
}
#[derive(serde::Deserialize)]
struct Playback {
    upload_id: Option<Uuid>,
}
async fn play(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, track)): Path<Track>,
    Query(playback): Query<Playback>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (mut tx, policy) = user.session(&s.pool, w, c, t, false).await?;
    policy.track(&track)?;
    if !policy.copy && headers.contains_key(header::AUTHORIZATION) {
        return Err(crate::DENIED);
    }
    let id=sqlx::query_scalar("SELECT upload_id FROM audio_tracks WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND track=$4")
        .bind(w).bind(c).bind(t).bind(track).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    // Browser audio elements cannot attach If-Match to their range requests.
    if playback.upload_id.is_some_and(|expected| expected != id) {
        return Err(ApiError(
            StatusCode::PRECONDITION_FAILED,
            "Recording changed",
        ));
    }
    tx.commit().await?;
    download(s, id, &method, headers, Grant::Reader(w, c, t, user.device)).await
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Input {
    upload: Option<Uuid>,
    window: Option<(i64, i64)>,
}
#[derive(Clone, Copy)]
enum Grant {
    Reader(Uuid, Uuid, Uuid, Uuid),
    Job(Uuid, Input),
}
impl Grant {
    async fn validate(self, s: &AppState, headers: &HeaderMap, id: Uuid) -> ApiResult<()> {
        match self {
            Grant::Reader(w, c, t, device) => {
                let user = crate::auth::playback_user(&s.pool, device, headers).await?;
                let (mut tx, policy) = user.session(&s.pool, w, c, t, false).await?;
                if !policy.copy && headers.contains_key(header::AUTHORIZATION) {
                    return Err(crate::DENIED);
                }
                let track:String=sqlx::query_scalar("SELECT track FROM audio_tracks WHERE workspace_id=$1 AND campaign_id=$2 AND session_id=$3 AND upload_id=$4")
                    .bind(w).bind(c).bind(t).bind(id).fetch_one(&mut *tx).await?;
                policy.track(&track)
            }
            Grant::Job(job, input) => {
                let (_, _, _, current) = jobs::leased(s, job, headers).await?;
                if current != input || current.upload != Some(id) {
                    return Err(crate::DENIED);
                }
                Ok(())
            }
        }
    }
}
async fn verified_chunk(
    store: &'static storage::Storage,
    state: &AppState,
    id: Uuid,
    start: i64,
    len: i64,
    digest: &str,
) -> ApiResult<Bytes> {
    let read = tokio::time::timeout(CHUNK_TIMEOUT, store.verified(id, start, len, digest)).await;
    state.metrics.media_read(matches!(read, Ok(Ok(_))));
    read.map_err(|_| unavailable())?
}
async fn download(
    s: AppState,
    id: Uuid,
    method: &Method,
    headers: HeaderMap,
    grant: Grant,
) -> ApiResult<Response> {
    let (mime, size): (String, i64) =
        sqlx::query_as("SELECT content_type,size FROM audio_uploads WHERE id=$1 AND received=size")
            .bind(id)
            .fetch_optional(&s.pool)
            .await?
            .ok_or_else(missing)?;
    if headers.contains_key(header::IF_MATCH) && expected_track(&headers)? != Some(id) {
        return Err(ApiError(
            StatusCode::PRECONDITION_FAILED,
            "Recording changed",
        ));
    }
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, mime.as_str())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, no-store")
        .header("x-content-type-options", "nosniff")
        .header(header::ETAG, format!("\"{id}\""));
    let bounds = if let Some(value) = headers.get(header::RANGE) {
        let Some(bounds) = value.to_str().ok().and_then(|v| parse_range(v, size)) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response());
        };
        response = response.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{size}", bounds.start, bounds.end - 1),
        );
        bounds
    } else {
        0..size
    };
    if let Grant::Job(
        _,
        Input {
            window: Some(window),
            ..
        },
    ) = grant
        && mime == "audio/wav"
        && (!headers.contains_key(header::RANGE) || !clip::permitted(window, &bounds))
        && clip::canonical(&s, id, size).await?
    {
        return Err(crate::DENIED);
    }
    response = response.header(header::CONTENT_LENGTH, bounds.end - bounds.start);
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        let store = STORAGE.get().ok_or_else(unavailable)?;
        let parts=sqlx::query_as::<_,(i64,i64,String)>("SELECT start_byte,length,digest FROM audio_chunks WHERE upload_id=$1 AND start_byte<$3 AND start_byte+length>$2 ORDER BY start_byte")
            .bind(id).bind(bounds.start).bind(bounds.end).fetch_all(&s.pool).await?;
        let mut cursor = bounds.start;
        for (start, len, _) in &parts {
            if *start > cursor
                || (*start < cursor && cursor != bounds.start)
                || !(1..=CHUNK as i64).contains(len)
            {
                return Err(unavailable());
            }
            cursor = start.checked_add(*len).ok_or_else(unavailable)?;
        }
        if cursor < bounds.end {
            return Err(unavailable());
        }
        // Check the whole immutable chunk even for a partial range. Revalidate
        // after storage I/O and before each chunk is handed to the HTTP stack.
        Body::from_stream(stream::iter(parts).then(move |(start, len, digest)| {
            let range =
                (bounds.start - start).max(0) as usize..(bounds.end - start).min(len) as usize;
            let state = s.clone();
            let request = headers.clone();
            async move {
                // Once headers have been sent, an interrupted stream is invisible to
                // HTTP status counters. Count storage errors before checking grants.
                let data = verified_chunk(store, &state, id, start, len, &digest)
                    .await
                    .map_err(|_| std::io::Error::other("Recording unavailable"))?;
                grant
                    .validate(&state, &request, id)
                    .await
                    .map_err(|_| std::io::Error::other("Recording unavailable"))?;
                Ok::<_, std::io::Error>(data.slice(range))
            }
        }))
    };
    response.body(body).map_err(|_| unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_single_ranges() {
        assert_eq!(parse_range("bytes=2-5", 12), Some(2..6));
        assert_eq!(parse_range("bytes=1-", 12), Some(1..12));
        assert_eq!(parse_range("bytes=-5", 12), Some(7..12));
        assert_eq!(parse_range("bytes=2-100", 12), Some(2..12));
        for input in [
            "bytes=12-",
            "bytes=1-0",
            "bytes=-0",
            "bytes=-",
            "bytes=1-3,5-7",
            "bytes=+1-2",
        ] {
            assert!(parse_range(input, 12).is_none());
        }
    }
    #[test]
    fn resumable_upload_validation() {
        assert_eq!(parse_upload("bytes 2-5/9", 4), Some((2, 9)));
        for input in [
            "bytes 1-2/2",
            "bytes -1-2/4",
            "bytes 1-2/4294967296000",
            "bytes 1-9/20",
            "bytes 1-9223372036854775807/2",
        ] {
            assert!(parse_upload(input, 2).is_none());
        }
        assert!(valid_track("speaker_1"));
        assert!(!valid_track("../notes"));
    }
}
