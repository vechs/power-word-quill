//! Apply a signed-in profile to the current window. All writes share the
//! version of the name, sharing default and presentation read together.
use super::*;
use quill_design::preferences::Preferences as Display;

/// Keep browser-specific fields from the last version intact during desktop edits.
pub(in crate::ui::server) struct Appearance {
    base: u64,
    display_name: String,
    audience: Audience,
    value: Display,
    pending_apply: bool,
    saving: bool,
    dirty: bool,
}

impl Appearance {
    fn read(profile: &Preferences, settings: &Settings) -> Option<Self> {
        // Missing on older servers, empty for accounts with no saved preferences.
        let pending_apply = !profile.preferences.as_object()?.is_empty();
        let value = if pending_apply {
            serde_json::from_value(profile.preferences.clone()).ok()?
        } else {
            let mut initial = settings.presentation();
            if initial.theme.is_empty() {
                initial.theme = "Original Gold".into();
            }
            initial
        };
        value.valid().then(|| Self {
            base: profile.version,
            display_name: profile.display_name.clone(),
            audience: profile.default_visibility,
            value,
            pending_apply,
            saving: false,
            dirty: false,
        })
    }

    // A settings draft may have been open when the remote profile arrived.
    // Merge only the fields the user edited, including when coalescing toggles.
    fn edit(&mut self, before: &Display, after: Display) {
        macro_rules! edits {
            ($($field:ident),+) => {
                $(if before.$field != after.$field {
                    self.value.$field = after.$field;
                    self.dirty = true;
                })+
            };
        }
        edits!(
            language,
            theme,
            light,
            contrast,
            custom,
            vision,
            shift_submits,
            large_tags,
            confidence,
            reduce_motion,
            backward,
            forward
        );
        if self.value.theme.is_empty() {
            self.value.theme = "Original Gold".into();
        }
    }

    fn start_write(&mut self) -> Option<serde_json::Value> {
        if self.saving || !self.dirty || !self.value.valid() {
            return None;
        }
        self.saving = true;
        self.dirty = false;
        Some(serde_json::json!({
            "base": self.base,
            "display_name": self.display_name,
            "default_visibility": self.audience,
            "preferences": self.value
        }))
    }

    pub(super) fn identity_saved(&mut self, version: u64, name: &str, audience: Audience) {
        if version > self.base {
            self.base = version;
            self.display_name = name.to_owned();
            self.audience = audience;
        }
    }
}

impl Desktop {
    pub(super) fn receive_appearance(&mut self, profile: &Preferences, cx: &mut Context<Self>) {
        if self.settings.demo
            || self
                .server
                .appearance
                .as_ref()
                .is_some_and(|a| a.saving || a.base > profile.version)
        {
            return;
        }
        if let Some(appearance) = Appearance::read(profile, &self.settings) {
            self.settings.begin_profile();
            self.server.appearance = Some(appearance);
            self.apply_appearance(cx);
        }
    }

    pub(in crate::ui::server) fn apply_appearance(&mut self, cx: &mut Context<Self>) {
        // Do not mutate an open draft, including a dialog stacked above it.
        if self.dialog.is_none()
            && let Some(a) = &mut self.server.appearance
            && std::mem::take(&mut a.pending_apply)
        {
            let before = self.settings.presentation();
            self.settings.apply_presentation(&a.value);
            if self.settings.presentation() != before {
                self.appearance_changed(cx);
            }
        }
    }

    fn appearance_changed(&mut self, cx: &mut Context<Self>) {
        i18n::select(&self.settings.language);
        magic::configure_motion(self.settings.reduce_motion, cx);
        self.confidence = Default::default();
        self.invalidate_passages();
        cx.notify();
    }

    pub(in crate::ui::server) fn restore_appearance(&mut self, cx: &mut Context<Self>) {
        self.server.appearance = None;
        if self.settings.end_profile() {
            self.appearance_changed(cx);
        }
        self.restore_settings_draft(cx);
    }

