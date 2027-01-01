//! Opt-out checks in official desktop packages. Source builds default to manual.
use super::*;
use quill_core::releases::Release;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400;

#[derive(Default)]
pub(super) enum Status {
    #[default]
    Idle,
    Checking,
    Failed,
    Current,
    Available(Release, Installation),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Installation {
    Initial,
    Preparing(u8),
    Incompatible,
    Unverified,
    Failed,
    Busy,
}

fn due(last: u64, now: u64) -> bool {
    last > now || now - last >= DAY
}

impl Desktop {
    pub(super) fn check_release(&mut self, automatic: bool, cx: &mut Context<Self>) {
        if matches!(
            self.updates,
            Status::Checking | Status::Available(_, Installation::Preparing(_))
        ) || std::env::var_os("CALL_NOTES_PREVIEW_HOME").is_some()
        {
            return;
        }
        if let Ok(path) = Settings::path() {
            let last_check = path.with_file_name("last-release-check.json");
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if automatic
                && store::read::<u64>(&last_check)
                    .ok()
                    .flatten()
                    .is_some_and(|last| !due(last, now))
            {
                return;
            }
            // Throttle offline attempts too. A manual request is always allowed.
            let _ = store::write(&last_check, &now);
        }
        self.updates = Status::Checking;
        let task = self
            .runtime
            .spawn_blocking(|| crate::installer::check().map_err(|_| ()));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                v.updates = match result {
                    Ok(Ok(Some(release))) => {
                        if automatic
                            && v.settings.release_notices
                            && v.notice.is_none()
                            && v.error.is_none()
                            && v.live.is_none()
                        {
                            v.inform(
                                format!(
                                    "{} {} · {}",
                                    tr("Update available"),
                                    release.version(),
                                    tr("Settings → General → Updates")
                                ),
                                cx,
                            );
                        }
                        Status::Available(release, Installation::Initial)
                    }
                    Ok(Ok(None)) => Status::Current,
                    _ => Status::Failed,
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn installing_release(&self) -> bool {
        matches!(
            self.updates,
            Status::Available(_, Installation::Preparing(_))
        )
    }

    fn ready_to_switch(&self) -> bool {
        self.demo.is_none()
            && !self.settings.demo
            && self.idle_for_exit()
            && !self.closing
            && !self.importing_references
            && !self.assistant.busy
            && matches!(self.capture, CaptureState::Ready)
    }

    pub(super) fn ready_for_demo(&self) -> bool {
        if matches!(self.dialog, Some(Dialog::SignIn)) {
            self.ready_to_switch()
        } else {
            self.ready_for_transition()
        }
    }

    fn ready_for_transition(&self) -> bool {
        self.ready_to_switch()
            && matches!(&self.dialog, Some(Dialog::Settings {model,review_model,template:None,..})
                if !model.busy() && !review_model.busy())
    }

    fn install_release(&mut self, cx: &mut Context<Self>) {
        let origin = self.server.connected_origin().map(str::to_owned);
        let safe = self.ready_for_transition();
        let Status::Available(release, state) = &mut self.updates else {
            return;
        };
        if matches!(state, Installation::Preparing(_)) {
            return;
        }
        if !safe {
            *state = Installation::Busy;
            cx.notify();
            return;
        }
        let Some(Dialog::Settings { root, .. }) = &self.dialog else {
            return;
        };
        let settings_id = root.entity_id();
        *state = Installation::Preparing(0);
        let release = release.clone();
        let (send, mut progress) = tokio::sync::watch::channel(0);
        let job = self.runtime.spawn_blocking(move || {
            if !crate::installer::compatibility::compatible(&release, origin.as_deref())
                .map_err(|_| Installation::Unverified)?
            {
                return Err(Installation::Incompatible);
            }
            crate::installer::Pending::prepare(&release, move |value| {
                send.send_replace(value);
            })
            .map_err(|_| Installation::Failed)
        });
        cx.spawn(async move |this, cx| {
            while progress.changed().await.is_ok() {
                let value = *progress.borrow_and_update();
                let _ = this.update(cx, |v, cx| {
                    if let Status::Available(_, Installation::Preparing(percent)) = &mut v.updates {
                        *percent = value;
                        cx.notify();
                    }
                });
            }
            let prepared = job.await.unwrap_or(Err(Installation::Failed));
            let _ = this.update(cx, |v, cx| {
                let result = prepared
                    .and_then(|pending| v.finish_install(settings_id, || pending.approve(), cx));
                if let Err(reason) = result
                    && let Status::Available(_, state) = &mut v.updates
                {
                    *state = reason;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn finish_install(
        &mut self,
        settings_id: gpui::EntityId,
        approve: impl FnOnce() -> io::Result<()>,
        cx: &mut Context<Self>,
    ) -> Result<(), Installation> {
        // A new Settings dialog must not approve an older download.
        if !self.ready_for_transition()
            || !matches!(&self.dialog, Some(Dialog::Settings { root, .. }) if root.entity_id() == settings_id)
            || !self.persist_settings(cx)
        {
            return Err(Installation::Busy);
        }
        // Keep Settings visible until the helper accepts the handoff. Reload
        // the saved campaign only if we are staying in this process.
        if !self.idle_for_exit() {
            self.load_campaigns(cx);
            return Err(Installation::Busy);
        }
        if approve().is_err() {
            self.load_campaigns(cx);
            return Err(Installation::Failed);
        }
        cx.quit();
        Ok(())
    }

    pub(super) fn release_settings(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        let busy = matches!(
            self.updates,
            Status::Checking | Status::Available(_, Installation::Preparing(_))
        );
        let text = match &self.updates {
            Status::Idle => tr("Checks GitHub for stable desktop releases.").into(),
            Status::Failed => tr("Could not check for updates.").into(),
            Status::Checking => tr("Checking for updates…").into(),
            Status::Current => tr("No newer release found.").into(),
            Status::Available(release, status) => match status {
                Installation::Initial => format!(
                    "{} {} · {} {}",
                    tr("Update available"),
                    release.version(),
                    std::env::consts::OS,
                    std::env::consts::ARCH
                ),
                Installation::Preparing(100) => {
                    tr("Checking the application… Keep Settings open.").into()
                }
                Installation::Preparing(percent) => format!(
                    "{} · {}% · {}",
                    tr("Downloading"),
                    percent,
                    tr("Keep Settings open.")
                ),
                Installation::Incompatible => tr("Update your server first. It does not support the API required by this release.").into(),
                Installation::Unverified => tr("Could not verify server compatibility. Check your connection and try again.").into(),
                Installation::Failed => tr(
                    "Update failed. Check your connection and whether the app folder is writable.",
                )
                .into(),
                Installation::Busy => {
                    tr("Finish active work and keep Settings open to install the update.").into()
                }
            },
        };
        let group = setting_group(tr("Updates"))
            .child(
                option_switch(
                    "automatic-release-check",
                    tr("Check GitHub daily at launch"),
                    draft.release_notices,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                        draft.release_notices = !draft.release_notices;
                        cx.notify();
                    }
                })),
            )
            .child(label(text).whitespace_normal());
        if let Status::Available(_, Installation::Preparing(percent)) = &self.updates {
            return group.child(
                div()
                    .id("release-download-progress")
                    .role(Role::ProgressIndicator)
                    .aria_label(tr("Download & Install"))
                    .aria_value(format!("{percent}%"))
                    .w_full()
                    .h(ui_px(7.))
                    .rounded_full()
                    .bg(color(BORDER))
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(f32::from(*percent) / 100.))
                            .rounded_full()
                            .bg(color(ACCENT)),
                    ),
            );
        }
        let mut row = div().flex().flex_wrap().gap_2();
        if !busy {
            row = if matches!(self.updates, Status::Available(..)) {
                row.child(
                    button("install-release", tr("Download & Install"))
                        .bg(color(ACCENT))
                        .text_color(color(BACKGROUND))
                        .on_click(cx.listener(|v, _, _, cx| v.install_release(cx))),
                )
                .child(label(tr("Saves settings and restarts Power Word Quill.")))
            } else {
                row.child(
                    button("check-release", tr("Check now"))
                        .on_click(cx.listener(|v, _, _, cx| v.check_release(false, cx))),
                )
            };
        }
        group.child(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_checks_throttle_and_handle_clock_changes() {
        assert!(!due(100, 100));
        assert!(!due(100, 100 + DAY - 1));
        assert!(due(100, 100 + DAY));
        assert!(due(100, 90));
    }
}
