//! Personal campaign GM appointment. Keep the workspace membership unchanged.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    enabled: bool,
    expected: bool,
    confirmation: String,
}

pub(super) async fn change(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(choice): Json<Choice>,
) -> ApiResult<StatusCode> {
    user.account()?;
    if choice.confirmation != "GM" || choice.enabled == choice.expected {
        return Err(INVALID);
    }
    // Lock in departure order. Every document or wizard action takes a shared
    // workspace lock and therefore sees either all of this change or none.
    let mut tx = user.begin(&state.pool).await?;
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
        .bind(wid)
        .fetch_one(&mut *tx)
        .await?;
    let member = Membership::lock(&mut tx, wid, user.id).await?;
    let role = member.check(cid, false)?;
    if !member.owns(cid) {
        return Err(DENIED);
    }
    sqlx::query("SELECT id FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR UPDATE")
        .bind(wid)
        .bind(cid)
        .fetch_one(&mut *tx)
        .await?;
    if choice.expected != member.owner_gm.contains(&cid) || choice.enabled && role == "gm" {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Your role changed. Refresh campaign settings.",
        ));
    }
    let statement = if choice.enabled {
        "INSERT INTO campaign_gm_grants(workspace_id,user_id,campaign_id) VALUES ($1,$2,$3)"
    } else {
        "DELETE FROM campaign_gm_grants WHERE (workspace_id,user_id,campaign_id)=($1,$2,$3)"
    };
    sqlx::query(statement)
        .bind(wid)
        .bind(user.id)
        .bind(cid)
        .execute(&mut *tx)
        .await?;
    let action = if choice.enabled {
        "Enabled owner GM role"
    } else {
        "Disabled owner GM role"
    };
    sqlx::query("INSERT INTO workspace_audit(workspace_id,campaign_id,actor,action,subject,previous_role,next_role)
                 VALUES ($1,$2,$3,$4,$3,$5,$6)")
        .bind(wid).bind(cid).bind(user.id).bind(action).bind(role)
        .bind(if choice.enabled { "gm" } else { "owner" })
        .execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
