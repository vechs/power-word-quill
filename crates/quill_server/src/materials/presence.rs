//! Reviewers explicitly join a short-lived head count for one material version.
//! Keep heartbeats off the workspace notification channel.
use super::{discussion::Thread, *};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Heartbeat {
    base: i64,
    lease: Uuid,
    active: bool,
}

pub(super) async fn update(
    State(state): State<AppState>,
    user: User,
    Path(thread): Path<Thread>,
    Json(Heartbeat {
        base,
        lease,
        active,
    }): Json<Heartbeat>,
) -> ApiResult<Json<Value>> {
    if lease.is_nil() {
        return Err(INVALID);
    }
    let (mut tx, role) = thread.authorized(&state, &user, base, false).await?;
    if role == "viewer" {
        return Err(DENIED);
    }
    let Thread { wid, cid, id } = thread;
    if !active {
        // A late close from a previous tab must not remove its replacement.
        sqlx::query("DELETE FROM review_presence WHERE (device,workspace_id,campaign_id,material_id,lease)=($1,$2,$3,$4,$5)")
            .bind(user.device).bind(wid).bind(cid).bind(id).bind(lease).execute(&mut *tx).await?;
        tx.commit().await?;
        return Ok(Json(json!({})));
    }
    sqlx::query("DELETE FROM review_presence WHERE device IN
        (SELECT device FROM review_presence WHERE expires<=now() ORDER BY expires LIMIT 32 FOR UPDATE SKIP LOCKED)")
        .execute(&mut *tx).await?;
    sqlx::query("INSERT INTO review_presence(device,participant,workspace_id,campaign_id,material_id,lease,expires)
         VALUES ($1,$2,$3,$4,$5,$6,now()+interval '45 seconds')
         ON CONFLICT(device) DO UPDATE SET workspace_id=excluded.workspace_id,
            campaign_id=excluded.campaign_id,material_id=excluded.material_id,
            lease=excluded.lease,expires=excluded.expires")
        .bind(user.device).bind(user.id).bind(wid).bind(cid).bind(id).bind(lease).execute(&mut *tx).await?;
    let others: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT p.participant)
         FROM review_presence p JOIN devices d ON d.id=p.device
         WHERE (p.workspace_id,p.campaign_id,p.material_id)=($1,$2,$3)
            AND p.participant<>$4 AND p.expires>now() AND d.expires>now()",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"others":others})))
}
