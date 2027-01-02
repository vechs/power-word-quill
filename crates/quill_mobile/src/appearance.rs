//! The server profile is a temporary overlay. Never persist its values on the phone.
mod plugins;
use super::*;
use quill_design::{
    CUSTOM, Palette, preferences::Preferences as Profile, themes, transcript::PROFILES,
};
use quill_sync::AccountPreferences;
use std::{
    cell::Cell,
    io,
    sync::mpsc::{Receiver, TryRecvError},
};

thread_local! {
    // The single Android window sets this before drawing, including lazy list rows.
    static CURRENT: Cell<Option<Palette>> = const { Cell::new(None) };
}

pub(super) fn colours() -> Palette {
    CURRENT
        .get()
        .unwrap_or_else(|| quill_design::original_gold(false))
}

pub(super) struct Appearance {
    profile: Profile,
    scope: String,
    base: Option<AccountPreferences>,
    pending: Option<Receiver<io::Result<AccountPreferences>>>,
    connected: bool,
    failed: bool,
    plugin: Option<plugins::Editor>,
}

pub(super) enum Edit {
    Theme(usize),
    Light(bool),
    Contrast,
    Vision(usize),
}

fn names() -> impl Iterator<Item = &'static str> {
    themes().iter().map(|theme| theme.name).chain([CUSTOM])
}

fn theme_index(name: &str) -> usize {
    names().position(|n| n == name).unwrap_or_default()
}

impl Appearance {
    pub(super) fn local(device: Preferences) -> Self {
        let profile = Profile {
            theme: names()
                .nth(device.theme)
                .unwrap_or("Original Gold")
                .to_owned(),
            vision: PROFILES[device.vision].to_owned(),
            light: device.light,
            contrast: device.contrast,
            ..Profile::default()
        };
        Self {
            profile,
            scope: String::new(),
            base: None,
            pending: None,
            connected: false,
            failed: false,
            plugin: None,
        }
    }

    fn updated(&self, edit: Edit) -> Option<Profile> {
        let mut p = self.profile.clone();
        match edit {
            Edit::Theme(index) => p.theme = names().nth(index)?.to_owned(),
            Edit::Light(light) => p.light = light,
            Edit::Contrast => p.contrast = !p.contrast,
            Edit::Vision(index) => p.vision = PROFILES.get(index)?.to_string(),
        }
        (p != self.profile && p.valid()).then_some(p)
    }

    fn accept(&mut self, snapshot: AccountPreferences) -> Option<()> {
        let profile: Profile = serde_json::from_value(snapshot.values().clone()).ok()?;
        if !profile.valid() {
            return None;
        }
        self.profile = profile;
        self.base = Some(snapshot);
        Some(())
    }

    fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok(snapshot)) => self.accept(snapshot),
            _ => None,
        };
        self.pending = None;
        self.failed = result.is_none();
        if self.failed {
            self.base = None;
        }
        true
    }
}

impl Reader {
    fn account_client(&self) -> Option<&Arc<Client>> {
        if self.remote {
            self.client.as_ref()
        } else {
            self.alternate.as_ref()
        }
    }

    pub(super) fn header_light_mode(&self) -> Option<bool> {
        let a = &self.appearance;
        (a.pending.is_none() && (a.scope.is_empty() || (a.connected && a.base.is_some())))
            .then_some(a.profile.light)
    }

    pub(super) fn display(&self) -> Preferences {
        Preferences {
            vision: self.appearance.profile.vision_profile(),
            ..self.prefs
        }
    }

    pub(super) fn sync_appearance(&self, _cx: &mut Context<Self>) {
        let palette = self.appearance.profile.palette();
        let _changed = CURRENT.replace(Some(palette)) != Some(palette);
        #[cfg(target_os = "android")]
        if _changed {
            android::set_theme(palette, self.appearance.profile.light, _cx);
        }
    }

