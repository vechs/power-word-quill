//! Try processing on one immutable microphone sample. There is no settings writer here.
use super::*;
use quill_core::processing::Filters;

pub(super) struct Trial {
    id: Uuid,
    filters: Filters,
    working: bool,
    result: Option<Audition>,
}

impl Trial {
    fn new(filters: Filters) -> Self {
        Self {
            id: Uuid::new_v4(),
            filters,
            working: false,
            result: None,
        }
    }

    pub(super) fn output(&self) -> Option<&audio::Sample> {
        self.result
            .as_ref()
            .map(|a| a.filtered.as_ref().unwrap_or(&a.original))
    }
}

impl Panel {
    fn edit_trial(&mut self, id: Uuid) -> Option<&mut Filters> {
        let trial = self
            .comparison
            .as_mut()
            .filter(|t| t.id == id && !t.working)?;
        trial.result = None;
        if self.playing == Playback::Trial {
            self.player = None;
        }
        Some(&mut trial.filters)
    }

    fn complete_trial(&mut self, id: Uuid, result: Option<Audition>) -> bool {
        let Some(trial) = self.comparison.as_mut().filter(|t| t.id == id && t.working) else {
            return false;
        };
        trial.working = false;
        trial.result = result;
        true
    }

    pub(super) fn compare_controls(&self, baseline: &Audition, cx: &Context<Desktop>) -> Div {
        let panel_id = self.id;
        let Some(trial) = &self.comparison else {
            return div().flex().child(
                button("try-processing", tr("Try microphone settings…")).on_click(cx.listener(
                    move |v, _, _, cx| {
                        let filters = v.audio_settings().processing.microphone;
                        if let Some(p) = panel(&mut v.dialog, panel_id)
                            && p.sample.is_some()
                            && p.testing.is_none()
                            && p.comparison.is_none()
                        {
                            p.comparison = Some(Trial::new(filters));
                            cx.notify();
                        }
                    },
                )),
            );
        };
        let id = trial.id;
        let group = settings::setting_group(tr("Microphone processing")).child(label(tr(
            "Try changes on this sample only. To keep them, edit Settings → Audio or a session template.",
        )).whitespace_normal());
        let mut controls = Desktop::filter_controls(group, trial.filters, true, cx, move |view| {
            panel(&mut view.dialog, panel_id)?.edit_trial(id)
        });
        let mut actions = div().flex().flex_wrap().gap_2().items_center();
        if trial.working {
            actions = actions.child(label(tr("Loading…")));
        } else if let Some(result) = &trial.result
            && let Some(output) = trial.output()
        {
            let current = format!("{:.2}", baseline.voiced_seconds);
            let preview = format!("{:.2}", result.voiced_seconds);
            controls = controls
                .child(meter(tr("Preview"), Some(output.peak)))
                .child(
                    label(crate::i18n::tr_format!(
                        "Voice detected · current {current} s · preview {preview} s",
                        [current, preview]
                    ))
                    .whitespace_normal(),
                );
            let playing = self.player.is_some() && self.playing == Playback::Trial;
            actions = actions.child(
                button(
                    "listen-trial",
                    if playing {
                        tr("Cancel")
                    } else {
                        tr("Listen to preview")
                    },
                )
                .on_click(cx.listener(|view, _, _, cx| view.listen_sample(Playback::Trial, cx))),
            );
        } else {
            actions = actions.child(button("run-trial", tr("Compare")).on_click(
                cx.listener(move |view, _, _, cx| view.compare_sample(panel_id, id, cx)),
            ));
        }
        controls.child(
            actions.child(
                button("discard-trial", tr("Discard preview")).on_click(cx.listener(
                    move |view, _, _, cx| {
                        if let Some(p) = panel(&mut view.dialog, panel_id)
                            && p.comparison.as_ref().is_some_and(|t| t.id == id)
                        {
                            if p.playing == Playback::Trial {
                                p.player = None;
                            }
                            p.comparison = None;
                            cx.notify();
                        }
                    },
                )),
            ),
        )
    }
}

impl Desktop {
    fn compare_sample(&mut self, panel_id: Uuid, id: Uuid, cx: &mut Context<Self>) {
        let Some(p) = panel(&mut self.dialog, panel_id) else {
            return;
        };
        if p.campaign != self.active
            || self.live.is_some()
            || p.recording.is_some()
            || p.testing.is_some()
        {
            return;
        }
        let Some(sample) = &p.sample else {
            return;
        };
        let Some(trial) = p
            .comparison
            .as_mut()
            .filter(|t| t.id == id && !t.working && t.result.is_none())
        else {
            return;
        };
        let original = sample.original.duplicate();
        let filters = trial.filters;
        trial.working = true;
        let job = self
            .runtime
            .spawn_blocking(move || original.audition(filters));
        cx.spawn(async move |this, cx| {
            let result = job.await.ok();
            let failed = result.is_none();
            let _ = this.update(cx, |view, cx| {
                if let Some(p) = panel(&mut view.dialog, panel_id)
                    && view.active == p.campaign
                    && view.live.is_none()
                    && p.complete_trial(id, result)
                {
                    if failed {
                        view.error = Some(tr("Unavailable").into());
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
    use super::*;

    #[test]
    fn comparison_is_an_isolated_copy_and_late_jobs_cannot_replace_new_trials() {
        let configured = Filters {
            sensitivity: 75,
            ..Default::default()
        };
        let mut panel = Panel::default();
        let trial = Trial::new(configured);
        let first = trial.id;
        panel.comparison = Some(trial);
        panel.edit_trial(first).expect("editable draft").sensitivity = 175;
        assert_eq!(configured.sensitivity, 75);
        let trial = panel.comparison.as_mut().expect("trial");
        assert_eq!(trial.filters.sensitivity, 175);
        trial.working = true;
        assert!(panel.edit_trial(first).is_none());
        panel.comparison = None;
        assert!(!panel.complete_trial(first, None));
        let mut next = Trial::new(configured);
        let second = next.id;
        next.working = true;
        panel.comparison = Some(next);
        assert!(!panel.complete_trial(first, None));
        assert!(panel.complete_trial(second, None));
        assert_eq!(panel.edit_trial(second).expect("new draft").sensitivity, 75);
        assert!(!panel.complete_trial(second, None));
    }
}
