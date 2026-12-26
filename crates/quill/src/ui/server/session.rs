//! Inspect only this device's login, on demand. Account administration stays
//! behind an independent sign-in in the system browser.
use super::*;
use chrono::{DateTime, Local, Utc};

#[derive(Default)]
pub(super) enum Inspection {
    #[default]
    Idle,
    Pending,
    Unavailable,
    Checked(Option<LoginInfo>),
}

#[derive(serde::Deserialize)]
struct Account {
    session: Option<LoginInfo>,
}

#[derive(serde::Deserialize)]
pub(super) struct LoginInfo {
    reference: String,
    #[serde(deserialize_with = "expiry")]
    expires: DateTime<Utc>,
    delegated: bool,
}

fn expiry<'de, D: serde::Deserializer<'de>>(value: D) -> Result<DateTime<Utc>, D::Error> {
    let text: String = serde::Deserialize::deserialize(value)?;
    text.parse().map_err(serde::de::Error::custom)
}

impl LoginInfo {
    fn valid(&self) -> bool {
        self.reference.len() == 8 && self.reference.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

fn browser_url(origin_url: &str) -> Option<String> {
    (origin(origin_url).as_deref() == Some(origin_url)).then(|| format!("{origin_url}/#account"))
}

impl Inspection {
    fn copy_reference(&self) -> Option<String> {
        match self {
            Self::Checked(Some(info)) if info.valid() => Some(format!("#{}", info.reference)),
            _ => None,
        }
    }
}

impl Desktop {
    fn inspect_login(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.server;
        if matches!(panel.inspection, Inspection::Pending) {
            return;
        }
        let Some(url) = panel.account.as_deref() else {
            return;
        };
        let Some(api) = panel.client_for(url, &panel.stop) else {
            return;
        };
        let stop = Arc::clone(&panel.stop);
        panel.inspection = Inspection::Pending;
        let request = self
            .runtime
            .spawn_blocking(move || api.get::<Account>("account").ok());
        cx.spawn(async move |this, cx| {
            let response = request.await;
            let _ = this.update(cx, |app, cx| {
                let panel = &mut app.server;
                if stop.load(Ordering::Acquire) || !Arc::ptr_eq(&panel.stop, &stop) {
                    return;
                }
                panel.inspection = match response {
                    Ok(Some(account)) => {
                        Inspection::Checked(account.session.filter(LoginInfo::valid))
                    }
                    _ => Inspection::Unavailable,
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn session_controls(&self, group: Div, cx: &Context<Self>) -> Div {
        let panel = &self.server;
        let Some(server) = panel.account.as_deref() else {
            return group;
        };
        let Some(url) = browser_url(server) else {
            return group;
        };
        let ready = panel
            .client
            .as_ref()
            .is_some_and(|api| api.active_for(server, &panel.stop));
        if !ready {
            return group;
        }
        let mut buttons = div().flex().items_center().flex_wrap().gap_2();
        if !matches!(panel.inspection, Inspection::Pending) {
            buttons = buttons.child(
                button("check-current-login", tr("Check this login"))
                    .on_click(cx.listener(|app, _, _, cx| app.inspect_login(cx))),
            );
        }
        let account = button("manage-account", tr("Manage account in browser"))
            .on_click(move |_, _, cx| cx.open_url(&url));
        let group = group.child(buttons.child(account));
        let text = match &panel.inspection {
            Inspection::Idle => return group,
            Inspection::Pending => tr("Checking login…").to_owned(),
            Inspection::Unavailable => {
                tr("Unable to verify this login. Check your connection.").to_owned()
            }
            Inspection::Checked(None) => {
                tr("Login verified. This server did not supply an expiry date.").to_owned()
            }
            Inspection::Checked(Some(info)) => format!(
                "{} #{} · {} {}",
                if info.delegated {
                    tr("QR login")
                } else {
                    tr("This login")
                },
                info.reference,
                tr("Expires"),
                info.expires
                    .with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M %:z")
            ),
        };
        let Some(reference) = panel.inspection.copy_reference() else {
            return group.child(label(text).whitespace_normal());
        };
        let stop = Arc::clone(&panel.stop);
        let copy = tool_button(
            "copy-login-reference",
            "copy.svg",
            tr("Copy login reference"),
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            let panel = &app.server;
            if Arc::ptr_eq(&stop, &panel.stop)
                && !stop.load(Ordering::Acquire)
                && !panel.rejected()
                && panel.inspection.copy_reference().as_ref() == Some(&reference)
            {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(reference.clone()));
                app.inform(tr("Login reference copied"), cx);
            }
        }));
        group.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(label(text).min_w_0().whitespace_normal())
                .child(copy),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens_only_the_configured_origin_and_never_passes_a_credential() {
        assert_eq!(
            browser_url("https://pwq.example:9443").as_deref(),
            Some("https://pwq.example:9443/#account")
        );
        for input in [
            "http://pwq.example",
            "https://pwq.example/#bad",
            "https://pwq.example/?bad",
            "https://user@pwq.example",
            "file:///tmp",
        ] {
            assert!(browser_url(input).is_none());
        }
    }

    #[test]
    fn clipboard_only_contains_the_verified_reference_for_device_search() {
        let checked = |reference: &str| {
            Inspection::Checked(Some(LoginInfo {
                reference: reference.into(),
                expires: Utc::now(),
                delegated: false,
            }))
        };
        for state in [
            Inspection::Pending,
            Inspection::Idle,
            Inspection::Unavailable,
            Inspection::Checked(None),
        ] {
            assert!(state.copy_reference().is_none());
        }
        for bad in ["1234567!", "123456789", "unverified", ""] {
            assert!(checked(bad).copy_reference().is_none());
        }
        assert_eq!(
            checked("1234abcd").copy_reference().as_deref(),
            Some("#1234abcd")
        );
    }

    #[test]
    fn older_servers_can_confirm_a_login_without_a_display_id() -> Result<(), serde_json::Error> {
        let legacy: Account = serde_json::from_str(r#"{"username":"Example"}"#)?;
        assert!(legacy.session.is_none());
        let data: Account = serde_json::from_str(
            r#"{"session":{"reference":"a1234567","expires":"2027-01-01T00:00:00+00:00","delegated":true}}"#,
        )?;
        let mut info = data.session.expect("synthetic QR login");
        assert!(info.valid() && info.delegated);
        info.reference.push('8');
        assert!(!info.valid());
        Ok(())
    }
}
