//! Only typed runs can reserve managed capacity. Never route arbitrary jobs
//! to a managed provider or silently switch processing locations.
use super::*;

pub(super) struct Credit {
    pub account: Uuid,
    pub region: String,
    pub remaining: i64,
}

pub(super) async fn balance(
    tx: &mut Tx,
    w: Uuid,
    c: Uuid,
    u: Uuid,
    sponsored: bool,
    lock: bool,
) -> ApiResult<Option<Credit>> {
    let payer = if sponsored {
        let Some(payer)=sqlx::query_scalar::<_,Uuid>(
            "SELECT f.account FROM intelligence_sponsors f
             JOIN memberships owner ON owner.workspace_id=f.workspace_id AND owner.user_id=f.account AND owner.role='owner'
             JOIN memberships m ON m.workspace_id=f.workspace_id AND m.user_id=$2
             LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(f.workspace_id,$3,$2)
             WHERE f.workspace_id=$1 AND coalesce(d.rejoined_as,m.role)=ANY(f.roles) FOR SHARE OF f,owner")
            .bind(w).bind(u).bind(c).fetch_optional(&mut **tx).await? else{return Ok(None)};
        payer
    } else {
        u
    };
    // Read the ledger in a separate statement after obtaining the account
    // lock so concurrent reservations across workspaces cannot overspend.
    if lock {
        sqlx::query("SELECT account FROM intelligence_plans WHERE account=$1 FOR UPDATE")
            .bind(payer)
            .fetch_optional(&mut **tx)
            .await?;
    }
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT region, monthly_bytes-COALESCE((SELECT sum(bytes) FROM intelligence_usage
          WHERE account=$1 AND period=date_trunc('month',now() AT TIME ZONE 'UTC')::date),0)::bigint
          FROM intelligence_plans WHERE account=$1 AND valid_until>now()",
    )
    .bind(payer)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(region, remaining)| Credit {
        account: payer,
        region,
        remaining: remaining.max(0),
    }))
}
pub(super) async fn reserve(
    tx: &mut Tx,
    key: Key,
    user: Uuid,
    id: Uuid,
    location: &str,
    bytes: i64,
) -> ApiResult<Option<String>> {
    if location == "workspace" {
        return Ok(None);
    }
    let credit = balance(tx, key.0, key.1, user, location == "sponsored", true)
        .await?
        .ok_or(crate::DENIED)?;
    if credit.remaining < bytes {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Monthly intelligence allowance exhausted",
        ));
    }
    sqlx::query("INSERT INTO intelligence_usage(run,account,bytes) VALUES($1,$2,$3)")
        .bind(id)
        .bind(credit.account)
        .bind(bytes)
        .execute(&mut **tx)
        .await?;
    Ok(Some(credit.region))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sponsorship {
    roles: Vec<String>,
}

pub(super) async fn sponsor(
    State(s): State<AppState>,
    user: User,
    Path(w): Path<Uuid>,
    Json(spec): Json<Sponsorship>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let mut tx = user.owner(&s.pool, w).await?;
    if !spec
        .roles
        .iter()
        .all(|v| matches!(v.as_str(), "gm" | "editor" | "owner"))
        || spec.roles.len() > 3
    {
        return Err(crate::INVALID);
    }
    if spec.roles.is_empty() {
        sqlx::query("DELETE FROM intelligence_sponsors WHERE workspace_id=$1")
            .bind(w)
            .execute(&mut *tx)
            .await?;
    } else {
        if balance(&mut tx, w, Uuid::nil(), user.id, false, false)
            .await?
            .is_none()
        {
            return Err(crate::DENIED);
        }
        sqlx::query(
            "INSERT INTO intelligence_sponsors VALUES($1,$2,$3) ON CONFLICT(workspace_id)
          DO UPDATE SET account=excluded.account,roles=excluded.roles",
        )
        .bind(w)
        .bind(user.id)
        .bind(spec.roles)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE intelligence_runs SET status='cancelled',batches='[]',drafts='[]',lease=NULL,worker_hash=NULL
       WHERE workspace_id=$1 AND location='sponsored' AND status IN ('running','queued','failed')")
       .bind(w).execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
