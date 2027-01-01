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
    campaigns: Option<Vec<Uuid>>,
    #[serde(default)]
    keep: Vec<Uuid>,
    workspace_id: Option<Uuid>,
    name: Option<String>,
}

impl Update {
    async fn prepare_transfer(
        &self,
        tx: &mut Tx,
        wid: Uuid,
        owner: Uuid,
        successor: Uuid,
    ) -> ApiResult<()> {
        crate::relay::require_detached(tx, wid, None, owner).await?;
        let mut actual:Vec<Uuid>=sqlx::query_scalar(
            "SELECT c.id FROM campaigns c WHERE c.workspace_id=$1 AND
               NOT EXISTS(SELECT FROM campaign_owners o WHERE (o.workspace_id,o.campaign_id)=(c.workspace_id,c.id) AND o.user_id<>$2)
             ORDER BY c.id FOR UPDATE OF c")
            .bind(wid).bind(owner).fetch_all(&mut **tx).await?;
        let stale = ApiError(
            StatusCode::CONFLICT,
            "Campaigns changed. Review the workspace transfer again.",
        );
        let mut reviewed = self.campaigns.clone().ok_or(stale)?;
        reviewed.sort_unstable();
        if reviewed.windows(2).any(|w| w[0] == w[1]) {
            return Err(INVALID);
        }
        if actual != reviewed {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Campaigns changed. Review the workspace transfer again.",
            ));
        }
        let keep: std::collections::BTreeSet<_> = self.keep.iter().copied().collect();
        if keep.len() != self.keep.len() || keep.iter().any(|c| actual.binary_search(c).is_err()) {
            return Err(INVALID);
        }
        let destination = match (keep.is_empty(), self.workspace_id, self.name.as_deref()) {
            (true, None, None) => None,
            (false, Some(id), None) if id != wid => Some(id),
            (false, None, Some(name)) => Some(new_workspace(tx, owner, name).await?.0),
            _ => return Err(INVALID),
        };
        if let Some(id) = destination {
            transfers::retain(tx, wid, owner, id, &self.keep).await?;
            actual.retain(|c| !keep.contains(c));
        }
        // Inherit every remaining campaign, including any the recipient
        // formerly left, rejoined with a narrower grant or could only view.
        sqlx::query("SET CONSTRAINTS ALL DEFERRED")
            .execute(&mut **tx)
            .await?;
        sqlx::query("DELETE FROM campaign_owners WHERE workspace_id=$1 AND user_id=$2 AND campaign_id=ANY($3)")
            .bind(wid).bind(owner).bind(&actual).execute(&mut **tx).await?;
        sqlx::query("DELETE FROM campaign_departures WHERE workspace_id=$1 AND user_id=$2 AND campaign_id=ANY($3)")
            .bind(wid).bind(successor).bind(&actual).execute(&mut **tx).await?;
        Ok(())
    }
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
    if !transfer
        && (body.campaigns.is_some()
            || body.workspace_id.is_some()
            || body.name.is_some()
            || !body.keep.is_empty())
    {
        return Err(INVALID);
    }
    sqlx::query("SELECT id FROM workspaces WHERE id IN ($1,$2) ORDER BY id FOR UPDATE")
        .bind(wid)
        .bind(body.workspace_id)
        .fetch_all(&mut *tx)
        .await?;
    if user.lock_workspace(&mut tx, wid).await?.role != "owner" {
        return Err(DENIED);
    }
    if user.id == target
        || body.role == body.expected_role
        || !matches!(body.role.as_str(), "viewer" | "player" | "editor" | "owner")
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
        if scope.is_some() {
            return Err(INVALID);
        }
        body.prepare_transfer(&mut tx, wid, user.id, target).await?;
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
