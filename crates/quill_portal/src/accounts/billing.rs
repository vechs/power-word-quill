//! Account-wide plan projection. The server owns policy and allowance values.
//! No checkout URL, price identifier or credential enters the view model.
use super::*;
use quill_design::plugins::{Page, Section, account_plan, offers::Offer, tier_id};
use quill_design::usage::{Gauge, Interval, Unit, offer_action};

#[derive(Default)]
pub(super) struct Billing {
    data: Value,
    ticket: u64,
    period: Interval,
    loading: bool,
    failed: bool,
    opening: bool,
    pub(super) returning: bool,
}

fn plans(data: &Value) -> impl Iterator<Item = &Value> {
    arr(&data["billing"], "plans")
        .iter()
        .take(64)
        .filter(|p| tier_id(s(p, "tier")) && p["tier"] != data["tier"])
}

fn period(plan: &Value) -> Option<Interval> {
    Interval::read(s(plan, "interval"))
}

impl Billing {
    fn offers(&self, interval: Interval) -> bool {
        plans(&self.data).any(|plan| period(plan) == Some(interval))
    }

    fn can_compare(&self) -> bool {
        !self.loading && !self.failed && plans(&self.data).any(|plan| self.visible(plan))
    }

    fn visible(&self, plan: &Value) -> bool {
        period(plan).is_none_or(|interval| interval == self.period)
    }
}

impl App {
    pub(super) fn directory_plugins(&self) -> &Value {
        let state = &self.accounts.billing;
        if state.loading || state.failed {
            &Value::Null
        } else {
            &state.data["plugins"]
        }
    }
    pub(super) fn plan_page(&self) -> Option<Page> {
        if !self.administration_available() {
            return None;
        }
        account_plan(&self.accounts.billing.data)
    }