    // Also runs when a nested dialog returns to Settings after login expiry.
    pub(in crate::ui) fn restore_settings_draft(&mut self, cx: &mut Context<Self>) {
        if self.settings.device_appearance.is_none()
            && let Some(Dialog::Settings {
                draft,
                custom_fields,
                backward,
                forward,
                ..
            }) = &mut self.dialog
            && draft.end_profile()
        {
            **custom_fields = theme::ColourFields::new(draft.custom_theme, cx);
            *backward = field(draft.playback_backward.to_string(), cx);
            *forward = field(draft.playback_forward.to_string(), cx);
            cx.notify();
        }
    }

    pub(in crate::ui) fn sync_appearance(&mut self, before: &Display, cx: &Context<Self>) {
        if let Some(profile) = self.server.appearance.as_mut() {
            profile.edit(before, self.settings.presentation());
            self.send_appearance(cx);
        }
    }

    fn send_appearance(&mut self, cx: &Context<Self>) {
        let panel = &mut self.server;
        let Some(api) = panel
            .account
            .as_ref()
            .and_then(|url| panel.client_for(url, &panel.stop))
        else {
            return;
        };
        let Some(body) = panel.appearance.as_mut().and_then(Appearance::start_write) else {
            return;
        };
        let stop = Arc::clone(&panel.stop);
        let req = self.runtime.spawn_blocking(move || {
            api.put("account/settings", &body)
                .map_err(|e| crate::server::Fault::classify(e.as_ref()))
        });
        cx.spawn(async move |this, cx| {
            let result = req.await.unwrap_or(Err(crate::server::Fault::Data));
            let _ = this.update(cx, |v, cx| {
                if stop.load(Ordering::Acquire) || !Arc::ptr_eq(&stop, &v.server.stop) {
                    return;
                }
                if let Ok(saved) = result {
                    if let Some(profile) = v.server.appearance.as_mut() {
                        profile.base = saved;
                        profile.saving = false;
                        v.send_appearance(cx);
                    }
                } else {
                    // A failed CAS is never retried over another device's changes.
                    v.server.appearance = None;
                    use crate::server::Fault;
                    v.error = Some(
                        tr(match result {
                            Err(Fault::Offline | Fault::Busy) => {
                                "Settings save unconfirmed. Reconnect and review before retrying."
                            }
                            Err(Fault::Expired | Fault::Credential) => {
                                "Your server session ended. Sign in again."
                            }
                            _ => "Reopen account settings to review the latest changes.",
                        })
                        .into(),
                    );
                    v.load_personal(None, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn account(preferences: serde_json::Value) -> Preferences {
        Preferences {
            display_name: "Robin".into(),
            username: "robin".into(),
            managed_billing: false,
            plugins: serde_json::Value::Null,
            default_visibility: Audience::Private,
            version: 11,
            preferences,
        }
    }

    #[test]
    fn unconfigured_or_unsupported_accounts_do_not_apply_defaults() {
        let s = Settings {
            light_mode: true,
            ..Default::default()
        };
        for p in [
            serde_json::Value::Null,
            serde_json::json!({"theme":""}),
            serde_json::json!({"invalid":1}),
        ] {
            assert!(Appearance::read(&account(p), &s).is_none());
        }
        let a = Appearance::read(&account(serde_json::json!({})), &s).expect("empty");
        assert!(a.value.light);
        assert!(!a.pending_apply);
    }

    #[test]
    fn desktop_edits_keep_browser_bindings_and_serialize_writes() {
        let s = Settings::default();
        let mut p = Display {
            language: "de".into(),
            ..Default::default()
        };
        p.hotkeys[3][1] = "R".into();
        let mut a = Appearance::read(&account(serde_json::json!(p)), &s).expect("profile");
        let mut current = s.presentation();
        current.light = true;
        a.edit(&s.presentation(), current.clone());
        let first = a.start_write().expect("first");
        assert_eq!(first["base"], 11);
        assert_eq!(first["display_name"], "Robin");
        assert_eq!(first["default_visibility"], "private");
        assert_eq!(first["preferences"]["hotkeys"][3][1], "R");
        assert_eq!(first["preferences"]["language"], "de");
        assert_eq!(first["preferences"]["light"], true);
        a.edit(&current, s.presentation());
        assert!(a.start_write().is_none());
        a.saving = false;
        a.base = 12;
        let second = a.start_write().expect("queued");
        assert_eq!(second["base"], 12);
        assert_eq!(second["preferences"]["light"], false);
    }
}
