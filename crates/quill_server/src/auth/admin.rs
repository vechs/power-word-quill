//! Administrative changes share the workspace lock with campaign departures.
use super::*;

pub(crate) async fn audit(
    tx: &mut Tx,
    wid: Uuid,
    actor: Uuid,
    action: &'static str,
    subject: Option<Uuid>,
    previous: Option<&str>,
    next: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO workspace_audit(workspace_id,actor,action,subject,previous_role,next_role)
                 VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(wid)
    .bind(actor)
    .bind(action)
    .bind(subject)
    .bind(previous)
    .bind(next)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
pub(super) struct Page {
    before: Option<i64>,
}

pub(super) async fn history(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    axum::extract::Query(page): axum::extract::Query<Page>,
) -> ApiResult<Json<Vec<Value>>> {
    let mut tx = user.owner(&state.pool, wid).await?;
    let events = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',a.seq::text,'at',a.at,'actor',coalesce(u.username,'Server operator'),'action',a.action,
            'subject',m.username,'previous',a.previous_role,'next',a.next_role,'campaign_id',a.campaign_id)
         FROM workspace_audit a LEFT JOIN users u ON a.actor=u.id LEFT JOIN users m ON a.subject=m.id
         WHERE a.workspace_id=$1 AND ($2::bigint IS NULL OR a.seq<$2)
         ORDER BY a.seq DESC LIMIT 50",
    )
    .bind(wid)
    .bind(page.before)
    .fetch_all(&mut *tx)
    .await?;
    Ok(Json(events))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    expected_role: String,
    campaign_id: Option<Uuid>,
    role: String,
    confirmation: Option<String>,
    suggestion: Option<Uuid>,
}

pub(super) async fn change(
    State(state): State<AppState>,
    user: User,
    Path((wid, target)): Path<(Uuid, Uuid)>,
    Json(body): Json<Update>,
) -> ApiResult<StatusCode> {
    let transfer = body.role == "owner";
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
        .bind(wid)
        .fetch_one(&mut *tx)
        .await?;
    if user.lock_workspace(&mut tx, wid).await?.role != "owner" {
        return Err(DENIED);
    }
    if user.id == target
        || body.role == body.expected_role
        || !matches!(
            body.role.as_str(),
            "viewer" | "player" | "editor" | "gm" | "owner"
        )
        || (transfer && body.confirmation.as_deref() != Some("TRANSFER"))
    {
        return Err(INVALID);
    }
    let (role, scope): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT role,campaign_id FROM memberships WHERE workspace_id=$1 AND user_id=$2 AND guest_until IS NULL FOR UPDATE",
    )
    .bind(wid)
    .bind(target)
    .fetch_one(&mut *tx)
    .await?;
    if role != body.expected_role || scope != body.campaign_id {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Membership changed. Refresh settings.",
        ));
    }
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT FROM campaign_transfers WHERE workspace_id=$1
         AND ($2 OR sender=$3 OR recipient=$3 OR $3=ANY(scoped)))",
    )
    .bind(wid)
    .bind(transfer)
    .bind(target)
    .fetch_one(&mut *tx)
    .await?
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Resolve the pending campaign transfer first.",
        ));
    }
    hints::consume(&mut tx, wid, target, body.suggestion, &body.role).await?;
    if transfer {
        crate::relay::require_detached(&mut tx, wid, None, user.id).await?;
        if scope.is_some() {
            return Err(INVALID);
        }
        // A previously departed successor cannot take responsibility for a
        // campaign with no other owner without explicitly rejoining first.
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM campaign_departures d WHERE workspace_id=$1 AND user_id=$2
             AND NOT EXISTS(SELECT FROM campaign_owners o WHERE o.workspace_id=$1 AND o.campaign_id=d.campaign_id))")
            .bind(wid).bind(target).fetch_one(&mut *tx).await?;
        if blocked {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Resolve the successor's campaign exceptions before transferring.",
            ));
        }
        // Preserve delegated campaigns and any existing narrower grants.
        sqlx::query(
            "INSERT INTO campaign_departures(workspace_id,campaign_id,user_id,rejoined_as)
                     SELECT workspace_id,campaign_id,$2,$3 FROM campaign_owners
                     WHERE workspace_id=$1 AND user_id<>$2 ON CONFLICT DO NOTHING",
        )
        .bind(wid)
        .bind(target)
        .bind(&role)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM campaign_access a WHERE workspace_id=$1 AND user_id=$2
            AND NOT EXISTS (SELECT FROM campaign_departures d WHERE (d.workspace_id,d.user_id,d.campaign_id)=($1,$2,a.campaign_id))")
            .bind(wid).bind(target).execute(&mut *tx).await?;
        sqlx::query("UPDATE memberships SET role='editor' WHERE workspace_id=$1 AND user_id=$2")
            .bind(wid)
            .bind(user.id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM invitations WHERE workspace_id=$1")
            .bind(wid)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE memberships SET role=$3 WHERE workspace_id=$1 AND user_id=$2")
        .bind(wid)
        .bind(target)
        .bind(&body.role)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE campaign_access SET publish=false, revision=gen_random_uuid() WHERE workspace_id=$1 AND user_id=$2")
        .bind(wid).bind(target).execute(&mut *tx).await?;
    if matches!(body.role.as_str(), "viewer" | "player") {
        sqlx::query(
            "UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL
                    WHERE workspace_id=$1 AND requester=$2 AND status IN ('queued','running')",
        )
        .bind(wid)
        .bind(target)
        .execute(&mut *tx)
        .await?;
    }
    let event = if transfer {
        "Transferred ownership"
    } else if body.suggestion.is_some() {
        "Approved SSO role"
    } else {
        "Changed role"
    };
    audit(
        &mut tx,
        wid,
        user.id,
        event,
        Some(target),
        Some(&role),
        Some(&body.role),
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
