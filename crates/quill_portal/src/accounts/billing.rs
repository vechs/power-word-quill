//! Account-wide plan projection. The server owns policy and allowance values.
//! No checkout URL, price identifier or credential enters the view model.
use super::*;
use quill_design::usage::{Gauge, Unit};

#[derive(Default)]
pub(super) struct Billing {
    data: Value,
    ticket: u64,
    loading: bool,
    failed: bool,
    opening: bool,
    pub(super) returning: bool,
}

fn tier_id(name: &str) -> bool {
    name.len() <= 32
        && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn plans(data: &Value) -> impl Iterator<Item = &Value> {
    arr(&data["billing"], "plans")
        .iter()
        .filter(|p| tier_id(s(p, "tier")) && p["tier"] != data["tier"])
}

impl App {
    pub(super) fn has_plan(&self) -> bool {
        let data = &self.accounts.billing.data;
        self.administration_available()
            && data["version"] == 1
            && data["deployment"] == "managed"
            && data["capabilities"]["billing"] == true
            && tier_id(s(data, "tier"))
    }

    pub(super) fn discover_plan(&mut self) {
        if !self.administration_available() {
            return;
        }
        let billing = &mut self.accounts.billing;
        billing.ticket += 1;
        billing.loading = true;
        billing.failed = false;
        billing.opening = false;
        let tag = format!("a:capabilities:{}", billing.ticket);
        self.request(&tag, "GET", "/capabilities", Value::Null);
    }

    pub(super) fn plan_current(&self, tag: &str) -> bool {
        tag.strip_prefix("a:capabilities:").is_some_and(|seq| {
            self.administration_available()
                && seq.parse::<u64>().ok() == Some(self.accounts.billing.ticket)
        })
    }

    pub(super) fn enter_plan(&mut self) {
        self.set("pref-tab", "plan");
        self.discover_plan();
    }

    pub(super) fn billing_action(&mut self, action: &str) {
        if !self.has_plan() || !self.modal.is_empty() {
            return;
        }
        if action == "a:plan" {
            if self.tab == "Preferences" {
                self.enter_plan();
            } else {
                self.request("a:plan-settings", "GET", "/account/settings", Value::Null);
            }
            return;
        }
        if self.tab != "Preferences" || self.get("pref-tab") != "plan" {
            return;
        }
        let state = &self.accounts.billing;
        if state.loading || state.opening {
            return;
        }
        if action == "a:plan-refresh" {
            self.discover_plan();
            return;
        }
        if state.failed || !self.accounts.secure || self.preferences_changed() {
            return;
        }
        let path = if action == "a:plan-portal" && state.data["billing"]["portal"] == true {
            "/portal".to_owned()
        } else if let Some(index) = action
            .strip_prefix("a:plan-checkout:")
            .and_then(|i| i.parse::<usize>().ok())
            && let Some(plan) = plans(&state.data).nth(index)
            && plan["checkout"] == true
        {
            format!("/checkout/{}", s(plan, "tier"))
        } else {
            return;
        };
        self.notice.clear();
        // Retire any pending handoff from an earlier visit to this tab.
        self.form_epoch += 1;
        self.accounts.billing.opening = true;
        self.request("a:plan-location", "POST", &path, Value::Null);
    }

    pub(super) fn plan_reply(&mut self, tag: &str, data: Value) {
        if self.plan_current(tag) {
            self.accounts.billing.data = data;
            self.accounts.billing.loading = false;
            if self.accounts.billing.returning && self.tab == "Preferences" {
                self.accounts.billing.returning = false;
                if self.has_plan() {
                    self.set("pref-tab", "plan");
                }
            }
        } else if tag == "a:plan-location" && self.has_plan() && self.accounts.billing.opening {
            self.accounts.billing.opening = false;
            if self.tab == "Preferences" && self.get("pref-tab") == "plan" && self.modal.is_empty()
            {
                self.effect(json!({"kind":"a:plan-redirect","url":data["url"]}));
            }
        }
    }

    pub(super) fn plan_error(&mut self, tag: &str) {
        if self.plan_current(tag) {
            self.accounts.billing.loading = false;
            self.accounts.billing.failed = true;
        } else if tag == "a:plan-location" && self.accounts.billing.opening {
            self.accounts.billing.opening = false;
            self.notice = "Billing is unavailable. Refresh your plan and try again.".into();
        }
    }
}

fn metric(title: &'static str, unit: Unit, used: &Value, limit: &Value) -> Node {
    let gauge = Gauge::new(unit, used.as_u64(), limit.as_u64());
    let mut values = vec![caption("strong", title), text("span", gauge.label)];
    if let Some(percent) = gauge.percent {
        values.push(node("progress").value(percent.to_string()).hint(title));
    }
    if let Some(alert) = gauge.warning {
        values.push(caption("small", alert).class("quota-warning"));
    }
    group("plan-metric", values)
}

fn offer(plan: &Value, index: usize, disabled: bool) -> Node {
    let name = s(plan, "tier");
    let campaigns = plan["campaigns"]
        .as_u64()
        .map_or_else(|| "Unlimited".into(), |v| v.to_string());
    let mut features = vec![
        format!("{} GB", plan["storage_gb"]),
        format!("{campaigns} owned campaigns"),
    ];
    if let Some(bytes) = plan["monthly_bytes"].as_u64().filter(|n| *n > 0) {
        features.push(format!("{} AI input per month", Unit::Bytes.amount(bytes)));
    }
    if let Some(cap) = plan["monthly_usd_micros"].as_u64().filter(|n| *n > 0) {
        features.push(format!(
            "{} AI budget per month",
            Unit::UsdMicros.amount(cap)
        ));
    }
    for (key, label) in [
        ("relay", "Managed Foundry relay"),
        ("wizard", "Campaign wizard"),
        ("api", "Developer API"),
        ("mcp", "Hosted MCP"),
    ] {
        if plan[key] == true {
            features.push(label.into());
        }
    }
    let mut children = vec![text("strong", name), text("small", features.join(" · "))];
    if plan["checkout"] == true {
        children.push(
            command("View pricing", format!("a:plan-checkout:{index}"))
                .hint(format!("View pricing for {name}"))
                .disabled(disabled),
        );
    }
    group("card plan-offer", children)
}

impl App {
    pub(super) fn plan_panel(&self) -> Node {
        let state = &self.accounts.billing;
        let data = &state.data;
        let billing = &data["billing"];
        let mut rows = vec![row(vec![
            caption("h3", "Plan and usage"),
            node("div").class("spacer"),
            command("Refresh", "a:plan-refresh")
                .glyph("refresh")
                .disabled(state.loading || state.opening),
        ])];
        if state.loading {
            rows.push(caption("p", "Checking your plan…"));
        } else if state.failed {
            rows.push(caption("p", "Could not load usage. Refresh to try again."));
        } else {
            let mut line = vec![text("strong", s(data, "tier"))];
            let (status, date) = match s(billing, "status") {
                "grace" => ("Payment overdue. Grace period ends", "grace_until"),
                "past_due" => ("Payment overdue. Check your billing details.", ""),
                "canceling" => ("Subscription ends", "valid_until"),
                "active" => ("Active", ""),
                "trialing" => ("Trial ends", "valid_until"),
                "expired" => ("Subscription expired", ""),
                _ => ("Current plan", ""),
            };
            line.push(caption("span", status));
            if let Some(stamp) = billing[date].as_str().filter(|_| !date.is_empty()) {
                line.push(local_time(stamp));
            }
            rows.push(row(line));
            let storage = &data["storage"];
            let campaigns = &data["campaigns"];
            let ai = &data["intelligence"];
            rows.push(group(
                "plan-metrics",
                vec![
                    metric(
                        "Storage",
                        Unit::Bytes,
                        &storage["used_bytes"],
                        &storage["limit_bytes"],
                    ),
                    metric(
                        "Owned campaigns",
                        Unit::Count,
                        &campaigns["owned"],
                        &campaigns["limit"],
                    ),
                    metric(
                        "Monthly AI input",
                        Unit::Bytes,
                        &ai["used_bytes"],
                        &ai["monthly_bytes"],
                    ),
                    metric(
                        "Monthly AI budget",
                        Unit::UsdMicros,
                        &ai["used_usd_micros"],
                        &ai["monthly_usd_micros"],
                    ),
                ],
            ));
            rows.push(caption("small","AI usage resets each month in UTC. Campaigns you join do not count towards your ownership limit."));
            let explanation = if !self.accounts.secure {
                "Use a secure connection to manage billing."
            } else if self.preferences_changed() {
                "Save or cancel your preference changes before opening billing."
            } else if state.opening {
                "Opening Stripe…"
            } else {
                "Review pricing and confirm changes on Stripe. Existing subscribers can change plans in the billing portal."
            };
            let disabled = !self.accounts.secure || self.preferences_changed() || state.opening;
            if billing["portal"] == true {
                rows.push(primary("Manage subscription", "a:plan-portal").disabled(disabled));
            }
            rows.push(caption("small", explanation));
            let offers: Vec<_> = plans(data)
                .enumerate()
                .map(|(i, p)| offer(p, i, disabled))
                .collect();
            if !offers.is_empty() {
                rows.push(caption("h3", "Other plans"));
                rows.push(group("plan-offers", offers));
            }
        }
        group("plan-panel", rows)
    }
}
