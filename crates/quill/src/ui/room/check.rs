//! Seat measurements live only for this editor. Audio stays in the worker.
use super::*;
use crate::{
    i18n::tr_format,
    media::table_check::{self, Failure, Progress},
};
use quill_core::spatial::{CalibrationIssue, CalibrationReport};

pub(super) struct Pending {
    seat: usize,
    layout: Layout,
    progress: Arc<Progress>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

pub(super) struct Latest {
    seat: usize,
    report: CalibrationReport,
}

impl Editor {
    fn input_lost(&mut self) {
        self.latest = None;
        if let Some(pending) = &self.checking {
            pending.progress.cancel();
        }
    }

    pub(super) fn begin_check(&mut self, seat: usize) -> Arc<Progress> {
        let progress = Arc::new(Progress::default());
        self.latest = None;
        self.checking = Some(Pending {
            seat,
            layout: self.layout.clone(),
            progress: Arc::clone(&progress),
        });
        progress
    }

    fn finish_check(
        &mut self,
        progress: &Arc<Progress>,
        result: Result<CalibrationReport, Failure>,
        current: bool,
    ) -> Option<String> {
        let pending = self
            .checking
            .take_if(|p| Arc::ptr_eq(&p.progress, progress))?;
        let seat = pending.seat;
        if !current
            || progress.cancelled()
            || pending.layout != self.layout
            || seat >= self.layout.seats.len()
        {
            return None;
        }
        let report = match result {
            Ok(report) => report,
            Err(Failure::Cancelled) => return None,
            Err(Failure::Open) => {
                return Some(
                    tr("Microphone did not start. Check microphone access and the selected input.")
                        .into(),
                );
            }
            Err(Failure::Interrupted) => {
                return Some(
                    tr("Incomplete array input. Check six-channel USB routing and retry.").into(),
                );
            }
        };
        let before = self.snapshot();
        self.layout.seats[seat].calibration = report.outcome.ok();
        self.remember(before);
        self.latest = Some(Latest { seat, report });
        None
    }

    pub(super) fn check_button(&self, seat: usize, cx: &Context<Desktop>) -> Stateful<Div> {
        if let Some(check) = &self.checking
            && check.seat == seat
        {
            let progress = Arc::clone(&check.progress);
            let title = if progress.cancelled() {
                tr("Stopping…").to_owned()
            } else {
                format!("{} · {:.1}/3 s", tr("Cancel"), progress.seconds())
            };
            return button(("cancel-seat", seat), title).on_click(cx.listener(
                move |_, _, _, cx| {
                    progress.cancel();
                    cx.notify();
                },
            ));
        }
        let title = if self.layout.seats[seat].calibration.is_some() {
            tr("✓ Recalibrate")
        } else {
            tr("Calibrate")
        };
        button(("check-seat", seat), title)
            .when(self.checking.is_some(), |b| {
                b.aria_disabled(true).tab_stop(false).opacity(0.45)
            })
            .when(self.checking.is_none(), |b| {
                b.on_click(cx.listener(move |v, _, _, cx| v.sound_check(seat, cx)))
            })
    }

    pub(super) fn check_feedback(&self, seat: usize) -> Option<Div> {
        let report = self
            .latest
            .as_ref()
            .filter(|last| last.seat == seat)?
            .report;
        let levels = report
            .peaks
            .iter()
            .enumerate()
            .map(|(i, &peak)| {
                let level = if peak > 0. {
                    format!("{:.1}", 20. * peak.log10())
                } else {
                    "−∞".to_owned()
                };
                format!("{} · {level}", i + 3)
            })
            .collect::<Vec<_>>()
            .join("    ");
        let mut feedback = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label(format!("{}   {levels}", tr("USB peaks (dBFS)"))).whitespace_normal());
        if report.clipped_frames > 0 {
            feedback = feedback.child(
                label(tr(
                    "Peak reached full scale. Lower the input level and test again.",
                ))
                .whitespace_normal(),
            );
        }
        let hint = match report.outcome {
            Ok(_) => tr("Direction calibrated.").to_owned(),
            Err(CalibrationIssue::Silent(channel)) => tr_format!("USB channel {channel} is too quiet. Check the raw inputs.", [channel]),
            Err(CalibrationIssue::Duplicated) => tr("All four inputs are identical. Disable remixing and check raw channel routing.").to_owned(),
            Err(CalibrationIssue::Insufficient) => tr("Too little clear audio. Speak throughout the three-second check.").to_owned(),
            Err(CalibrationIssue::Moved) => tr("Direction changed. Stay in one seat and speak alone.").to_owned(),
            Err(CalibrationIssue::Unclear) => tr("No clear direction. Check the six-channel input and speak alone for three seconds.").to_owned(),
        };
        Some(feedback.child(label(hint).whitespace_normal()))
    }
}

