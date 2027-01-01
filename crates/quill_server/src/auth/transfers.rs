//! The campaign itself changes workspace twice. A staging workspace has no
//! memberships, so even a source administrator cannot browse pending content.
use super::*;
mod policy;
mod scope;

pub(super) async fn inbox(
    State(state): State<AppState>,
    user: User,
) -> ApiResult<Json<Vec<Value>>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    Ok(Json(sqlx::query_scalar(
        "SELECT jsonb_build_object('id',t.id,'workspace_id',t.workspace_id,'workspace_name',w.name,
           'campaign_id',t.campaign_id,'name',c.name,
           'direction',CASE WHEN t.recipient=$1 THEN 'incoming' ELSE 'outgoing' END,
           'allowed_workspaces',ARRAY(
             SELECT m.workspace_id FROM memberships m
             WHERE t.recipient=$1 AND m.user_id=$1 AND m.role='owner' AND m.guest_until IS NULL
              AND m.workspace_id<>t.workspace_id
              AND NOT EXISTS(SELECT FROM campaigns x WHERE x.workspace_id=m.workspace_id AND x.id=t.campaign_id)
              AND NOT EXISTS(SELECT FROM deleted_campaigns x WHERE x.workspace_id=m.workspace_id AND x.campaign_id=t.campaign_id)
           ))
          FROM campaign_transfers t JOIN workspaces w ON w.id=t.workspace_id
          JOIN campaigns c ON c.workspace_id=t.staging AND c.id=t.campaign_id
          WHERE t.recipient=$1 OR t.sender=$1 ORDER BY lower(c.name),t.id"
    ).bind(user.id).fetch_all(&mut *tx).await?))
}

pub(super) async fn stage(
    tx: &mut Tx,
    wid: Uuid,
    cid: Uuid,
    sender: Uuid,
    recipient: Uuid,
) -> ApiResult<()> {
    if sender == recipient {
        return Err(INVALID);
    }
    begin_move(tx, wid, cid, sender, recipient).await?;
    admin::audit(
        tx,
        wid,
        sender,
        "Offered campaign transfer",
        Some(recipient),
        None,
        None,
    )
    .await?;
    crate::changes::workspace(tx, wid).await?;
    Ok(())
}

async fn begin_move(
    tx: &mut Tx,
    wid: Uuid,
    cid: Uuid,
    sender: Uuid,
    recipient: Uuid,
) -> ApiResult<(Uuid, Uuid)> {
    policy::stage(tx, wid, cid, sender, recipient).await?;
    let staging = Uuid::new_v4();
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces(id,name) VALUES ($1,'Campaign transfer')")
        .bind(staging)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO campaign_transfers(id,workspace_id,campaign_id,sender,recipient,staging,scoped)
        VALUES ($1,$2,$3,$4,$5,$6,ARRAY(SELECT user_id FROM memberships WHERE workspace_id=$2 AND campaign_id=$3))")
        .bind(id).bind(wid).bind(cid).bind(sender).bind(recipient).bind(staging).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO deleted_campaigns VALUES($1,$2)")
        .bind(wid)
        .bind(cid)
        .execute(&mut **tx)
        .await?;
    scope::suspend(tx, wid, cid).await?;
    scope::move_content(tx, wid, cid, staging).await?;
    Ok((id, staging))
}

async fn clear(tx: &mut Tx, id: Uuid, staging: Uuid) -> ApiResult<()> {
    sqlx::query("DELETE FROM campaign_transfers WHERE id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM workspaces WHERE id=$1")
        .bind(staging)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// The same owner controls both endpoints. No offer is ever visible outside
// this transaction, and any error rolls back the entire workspace transfer.
pub(super) async fn retain(
    tx: &mut Tx,
    source: Uuid,
    owner: Uuid,
    target: Uuid,
    campaigns: &[Uuid],
) -> ApiResult<()> {
    for &cid in campaigns {
        policy::accept(tx, source, cid, target, owner).await?;
        let (id, staging) = begin_move(tx, source, cid, owner, owner).await?;
        scope::move_content(tx, staging, cid, target).await?;
        scope::finish(tx, source, cid, target, owner).await?;
        clear(tx, id, staging).await?;
    }
    policy::check_quota(tx, target).await?;
    admin::audit(
        tx,
        target,
        owner,
        "Kept campaigns during workspace transfer",
        None,
        None,
        None,
    )
    .await?;
    crate::changes::workspace(tx, target).await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Decision {
    Accept {
        workspace_id: Option<Uuid>,
        name: Option<String>,
    },
    Decline {},
    Cancel {},
}

pub(super) async fn decide(
    State(state): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(choice): Json<Decision>,
) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let (source, cid, staging, sender, recipient): (Uuid, Uuid, Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT workspace_id,campaign_id,staging,sender,recipient FROM campaign_transfers
         WHERE id=$1 AND $2 IN (sender,recipient) FOR UPDATE",
    )
    .bind(id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    let (target, event) = match choice {
        Decision::Cancel {} if user.id == sender => (source, "Cancelled campaign transfer"),
        Decision::Decline {} if user.id == recipient => (source, "Declined campaign transfer"),
        Decision::Accept { workspace_id, name } if user.id == recipient => {
            let destination = match (workspace_id, name) {
                (Some(w), None) if w != source && w != staging => w,
                (None, Some(n)) => new_workspace(&mut tx, recipient, &n).await?.0,
                _ => return Err(INVALID),
            };
            (destination, "Transferred campaign")
        }
        _ => return Err(DENIED),
    };
    // A consistent order also covers simultaneous handoffs in opposite directions.
    sqlx::query("SELECT id FROM workspaces WHERE id IN ($1,$2,$3) ORDER BY id FOR UPDATE")
        .bind(source)
        .bind(staging)
        .bind(target)
        .fetch_all(&mut *tx)
        .await?;
    if target != source {
        policy::accept(&mut tx, staging, cid, target, recipient).await?;
    }
    scope::move_content(&mut tx, staging, cid, target).await?;
    if target == source {
        scope::restore(&mut tx, source, cid).await?;
    } else {
        scope::finish(&mut tx, source, cid, target, recipient).await?;
        policy::check_quota(&mut tx, target).await?;
        admin::audit(
            &mut tx,
            target,
            recipient,
            "Accepted campaign transfer",
            None,
            None,
            None,
        )
        .await?;
        crate::changes::workspace(&mut tx, target).await?;
    }
    admin::audit(&mut tx, source, user.id, event, Some(recipient), None, None).await?;
    clear(&mut tx, id, staging).await?;
    crate::changes::workspace(&mut tx, source).await?;
    tx.commit().await?;
    Ok(if target == source {
        StatusCode::NO_CONTENT.into_response()
    } else {
        Json(json!({"id":target})).into_response()
    })
}
