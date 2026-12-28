//! Local account policy. The discovery result is a display hint, never a grant.
//! Select one provider per writer database and read live policy per transaction.
use super::*;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
enum Provider {
    SelfHosted,
    Managed,
}
static PROVIDER: OnceLock<Provider> = OnceLock::new();

pub(super) async fn configure(pool: &PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let version: i32 = sqlx::query_scalar("SELECT public.pwq_entitlement_version()")
        .fetch_one(pool)
        .await?;
    let provider = match version {
        0 => Provider::SelfHosted,
        1 => Provider::Managed,
        _ => return Err("Entitlement contract is unavailable or incompatible".into()),
    };
    PROVIDER
        .set(provider)
        .map_err(|_| "Entitlements already configured")?;
    Ok(())
}
pub(crate) fn managed() -> bool {
    matches!(PROVIDER.get(), Some(Provider::Managed))
}

// Never forward a raw database row, payment customer ID or provider price.
#[derive(Serialize, Deserialize)]
struct Plan {
    tier: String,
    storage_gb: i64,
    campaigns: Option<i64>,
    monthly_bytes: i64,
    monthly_usd_micros: i64,
    relay: bool,
    mcp: bool,
    api: bool,
    wizard: bool,
    checkout: bool,
}
#[derive(Default, Serialize, Deserialize)]
struct Billing {
    portal: bool,
    status: Option<String>,
    valid_until: Option<String>,
    grace_until: Option<String>,
    plans: Vec<Plan>,
}
#[derive(Serialize, Deserialize)]
struct Storage {
    used_bytes: Option<i64>,
    limit_bytes: Option<i64>,
}
#[derive(Serialize, Deserialize)]
struct Campaigns {
    owned: i64,
    limit: Option<i64>,
}
#[derive(Serialize, Deserialize)]
struct Intelligence {
    monthly_bytes: i64,
    used_bytes: i64,
    monthly_usd_micros: Option<i64>,
    used_usd_micros: i64,
}
#[derive(Serialize, Deserialize)]
struct Features {
    managed_intelligence: bool,
    managed_foundry_relay: bool,
    campaign_wizard: bool,
    developer_api: bool,
    hosted_mcp: bool,
}
#[derive(Serialize, Deserialize)]
struct Account {
    tier: Option<String>,
    storage: Storage,
    campaigns: Campaigns,
    intelligence: Intelligence,
    capabilities: Features,
    billing: Billing,
}
trait EntitlementProvider {
    async fn account(tx: &mut auth::Tx, id: Uuid) -> ApiResult<Account>;
}
struct SelfHosted;
struct Managed;

impl EntitlementProvider for SelfHosted {
    async fn account(tx: &mut auth::Tx, id: Uuid) -> ApiResult<Account> {
        let (owned,monthly_bytes,used_bytes,wizard) : (i64,i64,i64,bool)=sqlx::query_as(
        "SELECT (SELECT count(*) FROM campaigns c JOIN memberships m
           ON c.workspace_id=m.workspace_id AND m.role='owner'
           LEFT JOIN campaign_owners o ON (c.workspace_id,c.id)=(o.workspace_id,o.campaign_id)
           WHERE coalesce(o.user_id,m.user_id)=$1),
         coalesce((SELECT monthly_bytes FROM intelligence_plans WHERE account=$1 AND valid_until>now()),0),
         coalesce((SELECT sum(bytes)::bigint FROM intelligence_usage WHERE account=$1
           AND period=date_trunc('month',now() AT TIME ZONE 'UTC')::date),0),
         public.pwq_wizard_allowed($1,$2)")
         .bind(id).bind(wizard::REQUIRE_PLAN.get()!=Some(&false)).fetch_one(&mut **tx).await?;
        Ok(Account {
            tier: None,
            storage: Storage {
                used_bytes: None,
                limit_bytes: None,
            },
            campaigns: Campaigns { owned, limit: None },
            intelligence: Intelligence {
                monthly_bytes,
                used_bytes,
                monthly_usd_micros: None,
                used_usd_micros: 0,
            },
            capabilities: Features {
                managed_intelligence: monthly_bytes > 0,
                managed_foundry_relay: relay::managed_configured(),
                campaign_wizard: wizard,
                developer_api: false,
                hosted_mcp: false,
            },
            billing: Billing::default(),
        })
    }
}

impl EntitlementProvider for Managed {
    async fn account(tx: &mut auth::Tx, id: Uuid) -> ApiResult<Account> {
        let sqlx::types::Json(mut account): sqlx::types::Json<Account> =
            sqlx::query_scalar("SELECT public.pwq_entitlements($1)")
                .bind(id)
                .fetch_one(&mut **tx)
                .await?;
        account.capabilities.managed_foundry_relay &= relay::managed_configured();
        Ok(account)
    }
}

pub(super) async fn read(State(state): State<AppState>, user: User) -> ApiResult<Response> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let (deployment, account) = if managed() {
        ("managed", Managed::account(&mut tx, user.id).await?)
    } else {
        ("self_hosted", SelfHosted::account(&mut tx, user.id).await?)
    };
    tx.commit().await?;
    let mut body = json!(account);
    body["version"] = json!(1);
    body["deployment"] = json!(deployment);
    body["capabilities"]["billing"] = json!(managed());
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}
