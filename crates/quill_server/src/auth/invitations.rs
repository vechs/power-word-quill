//! Invitation secrets are returned only on creation. Listing and revocation
//! use independent identifiers and require a browser login in the exact scope.
use super::*;
use axum::extract::Query;

async fn authorised(user: &User, pool: &PgPool, wid: Uuid, scope: Option<Uuid>) -> ApiResult<Tx> {
    user.account()?;
    let (tx, m) = user.workspace(pool, wid).await?;
    if let Some(cid) = scope.filter(|id| !id.is_nil()) {
        m.check(cid, false)?;
        if !m.owns(cid) {
            return Err(DENIED);
        }
    } else if m.role != "owner" {
        return Err(DENIED);
    }
    Ok(tx)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    campaign_id: Option<Uuid>,
    after: Option<Uuid>,
}

pub(super) async fn list(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Vec<Value>>> {
    let mut tx = authorised(&user, &state.pool, wid, page.campaign_id).await?;
    let invitations = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',id,'role',role,'expires',expires,'hold_sessions',hold_sessions)
         FROM invitations WHERE workspace_id=$1 AND campaign_id IS NOT DISTINCT FROM $2
         AND expires>clock_timestamp() AND ($3::uuid IS NULL OR id>$3)
         ORDER BY id LIMIT 50"
    ).bind(wid).bind(page.campaign_id).bind(page.after).fetch_all(&mut *tx).await?;
    Ok(Json(invitations))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    campaign_id: Option<Uuid>,
}

pub(super) async fn revoke(
    State(state): State<AppState>,
    user: User,
    Path((wid, id)): Path<(Uuid, Uuid)>,
    Query(scope): Query<Scope>,
) -> ApiResult<StatusCode> {
    let mut tx = authorised(&user, &state.pool, wid, scope.campaign_id).await?;
    // Deletion races with redemption in one statement. An already used or
    // expired code must never appear to have been successfully cancelled.
    let role: String = sqlx::query_scalar(
        "DELETE FROM invitations WHERE workspace_id=$1 AND campaign_id IS NOT DISTINCT FROM $2
         AND id=$3 AND expires>clock_timestamp() RETURNING role",
    )
    .bind(wid)
    .bind(scope.campaign_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(MISSING)?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Revoked invitation",
        None,
        Some(&role),
        None,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(super) struct Invite {
    role: String,
    campaign_id: Option<Uuid>,
    #[serde(default)]
    hold_sessions: bool,
}
pub(super) async fn invite(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Json(body): Json<Invite>,
) -> ApiResult<Json<Value>> {
    let mut tx = authorised(&user, &state.pool, wid, body.campaign_id).await?;
    if body.hold_sessions && body.campaign_id.is_none_or(|id| id.is_nil())
        || !matches!(body.role.as_str(), "gm" | "editor" | "player" | "viewer")
    {
        return Err(INVALID);
    }
    if let Some(cid) = body.campaign_id.filter(|id| !id.is_nil()) {
        sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR SHARE")
            .bind(wid)
            .bind(cid)
            .fetch_one(&mut *tx)
            .await?;
    }
    let code = secret();
    let id:Uuid=sqlx::query_scalar(
        "INSERT INTO invitations(digest,workspace_id,role,campaign_id,hold_sessions) VALUES($1,$2,$3,$4,$5) RETURNING id",
    )
    .bind(digest(&code))
    .bind(wid)
    .bind(&body.role)
    .bind(body.campaign_id)
    .bind(body.hold_sessions)
    .fetch_one(&mut *tx)
    .await?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Created invitation",
        None,
        None,
        Some(&body.role),
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"invitation":code,"id":id})))
}
pub(super) async fn clear(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = user.owner(&state.pool, wid).await?;
    sqlx::query("DELETE FROM invitations WHERE workspace_id=$1")
        .bind(wid)
        .execute(&mut *tx)
        .await?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Expired invitations",
        None,
        None,
        None,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