impl Desktop {
    pub(in crate::ui) fn check_table_connection(&mut self) {
        let dialog = match self.dialog.as_mut() {
            Some(Dialog::Shortcuts(guide)) => guide.parent.as_deref_mut(),
            other => other,
        };
        if let Some(Dialog::Room(editor)) = dialog
            && editor
                .input_issue(self.devices.as_ref(), self.device_error.is_some())
                .is_some()
        {
            editor.input_lost();
        }
    }

    fn sound_check(&mut self, seat: usize, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if !self.permissions.allows_microphone() {
            self.recheck_permissions(cx);
            return;
        }
        let Some(Dialog::Room(editor)) = &mut self.dialog else {
            return;
        };
        if !editor.can_edit_plan()
            || self.live.is_some()
            || self.active != Some(editor.campaign)
            || seat >= editor.layout.seats.len()
        {
            return;
        }
        if let Some(issue) = editor.input_issue(self.devices.as_ref(), self.device_error.is_some())
        {
            self.error = Some(issue.into());
            cx.notify();
            return;
        }
        let device = editor.layout.device.clone();
        let progress = editor.begin_check(seat);
        self.error = None;
        self.pause_playback();
        let worker = Arc::clone(&progress);
        let job = self
            .runtime
            .spawn_blocking(move || table_check::run(&device, &worker));
        cx.spawn(async move |this, cx| {
            while !job.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    progress.cancel();
                    return;
                }
            }
            let result = job.await.unwrap_or(Err(Failure::Interrupted));
            let _ = this.update(cx, |view, cx| {
                let dialog = match view.dialog.as_mut() {
                    Some(Dialog::Shortcuts(guide)) => guide.parent.as_deref_mut(),
                    other => other,
                };
                if let Some(Dialog::Room(editor)) = dialog {
                    let current = view.active == Some(editor.campaign)
                        && view.live.is_none()
                        && editor
                            .input_issue(view.devices.as_ref(), view.device_error.is_some())
                            .is_none();
                    if let Some(error) = editor.finish_check(&progress, result, current) {
                        view.error = Some(error);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::editor;
    use super::*;

    #[test]
    fn cancelled_stale_and_interrupted_checks_never_replace_the_plan() {
        let mut e = editor();
        e.tool = Tool::Add;
        e.place([10., 20.]);
        let original = e.layout.clone();
        let report = CalibrationReport {
            peaks: [0.3; 4],
            clipped_frames: 0,
            outcome: Ok(
                serde_json::from_value(json!({"delay":[0.,1.,2.,3.],"rms":0.2}))
                    .expect("calibration"),
            ),
        };
        let stopped = e.begin_check(0);
        stopped.cancel();
        assert!(e.finish_check(&stopped, Ok(report), true).is_none());
        assert_eq!(e.layout, original);
        let disconnected = e.begin_check(0);
        e.input_lost();
        assert!(disconnected.cancelled());
        assert!(e.finish_check(&disconnected, Ok(report), true).is_none());
        let first = e.begin_check(0);
        assert!(e.finish_check(&first, Ok(report), false).is_none());
        let stale = e.begin_check(0);
        e.layout.mic[0] += 10.;
        assert!(e.finish_check(&stale, Ok(report), true).is_none());
        assert!(e.latest.is_none());
        e.layout = original.clone();
        let current = e.begin_check(0);
        assert!(e.finish_check(&first, Ok(report), true).is_none());
        assert!(e.checking.is_some());
        assert_eq!(e.layout, original);
        assert!(e.finish_check(&current, Ok(report), true).is_none());
        assert_eq!(e.layout.seats[0].calibration, report.outcome.ok());
        assert!(e.latest.is_some());
        assert!(
            !serde_json::to_string(&e.layout)
                .expect("plan")
                .contains("peaks")
        );
        let retry = e.begin_check(0);
        assert!(
            e.finish_check(&retry, Err(Failure::Interrupted), true)
                .is_some()
        );
        assert_eq!(e.layout.seats[0].calibration, report.outcome.ok());
        assert!(e.latest.is_none());
        e.history(false);
        assert_eq!(e.layout, original);
        assert!(e.latest.is_none());
    }
}
