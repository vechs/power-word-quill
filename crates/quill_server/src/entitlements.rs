//! Local account policy. The discovery result is a display hint, never a grant.
//! Select one provider per writer database and read live policy per transaction.
use super::*;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
enum Provider {
    SelfHosted,
    Managed,
    Plugin,
}
static PROVIDER: OnceLock<Provider> = OnceLock::new();

pub(super) async fn configure(pool: &PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let version: i32 = sqlx::query_scalar("SELECT public.pwq_entitlement_version()")
        .fetch_one(pool)
        .await?;
    let enabled: bool = sqlx::query_scalar("SELECT public.pwq_policy_enabled()")
        .fetch_one(pool)
        .await?;
    let provider = match (version, enabled) {
        (0, false) => Provider::SelfHosted,
        (1, false) => Provider::Managed,
        (0, true) => Provider::Plugin,
        _ => return Err("Entitlement contract is unavailable or incompatible".into()),
    };
    PROVIDER
        .set(provider)
        .map_err(|_| "Entitlements already configured")?;
    Ok(())
}
pub(crate) fn managed() -> bool {
    matches!(PROVIDER.get(), Some(Provider::Managed | Provider::Plugin))
}

pub(crate) fn legacy_billing() -> bool {
    matches!(PROVIDER.get(), Some(Provider::Managed))
}

pub(crate) fn policy() -> bool {
    matches!(PROVIDER.get(), Some(Provider::Plugin))
}

// Validate optional presentation fields before caching a policy. SQL validates
// the authoritative limits and versions, independently of this display model.
pub(super) fn valid_policy(snapshot: &Value) -> bool {
    snapshot
        .get("billing")
        .is_none_or(|v| serde_json::from_value::<Billing>(v.clone()).is_ok())
}

// Never forward a raw database row, payment customer ID or provider price ID.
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
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    amount_minor: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    currency_exponent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sandbox: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<i64>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Billing {
    pub(super) portal: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<i64>,
    status: Option<String>,
    valid_until: Option<String>,
    grace_until: Option<String>,
    plans: Vec<Plan>,
}
impl Billing {
    pub(super) fn can_checkout(&self, offer: &str) -> bool {
        let mut matches = self.plans.iter().filter(|p| p.tier == offer);
        matches.next().is_some_and(|p| p.checkout) && matches.next().is_none()
    }
}

