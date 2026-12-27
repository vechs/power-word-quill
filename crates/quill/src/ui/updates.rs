//! Opt-out checks in official desktop packages. Source builds default to manual.
use super::*;
use quill_core::releases::Release;
use std::time::{SystemTime, UNIX_EPOCH};

const API: &str = "https://api.github.com/repos/vechs/power-word-quill/releases/latest";
const DAY: u64 = 86_400;

#[derive(Default)]
pub(super) enum Status {
    #[default]
    Idle,
    Checking,
    Failed,
    Current,
    Available(Release, Verification),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Verification {
    Initial,
    Reading,
    Valid,
    Invalid,
}

fn due(last: u64, now: u64) -> bool {
    last > now || now - last >= DAY
}

fn check() -> StorageResult<Option<Release>> {
    let mut response = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent()
        .get(API)
        .header("User-Agent", "Power-Word-Quill")
        .header("Accept", "application/vnd.github+json")
        .call()?;
    if !response.status().is_success() {
        return Err(io::Error::other("Release check unavailable").into());
    }
    let data = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()?;
    Ok(Release::newer(
        &serde_json::from_slice(&data)?,
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )?)
}

impl Desktop {
    pub(super) fn ready_for_transition(&self) -> bool {
        self.demo.is_none()
            && !self.settings.demo
            && self.idle_for_exit()
            && !self.closing
            && !self.assistant.busy
            && matches!(self.capture, CaptureState::Ready)
            && matches!(&self.dialog, Some(Dialog::Settings {model,review_model,template:None,..})
                if !model.busy() && !review_model.busy())
    }

    pub(super) fn check_release(&mut self, automatic: bool, cx: &mut Context<Self>) {
        if matches!(
            self.updates,
            Status::Checking | Status::Available(_, Verification::Reading)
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
        let task = self.runtime.spawn_blocking(|| check().map_err(|_| ()));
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
                        Status::Available(release, Verification::Initial)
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

    fn verify_release(&mut self, cx: &mut Context<Self>) {
        let Status::Available(release, state) = &mut self.updates else {
            return;
        };
        if *state == Verification::Reading {
            return;
        }
        *state = Verification::Reading;
        let release = release.clone();
        let runtime = self.runtime.clone();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Verify archive…").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = if let Ok(Ok(Some(paths))) = prompt.await
                && let Some(path) = paths.into_iter().next()
            {
                if runtime
                    .spawn_blocking(move || release.verify(&path))
                    .await
                    .is_ok_and(|r| matches!(r, Ok(true)))
                {
                    Verification::Valid
                } else {
                    Verification::Invalid
                }
            } else {
                Verification::Initial
            };
            let _ = this.update(cx, |v, cx| {
                if let Status::Available(_, state) = &mut v.updates {
                    *state = result;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn release_settings(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        let busy = matches!(
            self.updates,
            Status::Checking | Status::Available(_, Verification::Reading)
        );
        let text = match &self.updates {
            Status::Idle => tr("Checks GitHub for stable desktop releases.").into(),
            Status::Failed => tr("Could not check for updates.").into(),
            Status::Checking => tr("Checking for updates…").into(),
            Status::Current => tr("No newer release found.").into(),
            Status::Available(release, status) => match status {
                Verification::Initial => format!(
                    "{} {} · {} {}",
                    tr("Update available"),
                    release.version(),
                    std::env::consts::OS,
                    std::env::consts::ARCH
                ),
                Verification::Reading => tr("Verifying archive…").into(),
                Verification::Valid => tr("SHA-256 matches the release archive.").into(),
                Verification::Invalid => {
                    tr("Could not verify this archive. Do not install it.").into()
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
        let mut row = div().flex().flex_wrap().gap_2();
        if !busy {
            row = row.child(
                button("check-release", tr("Check now"))
                    .on_click(cx.listener(|v, _, _, cx| v.check_release(false, cx))),
            );
        }
        if let Status::Available(release, _) = &self.updates {
            let notes = release.notes();
            let download = release.download();
            row = row
                .child(
                    button("release-notes", tr("Release notes"))
                        .on_click(move |_, _, cx| cx.open_url(&notes)),
                )
                .child(
                    button("release-download", tr("Download"))
                        .on_click(move |_, _, cx| cx.open_url(&download)),
                );
            if !busy {
                row = row.child(
                    button("verify-release", tr("Verify archive…"))
                        .on_click(cx.listener(|v, _, _, cx| v.verify_release(cx))),
                );
            }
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
