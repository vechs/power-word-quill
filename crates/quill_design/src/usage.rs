//! Presentation for account quotas. Only the server decides what is allowed.

/// Units returned by the capabilities endpoint.
#[derive(Clone, Copy, Debug)]
pub enum Unit {
    /// Decimal storage and input bytes.
    Bytes,
    /// Individual resources.
    Count,
    /// Millionths of a US dollar.
    UsdMicros,
}
impl Unit {
    /// Keep small nonzero usage visible, including fractional cents.
    pub fn amount(self, value: u64) -> String {
        match self {
            Self::Count => value.to_string(),
            Self::Bytes => {
                for (threshold, suffix) in [(1_000_000_000, "GB"), (1_000_000, "MB"), (1000, "kB")]
                {
                    if value >= threshold {
                        let whole = value / threshold;
                        let hundredths = (value % threshold) * 100 / threshold;
                        return if hundredths == 0 {
                            format!("{whole} {suffix}")
                        } else {
                            format!("{whole}.{hundredths:02} {suffix}")
                        };
                    }
                }
                format!("{value} B")
            }
            Self::UsdMicros if (1..10_000).contains(&value) => "< $0.01".into(),
            Self::UsdMicros => format!("${}.{:02}", value / 1_000_000, (value / 10_000) % 100),
        }
    }
}

/// Usage text and status shared by visual and accessible controls.
#[derive(Debug, PartialEq)]
pub struct Gauge {
    /// Display value includes the amount and any applicable allowance.
    pub label: String,
    /// Clipped visual fill. No bar for unlimited, unavailable or excluded resources.
    pub percent: Option<u8>,
    /// Omitted for a missing, excluded, unlimited or exhausted allowance.
    pub remaining: Option<String>,
    /// Textual cue. The early warning is advisory only.
    pub warning: Option<&'static str>,
}

impl Gauge {
    /// Project one account allowance. A missing limit means unlimited.
    pub fn new(unit: Unit, used: Option<u64>, limit: Option<u64>) -> Self {
        let (label, percent, warning) = match (used, limit) {
            (None, _) => ("Usage unavailable".into(), None, None),
            (Some(used), None) => (format!("{} · Unlimited", unit.amount(used)), None, None),
            (Some(0), Some(0)) => ("Not included".into(), None, None),
            (Some(used), Some(0)) => (unit.amount(used), None, Some("Over limit")),
            (Some(used), Some(limit)) => {
                let pct = (u128::from(used) * 100 / u128::from(limit)).min(100) as u8;
                let warning = if used > limit {
                    Some("Over limit")
                } else if used == limit {
                    Some("Limit reached")
                } else if pct >= 90 {
                    Some("Nearing limit")
                } else {
                    None
                };
                (
                    format!("{} of {} · {pct}%", unit.amount(used), unit.amount(limit)),
                    Some(pct),
                    warning,
                )
            }
        };
        Self {
            label,
            percent,
            remaining: used
                .zip(limit)
                .filter(|(v, c)| v < c)
                .map(|(v, c)| unit.amount(c - v)),
            warning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_unavailable_excluded_and_unlimited() {
        assert_eq!(
            Gauge::new(Unit::Count, None, None).label,
            "Usage unavailable"
        );
        assert_eq!(
            Gauge::new(Unit::Count, Some(0), Some(0)).label,
            "Not included"
        );
        assert_eq!(
            Gauge::new(Unit::Count, Some(12), None).label,
            "12 · Unlimited"
        );
        assert_eq!(Unit::Bytes.amount(1_500_000_000), "1.50 GB");
        assert_eq!(Unit::UsdMicros.amount(120_000), "$0.12");
        assert_eq!(Unit::UsdMicros.amount(250), "< $0.01");
    }
    #[test]
    fn never_infers_a_block_from_an_advisory() {
        let gauge = |used, limit| Gauge::new(Unit::Bytes, Some(used), Some(limit));
        assert_eq!(gauge(89, 100).warning, None);
        assert_eq!(gauge(90, 100).warning, Some("Nearing limit"));
        assert_eq!(gauge(u64::MAX, u64::MAX).warning, Some("Limit reached"));
        assert_eq!(gauge(u64::MAX, 1).percent, Some(100));
        assert_eq!(gauge(1, 0).warning, Some("Over limit"));
    }
}

/// The public billing interval. Legacy summaries can omit it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Interval {
    /// Charged each month.
    #[default]
    Monthly,
    /// Charged once a year.
    Annual,
}

impl Interval {
    /// Match only explicitly published intervals. A custom offer name is opaque.
    pub fn read(value: &str) -> Option<Self> {
        match value {
            "month" => Some(Self::Monthly),
            "year" => Some(Self::Annual),
            _ => None,
        }
    }

