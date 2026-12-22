//! macOS privacy checks run in the bundled media helper, off the UI thread.
use super::*;
use std::process::Command;

#[derive(serde::Deserialize)]
pub(super) struct Grants {
    microphone: bool,
    screen: bool,
}

pub(super) enum Access {
    Checking,
    Checked(Grants),
    Failed(String),
}

impl Access {
    pub(super) fn allows(&self, microphone_only: bool) -> bool {
        matches!(self, Self::Checked(g) if g.microphone && (microphone_only || g.screen))
    }
}

fn query(request: bool) -> Result<Grants, String> {
    // Never run a PATH lookup for a helper that can request access at launch.
    let helper = media::packaged_file("call-notes-media")
        .ok_or("Missing macOS media helper. Open the built Power Word Quill.app.")?;
    let result = Command::new(helper)
        .arg(if request {
            "request-permissions"
        } else {
            "permissions"
        })
        .output()
        .map_err(|e| format!("Cannot check recording permissions. {e}"))?;
    if !result.status.success() {
        return Err("The macOS media helper could not check recording permissions.".into());
    }
    serde_json::from_slice(&result.stdout)
        .map_err(|_| "Invalid permission response. Rebuild the macOS app.".into())
}

impl Desktop {
    pub(super) fn request_permissions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() && !view.permissions.allows(false) {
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

    fn check_permissions(&mut self, request: bool, cx: &mut Context<Self>) {
        self.permissions = Access::Checking;
        let check = self.runtime.spawn_blocking(move || query(request));
        cx.spawn(async move |this, cx| {
            let result = check
                .await
                .unwrap_or_else(|_| Err("Permission check interrupted.".into()));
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
        let row = div()
            .px_4()
            .py_2()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center();
        let retry = button("check-access", "Recheck")
            .on_click(cx.listener(|v, _, _, cx| v.recheck_permissions(cx)));
        match &self.permissions {
            Access::Checking => Some(row.child(label("Checking microphone and screen access…"))),
            Access::Failed(error) => Some(row.child(label(error.clone())).child(retry)),
            Access::Checked(_) if self.permissions.allows(false) => None,
            Access::Checked(grants) => Some(row
                .child(label("Allow access in System Settings. Reopen the app if macOS asks.")
                    .whitespace_normal().flex_1())
                .when(!grants.microphone, |row| row.child(
                    button("mic-access", "Microphone").on_click(|_, _, cx| {
                        cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
                    })
                ))
                .when(!grants.screen, |row| row.child(
                    button("screen-access", "Screen & System Audio Recording").on_click(|_, _, cx| {
                        cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
                    })
                ))
                .child(retry)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_gate_both_entry_points_until_the_required_grants_exist() {
        for access in [Access::Checking, Access::Failed(String::new())] {
            assert!(!access.allows(true) && !access.allows(false));
        }
        for microphone in [false, true] {
            for screen in [false, true] {
                let access = Access::Checked(Grants { microphone, screen });
                assert_eq!(access.allows(true), microphone);
                assert_eq!(access.allows(false), microphone && screen);
            }
        }
        assert!(serde_json::from_str::<Grants>(r#"{"microphone":true}"#).is_err());
    }
}