    pub(super) fn poll_appearance(&mut self) -> bool {
        let state = self.account_client().map(|client| client.state());
        let scope = state.as_ref().map_or("", |s| &s.account_id);
        let changed = self.appearance.scope != scope;
        if changed {
            // Discard even an in-flight response before changing identities.
            self.appearance = Appearance::local(self.prefs);
            self.appearance.scope = scope.to_owned();
        }
        let connected =
            state.is_some_and(|s| s.status == Status::Connected && !s.account_id.is_empty());
        if connected && !self.appearance.connected {
            self.refresh_appearance();
        }
        let connection_changed = self.appearance.connected != connected;
        self.appearance.connected = connected;
        if !connected {
            self.appearance.plugin = None;
        }
        self.appearance.poll() || changed || connection_changed
    }

    pub(super) fn refresh_appearance(&mut self) {
        if !self.appearance.scope.is_empty()
            && self.appearance.pending.is_none()
            && let Some(server) = self.account_client()
            && server.state().status == Status::Connected
        {
            self.appearance.pending =
                Some(server.account_preferences(&self.appearance.scope, None));
        }
    }

    pub(super) fn change_appearance(&mut self, edit: Edit) {
        let Some(profile) = self.appearance.updated(edit) else {
            return;
        };
        let state = self.account_client().map(|c| c.state());
        if self.appearance.pending.is_some()
            || self.appearance.scope != state.as_ref().map_or("", |s| &s.account_id)
        {
            return;
        }
        if self.appearance.scope.is_empty() {
            self.prefs.vision = profile.vision_profile();
            self.prefs.theme = theme_index(&profile.theme);
            self.prefs.light = profile.light;
            self.prefs.contrast = profile.contrast;
            self.appearance.profile = profile;
            self.save_settings();
        } else if let Some(server) = self.account_client()
            && let Some(base) = &self.appearance.base
            && state.is_some_and(|s| s.status == Status::Connected)
            && let Ok(values) = serde_json::to_value(profile)
        {
            self.appearance.pending =
                Some(server.account_preferences(&self.appearance.scope, Some((base, values))));
        }
    }

