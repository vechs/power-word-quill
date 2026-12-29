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
           || jsonb_strip_nulls(jsonb_build_object('guest_hours',guest_hours))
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
    guest_hours: Option<i32>,
    email: Option<String>,
}
// A separate endpoint prevents older servers from silently ignoring the
// requested duration and issuing a permanent invitation.
pub(super) async fn guest(
    state: State<AppState>,
    user: User,
    wid: Path<Uuid>,
    body: Json<Invite>,
) -> ApiResult<Json<Value>> {
    if body.guest_hours.is_none() {
        return Err(INVALID);
    }
    invite(state, user, wid, body).await
}

pub(super) async fn invite(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Json(body): Json<Invite>,
) -> ApiResult<Json<Value>> {
    let mut tx = authorised(&user, &state.pool, wid, body.campaign_id).await?;
    if body.guest_hours.is_some_and(|hours| {
        !matches!(hours, 6 | 24 | 168)
            || body.role != "viewer"
            || body.campaign_id.is_none_or(|id| id.is_nil())
    }) || body.hold_sessions && body.campaign_id.is_none_or(|id| id.is_nil())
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
    let recipient = body
        .email
        .as_deref()
        .map(crate::mail::address)
        .transpose()?;
    let deliver = state.mail.is_some()
        && recipient.is_some()
        && reserve_delivery(&mut tx, wid, user.id).await?;
    let code = secret();
    let id:Uuid=sqlx::query_scalar(
        "INSERT INTO invitations(digest,workspace_id,role,campaign_id,hold_sessions,guest_hours) VALUES($1,$2,$3,$4,$5,$6) RETURNING id",
    )
    .bind(digest(&code))
    .bind(wid)
    .bind(&body.role)
    .bind(body.campaign_id)
    .bind(body.hold_sessions).bind(body.guest_hours)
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
    // No transaction or database connection may remain pinned during SMTP.
    // A refused message must leave the original manual invitation usable.
    let mut result = json!({"invitation":code,"id":id});
    if let Some(to) = recipient {
        let sent = match state.mail.as_ref() {
            Some(mail) if deliver => mail.send(to, &code).await,
            _ => false,
        };
        result["email_sent"] = json!(sent);
    }
    Ok(Json(result))
}

// One short transaction lock serialises reservations across replicas. Bound both
// an individual sender and the installation (including open-registration sites).
// Failures also count. No address, URL or code is stored in the audit marker.
async fn reserve_delivery(tx: &mut Tx, wid: Uuid, actor: Uuid) -> ApiResult<bool> {
    sqlx::query("SELECT pg_advisory_xact_lock(80818284)")
        .execute(&mut **tx)
        .await?;
    let allowed: bool = sqlx::query_scalar(
        "SELECT count(*) < 120 AND count(*) FILTER (WHERE actor=$1) < 10
         FROM workspace_audit WHERE action='Requested invitation email'
         AND at > statement_timestamp() - interval '1 hour'",
    )
    .bind(actor)
    .fetch_one(&mut **tx)
    .await?;
    if allowed {
        admin::audit(
            tx,
            wid,
            actor,
            "Requested invitation email",
            None,
            None,
            None,
        )
        .await?;
    }
    Ok(allowed)
}
// The workspace owner can expire links across all scopes, including campaigns
// they no longer administer. Reveal only a count and an opaque revision.
pub(super) async fn summary(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let mut tx = user.owner(&state.pool, wid).await?;
    let (count, revision): (i64, String) = sqlx::query_as(
        "SELECT count(*), encode(sha256(convert_to(coalesce(string_agg(id::text, ',' ORDER BY id),''),'UTF8')), 'hex')
         FROM invitations WHERE workspace_id=$1 AND expires>statement_timestamp()"
    ).bind(wid).fetch_one(&mut *tx).await?;
    Ok(Json(json!({"count":count,"revision":revision})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Expiry {
    revision: Option<String>,
}

pub(super) async fn clear(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    Query(preview): Query<Expiry>,
) -> ApiResult<StatusCode> {
    let mut tx = user.owner(&state.pool, wid).await?;
    if let Some(expected) = preview.revision {
        // Check the rows actually deleted, including redemptions that raced
        // with confirmation. A mismatch rolls back the entire transaction.
        let actual: String = sqlx::query_scalar(
            "WITH removed AS (DELETE FROM invitations WHERE workspace_id=$1 AND expires>statement_timestamp() RETURNING id)
             SELECT encode(sha256(convert_to(coalesce(string_agg(id::text, ',' ORDER BY id),''),'UTF8')), 'hex') FROM removed"
        ).bind(wid).fetch_one(&mut *tx).await?;
        if actual != expected {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Invitations changed. Review the new count before expiring them.",
            ));
        }
    } else {
        // Classic clients do not yet request an expiry preview.
        sqlx::query("DELETE FROM invitations WHERE workspace_id=$1")
            .bind(wid)
            .execute(&mut *tx)
            .await?;
    }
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

pub(super) async fn recipient(user: &User, pool: &PgPool) -> ApiResult<Tx> {
    let mut tx = user.begin(pool).await?;
    if !user.login {
        sqlx::query(
            "SELECT id FROM devices WHERE id=$1 AND browser_qr AND approved_by IS NOT NULL",
        )
        .bind(user.device)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DENIED)?;
    }
    Ok(tx)
}

#[derive(Deserialize)]
pub(super) struct Link {
    invitation: String,
}

pub(super) async fn preview(
    State(state): State<AppState>,
    user: User,
    Json(link): Json<Link>,
) -> ApiResult<Json<Value>> {
    let mut tx = recipient(&user, &state.pool).await?;
    let invite = sqlx::query_scalar(
        "SELECT jsonb_build_object('workspace',w.name,'campaign_id',i.campaign_id,
             'campaign',c.name,'role',i.role,'guest_hours',i.guest_hours,'hold_sessions',i.hold_sessions,'expires',i.expires,
             'username',(SELECT username FROM users WHERE id=$2))
         FROM invitations i JOIN workspaces w ON w.id=i.workspace_id
         LEFT JOIN campaigns c ON (c.workspace_id,c.id)=(w.id,i.campaign_id)
         WHERE i.digest=$1 AND i.expires>clock_timestamp() AND (i.reserved_for IS NULL OR i.reserved_for=$2)"
    ).bind(digest(link.invitation.trim())).bind(user.id).fetch_optional(&mut *tx).await?.ok_or(MISSING)?;
    Ok(Json(invite))
}

pub(super) async fn decline(
    State(state): State<AppState>,
    user: User,
    Json(link): Json<Link>,
) -> ApiResult<StatusCode> {
    let mut tx = recipient(&user, &state.pool).await?;
    let wid: Uuid = sqlx::query_scalar(
        "DELETE FROM invitations WHERE digest=$1 AND expires>clock_timestamp()
        AND (reserved_for IS NULL OR reserved_for=$2) RETURNING workspace_id",
    )
    .bind(digest(link.invitation.trim()))
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(MISSING)?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