    /// Exact catalogue amounts without assuming a currency, a period or a scale.
    pub fn price(self, amount: u64, currency: &str, exponent: u64) -> Option<String> {
        if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
            return None;
        }
        let number = match exponent {
            0 => amount.to_string(),
            2 => format!("{}.{:02}", amount / 100, amount % 100),
            3 => format!("{}.{:03}", amount / 1000, amount % 1000),
            _ => return None,
        };
        let period = match self {
            Self::Monthly => "month",
            Self::Annual => "year",
        };
        Some(format!("{currency} {number} / {period}"))
    }
}

/// Only compare a pair of explicit tier priorities supplied by the same catalogue.
pub fn offer_action(current: Option<i64>, target: Option<i64>, sandbox: bool) -> &'static str {
    if sandbox {
        return "Test checkout";
    }
    match current.zip(target) {
        Some((a, b)) if b > a => "Upgrade",
        Some((a, b)) if b < a => "Downgrade",
        Some(_) => "Change plan",
        None => "View pricing",
    }
}

#[cfg(test)]
mod price_tests {
    use super::*;

    #[test]
    fn prices_use_the_catalogue_period_and_precision() {
        let month = Interval::Monthly;
        let year = Interval::Annual;
        assert_eq!(
            month.price(999, "USD", 2).as_deref(),
            Some("USD 9.99 / month")
        );
        assert_eq!(year.price(111, "JPY", 0).as_deref(), Some("JPY 111 / year"));
        assert_eq!(
            month.price(7, "BHD", 3).as_deref(),
            Some("BHD 0.007 / month")
        );
        assert_eq!(
            month.price(0, "AUD", 2).as_deref(),
            Some("AUD 0.00 / month")
        );
        assert!(month.price(5, "EUR", 100).is_none());
        assert!(month.price(5, "U$D", 2).is_none());
        assert!(Interval::read("monthly").is_none());
        assert_eq!(offer_action(Some(0), Some(2), false), "Upgrade");
        assert_eq!(offer_action(Some(5), Some(2), false), "Downgrade");
        assert_eq!(offer_action(Some(0), Some(2), true), "Test checkout");
        assert_eq!(offer_action(None, Some(2), false), "View pricing");
    }
}

/// Compare an offer with persistent resources, without authorising a plan change.
/// Input and model budgets reset each month and do not represent stored data.
pub fn plan_fit(
    used_bytes: u64,
    owned: u64,
    storage_gb: u64,
    campaign_limit: Option<u64>,
) -> (&'static str, bool) {
    match (
        used_bytes > storage_gb.saturating_mul(1_000_000_000),
        campaign_limit.is_some_and(|limit| owned > limit),
    ) {
        (false, false) => ("Fits current storage and campaigns", true),
        (true, false) => ("Storage exceeds this plan", false),
        (false, true) => ("Owned campaigns exceed this plan", false),
        (true, true) => ("Storage and campaigns exceed this plan", false),
    }
}

#[test]
fn plan_fit_uses_decimal_storage_and_counts_only_owned_campaigns() {
    assert!(plan_fit(1_000_000_000, 10, 1, Some(10)).1);
    assert!(plan_fit(0, u64::MAX, 1, None).1);
    assert!(!plan_fit(1_000_000_001, 10, 1, None).1);
    assert!(!plan_fit(0, 1, 1, Some(0)).1);
    assert_eq!(
        plan_fit(1, 1, 0, Some(0)).0,
        "Storage and campaigns exceed this plan"
    );
}

// Public capability keys and corresponding catalogue flags. No payment identifiers.
const SERVICES: [(&str, &str, &str); 4] = [
    ("managed_foundry_relay", "relay", "Managed Foundry relay"),
    ("campaign_wizard", "wizard", "Campaign wizard"),
    ("developer_api", "api", "Developer API"),
    ("hosted_mcp", "mcp", "Hosted MCP"),
];

/// Services explicitly included by a catalogue offer.
pub fn included_services(plan: &serde_json::Value) -> impl Iterator<Item = &'static str> + '_ {
    SERVICES
        .into_iter()
        .filter_map(move |(_, key, label)| (plan[key] == true).then_some(label))
}

/// Advisory differences only. The server still checks entitlement on each operation.
#[derive(Default)]
pub struct DowngradeImpact {
    /// Amount above each lower quota. No joined campaigns or unrelated account details.
    pub over: Vec<(&'static str, String)>,
    /// Entitled services which are explicitly excluded in the alternative.
    pub excluded: Vec<&'static str>,
}

impl std::fmt::Debug for DowngradeImpact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DowngradeImpact").finish_non_exhaustive()
    }
}