    pub(super) fn appearance_settings(&self, cx: &Context<Self>) -> Div {
        let a = &self.appearance;
        let p = &a.profile;
        let mut panel = card().child(label(if a.pending.is_some() {
            tr("Loading…")
        } else if a.scope.is_empty() {
            tr("Private on this device")
        } else {
            tr("PWQ Server")
        }));
        if !a.scope.is_empty() {
            if !a.connected {
                return panel.child(label(tr("Offline")));
            }
            if a.pending.is_some() && a.base.is_none() {
                return panel;
            }
            if a.failed || a.base.is_none() {
                return panel
                    .child(label(tr(
                        "Settings unavailable. Refresh before trying again.",
                    )))
                    .child(Self::refresh_button(
                        "refresh-profile",
                        cx,
                        Self::refresh_appearance,
                    ));
            }
        }
        #[cfg(target_os = "android")]
        if a.base
            .as_ref()
            .and_then(|base| base.plan_url(&a.scope))
            .is_some()
        {
            panel = panel.child(Self::button(
                "account-plan",
                tr("Plan and usage"),
                false,
                cx,
                |reader| {
                    if let Some(state) = reader.account_client().map(|client| client.state())
                        && state.status == Status::Connected
                        && let Some(base) = &reader.appearance.base
                        && let Some(link) = base.plan_url(&state.account_id)
                    {
                        android::open_browser(link);
                    }
                },
            ));
        }
        let controls = Controls::new(colours(), 1.25);
        panel = panel.children(self.plugin_links(cx));
        let select_theme = cx.listener(|reader, &index, _, cx| {
            reader.change_appearance(Edit::Theme(index));
            cx.notify();
        });
        let select_vision = cx.listener(|reader, &index, _, cx| {
            reader.change_appearance(Edit::Vision(index));
            cx.notify();
        });
        panel = panel.child(controls.select(
            "theme-choice",
            tr("Theme"),
            names(),
            theme_index(&p.theme),
            move |index, window, cx| select_theme(&index, window, cx),
        ));
        panel
            .child(
                div().flex().gap_2().children(
                    [
                        (true, tr("Light"), Glyph::Sun),
                        (false, tr("Dark"), Glyph::Moon),
                    ]
                    .map(|(light, label, glyph)| {
                        controls
                            .choice(glyph.path(), label, Some(glyph.path()), p.light == light)
                            .flex_1()
                            .h(px(metrics::TOUCH))
                            .justify_center()
                            .on_click(cx.listener(move |reader, _, _, cx| {
                                reader.change_appearance(Edit::Light(light));
                                cx.notify();
                            }))
                    }),
                ),
            )
            .child(
                Self::setting_toggle("contrast", tr("High contrast"), p.contrast).on_click(
                    cx.listener(|reader, _, _, cx| {
                        reader.change_appearance(Edit::Contrast);
                        cx.notify();
                    }),
                ),
            )
            .when(a.pending.is_some(), |panel| panel.opacity(0.6))
            .child(controls.select(
                "vision",
                tr("Colour vision"),
                settings::VISION.map(tr),
                p.vision_profile(),
                move |index, window, cx| select_vision(&index, window, cx),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot(values: serde_json::Value) -> AccountPreferences {
        serde_json::from_value(json!({
            "display_name":"Robin",
            "default_visibility":"selected",
            "version":3,
            "preferences":values
        }))
        .expect("profile")
    }

    #[test]
    fn device_options_round_trip_and_signout_restores_them_after_an_account_overlay() {
        let mut reader = Reader::new(Preferences::default());
        reader.change_appearance(Edit::Theme(1));
        reader.change_appearance(Edit::Vision(2));
        reader.change_appearance(Edit::Light(true));
        reader.change_appearance(Edit::Contrast);
        let local = reader.prefs;
        assert_eq!(local, Preferences::decode(local.encode()));
        assert_eq!(local.theme, 1);
        assert_eq!(local.vision, 2);
        assert!(local.light && local.contrast);
        reader.appearance.scope = "example".into();
        reader
            .appearance
            .accept(snapshot(json!({})))
            .expect("fresh profile");
        assert_eq!(reader.appearance.profile, Profile::default());
        reader
            .appearance
            .accept(snapshot(json!({
                "theme":"Custom","vision":"protanopia","custom":[[0,16777215,1024,2048],[1,2,3,4]],
                "backward":25,"language":"fr","large_tags":true
            })))
            .expect("account");
        let edited = reader
            .appearance
            .updated(Edit::Vision(1))
            .expect("valid edit");
        assert_eq!(edited.vision, "deuteranopia");
        assert_eq!(edited.language, "fr");
        assert_eq!(edited.custom[0][2], 1024);
        assert!(edited.large_tags);
        assert_eq!(edited.backward, 25);
        assert_eq!(reader.appearance.profile.palette().paper, 0);
        assert_eq!(reader.display().vision, 3);
        reader.prefs.zoom = 3;
        reader.prefs.follow = false;
        assert_eq!(
            reader.prefs,
            Preferences {
                zoom: 3,
                follow: false,
                ..local
            }
        );
        let (sender, rx) = std::sync::mpsc::channel();
        reader.appearance.pending = Some(rx);
        sender
            .send(Ok(snapshot(json!({"theme":"Gilded Grove"}))))
            .expect("late reply");
        assert!(reader.poll_appearance());
        assert_eq!(reader.appearance.profile.theme, themes()[1].name);
        assert_eq!(
            reader.appearance.profile.palette(),
            Palette::high_contrast(true)
        );
        assert!(reader.appearance.base.is_none());
        assert_eq!(reader.display().vision, 2);
        assert_eq!(reader.prefs.zoom, 3);
        assert!(!reader.prefs.follow);
    }

    #[test]
    fn a_failed_reply_keeps_the_previous_appearance_and_requires_an_explicit_refresh() {
        let mut appearance = Appearance::local(Preferences::default());
        appearance
            .accept(snapshot(json!({"theme":"Dracula"})))
            .expect("theme");
        let (sender, rx) = std::sync::mpsc::channel();
        appearance.pending = Some(rx);
        sender
            .send(Ok(snapshot(json!({"vision":"unrecognised"}))))
            .expect("reply");
        assert!(appearance.poll());
        assert!(appearance.failed);
        assert!(appearance.pending.is_none() && appearance.base.is_none());
        assert_eq!(appearance.profile.theme, "Dracula");
    }
}
