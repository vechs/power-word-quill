//! One versioned profile draft, independent of campaign and workspace.
use super::*;
use quill_design::navigation::PREFERENCE_TABS;
use quill_design::preferences::{Preferences, SHORTCUTS};

pub(crate) fn decode(profile: &Value) -> Preferences {
    serde_json::from_value::<Preferences>(profile["preferences"].clone())
        .ok()
        .filter(Preferences::valid)
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
pub(crate) struct DeviceZoom(pub [u16; 2]);
impl Default for DeviceZoom {
    fn default() -> Self {
        Self([100, 100])
    }
}
impl DeviceZoom {
    pub(crate) fn safe(pair: [u16; 2]) -> Self {
        let [ui, text] = pair;
        if (100..=130).contains(&ui)
            && (75..=200).contains(&text)
            && ui.is_multiple_of(5)
            && text.is_multiple_of(5)
        {
            Self(pair)
        } else {
            Self::default()
        }
    }
}
pub(crate) fn cycle(profile: &Value) -> Value {
    let mut p = decode(profile);
    (p.light, p.contrast) = if p.contrast {
        (false, false)
    } else if p.light {
        (false, true)
    } else {
        (true, false)
    };
    json!({"base":profile["version"],"display_name":s(profile,"display_name"),
           "default_visibility":s(profile,"default_visibility"),"preferences":p})
}
mod theme;

impl App {
    pub(super) fn start_preferences(&mut self) {
        if self.tab != "Preferences" {
            self.accounts.return_to = self.tab.clone();
        }
        self.go("Preferences");
        self.set(
            "visibility",
            s(&self.profile, "default_visibility").to_owned(),
        );
        self.set("interface_zoom", self.zoom.0[0]);
        self.set("transcript_zoom", self.zoom.0[1]);
        let p = decode(&self.profile);
        if let Value::Object(map) = json!(p) {
            for (key, value) in map {
                match value {
                    Value::String(text) => self.set(&key, text),
                    Value::Array(_) => {}
                    scalar => self.set(&key, scalar),
                }
            }
        }
        for (i, colour) in p.custom.iter().flatten().enumerate() {
            self.set(&format!("rgb{i}"), format!("#{colour:06X}"));
        }
        for (i, key) in p.hotkeys.iter().flatten().enumerate() {
            self.set(&format!("shortcut{i}"), key);
        }
    }

    pub(super) fn exit_preferences(&mut self) {
        let tab = std::mem::take(&mut self.accounts.return_to);
        let destination = if !self.demo && tab == "Settings"
            || self.administration_available()
                && (tab == "WorkspaceAdmin"
                    || tab == "CampaignAdmin" && self.selected["campaign_id"].is_string())
            || self.tabs().contains(&tab.as_str())
            || matches!(tab.as_str(), "Graph" | "Timeline" | "Board" | "Prepare")
                && self.tabs().contains(&"Knowledge")
        {
            &tab
        } else if self.demo {
            "Transcript"
        } else if self.workspace.is_null() {
            "Settings"
        } else {
            "Home"
        };
        self.go(destination);
    }

    fn draft_preferences(&self) -> Option<Preferences> {
        let mut p = Preferences {
            language: self.get("language").into(),
            theme: self.get("theme").into(),
            vision: self.get("vision").into(),
            backward: self.get("backward").parse().ok()?,
            forward: self.get("forward").parse().ok()?,
            light: self.get("light") == "true",
            contrast: self.get("contrast") == "true",
            large_tags: self.get("large_tags") == "true",
            confidence: self.get("confidence") == "true",
            reduce_motion: self.get("reduce_motion") == "true",
            shift_submits: self.get("shift_submits") == "true",
            ..Preferences::default()
        };
        for (i, colour) in p.custom.iter_mut().flatten().enumerate() {
            *colour = quill_design::parse_hex(self.get(&format!("rgb{i}")))?;
        }
        for (i, key) in p.hotkeys.iter_mut().flatten().enumerate() {
            *key = self.get(&format!("shortcut{i}")).trim().into();
        }
        p.valid().then_some(p)
    }

    pub(crate) fn preferences_changed(&self) -> bool {
        self.draft_preferences().as_ref() != Some(&decode(&self.profile))
            || self.get("visibility") != s(&self.profile, "default_visibility")
            || self.get("interface_zoom").parse::<u16>().ok() != Some(self.zoom.0[0])
            || self.get("transcript_zoom").parse::<u16>().ok() != Some(self.zoom.0[1])
    }

    pub(super) fn save_device_zoom(&mut self) {
        let pair =
            ["interface_zoom", "transcript_zoom"].map(|k| self.get(k).parse().unwrap_or(100));
        if self.zoom.0 != pair {
            self.zoom = DeviceZoom::safe(pair);
            self.effect(json!({"kind":"device-zoom","pair":self.zoom.0}));
        }
    }

    pub(super) fn save_preferences(&mut self) {
        let Some(p) = self.draft_preferences() else {
            self.notice =
                "Use six-digit hex colours, skip times from 1 to 300 seconds and unique hotkeys."
                    .into();
            return;
        };
        if p == decode(&self.profile)
            && self.get("visibility") == s(&self.profile, "default_visibility")
        {
            self.save_device_zoom();
            self.exit_preferences();
            return;
        }
        self.request("a:saved-preferences","PUT","/account/settings",json!({
            "display_name":s(&self.profile,"display_name"),"default_visibility":self.get("visibility"),
            "base":self.profile["version"],"preferences":p
        }));
        self.accounts.saving = Some((p, self.get("visibility").to_owned()));
    }

    pub(crate) fn preferences_view(&self) -> Node {
        if let Some(view) = self.plugin_view() {
            return view;
        }
        let plan = self.has_plan() && self.get("pref-tab") == "plan";
        let page = self
            .get("pref-tab")
            .parse::<usize>()
            .unwrap_or_default()
            .min(PREFERENCE_TABS.len() - 1);
        let choice = |key: &str, title, list: &[(&str, &str)]| {
            labelled(
                title,
                select(
                    key,
                    self.get(key),
                    list.iter().map(|&(k, v)| (k.into(), v.into())).collect(),
                ),
            )
        };
        let toggle = |key: &str, title| {
            labelled(
                title,
                field("checkbox", key, "").checked(self.get(key) == "true"),
            )
        };
        let zoom = |key: &str, title, min: u16, max: u16| {
            labelled(
                title,
                select(
                    key,
                    self.get(key),
                    (min..=max)
                        .step_by(5)
                        .map(|n| (n.to_string(), format!("{n}%")))
                        .collect(),
                ),
            )
        };
        let input = |key: &str, title| labelled(title, field("textinput", key, self.get(key)));
        let mut options = vec![];
        match page {
            _ if plan => options.push(self.plan_panel()),
            0 => {
                options.push(choice(
                    "language",
                    "Language",
                    &[
                        ("", "Browser default"),
                        ("en", "English"),
                        ("de", "Deutsch"),
                        ("es", "Español"),
                        ("fr", "Français"),
                        ("ja", "日本語"),
                        ("ko", "한국어"),
                        ("zh-CN", "简体中文"),
                    ],
                ));
                options.push(labelled(
                    "Default sharing",
                    select(
                        "visibility",
                        self.get("visibility"),
                        quill_design::composer::Audience::ALL
                            .map(|a| (a.key().to_string(), a.label_key().to_string()))
                            .to_vec(),
                    ),
                ));
                options.push(caption(
                    "small",
                    "GM only falls back to Only me outside your GM campaigns.",
                ));
                options.push(choice(
                    "shift_submits",
                    "Submit edits with",
                    &[("false", "Enter"), ("true", "Shift+Enter")],
                ));
                options.push(caption("small","Applies to dialogue edits and discussions. The other key combination adds a new line."));
                options.push(caption("h3", "Accessibility"));
                options.push(choice(
                    "vision",
                    "Colour vision",
                    &[
                        ("", "Standard"),
                        ("deuteranopia", "Deuteranopia"),
                        ("tritanopia", "Tritanopia"),
                        ("protanopia", "Protanopia"),
                        ("monochrome", "Monochrome"),
                    ],
                ));

                options.push(toggle("confidence", "Show confidence"));
                options.push(toggle("large_tags", "Larger classification buttons"));
                options.push(toggle("contrast", "High contrast"));
                options.push(toggle("reduce_motion", "Reduce motion"));
                options.push(caption("h3", "This browser"));
                options.push(zoom("interface_zoom", "Interface text zoom", 100, 130));
                options.push(zoom("transcript_zoom", "Transcript text zoom", 75, 200));
                options.push(caption("small", "Text zoom applies only to this browser."));
                options.extend(self.plugin_list());
            }
            1 => {
                let names = quill_design::themes()
                    .iter()
                    .map(|t| t.name)
                    .chain([quill_design::CUSTOM]);
                options.push(labelled(
                    "Colour theme",
                    select(
                        "theme",
                        self.get("theme"),
                        names.map(|name| (name.into(), name.into())).collect(),
                    ),
                ));
                options.extend(self.theme_options());
            }
            2 => {
                options.push(caption("small","Use one letter, number, Space, ArrowLeft, ArrowRight, ArrowUp or ArrowDown. Leave a field empty to remove a shortcut. Shortcuts pause while typing."));
                let header = node("tr").children(
                    ["Action", "Primary Hotkey", "Alternate Hotkey"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, title)| caption("th", title).class("column").value(i.to_string()))
                        .collect(),
                );
                let rows = SHORTCUTS.iter().enumerate().map(|(i, title)| {
                    let binding = |slot| {
                        let key = format!("shortcut{slot}");
                        node("td").children(vec![
                            field("textinput", &key, self.get(&key)).class("binding"),
                        ])
                    };
                    node("tr").children(vec![
                        caption("th", title).value(i.to_string()),
                        binding(i * 2),
                        binding(i * 2 + 1),
                    ])
                });
                let mut table = node("table")
                    .class("shortcut")
                    .child(node("thead").child(header));
                let mut rows = rows;
                // The profile stores bindings in this order. Keep the original
                // slot numbers and header relationships when grouping the rows.
                for (label, n) in [
                    ("Playback", 3),
                    ("Session tools", 3),
                    ("Navigation", 8),
                    ("Transcript", SHORTCUTS.len() - 14),
                ] {
                    table = table.child(
                        node("tbody")
                            .hint(label)
                            .children(rows.by_ref().take(n).collect()),
                    );
                }
                options.push(table);
            }
            _ => {
                options.push(caption(
                    "small",
                    "Choose how many seconds to skip during playback, from 1 to 300.",
                ));
                options.push(input("backward", "Skip back"));
                options.push(input("forward", "Skip forward"));
            }
        }
        let mut title = caption("h1", "Preferences").class("pref-title");
        title.focused = self.accounts.focus_preferences == Some(PreferencesFocus::Title);
        let saving = self.accounts.saving.is_some();
        let mut save = primary(
            if saving { "Saving…" } else { "Save" },
            "a:save-preferences",
        );
        save.disabled = saving;
        let mut cancel = command(
            if plan && !self.preferences_changed() {
                "Done"
            } else {
                "Cancel"
            },
            "a:cancel-preferences",
        );
        cancel.disabled = saving;
        let mut tabs: Vec<_> = PREFERENCE_TABS
            .iter()
            .enumerate()
            .map(|(i, &(section, icon))| {
                command(section, format!("a:pref-tab:{i}"))
                    .class("pref-tab")
                    .glyph(icon.path())
                    .checked(!plan && i == page)
            })
            .collect();
        if let Some(plugin) = self.plan_page() {
            tabs.push(
                match plugin.tab.as_deref() {
                    None | Some("Plan") => command("Plan", "a:pref-tab:plan"),
                    Some(name) => button(name, "a:pref-tab:plan"),
                }
                .class("pref-tab")
                .glyph(plugin.icon.path())
                .checked(plan),
            );
        }
        let mut header = vec![title, node("div").class("spacer"), cancel];
        if !plan || self.preferences_changed() {
            header.push(save);
        }
        group(
            "preferences",
            vec![
                row(header),
                group("pref-tabs", tabs),
                group("pref-fields", options),
            ],
        )
    }
}
