//! Never contacts a service. The gallery calls the same renderer as both
//! native clients, with only an in-memory comparison action bound.
use super::*;
use quill_design::plugins::{Page, Section, account_plan, offers::Summary};
use serde_json::{Value, json};

pub(super) struct Preview {
    page: Page,
    summary: Summary,
    compare: bool,
}

impl Preview {
    pub(super) fn new() -> Self {
        let declaration: Value = serde_json::from_str(include_str!(
            "../../../tests/studio/fixtures/plan-page.json"
        ))
        .expect("shared plan manifest");
        let data = json!({
            "version":1,"deployment":"managed","tier":"Advanced",
            "plugins":[{"id":"cloud","version":"1","name":"PWQ Cloud","pages":[declaration]}],
            "capabilities":{"billing":true},
            "storage":{"used_bytes":3_250_000_000_u64,"limit_bytes":10_000_000_000_u64},
            "campaigns":{"owned":3,"limit":10},
            "intelligence":{"used_bytes":7_000_000,"monthly_bytes":16_000_000,
                            "used_usd_micros":3_750_000,"monthly_usd_micros":5_000_000},
            "billing":{"status":"active","plans":[
                {"tier":"Pro","interval":"month","amount_minor":1999,"currency":"USD",
                    "currency_exponent":2,"storage_gb":100,"campaigns":null},
                {"tier":"ProAnnual","plan_tier":"Pro","interval":"year","amount_minor":19900,
                    "currency":"USD","currency_exponent":2,"storage_gb":100,"campaigns":null}
            ]}
        });
        let page = account_plan(&data).expect("approved plan");
        let summary = page.plan_summary(&data).expect("authorised snapshot");
        assert_eq!(summary.usage.metrics.len(), 4);
        assert_eq!(summary.offers.len(), 2);
        Self {
            page,
            summary,
            compare: false,
        }
    }

    fn activate(&mut self, section: Section) {
        if section == Section::Compare && self.page.sections.contains(&section) {
            self.compare = !self.compare;
        }
    }

    pub(super) fn check(&mut self, compare: bool) {
        let initial = self.compare;
        self.activate(Section::Manage);
        assert_eq!(initial, self.compare);
        if initial != compare {
            self.activate(Section::Compare);
        }
        assert_eq!(self.compare, compare);
    }
}

impl Gallery {
    pub(super) fn plugin_panel(&self, p: Palette, ui: Controls, cx: &Context<Self>) -> Div {
        let preview = &self.preview;
        let invoke = cx.listener(|v, section: &Section, _, cx| {
            v.preview.activate(*section);
            cx.notify();
        });
        panel(p)
            .child(
                row()
                    .child(ui.glyph(preview.page.icon.path(), 20., p.accent))
                    .child(ui.heading(preview.page.title.clone()))
                    .child(
                        ui.caption("Plugin preview · Synthetic offers · Browser handoff disabled"),
                    ),
            )
            .child(ui.plugin_usage(
                &preview.page,
                Some(&preview.summary),
                preview.compare,
                move |section, w, cx| invoke(&section, w, cx),
                |key| key,
            ))
    }
}