#[derive(Serialize, Deserialize)]
struct StorageBreakdown {
    library_bytes: u64,
    asset_bytes: u64,
    backup_bytes: u64,
}
#[derive(Serialize, Deserialize)]
struct Storage {
    #[serde(skip_serializing_if = "Option::is_none")]
    breakdown: Option<StorageBreakdown>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    resets_at: Option<String>,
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
    #[serde(skip_serializing)]
    calls_per_minute: Option<i64>,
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
            calls_per_minute: None,
            tier: None,
            storage: Storage {
                breakdown: None,
                used_bytes: None,
                limit_bytes: None,
            },
            campaigns: Campaigns { owned, limit: None },
            intelligence: Intelligence {
                resets_at: None,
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
            sqlx::query_scalar(if policy() {
                // Read the account counter and its breakdown from the same snapshot.
                "WITH account AS MATERIALIZED (SELECT public.pwq_policy_summary($1)
                       || jsonb_build_object('calls_per_minute', public.pwq_policy_call_limit($1)) AS data),
                      totals AS (SELECT coalesce(sum(size) FILTER (WHERE kind='backup'),0)::bigint AS backups,
                                     coalesce(sum(size) FILTER (WHERE kind='asset'),0)::bigint AS assets
                                FROM pwq_backups.objects WHERE payer=$1)
                 SELECT jsonb_set(jsonb_set(data, '{storage,breakdown}', jsonb_build_object(
                       'backup_bytes',backups,'asset_bytes',assets,
                       'library_bytes',greatest(0,(data#>>'{storage,used_bytes}')::bigint-backups-assets))),
                       '{intelligence,resets_at}',to_jsonb((date_trunc('month',now() AT TIME ZONE 'UTC')
                       + interval '1 month') AT TIME ZONE 'UTC'))
                 FROM account CROSS JOIN totals"
            } else {
                "SELECT public.pwq_entitlements($1)"
            })
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
        account.capabilities.managed_foundry_relay &= relay::managed_configured();
        if policy() && !plugins::gateway_enabled() {
            account.capabilities.developer_api = false;
            for plan in &mut account.billing.plans {
                plan.api = false;
            }
        }
        Ok(account)
    }
}

// Preserve the compact Cloud API without exposing the provider snapshot.
pub(super) async fn summary(state: AppState, user: User, manage: bool) -> ApiResult<Response> {
    if !policy() {
        return Err(MISSING);
    }
    plugins::refresh(&state.pool, user.id).await;
    let mut tx = user.begin(&state.pool).await?;
    let a = Managed::account(&mut tx, user.id).await?;
    tx.commit().await?;
    let tier = a.tier.ok_or(plugins::UNAVAILABLE)?;
    let storage = a.storage.limit_bytes.ok_or(plugins::UNAVAILABLE)?;
    let used = a.storage.used_bytes.ok_or(plugins::UNAVAILABLE)?;
    let ai = a.intelligence;
    let budget = ai.monthly_usd_micros.ok_or(plugins::UNAVAILABLE)?;
    let body = json!({
        "tier":tier,"storage_gb":storage/1_000_000_000,"campaigns":a.campaigns.limit,
        "monthly_bytes":ai.monthly_bytes,"monthly_usd_micros":budget,
        "relay":a.capabilities.managed_foundry_relay,"wizard":a.capabilities.campaign_wizard,
        "api":a.capabilities.developer_api,"mcp":a.capabilities.hosted_mcp,
        "calls_per_minute":a.calls_per_minute,"portal":manage && a.billing.portal,
        "valid_until":a.billing.valid_until,"status":a.billing.status,
        "storage_used":used,"owned":a.campaigns.owned,"monthly_used":ai.used_bytes,
        "used_usd_micros":ai.used_usd_micros,"storage_remaining_bytes":(storage-used).max(0),
        "monthly_remaining_bytes":(ai.monthly_bytes-ai.used_bytes).max(0),
        "remaining_usd_micros":(budget-ai.used_usd_micros).max(0),
        "storage_breakdown":a.storage.breakdown,"ai_resets_at":ai.resets_at,
    });
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}

pub(super) async fn read(State(state): State<AppState>, user: User) -> ApiResult<Response> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    if policy() {
        // The service may be slow. Do not hold credential locks across I/O.
        tx.commit().await?;
        plugins::refresh(&state.pool, user.id).await;
        tx = user.begin(&state.pool).await?;
    }
    let (deployment, mut account) = if managed() {
        ("managed", Managed::account(&mut tx, user.id).await?)
    } else {
        ("self_hosted", SelfHosted::account(&mut tx, user.id).await?)
    };
    let pages = plugins::pages(&mut tx, user.id).await?;
    if policy() && pages.billing() && !plugins::payment_session(&mut tx, &user).await? {
        account.billing.portal = false;
        for plan in &mut account.billing.plans {
            plan.checkout = false;
        }
    }
    tx.commit().await?;
    if !pages.checkout() {
        account.billing.plans.clear();
    }
    account.billing.portal &= pages.manage();
    let mut body = json!(account);
    body["version"] = json!(1);
    body["deployment"] = json!(deployment);
    body["capabilities"]["billing"] = json!(pages.billing());
    if policy() {
        body["capabilities"]["personal_backups"] = json!(plugins::backups_enabled());
        body["capabilities"]["document_mcp"] =
            json!(plugins::gateway_enabled() && body["capabilities"]["hosted_mcp"] == true);
    }
    pages.attach(&mut body);
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_allow_only_public_price_fields() {
        let mut raw = json!({
            "portal":false, "priority":1, "customer_id":"private",
            "plans":[{"tier":"Voyager-Year","plan_tier":"Voyager","interval":"year",
                "amount_minor":9990,"currency":"USD","currency_exponent":2,"sandbox":false,
                "priority":5,"checkout":true,"storage_gb":20,"monthly_bytes":42,
                "monthly_usd_micros":500,"relay":true,"mcp":false,"api":false,"wizard":true,
                "stripe_price":"private","url":"private"}]
        });
        let public = json!(serde_json::from_value::<Billing>(raw.clone()).expect("billing"));
        assert_eq!(public["priority"], 1);
        assert_eq!(public["plans"][0]["amount_minor"], 9990);
        assert_eq!(public["plans"][0]["plan_tier"], "Voyager");
        assert!(!public.to_string().contains("private"));
        assert!(valid_policy(&json!({"billing":raw})));
        assert!(!valid_policy(
            &json!({"billing":{"portal":true,"plans":[null]}})
        ));
        raw["plans"][0]["amount_minor"] = Value::Null;
        let legacy = json!(serde_json::from_value::<Billing>(raw).expect("legacy billing"));
        assert!(legacy["plans"][0].get("amount_minor").is_none());
    }
}
