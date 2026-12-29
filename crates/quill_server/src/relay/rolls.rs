//! Store only public numeric roll facts. Never ingest relay messages, speaker
//! names, world document IDs or credentials. Room audio has its own clock.
use super::*;

type Session = (Uuid, Uuid, Uuid);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Roll {
    room: Uuid,
    opened_ms: i64,
    offset_ms: i32,
    revision: i64,
    fingerprint: [u8; 32],
    kind: String,
    total: i32,
    d20: Option<i16>,
}

pub(super) async fn record(
    State(state): State<AppState>,
    user: User,
    Path((w, c, s)): Path<Session>,
    Json(roll): Json<Roll>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let (mut tx, member) = user.workspace(&state.pool, w).await?;
    let gm = member.check(c, true)? == "gm";
    let policy = auth::access::Policy::load(&mut tx, w, c, user.id).await?;
    policy.session(s, true)?;
    policy.new_track()?;
    if !policy.can_cite(s) {
        return Err(DENIED);
    }
    sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR SHARE")
        .bind(w)
        .bind(c)
        .fetch_one(&mut *tx)
        .await?;
    let target = preset(&mut tx, w, c).await?;
    if !target.visible(member.owns(c), gm)
        || target.revision != roll.revision
        || !ORIGINS
            .get()
            .is_some_and(|origins| allowed(origins, &target.relay_url))
    {
        return Err(DENIED);
    }
    if !(0..86_400_000).contains(&roll.offset_ms)
        || roll.total == i32::MIN
        || roll.d20.is_some_and(|d| !(1..=20).contains(&d))
        || !matches!(
            roll.kind.as_str(),
            "roll"
                | "attack"
                | "damage"
                | "spell"
                | "check"
                | "save"
                | "initiative"
                | "healing"
                | "action"
                | "hero_point"
        )
    {
        return Err(INVALID);
    }
    // Serialise writes per session across replicas, including the storage cap
    // and deletion. Never append to a fresh room after a reconnect.
    sqlx::query(
        "SELECT 1 FROM sessions WHERE (workspace_id,campaign_id,id)=($1,$2,$3)
         AND NOT deleted FOR NO KEY UPDATE",
    )
    .bind(w)
    .bind(c)
    .bind(s)
    .fetch_one(&mut *tx)
    .await?;
    // Allow the clock sample's midpoint uncertainty and short network delays.
    // A stopped, offline or unconsented take cannot establish a recording.
    sqlx::query("SELECT 1 FROM microphone_rooms r JOIN microphone_takes t ON t.room=r.id
        WHERE (r.workspace_id,r.campaign_id,r.session_id,r.id)=($1,$2,$3,$4)
        AND (extract(epoch FROM r.opened)*1000)::bigint=$5
        AND r.opened>clock_timestamp()-interval '24 hours'
        AND r.opened+$6::integer*interval '1 millisecond'
             BETWEEN greatest(clock_timestamp()-interval '15 seconds',t.consented-interval '1 second')
             AND clock_timestamp()+interval '1 second'
        AND NOT t.stopped AND t.draft_key IS NOT NULL
        AND t.heartbeat>=clock_timestamp()-interval '15 seconds'
        LIMIT 1 FOR SHARE OF r,t")
        .bind(w).bind(c).bind(s).bind(roll.room).bind(roll.opened_ms).bind(roll.offset_ms)
        .fetch_optional(&mut *tx).await?.ok_or(MISSING)?;
    let existing: Option<(String,i32,Option<i16>)> = sqlx::query_as(
        "SELECT kind,total,d20 FROM room_rolls WHERE (workspace_id,campaign_id,session_id,room,fingerprint)=($1,$2,$3,$4,$5)")
        .bind(w).bind(c).bind(s).bind(roll.room).bind(roll.fingerprint.as_slice())
        .fetch_optional(&mut *tx).await?;
    if let Some(previous) = existing {
        // Different listeners have slightly different estimated offsets. Keep
        // the first receipt and never change its facts or its clock.
        if previous != (roll.kind, roll.total, roll.d20) {
            return Err(ApiError(StatusCode::CONFLICT, "Roll details changed."));
        }
        return Ok(Json(json!({"saved":false})));
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM room_rolls WHERE (workspace_id,campaign_id,session_id)=($1,$2,$3)",
    )
    .bind(w)
    .bind(c)
    .bind(s)
    .fetch_one(&mut *tx)
    .await?;
    if count >= 10_000 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Session roll limit reached.",
        ));
    }
    sqlx::query(
        "INSERT INTO room_rolls(workspace_id,campaign_id,session_id,room,opened_ms,
            offset_ms,id,fingerprint,kind,total,d20) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(w)
    .bind(c)
    .bind(s)
    .bind(roll.room)
    .bind(roll.opened_ms)
    .bind(roll.offset_ms)
    .bind(Uuid::new_v4())
    .bind(roll.fingerprint.as_slice())
    .bind(roll.kind)
    .bind(roll.total)
    .bind(roll.d20)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"saved":true})))
}

pub(super) async fn list(
    State(state): State<AppState>,
    user: User,
    Path((w, c, s)): Path<Session>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, policy) = user.session(&state.pool, w, c, s, false).await?;
    if !policy.transcript || (!policy.copy && user.account().is_err()) {
        return Err(DENIED);
    }
    // Do not expose a restricted room's clock to members without any of
    // its tracks. The optional device reader requires transcript copy access.
    let rows = sqlx::query_scalar(
       "SELECT jsonb_build_object('id',r.id,'room',r.room,'opened_ms',r.opened_ms,
            'offset_ms',r.offset_ms,'event_details',jsonb_strip_nulls(jsonb_build_object(
               'kind',r.kind,'total',r.total,'d20',r.d20)))
        FROM room_rolls r JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id)=(r.workspace_id,r.campaign_id,r.session_id)
        LEFT JOIN campaign_access p ON (p.workspace_id,p.campaign_id,p.user_id)=($1,$2,$4)
        WHERE (r.workspace_id,r.campaign_id,r.session_id)=($1,$2,$3) AND NOT s.deleted
        AND coalesce(p.audio,true) AND (p.tracks IS NULL OR EXISTS (
           SELECT 1 FROM audio_tracks a JOIN microphone_clocks m ON a.upload_id=m.upload_id
           WHERE (a.workspace_id,a.campaign_id,a.session_id)=($1,$2,$3)
           AND a.track=ANY(p.tracks) AND (m.room,m.opened_ms)=(r.room,r.opened_ms)))
        ORDER BY r.opened_ms,r.offset_ms,r.ordinal LIMIT 10000")
        .bind(w).bind(c).bind(s).bind(user.id).fetch_all(&mut *tx).await?;
    Ok(Json(rows))
}
