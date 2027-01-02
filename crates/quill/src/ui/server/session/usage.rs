//! Read-only account usage. Billing actions stay in the authenticated browser.
use super::*;
use quill_design::usage::Gauge;
use serde_json::Value;

pub(super) enum Usage {
    Loading(Uuid),
    Unavailable,
    Ready(Summary),
}

pub(super) struct Summary {
    tier: String,
    status: quill_design::usage::PlanStatus,
    metrics: Vec<(&'static str, Gauge)>,
    breakdown: Vec<(&'static str, String)>,
    resets_at: Option<String>,
}

fn project(data: &Value) -> Option<Summary> {
    let tier = data["tier"].as_str()?;
    if data["version"] != 1
        || data["deployment"] != "managed"
        || data["capabilities"]["billing"] != true
        || tier.len() > 32
        || !tier.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !tier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    let usage = quill_design::usage::AccountUsage::project(data);
    let metrics = usage.metrics;
    let breakdown = usage.breakdown;
    let resets_at = usage
        .resets_at
        .map(|t| t.strftime("%Y-%m-%d %H:%M UTC").to_string());
    Some(Summary {
        tier: tier.into(),
        status: usage.status,
        metrics,
        breakdown,
        resets_at,
    })
}

impl Desktop {
    pub(super) fn load_usage(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Personal(form)) = &mut self.dialog else {
            return;
        };
        if form.saving
            || !form.profile.managed_billing
            || !matches!(form.page, AccountPage::Preferences)
            || matches!(form.usage, Some(Usage::Loading(_)))
            || !Arc::ptr_eq(&form.scope, &self.server.stop)
        {
            return;
        }
        let Some(api) = self.server.account.as_ref().and_then(|url| {
            signin::plan_url(url)?;
            self.server.client_for(url, &self.server.stop)
        }) else {
            return;
        };
        let ticket = Uuid::new_v4();
        form.usage = Some(Usage::Loading(ticket));
        let stop = Arc::clone(&self.server.stop);
        let read = self.runtime.spawn_blocking(move || {
            api.get::<Value>("capabilities")
                .ok()
                .as_ref()
                .and_then(project)
        });
        cx.spawn(async move |this, cx| {
            let response = read.await.ok().flatten();
            let _ = this.update(cx, |v, cx| {
                if !Arc::ptr_eq(&stop, &v.server.stop) || stop.load(Ordering::Acquire) {
                    return;
                }
                if v.server.rejected() {
                    v.poll_server(cx);
                    return;
                }
                if let Some(Dialog::Personal(form)) = &mut v.dialog
                    && matches!(form.usage,Some(Usage::Loading(id)) if id==ticket)
                {
                    form.usage = Some(response.map_or(Usage::Unavailable, Usage::Ready));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn usage_form(&self, state: &Usage, link: String, cx: &Context<Self>) -> Div {
        let mut tools = div().flex().items_center().gap_2().justify_between().child(
            button("usage-back", tr("Back")).on_click(cx.listener(|v, _, _, cx| {
                if let Some(Dialog::Personal(form)) = &mut v.dialog {
                    form.usage = None;
                    cx.notify();
                }
            })),
        );
        if !matches!(state, Usage::Loading(_)) {
            tools = tools.child(
                refresh_button("usage-refresh")
                    .on_click(cx.listener(|v, _, _, cx| v.load_usage(cx))),
            );
        }
        let mut panel = div().flex().flex_col().gap_2().child(tools);
        panel = match state {
            Usage::Loading(_) => panel.child(label(tr("Loading…"))),
            Usage::Unavailable => panel.child(label(tr("Usage unavailable"))),
            Usage::Ready(summary) => {
                let state = &summary.status;
                let mut status = tr(state.label).to_owned();
                if let Some(end) = state.deadline {
                    status.push_str(&end.strftime(" · %Y-%m-%d %H:%M UTC").to_string());
                }
                panel = panel.child(heading(summary.tier.clone())).child(
                    label(status)
                        .whitespace_normal()
                        .when(state.overdue, |line| line.text_color(color(ACCENT))),
                );
                for (name, gauge) in &summary.metrics {
                    let mut metric = card().p_2().flex().flex_col().gap_1().child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .justify_between()
                            .child(tr(name))
                            .child(label(tr(&gauge.label).to_owned()).whitespace_normal()),
                    );
                    if let Some(percent) = gauge.percent {
                        metric = metric.child(
                            div().w_full().rounded_md().bg(color(BORDER)).child(
                                div()
                                    .h(px(4.))
                                    .rounded_md()
                                    .bg(color(DIE))
                                    .w(gpui::relative(f32::from(percent) / 100.)),
                            ),
                        );
                    }
                    if let Some(remaining) = &gauge.remaining {
                        metric = metric.child(label(format!("{} · {remaining}", tr("Remaining"))));
                    }
                    if let Some(warning) = gauge.warning {
                        metric = metric.child(label(tr(warning)).text_color(color(ACCENT)));
                    }
                    if *name == "Storage" && !summary.breakdown.is_empty() {
                        let detail = summary
                            .breakdown
                            .iter()
                            .map(|(name, value)| format!("{} {value}", tr(name)))
                            .collect::<Vec<_>>()
                            .join(" · ");
                        metric = metric.child(label(detail).whitespace_normal());
                    }
                    panel = panel.child(metric);
                }
                if let Some(reset) = &summary.resets_at {
                    panel = panel.child(label(format!("{} · {reset}", tr("Next AI reset"))));
                }
                panel
            }
        };
        panel.child(
            button("usage-browser", tr("Manage account in browser"))
                .on_click(move |_, _, cx| cx.open_url(&link)),
        )
    }
}

#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_usage(&mut self, cx: &mut Context<Self>) {
        assert!(self.settings.demo);
        let example = serde_json::json!({
            "deployment":"managed","capabilities":{"billing":true},"tier":"Advanced","version":1,
            "billing":{"status":"active","valid_until":"2030-05-07T09:00:00Z"},
            "storage":{"used_bytes":3_250_000_000_u64,"limit_bytes":10_000_000_000_u64,
                "breakdown":{"asset_bytes":2_000_000_000,"backup_bytes":1_000_000_000,"library_bytes":250_000_000}},
            "campaigns":{"owned":3,"limit":10},
            "intelligence":{"resets_at":"2030-05-01T00:00:00Z","used_bytes":7_000_000,"monthly_bytes":16_000_000,
                "used_usd_micros":3_750_000,"monthly_usd_micros":5_000_000}
        });
        self.dialog = Some(Dialog::Personal(Box::new(Personal {
            page: AccountPage::Preferences,
            profile: Preferences {
                username: "robin".into(),
                managed_billing: true,
                plugins: Value::Null,
                display_name: "Robin".into(),
                default_visibility: Audience::Private,
                version: 1,
                preferences: Value::Null,
            },
            name: field("Robin", cx),
            saving: false,
            scope: Arc::default(),
            id: Uuid::nil(),
            plugin: None,
            usage: Some(Usage::Ready(
                project(&example).expect("synthetic account usage"),
            )),
        })));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_managed_versioned_and_enabled_plans_are_visible() {
        let mut data = json!({"deployment":"managed","capabilities":{"billing":true},"tier":"Sample","version":1,
            "storage":{"used_bytes":1_500_000_000,"limit_bytes":2_000_000_000,"breakdown":{"asset_bytes":4000}},
            "campaigns":{"owned":39,"limit":null},"intelligence":{"resets_at":"2030-01-01T01:00:00+01:00",
            "used_bytes":4,"used_usd_micros":500_000,"monthly_usd_micros":500_000}});
        let summary = project(&data).expect("managed");
        assert_eq!(summary.metrics[0].1.percent, Some(75));
        assert_eq!(summary.metrics[1].1.label, "39 · Unlimited");
        assert_eq!(summary.metrics[2].1.label, "Usage unavailable");
        assert_eq!(summary.metrics[3].1.warning, Some("Limit reached"));
        assert!(summary.resets_at.is_none());
        assert!(summary.breakdown.is_empty());
        for (k, v) in [
            ("tier", json!("unsafe text")),
            ("deployment", json!("self_hosted")),
            ("version", json!(2)),
            ("capabilities", json!({})),
        ] {
            let old = data[k].take();
            data[k] = v;
            assert!(project(&data).is_none());
            data[k] = old;
        }
    }
}