    pub(super) fn has_plan(&self) -> bool {
        self.plan_page().is_some()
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

    pub(crate) fn watching_plan(&self) -> bool {
        if !self.administration_available() || self.connection.online == Some(false) {
            return false;
        }
        if self.accounts.billing.data["plugins"].is_array() {
            let installed = &self.accounts.billing.data["plugins"];
            if let Some((_, page)) = self.active_surface() {
                return !page.is_plan() || !self.accounts.billing.opening;
            }
            if self.modal == "x:status"
                && !self.campaign_paused()
                && self.selected["campaign_id"].is_string()
            {
                return !quill_design::plugins::campaign_pages(installed).is_empty();
            }
            if self.tab == "WorkspaceAdmin"
                && self.modal.is_empty()
                && self.workspace_library_available()
                && self.workspace_overview_active()
            {
                return !quill_design::plugins::workspace_pages(installed).is_empty();
            }
        }
        self.modal.is_empty()
            && self.tab == "Preferences"
            && self.get("pref-tab") == "plan"
            && self.has_plan()
            && !self.accounts.billing.opening
    }

    pub(crate) fn check_plan(&mut self) {
        let tag = format!("a:capabilities:check:{}", self.accounts.billing.ticket);
        self.request(&tag, "GET", "/capabilities", Value::Null);
    }

    pub(crate) fn plan_current(&self, tag: &str) -> bool {
        tag.strip_prefix("a:capabilities:").is_some_and(|seq| {
            let seq = if let Some(ticket) = seq.strip_prefix("check:") {
                if !self.watching_plan() || self.accounts.billing.loading {
                    return false;
                }
                ticket
            } else {
                seq
            };
            self.administration_available()
                && seq.parse::<u64>().ok() == Some(self.accounts.billing.ticket)
        })
    }

    pub(super) fn enter_plan(&mut self) {
        self.set("pref-tab", "plan");
        self.discover_plan();
    }

    fn plan_visible(&self) -> bool {
        if self.fields.contains_key("plugin-surface") {
            return self
                .active_surface()
                .is_some_and(|(_, page)| page.is_plan());
        }
        self.tab == "Preferences" && self.get("pref-tab") == "plan" && self.modal.is_empty()
    }

    fn pending_preferences(&self) -> bool {
        self.tab == "Preferences" && self.preferences_changed()
    }

    pub(super) fn billing_action(&mut self, action: &str) {
        let Some(page) = self.plan_page() else {
            return;
        };
        if action == "a:plan" {
            if !self.modal.is_empty() {
                return;
            }
            if page.presentation != quill_design::plugins::Presentation::Inline {
                self.open_surface(&page.discovery_key());
            } else if self.tab == "Preferences" {
                self.enter_plan();
            } else {
                self.request("a:plan-settings", "GET", "/account/settings", Value::Null);
            }
            return;
        }
        if !self.plan_visible() {
            return;
        }
        let state = &self.accounts.billing;
        if state.loading || state.opening {
            return;
        }
        if action == "a:plan-compare"
            && page.sections.contains(&Section::Compare)
            && state.can_compare()
        {
            self.accounts.focus_preferences = Some(PreferencesFocus::Offers);
            return;
        }
        if action == "a:plan-refresh" {
            self.discover_plan();
            return;
        }
        if let Some(interval) = action
            .strip_prefix("a:plan-period:")
            .and_then(Interval::read)
        {
            if page.sections.contains(&Section::Offers) && !state.failed && state.offers(interval) {
                self.accounts.billing.period = interval;
            }
            return;
        }
        if state.failed || !self.accounts.secure || self.pending_preferences() {
            return;
        }
        let path = if action == "a:plan-portal"
            && page.sections.contains(&Section::Manage)
            && state.data["billing"]["portal"] == true
        {
            "/portal".to_owned()
        } else if let Some(index) = action
            .strip_prefix("a:plan-checkout:")
            .and_then(|key| key.split_once(':'))
            .filter(|(seq, _)| seq.parse::<u64>().ok() == Some(state.ticket))
            .and_then(|(_, i)| i.parse::<usize>().ok())
            && page.sections.contains(&Section::Offers)
            && let Some(plan) = plans(&state.data).nth(index)
            && state.visible(plan)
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
            let state = &mut self.accounts.billing;
            // Keep focus and checkout handles stable while usage changes. A
            // different offer list must invalidate old per-index actions.
            if tag.starts_with("a:capabilities:check:")
                && (state.data["tier"] != data["tier"]
                    || state.data["billing"] != data["billing"]
                    || state.data["plugins"] != data["plugins"])
            {
                state.ticket += 1;
            }
            state.failed = false;
            state.data = data;
            state.loading = false;
            if !state.offers(state.period) {
                state.period = if state.offers(Interval::Annual) {
                    Interval::Annual
                } else {
                    Interval::Monthly
                };
            }
            if self.fields.contains_key("plugin-surface") && self.active_surface().is_none() {
                self.end_surface();
                self.notice = self.message("Unavailable").to_owned();
            }
            if self.tab == "Preferences" && self.get("pref-tab") == "plan" && !self.has_plan() {
                self.set("pref-tab", 0);
                self.accounts.focus_preferences = None;
                self.notice = "This plan is no longer available.".into();
            }
            if self.accounts.billing.returning && self.tab == "Preferences" {
                self.accounts.billing.returning = false;
                if self.has_plan() {
                    self.set("pref-tab", "plan");
                }
            }
        } else if tag == "a:plan-location" && self.has_plan() && self.accounts.billing.opening {
            self.accounts.billing.opening = false;
            if self.plan_visible() {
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

fn metric(page: &Page, section: Section, (title, gauge): (&'static str, Gauge)) -> Node {
    let mut values = vec![
        section_caption(page, section, "strong", title),
        text("span", gauge.label),
    ];
    if let Some(percent) = gauge.percent {
        values.push(
            node("progress")
                .value(percent.to_string())
                .hint(page.section_title(section).unwrap_or(title)),
        );
    }
    if let Some(amount) = gauge.remaining {
        values.push(row(vec![
            caption("small", "Remaining"),
            text("small", amount),
        ]));
    }
    if let Some(alert) = gauge.warning {
        values.push(caption("small", alert).class("quota-warning"));
    }
    group("plan-metric", values)
}

fn offer(manage: bool, state: &Billing, plan: &Value, index: usize, disabled: bool) -> Node {
    let billing = &state.data["billing"];
    let current = billing["priority"].as_i64();
    let target = plan["priority"].as_i64();
    let Some(projection) = Offer::read(plan, s(&state.data, "tier")) else {
        return node("div");
    };
    let sandbox = projection.sandbox;
    let name = s(plan, "tier");
    let mut features = Vec::new();
    if let Some(gb) = projection.storage {
        features.push(format!("{gb} GB storage"));
    }
    if let Some(campaigns) = projection.campaigns {
        features.push(format!("{campaigns} owned campaigns"));
    }
    if let Some(bytes) = plan["monthly_bytes"].as_u64().filter(|n| *n > 0) {
        features.push(format!("{} AI input per month", Unit::Bytes.amount(bytes)));
    }
    if let Some(cap) = plan["monthly_usd_micros"].as_u64().filter(|n| *n > 0) {
        features.push(format!(
            "{} AI budget per month",
            Unit::UsdMicros.amount(cap)
        ));
    }
    features.extend(quill_design::usage::included_services(plan).map(str::to_owned));
    let canonical = s(plan, "plan_tier");
    let title = projection.name.as_str();
    let mut children = vec![text("strong", title)];
    if sandbox {
        children.push(caption("small", "Sandbox · Test payments only").class("plan-sandbox"));
        if tier_id(canonical) && canonical != name {
            children.push(text("small", format!("{canonical} access")));
        }
    }
    if let Some(label) = projection.price {
        children.push(text("span", label).class("plan-price"));
    } else if plan["checkout"] == true {
        let label = match period(plan) {
            Some(Interval::Annual) => "Annual · Price on Stripe",
            Some(Interval::Monthly) => "Monthly · Price on Stripe",
            None => "Price on Stripe",
        };
        children.push(caption("small", label));
    }
    children.push(node("ul").children(features.into_iter().map(|f| text("li", f)).collect()));
    if let (Some(bytes), Some(owned), Some(gb), Some(count)) = (
        state.data["storage"]["used_bytes"].as_u64(),
        state.data["campaigns"]["owned"].as_u64(),
        plan["storage_gb"].as_u64(),
        plan.get("campaigns").filter(|v| v.is_null() || v.is_u64()),
    ) {
        let (label, fits) = quill_design::usage::plan_fit(bytes, owned, gb, count.as_u64());
        children.push(caption("small", label).class(if fits {
            "plan-fit"
        } else {
            "quota-warning"
        }));
    }
    let impact = quill_design::usage::DowngradeImpact::project(&state.data, plan);
    if !impact.over.is_empty() {
        children.push(caption("small", "Over limit").class("quota-warning"));
        children.extend(
            impact
                .over
                .into_iter()
                .map(|(name, amount)| row(vec![caption("small", name), text("small", amount)])),
        );
    }
    if !impact.excluded.is_empty() {
        children.push(caption("small", "Not included").class("quota-warning"));
        children.push(
            node("ul").children(
                impact
                    .excluded
                    .into_iter()
                    .map(|service| caption("li", service))
                    .collect(),
            ),
        );
    }
    let label = offer_action(current, target, sandbox);
    if plan["checkout"] == true {
        children.push(
            command(label, format!("a:plan-checkout:{}:{index}", state.ticket))
                .hint(format!("{label} · {title}"))
                .disabled(disabled),
        );
    } else if manage
        && billing["portal"] == true
        && target == Some(0)
        && current.is_some_and(|priority| priority > 0)
        && !sandbox
    {
        // The catalogue's default tier has no recurring price. Return to it
        // through subscription management, never by checking out another offer.
        children.push(
            command(label, "a:plan-portal")
                .hint(format!("{label} · Review {title} in Stripe"))
                .disabled(disabled),
        );
    } else {
        children.push(caption("small", "Currently unavailable"));
    }
    group("card plan-offer", children)
}

fn section_caption(page: &Page, section: Section, kind: &str, fallback: &'static str) -> Node {
    let mut label = page
        .section_title(section)
        .map_or_else(|| caption(kind, fallback), |name| text(kind, name));
    if let Some(icon) = page.section_icon(section) {
        label = label.glyph(icon.path());
    }
    label
}

impl App {
    pub(super) fn plan_panel(&self) -> Node {
        let Some(page) = self.plan_page() else {
            return node("div");
        };
        let manage = page.sections.contains(&Section::Manage);
        let compare = page.sections.contains(&Section::Offers);
        let state = &self.accounts.billing;
        let data = &state.data;
        let billing = &data["billing"];
        let mut title = vec![
            if self.fields.contains_key("plugin-surface") {
                text("strong", &page.publisher).glyph(page.icon.path())
            } else if page.title == "Plan and usage" {
                caption("h3", "Plan and usage")
            } else {
                text("h3", &page.title)
            },
            node("div").class("spacer"),
        ];
        if page.sections.contains(&Section::Compare) && state.can_compare() {
            title.push(
                page.section_title(Section::Compare)
                    .map_or_else(
                        || command("Compare plans", "a:plan-compare"),
                        |v| button(v, "a:plan-compare"),
                    )
                    .glyph(
                        page.section_icon(Section::Compare)
                            .unwrap_or(quill_design::Glyph::ChevronDown)
                            .path(),
                    )
                    .disabled(state.opening),
            );
        }
        title.push(
            refresh_button("Refresh", "a:plan-refresh").disabled(state.loading || state.opening),
        );
        let mut rows = vec![row(title)];
        if state.loading {
            rows.push(caption("p", "Checking your plan…"));
        } else if state.failed {
            rows.push(caption("p", "Could not load usage. Refresh to try again."));
        } else {
            let usage = page.project_usage(data);
            let overdue = usage.status.overdue;
            if !page.text.is_empty() {
                rows.push(text("p", &page.text));
            }
            if page.sections.contains(&Section::Summary) {
                let mut line = Vec::new();
                if let Some(title) = page.section_title(Section::Summary) {
                    line.push(text("small", title));
                }
                let mut tier = text("strong", s(data, "tier"));
                if let Some(icon) = page.section_icon(Section::Summary) {
                    tier = tier.glyph(icon.path());
                }
                line.push(tier);
                line.push(caption("span", usage.status.label).class(if overdue {
                    "payment-alert"
                } else {
                    ""
                }));
                if let Some(stamp) = usage.status.deadline {
                    line.push(local_time(&stamp.to_string()));
                }
                rows.push(row(line));
            }
            if !usage.metrics.is_empty() {
                rows.push(group(
                    "plan-metrics",
                    page.sections
                        .iter()
                        .copied()
                        .filter(|s| s.metric_index().is_some())
                        .zip(usage.metrics)
                        .map(|(s, m)| metric(&page, s, m))
                        .collect(),
                ));
            }
            if !usage.breakdown.is_empty() {
                rows.push(group(
                    "row storage-breakdown",
                    usage
                        .breakdown
                        .into_iter()
                        .map(|(key, amount)| {
                            row(vec![caption("small", key), text("strong", amount)])
                        })
                        .collect(),
                ));
            }
            if let Some(at) = usage.resets_at {
                rows.push(row(vec![
                    caption("small", "Next AI reset"),
                    local_time(&at.to_string()),
                ]));
            }
            if page.sections.contains(&Section::Campaigns)
                && page.sections.contains(&Section::Intelligence)
            {
                rows.push(caption("small","AI usage resets each month in UTC. Campaigns you join do not count towards your ownership limit."));
            }
            let explanation = if !self.accounts.secure {
                "Use a secure connection to manage billing."
            } else if self.pending_preferences() {
                "Save or cancel your preference changes before opening billing."
            } else if state.opening {
                "Opening Stripe…"
            } else {
                "Review pricing and confirm changes on Stripe. Existing subscribers can change plans in the billing portal."
            };
            let disabled = !self.accounts.secure || self.pending_preferences() || state.opening;
            if manage && billing["portal"] == true {
                let label = if overdue {
                    "Update payment method"
                } else {
                    "Manage subscription"
                };
                let mut action = if overdue {
                    primary(label, "a:plan-portal")
                } else {
                    page.section_title(Section::Manage).map_or_else(
                        || primary(label, "a:plan-portal"),
                        |v| button(v, "a:plan-portal").class("primary"),
                    )
                };
                if let Some(icon) = page.section_icon(Section::Manage) {
                    action = action.glyph(icon.path());
                }
                rows.push(action.disabled(disabled));
            }
            if compare || (manage && billing["portal"] == true) {
                rows.push(caption("small", explanation));
            }
            let offers: Vec<_> = plans(data)
                .enumerate()
                .filter(|(_, p)| compare && state.visible(p))
                .map(|(i, p)| offer(manage, state, p, i, disabled))
                .collect();
            if !offers.is_empty() {
                let mut heading = section_caption(&page, Section::Offers, "h3", "Other plans")
                    .class("jump-target");
                heading.focused = self.accounts.focus_preferences == Some(PreferencesFocus::Offers);
                let mut header = vec![heading, node("div").class("spacer")];
                if state.offers(Interval::Monthly) && state.offers(Interval::Annual) {
                    header.push(group(
                        "plan-periods",
                        vec![
                            command("Monthly", "a:plan-period:month")
                                .class("plan-period")
                                .checked(state.period == Interval::Monthly)
                                .disabled(state.opening),
                            command("Annual", "a:plan-period:year")
                                .class("plan-period")
                                .checked(state.period == Interval::Annual)
                                .disabled(state.opening),
                        ],
                    ));
                }
                rows.push(row(header));
                rows.push(group("plan-offers", offers));
            }
        }
        group("plan-panel", rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn managed() -> Value {
        json!({
            "version":1,"deployment":"managed","tier":"Reader","capabilities":{"billing":true},
            "storage":{"limit_bytes":100,"used_bytes":101},"campaigns":{"owned":4,"limit":null},
            "intelligence":{"monthly_bytes":0,"used_bytes":0,"monthly_usd_micros":0,"used_usd_micros":0},
            "billing":{"portal":true,"status":"canceling","valid_until":"2027-03-01T00:00:00Z",
                "plans":[{"tier":"Reader","checkout":true},{"tier":"Story_2","checkout":true},
                {"tier":"../invalid","checkout":true},{"tier":"Paused","checkout":false}]}
        })
    }

    fn app() -> App {
        let mut app = App {
            logged_in: true,
            profile: json!({"version":1,"default_visibility":"private"}),
            ..App::default()
        };
        app.accounts.secure = true;
        app.start_preferences();
        app.enter_plan();
        app.plan_reply("a:capabilities:1", managed());
        app.effects.clear();
        app
    }

    #[test]
    fn scoped_commands_retire_with_the_visible_selection_and_inventory() {
        let mut app = app();
        app.tab = "Transcript".into();
        app.workspace = json!({"id":"w","name":"Library"});
        app.selected =
            json!({"id":"s","campaign_id":"c","campaign":"Test","access":{"transcript":true}});
        app.catalog = json!({"sessions":[app.selected]});
        app.accounts.billing.data["plugins"] = json!([{"id":"compass","name":"Compass","version":"1","pages":[
          {"id":"table","location":"campaign","title":"Overview","component":"dashboard",
           "sections":[{"component":"action","action":"campaign.notebook"}]},
          {"id":"groups","location":"workspace","title":"Visible groups","component":"dashboard",
           "sections":[{"component":"usage-meter","source":"workspace.campaigns","format":"count"}]}]}]);
        app.open("x:status");
        assert!(app.watching_plan());
        assert_eq!(app.campaign_cards(1).len(), 1);
        app.catalog["sessions"][0]["access"]["transcript"] = json!(false);
        assert!(app.campaign_cards(1).is_empty());
        app.dashboard_action("x:plugin-notebook");
        assert_eq!(app.tab, "Transcript");
        app.close();
        assert!(!app.watching_plan());
        app.tab = "WorkspaceAdmin".into();
        assert!(app.watching_plan());
        assert_eq!(app.workspace_cards().len(), 1);
        app.workspace["library_access"] = json!(false);
        assert!(app.workspace_cards().is_empty());
        assert!(!app.watching_plan());
        app.catalog["sessions"][0] = app.selected.clone();
        app.tab = "Transcript".into();
        app.open("x:status");
        app.plan_reply("a:capabilities:check:1", json!({"plugins":[]}));
        assert!(!app.watching_plan());
        app.dashboard_action("x:plugin-notebook");
        assert_eq!(app.tab, "Transcript");
        assert!(app.effects.is_empty());
    }

    #[test]
    fn replacement_dashboard_retires_offers_and_omitted_actions() {
        let mut app = app();
        let mut limited = managed();
        limited["plugins"] = json!([{"id":"provider","version":"1.1.0","name":"Provider","pages":[
          {"id":"usage","location":"account","component":"dashboard","icon":"book","tab":"Quotas","title":"My limits",
          "sections":[{"component":"usage-meter","source":"account.storage","format":"bytes","title":"Archive"}]}]}]);
        app.plan_reply("a:capabilities:check:1", limited);
        let panel = format!("{:?}", app.preferences_view());
        for key in ["Quotas", "My limits", "Archive"] {
            assert!(panel.contains(key));
        }
        for key in [
            "Compare plans",
            "Monthly AI input",
            "Story_2",
            "a:plan-portal",
        ] {
            assert!(!panel.contains(key));
        }
        for action in [
            "a:plan-portal",
            "a:plan-checkout:1:0",
            "a:plan-checkout:2:0",
            "a:plan-compare",
        ] {
            app.accounts_action(action, "");
        }
        assert!(app.effects.is_empty());
        let mut revoked = managed();
        revoked["plugins"] = json!([]);
        app.plan_reply("a:capabilities:check:2", revoked);
        assert!(!app.watching_plan());
        assert!(!app.has_plan());
        assert_eq!(app.get("pref-tab"), "0");
    }

    #[test]
    fn comparing_offers_is_local_and_requires_a_current_alternative() {
        let mut app = app();
        app.accounts_action("a:plan-compare", "");
        assert!(app.accounts.focus_preferences == Some(PreferencesFocus::Offers));
        assert!(app.effects.is_empty());
        app.accounts.focus_preferences = None;
        app.accounts.billing.data["billing"]["plans"] = json!([{"tier":"Reader"}]);
        app.accounts_action("a:plan-compare", "");
        assert!(app.accounts.focus_preferences.is_none());
        assert!(app.effects.is_empty());
    }

    #[test]
    fn background_checks_preserve_the_offer_unless_its_terms_changed() {
        let mut app = app();
        app.check_plan();
        let check = app.effects.pop().expect("quiet check");
        assert_eq!(check["method"], "GET");
        assert!(!app.accounts.billing.loading);
        let tag = s(&check, "tag");
        app.plan_reply(tag, managed());
        assert!(app.plan_current(tag));
        let mut changed = managed();
        changed["billing"]["plans"][1]["tier"] = json!("Replacement");
        app.plan_reply(tag, changed);
        assert!(!app.plan_current(tag));
        app.accounts_action("a:plan-checkout:1:0", "");
        assert!(app.effects.is_empty());
        app.check_plan();
        let delayed = app.effects.pop().expect("new check");
        app.accounts_action("a:plan-checkout:2:0", "");
        assert_eq!(app.effects[0]["path"], "/checkout/Replacement");
        assert!(!app.plan_current(s(&delayed, "tag")));
    }

    #[test]
    fn account_usage_hides_unverified_breakdowns_and_dates() {
        let mut app = app();
        let data = &mut app.accounts.billing.data;
        data["storage"]["breakdown"] = json!({"library_bytes":93,"asset_bytes":4,"backup_bytes":4});
        data["intelligence"]["monthly_bytes"] = json!(1000);
        data["intelligence"]["resets_at"] = json!("2027-02-01T00:00:00Z");
        let panel = format!("{:?}", app.plan_panel());
        assert!(panel.contains("Library and recordings") && panel.contains("Next AI reset"));
        app.accounts.billing.data["storage"]["used_bytes"] = json!(0);
        app.accounts.billing.data["intelligence"]["resets_at"] = json!("not a date");
        let panel = format!("{:?}", app.plan_panel());
        assert!(!panel.contains("Library and recordings") && !panel.contains("Next AI reset"));
    }

    #[test]
    fn plans_require_a_compatible_managed_server_and_full_login() {
        for key in ["demo", "qr", "deployment", "version", "disabled"] {
            let mut app = app();
            match key {
                "demo" => app.demo = true,
                "qr" => app.accounts.qr = true,
                "deployment" => app.accounts.billing.data["deployment"] = json!("self_hosted"),
                "version" => app.accounts.billing.data["version"] = json!(2),
                _ => app.accounts.billing.data["capabilities"]["billing"] = json!(false),
            }
            assert!(!app.has_plan());
            app.accounts_action("a:plan-checkout:1:0", "");
            assert!(app.effects.is_empty());
            assert!(!format!("{:?}", app.preferences_view()).contains("Plan and usage"));
        }
    }

    #[test]
    fn quota_explanations_and_choices_are_bound_to_the_latest_plan() {
        let mut app = app();
        let view = format!("{:?}", app.preferences_view());
        for phrase in [
            "Over limit",
            "Subscription ends",
            "Story_2",
            "Unlimited",
            "Not included",
        ] {
            assert!(view.contains(phrase), "{phrase}");
        }
        assert!(!view.contains("../invalid"));
        app.accounts_action("a:plan-checkout:1:1", "");
        app.accounts_action("a:plan-checkout:1:2", "");
        assert!(app.effects.is_empty());
        app.accounts_action("a:plan-checkout:1:0", "");
        app.accounts_action("a:plan-checkout:1:0", "");
        assert_eq!(app.effects.len(), 1);
        assert_eq!(app.effects[0]["path"], "/checkout/Story_2");
        assert_eq!(app.effects[0]["method"], "POST");
        let old = app.form_epoch;
        app.accounts_action("a:pref-tab:0", "");
        app.accounts_action("a:pref-tab:plan", "");
        app.accounts_reply("a:capabilities:2", managed());
        app.accounts_action("a:plan-portal", "");
        assert_eq!(
            app.effects.last().expect("payment action")["path"],
            "/portal"
        );
        assert!(!app.accounts_current("a:plan-location", app.generation, old));
        app.accounts_reply(
            "a:plan-location",
            json!({"url":"https://billing.stripe.com/p/session/example"}),
        );
        assert_eq!(
            app.effects.last().expect("payment action")["kind"],
            "a:plan-redirect"
        );
        assert!(!format!("{:?}", app.preferences_view()).contains("session/example"));
    }

    #[test]
    fn stale_and_dirty_preferences_cannot_navigate_to_checkout() {
        let mut app = app();
        app.set("interface_zoom", "125");
        app.accounts_action("a:plan-portal", "");
        assert!(app.effects.is_empty());
        app.set("interface_zoom", "100");
        app.accounts_action("a:plan-refresh", "");
        app.effects.clear();
        app.accounts_reply("a:capabilities:1", managed());
        app.accounts_action("a:plan-checkout:1:0", "");
        assert!(app.effects.is_empty());
        app.accounts_error("a:capabilities:2", 503, "private details");
        assert!(!format!("{:?}", app.preferences_view()).contains("private details"));
        app.accounts_action("a:plan-checkout:1:0", "");
        assert!(app.effects.is_empty());
    }

    #[test]
    fn purchased_offer_must_match_the_period_and_latest_snapshot() {
        let mut app = app();
        app.accounts.billing.data["billing"] = json!({
            "status":"free","priority":0,"plans":[
                {"tier":"Voyager-Year","plan_tier":"Voyager","interval":"year","amount_minor":9990,"currency":"USD","currency_exponent":2,"checkout":true,"priority":1},
                {"tier":"Voyager-Month","plan_tier":"Voyager","interval":"month","amount_minor":999,"currency":"USD","currency_exponent":2,"checkout":true,"priority":1},
                {"tier":"Test","plan_tier":"Voyager","interval":"month","sandbox":true,"amount_minor":0,"currency":"USD","currency_exponent":2,"checkout":true,"priority":1}
            ]
        });
        let monthly = format!("{:?}", app.plan_panel());
        assert!(monthly.contains("USD 9.99 / month") && monthly.contains("USD 0.00 / month"));
        assert!(monthly.contains("Sandbox") && monthly.contains("Upgrade"));
        assert!(!monthly.contains("99.90"));
        app.accounts_action("a:plan-checkout:1:0", "");
        app.accounts_action("a:plan-period:year", "");
        let annual = format!("{:?}", app.plan_panel());
        assert!(annual.contains("USD 99.90 / year") && !annual.contains("9.99 / month"));
        app.accounts_action("a:plan-checkout:1:1", "");
        assert!(app.effects.is_empty());
        let data = app.accounts.billing.data.clone();
        app.accounts_action("a:plan-refresh", "");
        app.accounts_reply("a:capabilities:2", data);
        app.effects.clear();
        app.accounts_action("a:plan-checkout:1:0", "");
        assert!(app.effects.is_empty());
        app.accounts_action("a:plan-checkout:2:0", "");
        assert_eq!(app.effects[0]["path"], "/checkout/Voyager-Year");
    }

    #[test]
    fn annual_only_catalogue_and_downgrade_to_unpriced_tier() {
        let mut app = app();
        let mut data = managed();
        data["billing"] = json!({
            "portal":true,"priority":2,"status":"past_due","plans":[
                {"tier":"Reader-Plus","interval":"year","checkout":true,"priority":3},
                {"tier":"Starter","checkout":false,"priority":0}
            ]
        });
        app.accounts_action("a:plan-refresh", "");
        app.accounts_reply("a:capabilities:2", data);
        let view = format!("{:?}", app.plan_panel());
        for phrase in [
            "Downgrade",
            "Update payment method",
            "Annual · Price on Stripe",
        ] {
            assert!(view.contains(phrase), "{phrase}");
        }
        assert!(!view.contains("a:plan-period:month"));
        app.accounts_action("a:plan-portal", "");
        assert_eq!(app.effects.last().expect("open portal")["path"], "/portal");
    }

    #[test]
    fn downgrade_preview_is_local_and_uses_live_flags() {
        let mut app = app();
        let data = &mut app.accounts.billing.data;
        data["capabilities"]["hosted_mcp"] = json!(true);
        data["billing"] = json!({"priority":2, "portal":true, "plans":[
            {"tier":"Starter", "priority":0, "mcp":false, "campaigns":1, "storage_gb":1}
        ]});
        let view = format!("{:?}", app.plan_panel());
        assert!(view.contains("Owned campaigns exceed this plan"));
        assert!(view.contains("Hosted MCP"));
        app.accounts.billing.data["capabilities"]["hosted_mcp"] = json!(false);
        assert!(!format!("{:?}", app.plan_panel()).contains("Hosted MCP"));
        assert!(app.effects.is_empty());
    }

    #[test]
    fn disabled_paid_offer_never_proposes_checkout_or_portal_downgrade() {
        let mut app = app();
        app.accounts.billing.data["billing"] = json!({
            "status":"active","priority":3,"portal":true,"plans":[
                {"tier":"Scribe","checkout":false,"priority":1}
            ]
        });
        let view = format!("{:?}", app.plan_panel());
        assert!(view.contains("Currently unavailable"));
        assert!(!view.contains("Downgrade"));
        app.accounts_action("a:plan-checkout:1:0", "");
        assert!(app.effects.is_empty());
    }
}