impl DowngradeImpact {
    /// Do not infer a downgrade from a price, an absent flag or a sandbox plan.
    pub fn project(account: &serde_json::Value, plan: &serde_json::Value) -> Self {
        let current = account["billing"]["priority"].as_u64();
        let target = plan["priority"].as_u64();
        let mut impact = Self::default();
        if plan["sandbox"] == true || !current.zip(target).is_some_and(|(a, b)| a > b) {
            return impact;
        }
        for (label, unit, usage, limit) in [
            (
                "Storage",
                Unit::Bytes,
                account["storage"]["used_bytes"].as_u64(),
                plan["storage_gb"]
                    .as_u64()
                    .and_then(|v| v.checked_mul(1_000_000_000)),
            ),
            (
                "Owned campaigns",
                Unit::Count,
                account["campaigns"]["owned"].as_u64(),
                plan["campaigns"].as_u64(),
            ),
        ] {
            if let Some((used, cap)) = usage.zip(limit).filter(|(u, c)| u > c) {
                impact.over.push((label, unit.amount(used - cap)));
            }
        }
        let ai = &account["intelligence"];
        for (label, unit, usage, limit) in [
            (
                "Monthly AI input",
                Unit::Bytes,
                "used_bytes",
                "monthly_bytes",
            ),
            (
                "Monthly AI budget",
                Unit::UsdMicros,
                "used_usd_micros",
                "monthly_usd_micros",
            ),
        ] {
            if let Some(cap) = plan[limit].as_u64() {
                if cap == 0 && ai[limit].as_u64().is_some_and(|v| v > 0) {
                    impact.excluded.push(label);
                } else if let Some(used) = ai[usage].as_u64().filter(|n| *n > cap) {
                    impact.over.push((label, unit.amount(used - cap)));
                }
            }
        }
        for (capability, key, label) in SERVICES {
            if account["capabilities"][capability] == true && plan[key] == false {
                impact.excluded.push(label);
            }
        }
        impact
    }
}

#[test]
fn downgrade_distinguishes_removed_services_from_excess_usage() {
    use serde_json::json;
    let data = json!({"billing":{"priority":4}, "storage":{"used_bytes":1_001_000_000},
        "campaigns":{"owned":5, "joined":50},
        "capabilities":{"developer_api":true,"managed_foundry_relay":true,"hosted_mcp":true},
        "intelligence":{"used_bytes":120,"monthly_bytes":200,"monthly_usd_micros":400}});
    let mut plan = json!({"priority":1, "storage_gb":1, "campaigns":2, "api":false, "relay":true,
        "monthly_bytes":100, "monthly_usd_micros":0});
    let impact = DowngradeImpact::project(&data, &plan);
    assert_eq!(
        impact.over,
        [
            ("Storage", "1 MB".into()),
            ("Owned campaigns", "3".into()),
            ("Monthly AI input", "20 B".into())
        ]
    );
    assert_eq!(impact.excluded, ["Monthly AI budget", "Developer API"]);
    plan["campaigns"] = json!(null);
    assert_eq!(DowngradeImpact::project(&data, &plan).over.len(), 2);
    for (priority, sandbox) in [(1, true), (4, false), (5, false)] {
        plan["priority"] = json!(priority);
        plan["sandbox"] = json!(sandbox);
        let hidden = DowngradeImpact::project(&data, &plan);
        assert!(hidden.excluded.is_empty() && hidden.over.is_empty());
    }
}

/// Only bounded subscription labels and parsed dates reach reader views.
/// The server resolves expiration, including expiry between billing runs.
pub struct PlanStatus {
    /// Stable message key for the current subscription state.
    pub label: &'static str,
    /// End of the reported coverage, trial, cancellation or grace period.
    pub deadline: Option<jiff::Timestamp>,
    /// The browser may offer payment recovery on a managed account.
    pub overdue: bool,
}

impl std::fmt::Debug for PlanStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanStatus").finish_non_exhaustive()
    }
}

