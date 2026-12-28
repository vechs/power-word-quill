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
    let grant: Option<(Uuid, i64, Option<Uuid>)> = if sponsored {
        sqlx::query_as("SELECT b.payer,b.monthly_bytes,b.campaign_id FROM review_budgets b
         JOIN memberships m ON m.workspace_id=b.workspace_id AND m.user_id=b.payer AND m.role='owner'
         WHERE b.workspace_id=$1 AND b.recipient=$2 AND (b.campaign_id=$3 OR b.campaign_id IS NULL)
         ORDER BY b.campaign_id NULLS LAST LIMIT 1 FOR SHARE OF b,m")
        .bind(w).bind(u).bind(c).fetch_optional(&mut **tx).await?
    } else {
        None
    };
    let payer = if let Some((payer, _, _)) = grant {
        payer
    } else if sponsored {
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
    let cap = if let Some((_, limit, scope)) = grant {
        let spent:i64=sqlx::query_scalar("SELECT coalesce(sum(bytes),0)::bigint FROM intelligence_usage
         WHERE account=$1 AND workspace_id=$2 AND recipient=$3 AND ($4::uuid IS NULL OR campaign_id=$4)
         AND period=date_trunc('month',now() AT TIME ZONE 'UTC')::date")
         .bind(payer).bind(w).bind(u).bind(scope).fetch_one(&mut **tx).await?;
        limit.saturating_sub(spent)
    } else {
        i64::MAX
    };
    Ok(row.map(|(region, remaining)| Credit {
        account: payer,
        region,
        remaining: remaining.min(cap).max(0),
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
    sqlx::query("INSERT INTO intelligence_usage(run,account,bytes,workspace_id,campaign_id,recipient) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id)
        .bind(credit.account)
        .bind(bytes).bind(key.0).bind(key.1).bind((location=="sponsored").then_some(user))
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Budget {
    recipient: Uuid,
    campaign: Option<Uuid>,
    monthly_bytes: i64,
}

pub(super) async fn budget(
    State(s): State<AppState>,
    user: User,
    Path(w): Path<Uuid>,
    Json(b): Json<Budget>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let mut tx = user.owner(&s.pool, w).await?;
    if b.monthly_bytes < 0 || b.recipient == user.id || b.campaign.is_some_and(|v| v.is_nil()) {
        return Err(crate::INVALID);
    }
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM memberships m
      WHERE m.workspace_id=$1 AND m.user_id=$2 AND ($3::uuid IS NULL OR EXISTS(SELECT FROM campaigns WHERE workspace_id=$1 AND id=$3)))
      AND ($4::bigint=0 OR EXISTS(SELECT FROM intelligence_plans WHERE account=$5 AND valid_until>now() AND monthly_bytes>=$4))")
       .bind(w).bind(b.recipient).bind(b.campaign).bind(b.monthly_bytes).bind(user.id).fetch_one(&mut *tx).await?;
    if !valid {
        return Err(crate::INVALID);
    }
    sqlx::query("INSERT INTO review_budgets VALUES($1,$2,$3,$4,$5) ON CONFLICT(workspace_id,campaign_id,recipient)
     DO UPDATE SET monthly_bytes=excluded.monthly_bytes,payer=excluded.payer")
    .bind(w).bind(b.campaign).bind(b.recipient).bind(user.id).bind(b.monthly_bytes).execute(&mut *tx).await?;
    sqlx::query("UPDATE intelligence_runs SET status='cancelled',batches='[]',drafts='[]',lease=NULL,worker_hash=NULL
        WHERE workspace_id=$1 AND requester=$2 AND ($3::uuid IS NULL OR campaign_id=$3)
         AND location='sponsored' AND status IN ('queued','running','failed')")
        .bind(w).bind(b.recipient).bind(b.campaign).execute(&mut *tx).await?;
    crate::changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
