//! Only the active panel can request a timer. Events can arrive in the middle
//! of a read, so remember one trailing refresh rather than overlapping reads.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Jobs,
    Plan,
}

#[derive(Default)]
pub(super) struct Refresh {
    scope: Option<(Panel, u64)>,
    armed: Option<u32>,
    pub(super) wake: bool,
    checks: u32,
    failures: u32,
}

impl Controller {
    fn panel(&self) -> Option<Panel> {
        let app = &self.app;
        if app.logged_in && !app.demo && app.modal.is_empty() {
            if app.tab == "Jobs" && app.worker_access() && !app.campaign_paused() {
                return Some(Panel::Jobs);
            }
            if app.watching_plan() {
                return Some(Panel::Plan);
            }
        }
        None
    }

    fn reading(&self, panel: Panel) -> bool {
        self.pending.values().any(|e| {
            let tag = s(e, "tag");
            e["workspace"] == self.app.workspace["id"]
                && match panel {
                    Panel::Jobs => tag == "s:jobs" && e["generation"] == self.app.generation,
                    Panel::Plan => self.app.plan_current(tag),
                }
        })
    }

    pub(super) fn refresh_result(&mut self, tag: &str, status: u16) {
        if tag == "s:jobs" || self.app.plan_current(tag) {
            self.refresh.failures = if (200..300).contains(&status) {
                0
            } else {
                self.refresh.failures.saturating_add(1)
            };
        }
    }

    pub(super) fn refresh_tick(&mut self) {
        if self.refresh.armed.take().is_none() {
            return;
        }
        if let Some(panel) = self.panel()
            && self.refresh.scope == Some((panel, self.app.generation))
            && !self.reading(panel)
        {
            self.refresh.wake = false;
            self.refresh.checks = self.refresh.checks.saturating_add(1);
            match panel {
                Panel::Jobs => self.app.refresh_jobs(),
                Panel::Plan => self.app.check_plan(),
            }
        }
    }

    pub(super) fn schedule_refresh(&mut self, out: &mut Vec<Value>) {
        let panel = self.panel();
        let scope = panel.map(|p| (p, self.app.generation));
        let changed = scope != self.refresh.scope;
        if changed {
            self.refresh.scope = scope;
            self.refresh.checks = 0;
            self.refresh.failures = 0;
            self.refresh.wake = false;
        }
        let delay = panel.filter(|&p| !self.reading(p)).map(|p| {
            if self.refresh.failures > 0 {
                return (2_500u32 << self.refresh.failures.min(5)).min(60_000);
            }
            if self.refresh.wake {
                return 100;
            }
            match p {
                Panel::Jobs => self.app.job_interval(),
                // Catch settlement after returning from checkout, including
                // accounts without a workspace socket. Ease off on quiet tabs.
                Panel::Plan => (2_000u32 << self.refresh.checks.min(5)).min(60_000),
            }
        });
        if delay != self.refresh.armed || changed && delay.is_some() {
            self.refresh.armed = delay;
            out.push(json!({"kind":"refresh-timer","ms":delay}));
        }
    }
}
