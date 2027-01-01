//! Only the active panel can request a timer. Events can arrive in the middle
//! of a read, so remember one trailing refresh rather than overlapping reads.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Jobs,
    Offers,
    RuleReview,
    Plan,
    Review,
    Focus,
    Receipt,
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
        if !app.logged_in || app.demo {
            return None;
        }
        if app.modal.is_empty() && !app.campaign_paused() && app.waiting_for_rules() {
            return Some(Panel::RuleReview);
        }
        if app.modal.is_empty() {
            if app.tab == "Jobs" && app.worker_access() && !app.campaign_paused() {
                return Some(Panel::Jobs);
            }
            if app.watching_plan() {
                return Some(Panel::Plan);
            }
        } else if !app.campaign_paused() && app.session_current() {
            match app.modal.as_str() {
                "s:reviews" if app.review_readable() => return Some(Panel::Review),
                "s:focus-wait" if app.focus_waiting() => return Some(Panel::Focus),
                "s:job" if app.worker_access() => {
                    return Some(if app.get("awaiting-job") == "true" {
                        Panel::Receipt
                    } else {
                        Panel::Offers
                    });
                }
                _ => {}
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
                    _ if e["generation"] != self.app.generation
                        || e["form_epoch"] != self.app.form_epoch =>
                    {
                        false
                    }
                    Panel::RuleReview => tag.starts_with("a:wizard-rules-"),
                    Panel::Offers => tag == "s:offers",
                    Panel::Review => matches!(tag, "s:reviews" | "s:reviewed"),
                    Panel::Focus => tag.starts_with("s:focus-"),
                    Panel::Receipt => matches!(tag, "s:submitted" | "s:receipt"),
                }
        })
    }

    pub(super) fn refresh_result(&mut self, tag: &str, status: u16) {
        if matches!(
            tag,
            "s:jobs"
                | "s:offers"
                | "s:reviews"
                | "s:focus-status"
                | "s:receipt"
                | "a:wizard-rules-check"
        ) || self.app.plan_current(tag)
        {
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
                Panel::RuleReview => self.app.accounts_action("a:wizard-rules-check", ""),
                Panel::Jobs => self.app.refresh_jobs(),
                Panel::Offers => self.app.refresh_worker_offers(),
                Panel::Plan => self.app.check_plan(),
                Panel::Review => self.app.sessions_action("s:review-refresh", ""),
                Panel::Focus => self.app.sessions_action("s:focus-poll", ""),
                Panel::Receipt => self.app.sessions_action("s:receipt", ""),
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
                Panel::Offers if self.refresh.checks == 0 => 100,
                Panel::Offers => 30_000,
                Panel::RuleReview | Panel::Focus => 5_000,
                Panel::Review => self.app.review_interval(),
                // Catch settlement after returning from checkout, including
                // accounts without a workspace socket. Ease off on quiet tabs.
                Panel::Receipt | Panel::Plan => {
                    (2_000u32 << self.refresh.checks.min(5)).min(60_000)
                }
            }
        });
        if delay != self.refresh.armed || changed && delay.is_some() {
            self.refresh.armed = delay;
            out.push(json!({"kind":"refresh-timer","ms":delay}));
        }
    }
}
