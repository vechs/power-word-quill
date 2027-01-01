//! Admission runs under the same exclusive workspace locks as the move.
//! No storage operations or remote calls can race a partially moved campaign.
use crate::{ApiError, ApiResult, DENIED, INVALID, MISSING, auth::Tx, media, relay};
use axum::http::StatusCode;
use uuid::Uuid;

pub(super) async fn stage(
    tx: &mut Tx,
    wid: Uuid,
    cid: Uuid,
    sender: Uuid,
    successor: Uuid,
) -> ApiResult<()> {
    if sender == successor {
        return Err(INVALID);
    }
    // A workspace invitation alone, a guest seat and a former membership
    // cannot be used as authority to hand off the entire campaign.
    sqlx::query(
        "SELECT 1 FROM memberships m
         LEFT JOIN campaign_departures d ON (d.workspace_id,d.user_id,d.campaign_id)=($1,$3,$2)
         WHERE (m.workspace_id,m.user_id)=($1,$3) AND m.guest_until IS NULL
           AND (d.rejoined_as IS NOT NULL OR
                (d.user_id IS NULL AND (m.campaign_id IS NULL OR m.campaign_id=$2)))
         FOR SHARE OF m",
    )
    .bind(wid)
    .bind(cid)
    .bind(successor)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(MISSING)?;
    relay::require_detached(tx, wid, Some(cid), sender).await?;
    // Incomplete uploads can still have a first chunk in flight outside
    // Postgres. Old retired reservations are preserved with the session.
    // A published proposal is already in materials. Do not move private job
    // prompts, worker scopes or proposals that still require a decision.
    let blocker: Option<i32> = sqlx::query_scalar(
        "SELECT CASE
          WHEN EXISTS (SELECT FROM microphone_rooms WHERE workspace_id=$1 AND campaign_id=$2
                       AND opened>clock_timestamp()-interval '24 hours')
            THEN 1
          WHEN EXISTS (SELECT FROM sessions WHERE workspace_id=$1 AND campaign_id=$2
                       AND NOT deleted AND body->>'live'='true')
            THEN 2
          WHEN EXISTS (SELECT FROM audio_uploads WHERE workspace_id=$1 AND campaign_id=$2
                       AND received<size AND NOT retired)
            THEN 3
          WHEN EXISTS (SELECT FROM inference_jobs WHERE workspace_id=$1 AND campaign_id=$2
                       AND status IN ('running','queued'))
            OR EXISTS (SELECT FROM intelligence_runs WHERE workspace_id=$1 AND campaign_id=$2
                       AND status IN ('running','queued') AND deadline>now())
            THEN 4
          WHEN EXISTS (SELECT FROM material_proposals WHERE workspace_id=$1 AND campaign_id=$2)
            THEN 5
          WHEN EXISTS (SELECT FROM intelligence_runs r WHERE workspace_id=$1 AND campaign_id=$2
                       AND status='completed' AND drafts @> '[{\"decision\":\"pending\"}]'::jsonb
                       AND pwq_run_current(r))
            THEN 6
          END",
    )
    .bind(wid)
    .bind(cid)
    .fetch_one(&mut **tx)
    .await?;
    let reason = match blocker {
        Some(1) => "Close the microphone room before transferring this campaign.",
        Some(2) => "Finish the live session before transferring this campaign.",
        Some(3) => "Complete or retire recording uploads before transferring this campaign.",
        Some(4) => "Finish or cancel queued and running jobs before transferring this campaign.",
        Some(5) => "Resolve pending document suggestions before transferring this campaign.",
        Some(6) => "Resolve pending intelligence drafts before transferring this campaign.",
        None => return Ok(()),
        _ => "Finish pending work before transferring this campaign.",
    };
    Err(ApiError(StatusCode::CONFLICT, reason))
}

pub(super) async fn accept(
    tx: &mut Tx,
    staging: Uuid,
    cid: Uuid,
    destination: Uuid,
    successor: Uuid,
    sender: Uuid,
) -> ApiResult<()> {
    if destination == staging || successor == sender {
        return Err(INVALID);
    }
    let permitted: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM memberships WHERE workspace_id=$1 AND user_id=$2
                        AND role='owner' AND guest_until IS NULL)",
    )
    .bind(destination)
    .bind(successor)
    .fetch_one(&mut **tx)
    .await?;
    if !permitted {
        return Err(DENIED);
    }
    let conflict: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM campaigns WHERE workspace_id=$1 AND id=$2)
             OR EXISTS (SELECT FROM deleted_campaigns WHERE workspace_id=$1 AND campaign_id=$2)",
    )
    .bind(destination)
    .bind(cid)
    .fetch_one(&mut **tx)
    .await?;
    if conflict {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Choose a workspace without a current or deleted copy of this campaign.",
        ));
    }
    Ok(())
}

// Call after moving the uploads and before committing acceptance. Managed
// account limits are additionally enforced by the cloud storage ledger.
pub(super) async fn check_quota(tx: &mut Tx, destination: Uuid) -> ApiResult<()> {
    media::quota::check(tx, destination).await
}
