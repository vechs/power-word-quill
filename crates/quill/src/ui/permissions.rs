//! Only microphone access is persistent. Discord consent belongs to the
//! ScreenCaptureKit picker and is never gated on a global screen grant.
use super::*;
use std::process::Command;

#[derive(serde::Deserialize)]
pub(super) struct Grants {
    microphone: bool,
}

pub(super) enum Access {
    Checking,
    Checked(Grants),
    Failed(String),
}

impl Access {
    pub(super) fn allows_microphone(&self) -> bool {
        matches!(self, Self::Checked(g) if g.microphone)
    }
}

fn query(startup: bool) -> Result<Grants, String> {
    let startup = startup && std::env::var_os("CALL_NOTES_PREVIEW_HOME").is_none();
    // Never run a PATH lookup for a helper that can request access at launch.
    let helper = media::packaged_file("power-word-quill-media")
        .ok_or_else(|| tr("Missing macOS media helper. Open the built Power Word Quill.app."))?;
    let result = Command::new(helper)
        .arg(if startup {
            "request-microphone"
        } else {
            "permissions"
        })
        .output()
        .map_err(|e| crate::i18n::tr_format!("Cannot check recording permissions. {e}", [e]))?;
    if !result.status.success() {
        return Err(tr("The macOS media helper could not check recording permissions.").into());
    }
    serde_json::from_slice(&result.stdout)
        .map_err(|_| tr("Invalid microphone response. Rebuild the macOS app.").into())
}

impl Desktop {
    pub(super) fn request_permissions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() && !view.permissions.allows_microphone() {
                view.recheck_permissions(cx);
            }
        })
        .detach();
        self.check_permissions(true, cx);
    }

    pub(super) fn recheck_permissions(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.permissions, Access::Checking) {
            self.check_permissions(false, cx);
        }
    }

    fn check_permissions(&mut self, startup: bool, cx: &mut Context<Self>) {
        self.permissions = Access::Checking;
        let worker = self.runtime.spawn_blocking(move || query(startup));
        cx.spawn(async move |this, cx| {
            let result = worker
                .await
                .unwrap_or_else(|_| Err(tr("Microphone check interrupted.").into()));
            let _ = this.update(cx, |view, cx| {
                view.permissions = match result {
                    Ok(grants) => Access::Checked(grants),
                    Err(error) => Access::Failed(error),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn permission_notice(&self, cx: &Context<Self>) -> Option<Div> {
        if matches!(self.permissions, Access::Checking) || self.permissions.allows_microphone() {
            return None;
        }
        let row = div()
            .px_4()
            .py_2()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center();
        let row = if let Access::Failed(error) = &self.permissions {
            row.child(label(error.clone()))
        } else {
            row.child(label(tr(
                "Allow microphone access for Power Word Quill to start transcription.",
            )))
            .child(button("mic-access", tr("Microphone")).on_click(|_, _, cx| {
                cx.open_url(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
                )
            }))
        };
        Some(
            row.child(
                button("check-access", tr("Recheck"))
                    .on_click(cx.listener(|v, _, _, cx| v.recheck_permissions(cx))),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microphone_gate_is_independent_of_global_screen_access() {
        for input in [
            r#"{"microphone":true}"#,
            r#"{"microphone":true,"screen":false}"#,
        ] {
            let access = Access::Checked(serde_json::from_str(input).expect("valid JSON fixture"));
            assert!(access.allows_microphone());
        }
        for access in [
            Access::Checking,
            Access::Failed(String::new()),
            Access::Checked(Grants { microphone: false }),
        ] {
            assert!(!access.allows_microphone());
        }
        assert!(serde_json::from_str::<Grants>(r#"{"screen":true}"#).is_err());
    }
}
