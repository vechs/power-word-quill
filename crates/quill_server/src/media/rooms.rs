//! A microphone invitation locates a shared clock. Existing recording rights
//! and a browser login are required for every operation, including retries.
use super::*;
use crate::{DENIED, INVALID, MISSING, auth::access::Policy};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;

const PREFIX: &str = "pwq-mic-";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/microphone",
            get(status).post(open),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/microphone/{room}",
            post(change).delete(close),
        )
        .layer(DefaultBodyLimit::max(2048))
}

async fn access(s: &AppState, user: &User, (w, c, t): Session) -> ApiResult<(Tx, bool)> {
    user.account()?;
    let (mut tx, member) = user.workspace(&s.pool, w).await?;
    let host = matches!(member.check(c, true)?, "gm" | "owner");
    let policy = Policy::load(&mut tx, w, c, user.id).await?;
    policy.session(t, true)?;
    policy.new_track()?;
    sqlx::query("SELECT id FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted FOR SHARE")
        .bind(w).bind(c).bind(t).fetch_one(&mut *tx).await?;
    Ok((tx, host))
}

async fn open(
    State(s): State<AppState>,
    user: User,
    Path(session @ (w, c, t)): Path<Session>,
) -> ApiResult<Json<Value>> {
    let (mut tx, host) = access(&s, &user, session).await?;
    if !host {
        return Err(DENIED);
    }
    sqlx::query("DELETE FROM microphone_rooms WHERE (workspace_id,campaign_id,session_id)=($1,$2,$3) AND opened<=clock_timestamp()-interval '24 hours'")
        .bind(w).bind(c).bind(t).execute(&mut *tx).await?;
    let room = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO microphone_rooms(workspace_id,campaign_id,session_id,id) VALUES($1,$2,$3,$4)",
    )
    .bind(w)
    .bind(c)
    .bind(t)
    .bind(room)
    .execute(&mut *tx)
    .await?;
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(Json(json!({"room":room})))
}

type Room = (Uuid, Uuid, Uuid, Uuid);

async fn close(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, r)): Path<Room>,
) -> ApiResult<StatusCode> {
    let (mut tx, host) = access(&s, &user, (w, c, t)).await?;
    if !host {
        return Err(DENIED);
    }
    sqlx::query("DELETE FROM microphone_rooms WHERE (workspace_id,campaign_id,session_id,id)=($1,$2,$3,$4) RETURNING id")
        .bind(w).bind(c).bind(t).bind(r).fetch_one(&mut *tx).await?;
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn status(
    State(s): State<AppState>,
    user: User,
    Path(session @ (w, c, t)): Path<Session>,
) -> ApiResult<Json<Value>> {
    let (mut tx, host) = access(&s, &user, session).await?;
    let room:Option<(Uuid,i64)>=sqlx::query_as("SELECT id,(extract(epoch FROM opened)*1000)::bigint FROM microphone_rooms
        WHERE (workspace_id,campaign_id,session_id)=($1,$2,$3) AND opened>clock_timestamp()-interval '24 hours' FOR SHARE")
        .bind(w).bind(c).bind(t).fetch_optional(&mut *tx).await?;
    let Some((id, opened)) = room else {
        return Ok(Json(json!({"host":host,"room":null})));
    };
    let people=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('track',a.track,'mine',participant=$2,
        'id',CASE WHEN participant=$2 THEN a.id END,'state',CASE
          WHEN draft_key IS NULL THEN 'uploaded' WHEN stopped THEN 'stopped'
          WHEN heartbeat<clock_timestamp()-interval '15 seconds' THEN 'offline' ELSE 'recording' END)
        FROM microphone_takes a WHERE room=$1 ORDER BY consented")
        .bind(id).bind(user.id).fetch_all(&mut *tx).await?;
    let now: i64 =
        sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp())*1000)::bigint")
            .fetch_one(&mut *tx)
            .await?;
    Ok(Json(
        json!({"host":host,"room":id,"opened":opened,"now":now,"participants":people}),
    ))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Consent { label: String, consent: bool },
    Tick { id: Uuid },
    Stop { id: Uuid },
    Approve { id: Uuid },
    Discard { id: Uuid },
}

