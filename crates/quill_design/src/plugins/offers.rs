//! Read-only account data for native views. Redirects and checkout remain browser actions.
use super::{Page, Section, tier_id};
use crate::usage::{AccountUsage, Interval};
use serde_json::Value;

/// Only the bounded display values needed by a native account panel.
#[derive(Debug)]
pub struct Summary {
    /// Current tier returned by the matching managed server.
    pub tier: String,
    /// Approved meters only, in the publisher's order.
    pub usage: AccountUsage,
    /// Available alternatives for the local comparison, in catalogue order.
    pub offers: Vec<Offer>,
}

/// Render prices without copying provider identifiers or checkout addresses.
#[derive(Debug)]
pub struct Offer {
    /// Public plan name, or sandbox test label.
    pub name: String,
    /// Exact currency and cadence if published.
    pub price: Option<String>,
    /// Never present a test plan as a real subscription.
    pub sandbox: bool,
    /// Storage in decimal gigabytes, where provided.
    pub storage: Option<u64>,
    /// Number of owned campaigns. Explicit null means unlimited.
    pub campaigns: Option<String>,
}

impl Offer {
    /// Keep only displayable alternatives to the current tier.
    pub fn read(plan: &Value, current: &str) -> Option<Self> {
        let id = plan["tier"].as_str()?;
        if !tier_id(id) || id == current {
            return None;
        }
        let sandbox = plan["sandbox"] == true;
        let name = plan["plan_tier"]
            .as_str()
            .filter(|s| !sandbox && tier_id(s))
            .unwrap_or(id);
        let price = || {
            Interval::read(plan["interval"].as_str()?)?.price(
                plan["amount_minor"].as_u64()?,
                plan["currency"].as_str()?,
                plan["currency_exponent"].as_u64()?,
            )
        };
        Some(Self {
            name: name.into(),
            price: price(),
            sandbox,
            storage: plan["storage_gb"].as_u64(),
            campaigns: plan.get("campaigns").and_then(|v| {
                if v.is_null() {
                    Some("Unlimited".into())
                } else {
                    v.as_u64().map(|n| n.to_string())
                }
            }),
        })
    }
}

impl Page {
    /// Bind to a fresh account response, rejecting removed or revised panels.
    pub fn plan_summary(&self, data: &Value) -> Option<Summary> {
        let tier = self.plan_tier(data)?;
        let offers = if self.sections.contains(&Section::Offers) {
            data["billing"]["plans"]
                .as_array()
                .into_iter()
                .flatten()
                .take(64)
                .filter_map(|p| Offer::read(p, tier))
                .collect()
        } else {
            Vec::new()
        };
        Some(Summary {
            tier: tier.into(),
            usage: self.project_usage(data),
            offers,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::plugins::account_plan;
    use serde_json::json;

    #[test]
    fn subscriptions_follow_the_latest_manifest_without_checkout_data() {
        let mut data = json!({"version":1,"deployment":"managed","capabilities":{"billing":true},
        "tier":"Free","billing":{"plans":[{"tier":"Free"},{"tier":"Pro","currency":"JPY",
        "amount_minor":4500,"currency_exponent":0,"interval":"year","checkout":"never-copy",
        "campaigns":null},{"tier":"Demo","sandbox":true,"currency":"XXX"}]}});
        let page = account_plan(&data).expect("legacy");
        let view = page.plan_summary(&data).expect("read");
        assert_eq!(view.offers.len(), 2);
        assert_eq!(view.offers[0].price.as_deref(), Some("JPY 4500 / year"));
        assert_eq!(view.offers[0].campaigns.as_deref(), Some("Unlimited"));
        assert!(view.offers[1].sandbox && view.offers[1].price.is_none());
        assert!(!format!("{view:?}").contains("never-copy"));
        data["plugins"] = json!([]);
        assert!(page.plan_summary(&data).is_none());
    }
}
