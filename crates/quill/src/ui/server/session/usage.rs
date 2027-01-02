//! Read-only account usage. Billing actions stay in the authenticated browser.
use super::*;
use quill_design::plugins::{Page, Section, offers::Summary};
use serde_json::Value;

pub(super) enum Usage {
    Loading(Uuid),
    Unavailable,
    BrowserOnly,
    Ready(Summary, bool),
}

impl Desktop {
    pub(super) fn load_usage(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Personal(form)) = &mut self.dialog else {
            return;
        };
        let Some(plan) = form.profile.plan_page() else {
            return;
        };
        if form.saving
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
            use crate::server::Fault;
            match api.get::<Value>("capabilities") {
                Ok(data) => plan
                    .plan_summary(&data)
                    .map_or(Usage::Unavailable, |view| Usage::Ready(view, false)),
                Err(e)
                    if matches!(
                        Fault::classify(e.as_ref()),
                        Fault::Access | Fault::Credential
                    ) && plan.sections.contains(&Section::Manage) =>
                {
                    Usage::BrowserOnly
                }
                Err(_) => Usage::Unavailable,
            }
        });
        cx.spawn(async move |this, cx| {
            let response = read.await.unwrap_or(Usage::Unavailable);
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
                    form.usage = Some(response);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn usage_form(
        &self,
        state: &Usage,
        dialog: Uuid,
        plan: &Page,
        cx: &Context<Self>,
    ) -> Div {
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
        if !plan.text.is_empty() {
            panel = panel.child(label(plan.text.clone()).whitespace_normal());
        }
        match state {
            Usage::Loading(_) => panel.child(label(tr("Loading…"))),
            Usage::Unavailable => panel.child(label(tr("Usage unavailable"))),
            Usage::Ready(..) | Usage::BrowserOnly => {
                let (summary, compare) = if let Usage::Ready(value, compare) = state {
                    (Some(value), *compare)
                } else {
                    (None, false)
                };
                let opened = plan.clone();
                let action = cx.listener(move |v, action: &Section, _, cx| {
                    if let Some(Dialog::Personal(form)) = &mut v.dialog
                        && form.id == dialog
                        && Arc::ptr_eq(&form.scope, &v.server.stop)
                        && v.server.can_manage()
                        && form.profile.plan_page().as_ref() == Some(&opened)
                        && opened.sections.contains(action)
                    {
                        match (action, &mut form.usage) {
                            (Section::Compare, Some(Usage::Ready(_, compare))) => {
                                *compare = !*compare;
                                cx.notify();
                            }
                            (Section::Manage, Some(Usage::Ready(..) | Usage::BrowserOnly)) => {
                                if let Some(link) =
                                    v.server.account.as_deref().and_then(signin::plan_url)
                                {
                                    cx.open_url(&link);
                                }
                            }
                            _ => {}
                        }
                    }
                });
                panel.child(controls().plugin_usage(
                    plan,
                    summary,
                    compare,
                    move |section, win, cx| action(&section, win, cx),
                    tr,
                ))
            }
        }
    }
}

#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_usage(&mut self, cx: &mut Context<Self>) {
        assert!(self.settings.demo);
        let manifest: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/studio/fixtures/plan-page.json"
        )))
        .expect("shared plan fixture");
        let plugins =
            serde_json::json!([{"id":"cloud","version":"1","name":"PWQ Cloud","pages":[manifest]}]);
        let example = serde_json::json!({
            "plugins":plugins,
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
                plugins,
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
            dashboard: None,
            usage: Some(Usage::Ready(
                quill_design::plugins::account_plan(&example)
                    .and_then(|page| page.plan_summary(&example))
                    .expect("synthetic account usage"),
                false,
            )),
        })));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn only_managed_versioned_and_enabled_plans_are_visible() {
        let mut data = json!({"deployment":"managed","capabilities":{"billing":true},"tier":"Sample","version":1,
            "storage":{"used_bytes":1_500_000_000,"limit_bytes":2_000_000_000,"breakdown":{"asset_bytes":4000}},
            "campaigns":{"owned":39,"limit":null},"intelligence":{"resets_at":"2030-01-01T01:00:00+01:00",
            "used_bytes":4,"used_usd_micros":500_000,"monthly_usd_micros":500_000}});
        let page = quill_design::plugins::account_plan(&data).expect("managed");
        let summary = page.plan_summary(&data).expect("usage").usage;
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
            assert!(page.plan_summary(&data).is_none());
            data[k] = old;
        }
    }
}