async fn change(
    State(s): State<AppState>,
    user: User,
    Path((w, c, t, r)): Path<Room>,
    Json(change): Json<Change>,
) -> ApiResult<Json<Value>> {
    let (mut tx, _) = access(&s, &user, (w, c, t)).await?;
    sqlx::query("SELECT id FROM microphone_rooms WHERE (workspace_id,campaign_id,session_id,id)=($1,$2,$3,$4)
        AND opened>clock_timestamp()-interval '24 hours' FOR SHARE")
        .bind(w).bind(c).bind(t).bind(r).fetch_one(&mut *tx).await?;
    let notify = !matches!(change, Change::Tick { .. });
    let result = match change {
        Change::Consent { label, consent } => {
            if !consent || !valid_track(&label) || label.len() > 24 {
                return Err(INVALID);
            }
            let id = Uuid::new_v4();
            let track = format!("{PREFIX}{label}-{}", Uuid::new_v4().simple());
            let key = rand::random::<[u8; 32]>();
            sqlx::query("INSERT INTO microphone_takes(id,room,participant,track,draft_key) VALUES($1,$2,$3,$4,$5)")
                .bind(id).bind(r).bind(user.id).bind(&track).bind(key.as_slice()).execute(&mut *tx).await?;
            json!({"track":track,"id":id,"key":STANDARD.encode(key)})
        }
        Change::Tick { id } => {
            sqlx::query("UPDATE microphone_takes SET heartbeat=clock_timestamp() WHERE id=$1 AND room=$2 AND participant=$3 AND NOT stopped RETURNING id")
                .bind(id).bind(r).bind(user.id).fetch_one(&mut *tx).await?;
            json!({})
        }
        Change::Stop { id } => {
            let key:Vec<u8>=sqlx::query_scalar("UPDATE microphone_takes SET stopped=true WHERE id=$1 AND room=$2 AND participant=$3 AND draft_key IS NOT NULL RETURNING draft_key")
                .bind(id).bind(r).bind(user.id).fetch_one(&mut *tx).await?;
            json!({"key":STANDARD.encode(key)})
        }
        Change::Approve { id } => {
            sqlx::query("UPDATE microphone_takes SET approved=true WHERE id=$1 AND room=$2 AND participant=$3 AND stopped AND draft_key IS NOT NULL RETURNING id")
                .bind(id).bind(r).bind(user.id).fetch_one(&mut *tx).await?;
            json!({})
        }
        Change::Discard { id } => {
            sqlx::query("DELETE FROM microphone_takes WHERE id=$1 AND room=$2 AND participant=$3 AND draft_key IS NOT NULL RETURNING id")
                .bind(id).bind(r).bind(user.id).fetch_one(&mut *tx).await?;
            json!({})
        }
    };
    if notify {
        crate::changes::workspace(&mut tx, w).await?;
    }
    tx.commit().await?;
    Ok(Json(result))
}

// Validate in each upload transaction. A participant cannot replace another
// person's take, finish a revoked one, or recycle the consent on a new upload.
pub(super) async fn guard(
    tx: &mut Tx,
    user: &User,
    (w, c, t): Session,
    track: &str,
    id: Uuid,
) -> ApiResult<()> {
    if !track.starts_with(PREFIX) {
        return Ok(());
    }
    user.account()?;
    sqlx::query("SELECT a.id FROM microphone_takes a JOIN microphone_rooms r ON r.id=a.room
        WHERE (r.workspace_id,r.campaign_id,r.session_id)=($1,$2,$3) AND a.track=$4 AND a.participant=$5
        AND a.id=$6 AND a.stopped AND a.approved AND r.opened>clock_timestamp()-interval '24 hours' FOR SHARE OF r,a")
        .bind(w).bind(c).bind(t).bind(track).bind(user.id).bind(id)
        .fetch_optional(&mut **tx).await?.ok_or(MISSING)?;
    Ok(())
}

pub(super) async fn finish(tx: &mut Tx, track: &str, id: Uuid) -> ApiResult<()> {
    if track.starts_with(PREFIX) {
        sqlx::query("INSERT INTO microphone_clocks(upload_id,room,opened_ms)
            SELECT a.id,r.id,(extract(epoch FROM r.opened)*1000)::bigint
            FROM microphone_takes a JOIN microphone_rooms r ON r.id=a.room WHERE a.id=$1 RETURNING upload_id")
            .bind(id).fetch_one(&mut **tx).await?;
        sqlx::query("UPDATE microphone_takes SET draft_key=NULL WHERE id=$1 RETURNING id")
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
    }
    Ok(())
}

pub(super) fn validate(
    track: &str,
    mime: &str,
    start: i64,
    total: i64,
    bytes: &[u8],
) -> ApiResult<()> {
    if !track.starts_with(PREFIX) {
        return Ok(());
    }
    if mime != "audio/wav" || !(46..=44 + 86400 * 32000).contains(&total) || total % 2 != 0 {
        return Err(INVALID);
    }
    if start == 0
        && (bytes.len() < 44
            || &bytes[..4] != b"RIFF"
            || bytes[4..8] != (total as u32 - 8).to_le_bytes()
            || &bytes[8..40]
                != b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data"
            || bytes[40..44] != (total as u32 - 44).to_le_bytes())
    {
        return Err(INVALID);
    }
    Ok(())
}