impl PlanStatus {
    fn project(billing: &serde_json::Value) -> Self {
        let status = billing["status"].as_str().unwrap_or_default();
        let date = |key: &str| billing[key].as_str()?.parse::<jiff::Timestamp>().ok();
        let end = date("valid_until");
        let (label, deadline) = match status {
            "grace" if date("grace_until").is_some() => {
                ("Payment overdue. Grace period ends", date("grace_until"))
            }
            "past_due" | "grace" => ("Payment overdue. Check your billing details.", None),
            "canceling" => ("Subscription ends", end),
            "active" if end.is_some() => ("Active through", end),
            "active" => ("Active", None),
            "trialing" => ("Trial ends", end),
            "expired" => ("Subscription expired", None),
            _ => ("Current plan", None),
        };
        Self {
            label,
            deadline,
            overdue: matches!(status, "grace" | "past_due"),
        }
    }
}

#[test]
fn plan_status_keeps_payment_deadlines_separate_and_ignores_untrusted_text() {
    use serde_json::json;
    let mut billing = json!({"status":"grace", "valid_until":"2027-01-01T00:00:00Z",
        "grace_until":"2027-01-02T01:00:00+01:00"});
    let grace = PlanStatus::project(&billing);
    assert!(grace.overdue);
    assert_eq!(
        grace.deadline.expect("grace").to_string(),
        "2027-01-02T00:00:00Z"
    );
    billing["grace_until"] = json!("unknown");
    assert!(PlanStatus::project(&billing).deadline.is_none());
    for (status, expected) in [
        ("canceling", "Subscription ends"),
        ("trialing", "Trial ends"),
        ("active", "Active through"),
    ] {
        billing["status"] = json!(status);
        let state = PlanStatus::project(&billing);
        assert!(!state.overdue);
        assert_eq!(state.label, expected);
        assert_eq!(
            state.deadline.expect("end").to_string(),
            "2027-01-01T00:00:00Z"
        );
    }
    for status in ["expired", "free", "unknown"] {
        billing["status"] = json!(status);
        let state = PlanStatus::project(&billing);
        assert!(state.deadline.is_none());
        assert_ne!(state.label, status);
    }
}

/// A content-free projection of authorised account totals. Hosts are
/// responsible for checking the provider, contract version and login.
pub struct AccountUsage {
    /// Subscription lifecycle shared by desktop and browser.
    pub status: PlanStatus,
    /// Stable ordered cards and the label keys for each allowance.
    pub metrics: Vec<(&'static str, Gauge)>,
    /// Display only complete byte counts that reconcile to the payer total.
    pub breakdown: Vec<(&'static str, String)>,
    /// A date is meaningful only when the account has metered AI input.
    pub resets_at: Option<jiff::Timestamp>,
}
impl AccountUsage {
    /// Read the display fields only. No subscription actions or identity data.
    pub fn project(data: &serde_json::Value) -> Self {
        use serde_json::Value;
        let storage = &data["storage"];
        let campaigns = &data["campaigns"];
        let ai = &data["intelligence"];
        let metrics = [
            ("Storage", Unit::Bytes, storage, "used_bytes", "limit_bytes"),
            ("Owned campaigns", Unit::Count, campaigns, "owned", "limit"),
            (
                "Monthly AI input",
                Unit::Bytes,
                ai,
                "used_bytes",
                "monthly_bytes",
            ),
            (
                "Monthly AI budget",
                Unit::UsdMicros,
                ai,
                "used_usd_micros",
                "monthly_usd_micros",
            ),
        ]
        .into_iter()
        .map(|(title, unit, source, used, limit)| {
            // Only explicit null means unlimited. Older services may omit a metric.
            let cap = source.get(limit);
            let value = cap
                .filter(|v| v.is_null() || v.is_u64())
                .and_then(|_| source[used].as_u64());
            (title, Gauge::new(unit, value, cap.and_then(Value::as_u64)))
        })
        .collect();

        let parts = &storage["breakdown"];
        let breakdown = match (
            parts["library_bytes"].as_u64(),
            parts["asset_bytes"].as_u64(),
            parts["backup_bytes"].as_u64(),
            storage["used_bytes"].as_u64(),
        ) {
            (Some(l), Some(a), Some(b), Some(total))
                if l.checked_add(a).and_then(|v| v.checked_add(b)) == Some(total) =>
            {
                [("Library and recordings", l), ("Assets", a), ("Backups", b)]
                    .into_iter()
                    .map(|(key, n)| (key, Unit::Bytes.amount(n)))
                    .collect()
            }
            _ => Vec::new(),
        };
        let resets_at = ai["resets_at"]
            .as_str()
            .filter(|_| ai["monthly_bytes"].as_u64().is_some_and(|v| v > 0))
            .and_then(|s| s.parse().ok());
        Self {
            status: PlanStatus::project(&data["billing"]),
            metrics,
            breakdown,
            resets_at,
        }
    }
}

impl std::fmt::Debug for AccountUsage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountUsage").finish_non_exhaustive()
    }
}
