//! Campaign departure is independent of signing out or deleting a workspace.
use super::*;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Decision {
    Leave {},
    Transfer { successor: Uuid },
    Delete { confirmation: String },
}

pub(super) async fn leave(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(action): Json<Decision>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    // Serialize against departures, new invites, publication and membership
    // changes. No storage I/O or user interaction under the workspace lock.
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
        .bind(wid)
        .fetch_one(&mut *tx)
        .await?;
    let m = user.lock_workspace(&mut tx, wid).await?;
    m.check(cid, false)?;
    sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2")
        .bind(wid)
        .bind(cid)
        .fetch_one(&mut *tx)
        .await?;
    if m.owns(cid) {
        crate::relay::require_detached(&mut tx, wid, Some(cid), user.id).await?;
    }
    let (event, target) = match &action {
        Decision::Leave {} => ("Left campaign", None),
        Decision::Delete { .. } => ("Deleted campaign", None),
        Decision::Transfer { successor } => ("Transferred campaign", Some(*successor)),
    };
    let delete = matches!(action, Decision::Delete { .. });
    match action {
        Decision::Leave {} if !m.owns(cid) => {}
        Decision::Transfer { successor } if m.owns(cid) => {
            if user.id == successor {
                return Err(INVALID);
            }
            sqlx::query("DELETE FROM campaign_access WHERE workspace_id=$1 AND campaign_id=$2 AND user_id=$3")
                .bind(wid).bind(cid).bind(successor).execute(&mut *tx).await?;
            sqlx::query(
                "INSERT INTO campaign_owners(workspace_id,campaign_id,user_id)
                 SELECT $1,$2,$3 FROM memberships
                 WHERE workspace_id=$1 AND user_id=$3 AND guest_until IS NULL AND (campaign_id IS NULL OR campaign_id=$2 OR EXISTS(
          SELECT FROM campaign_departures d WHERE (d.workspace_id,d.user_id,d.campaign_id)=($1,memberships.user_id,$2) AND d.rejoined_as IS NOT NULL))
                 AND NOT EXISTS(SELECT FROM campaign_departures WHERE workspace_id=$1 AND campaign_id=$2 AND user_id=$3 AND rejoined_as IS NULL)
                 ON CONFLICT (workspace_id,campaign_id) DO UPDATE SET user_id=EXCLUDED.user_id
                 RETURNING user_id")
                .bind(wid).bind(cid).bind(successor).fetch_one(&mut *tx).await?;
        }
        Decision::Delete { confirmation } if m.owns(cid) => {
            if confirmation != "DELETE" {
                return Err(INVALID);
            }
        }
        _ => return Err(DENIED),
    }
    if m.owns(cid) {
        sqlx::query("DELETE FROM invitations WHERE workspace_id=$1 AND campaign_id=$2")
            .bind(wid)
            .bind(cid)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "DELETE FROM streams s USING devices d WHERE s.device=d.id AND s.path LIKE $1
         AND ($2 OR d.user_id=$3)",
    )
    .bind(format!("/api/v1/workspaces/{wid}/sessions/{cid}/%"))
    .bind(delete)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    if delete {
        delete_campaign(&mut tx, wid, cid).await?;
    } else {
        depart(&mut tx, wid, cid, user.id, m.campaign == Some(cid)).await?;
    }
    admin::audit(&mut tx, wid, user.id, event, target, None, None).await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    if delete {
        media::request_purge();
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn depart(tx: &mut Tx, wid: Uuid, cid: Uuid, uid: Uuid, scoped: bool) -> ApiResult<()> {
    sqlx::query(
        "UPDATE materials SET recipients=array_remove(recipients,$3),version=version+1
         WHERE workspace_id=$1 AND campaign_id=$2 AND $3=ANY(recipients)",
    )
    .bind(wid)
    .bind(cid)
    .bind(uid)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL
         WHERE workspace_id=$1 AND campaign_id=$2 AND requester=$3 AND status IN ('running','queued')")
        .bind(wid).bind(cid).bind(uid).execute(&mut **tx).await?;
    sqlx::query(
        "UPDATE audio_uploads SET retired=true
         WHERE workspace_id=$1 AND campaign_id=$2 AND uploader=$3 AND received<size",
    )
    .bind(wid)
    .bind(cid)
    .bind(uid)
    .execute(&mut **tx)
    .await?;
    // A new invitation does not restore delegated publication.
    sqlx::query("UPDATE campaign_access SET publish=false, revision=gen_random_uuid() WHERE workspace_id=$1 AND campaign_id=$2 AND user_id=$3")
        .bind(wid).bind(cid).bind(uid).execute(&mut **tx).await?;
    sqlx::query(
        "DELETE FROM campaign_players WHERE workspace_id=$1 AND campaign_id=$2 AND user_id=$3",
    )
    .bind(wid)
    .bind(cid)
    .bind(uid)
    .execute(&mut **tx)
    .await?;
    if scoped {
        // Preserve unrelated explicit grants, including ownership, when
        // the user departs their original single-campaign membership.
        sqlx::query(KEEP_OTHER_CAMPAIGNS)
            .bind(wid)
            .bind(cid)
            .bind(uid)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "DELETE FROM memberships WHERE workspace_id=$1 AND campaign_id=$2 AND user_id=$3",
        )
        .bind(wid)
        .bind(cid)
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    } else {
        sqlx::query(
            "INSERT INTO campaign_departures(workspace_id,campaign_id,user_id) VALUES($1,$2,$3)
             ON CONFLICT (workspace_id,user_id,campaign_id) DO UPDATE SET rejoined_as=NULL",
        )
        .bind(wid)
        .bind(cid)
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

const KEEP_OTHER_CAMPAIGNS: &str =
    "UPDATE memberships m SET campaign_id='00000000-0000-0000-0000-000000000000',role='viewer'
     WHERE m.workspace_id=$1 AND m.campaign_id=$2 AND ($3::uuid IS NULL OR m.user_id=$3)
       AND EXISTS(SELECT FROM campaign_departures d WHERE d.workspace_id=$1 AND d.user_id=m.user_id
                  AND d.campaign_id<>$2 AND d.rejoined_as IS NOT NULL)";

async fn delete_campaign(tx: &mut Tx, wid: Uuid, cid: Uuid) -> ApiResult<()> {
    // Keep the object keys of completed, superseded and interrupted uploads.
    // Once committed, the cleanup worker takes the normal per-upload lock so
    // an outstanding storage write cannot race removal of its last chunk.
    sqlx::query(KEEP_OTHER_CAMPAIGNS)
        .bind(wid)
        .bind(cid)
        .bind(None::<Uuid>)
        .execute(&mut **tx)
        .await?;
    for statement in [
        "INSERT INTO deleted_campaigns VALUES($1,$2)",
        "INSERT INTO deleted_uploads SELECT id FROM audio_uploads WHERE workspace_id=$1 AND campaign_id=$2",
        "INSERT INTO deleted_chunks
         SELECT upload_id,start_byte,digest FROM audio_chunks c JOIN audio_uploads a ON c.upload_id=a.id
          WHERE a.workspace_id=$1 AND a.campaign_id=$2
         UNION
         SELECT upload_id,start_byte,digest FROM audio_staging s JOIN audio_uploads a ON s.upload_id=a.id
          WHERE a.workspace_id=$1 AND a.campaign_id=$2",
        "DELETE FROM audio_staging s USING audio_uploads a
         WHERE s.upload_id=a.id AND a.workspace_id=$1 AND a.campaign_id=$2",
        "DELETE FROM campaign_emojis WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM materials WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM deleted_material_versions WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM campaign_access WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM campaign_owners WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM campaign_departures WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM memberships WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM sessions WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM campaigns WHERE workspace_id=$1 AND id=$2",
    ] {
        sqlx::query(statement).bind(wid).bind(cid).execute(&mut **tx).await?;
    }
    Ok(())
}
