//! Saved templates are allow-listed audio preferences, keyed by campaign UUID
//! in device settings. Applying one never overwrites the desktop defaults.
use super::*;
use store::{SessionTemplate, TranscriptionMode};

pub(super) struct Active {
    pub(super) name: String,
    campaign: Uuid,
    settings: Box<Settings>,
}

fn missing(template: &SessionTemplate, devices: &media::Devices) -> (bool, bool) {
    (
        template
            .input_device
            .as_ref()
            .is_some_and(|id| !devices.inputs.contains_key(id)),
        template
            .output_device
            .as_ref()
            .is_some_and(|id| !devices.outputs.contains_key(id)),
    )
}

fn prepare(
    settings: &Settings,
    template: &SessionTemplate,
    devices: &media::Devices,
    defaults: (bool, bool),
) -> Option<Settings> {
    let unavailable = missing(template, devices);
    if unavailable != defaults {
        return None;
    }
    let mut draft = settings.clone();
    draft.transcription_mode = template.transcription_mode;
    draft.input_device = if defaults.0 {
        None
    } else {
        template.input_device.clone()
    };
    draft.output_device = if defaults.1 {
        None
    } else {
        template.output_device.clone()
    };
    draft.processing = template.processing;
    draft.codec.clone_from(&template.codec);
    draft.acceleration.clone_from(&template.acceleration);
    draft.model.clone_from(&template.model);
    draft.review_model.clone_from(&template.review_model);
    draft.model_preset.clone_from(&template.model_preset);
    draft
        .review_model_preset
        .clone_from(&template.review_model_preset);
    Some(draft)
}

fn summary(t: &SessionTemplate, devices: &media::Devices) -> String {
    let input = t.input_device.as_ref().map_or_else(
        || tr("System default"),
        |id| {
            devices
                .inputs
                .get(id)
                .map_or_else(|| tr("Unavailable"), String::as_str)
        },
    );
    let output = t.output_device.as_ref().map_or_else(
        || tr("System default"),
        |id| {
            devices
                .outputs
                .get(id)
                .map_or_else(|| tr("Unavailable"), String::as_str)
        },
    );
    let mode = tr(match t.transcription_mode {
        TranscriptionMode::Live => "Live",
        TranscriptionMode::Deferred => "Deferred",
        TranscriptionMode::Hybrid => "Hybrid",
    });
    let file = |path: &std::path::Path| {
        path.file_name().map_or_else(
            || tr("Use primary model").to_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
    };
    format!(
        "{} · {input}   /   {} · {output}\n{mode} · {} · {} · {} · {}",
        tr("Microphone input"),
        tr("Playback output"),
        file(&t.model),
        file(&t.review_model),
        t.acceleration,
        t.codec.to_uppercase()
    )
}

impl Desktop {
    pub(super) fn audio_settings(&self) -> &Settings {
        self.template
            .as_ref()
            .filter(|t| Some(t.campaign) == self.active)
            .map_or(&self.settings, |t| &t.settings)
    }

    pub(super) fn open_templates(&mut self, cx: &mut Context<Self>) {
        let Some(campaign) = self.active else { return };
        if self.live.is_some() {
            return;
        }
        self.dialog = Some(Dialog::Templates {
            campaign,
            name: field("", cx),
            remove: None,
        });
        cx.notify();
    }

    fn apply_template(
        &mut self,
        campaign: Uuid,
        name: &str,
        defaults: (bool, bool),
        cx: &mut Context<Self>,
    ) {
        if self.live.is_some() || self.active != Some(campaign) || self.device_error.is_some() {
            return;
        }
        let Some(template) = self
            .settings
            .session_templates
            .get(&campaign)
            .and_then(|m| m.get(name))
        else {
            return;
        };
        let Some(devices) = &self.devices else { return };
        let Some(mut draft) = prepare(&self.settings, template, devices, defaults) else {
            return;
        };
        // Re-resolve named presets after package moves. Never substitute a
        // bundled file for a missing custom path.
        if draft.model_preset.is_some() || draft.model.is_file() {
            draft.resolve_model();
        }
        if !draft.model.is_file() || !draft.review_model().is_file() {
            self.error = Some(tr("The selected Whisper model file does not exist.").into());
            cx.notify();
            return;
        }
        self.pause_playback();
        self.template = Some(Active {
            campaign,
            name: name.to_owned(),
            settings: Box::new(draft),
        });
        self.dialog = None;
        self.error = None;
        self.inform(format!("{} · {name}", tr("Session templates")), cx);
    }

    fn edit_templates(&mut self, remove: Option<&str>, cx: &mut Context<Self>) {
        let Some(Dialog::Templates { campaign, name, .. }) = &self.dialog else {
            return;
        };
        if Some(*campaign) != self.active || self.live.is_some() {
            return;
        }
        let mut draft = self.settings.clone();
        let entries = draft.session_templates.entry(*campaign).or_default();
        if let Some(key) = remove {
            entries.remove(key);
        } else {
            let name = name.read(cx).as_str().trim();
            if name.is_empty()
                || name.chars().count() > 64
                || name.chars().any(char::is_control)
                || entries
                    .keys()
                    .any(|k| k.to_lowercase() == name.to_lowercase())
            {
                self.error =
                    Some(tr("Enter a unique template name of up to 64 characters.").into());
                cx.notify();
                return;
            }
            entries.insert(name.to_owned(), SessionTemplate::from(&self.settings));
        }
        if self.result(draft.save(), cx).is_some() {
            if remove.is_some_and(|key| self.template.as_ref().is_some_and(|t| t.name == key)) {
                self.pause_playback();
                self.template = None;
            }
            self.settings.session_templates = draft.session_templates;
            self.error = None;
            self.open_templates(cx);
        }
    }

    pub(super) fn templates_form(
        &self,
        campaign: Uuid,
        name: &Field,
        remove: Option<&str>,
        cx: &Context<Self>,
    ) -> Div {
        let mut form = div().flex().flex_col().gap_3();
        if self.active != Some(campaign) {
            return form.child(tr("Create or choose a campaign first."));
        }
        form = form.child(label(tr("Save your current Audio settings for this campaign. Applying a template lasts until you switch campaigns, save Settings or quit.")).whitespace_normal());
        if let Some(t) = &self.template {
            form = form.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(label(t.name.clone()).text_color(color(ACCENT)))
                    .child(button("template-reset", tr("Reset")).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.pause_playback();
                            v.template = None;
                            cx.notify();
                        },
                    ))),
            );
        }
        form = form.child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(input("template-name", name, tr("Template name")))
                .child(
                    button("template-save", tr("Save"))
                        .bg(color(ACCENT))
                        .text_color(color(BACKGROUND))
                        .on_click(cx.listener(|v, _, _, cx| v.edit_templates(None, cx))),
                ),
        );
        if self.device_error.is_some() {
            return form.child(label(tr("Unavailable")).text_color(color(DANGER)));
        }
        let Some(devices) = &self.devices else {
            return form.child(label(tr("Loading…")));
        };
        for (i, (key, t)) in self
            .settings
            .session_templates
            .get(&campaign)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let defaults = missing(t, devices);
            let apply = if defaults == (false, false) {
                tr("Use template")
            } else {
                tr("Use system defaults for missing devices")
            };
            let selected = key.clone();
            let delete = key.clone();
            let confirm = remove == Some(key);
            form = form.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .bg(color(BACKGROUND))
                    .child(key.clone())
                    .child(label(summary(t, devices)).whitespace_normal())
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .flex_wrap()
                            .child(button(("template-use", i), apply).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    v.apply_template(campaign, &selected, defaults, cx)
                                },
                            )))
                            .child(
                                button(
                                    ("template-remove", i),
                                    if confirm { tr("Delete") } else { tr("Remove") },
                                )
                                .text_color(color(DANGER))
                                .on_click(cx.listener(
                                    move |v, _, _, cx| {
                                        if confirm {
                                            v.edit_templates(Some(&delete), cx)
                                        } else if let Some(Dialog::Templates { remove, .. }) =
                                            &mut v.dialog
                                        {
                                            *remove = Some(delete.clone());
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                    ),
            );
        }
        form
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_scope_audio_to_campaign_and_require_explicit_device_fallback() -> StorageResult<()>
    {
        let id = Uuid::new_v4();
        let saved = Settings {
            input_device: Some("fixture-input".into()),
            output_device: Some("fixture-speakers".into()),
            model: "test.bin".into(),
            review_model: "second.bin".into(),
            codec: "flac".into(),
            transcription_mode: TranscriptionMode::Deferred,
            assistant_model: "private-fixture".into(),
            ..Default::default()
        };
        let preset = SessionTemplate::from(&saved);
        let mut settings = Settings::default();
        settings
            .session_templates
            .entry(id)
            .or_default()
            .insert("Table".into(), preset);
        let bytes = serde_json::to_vec(&settings)?;
        let restored: Settings = serde_json::from_slice(&bytes)?;
        assert!(!restored.session_templates.contains_key(&Uuid::new_v4()));
        let preset = &restored.session_templates[&id]["Table"];
        assert!(!serde_json::to_string(preset)?.contains("private-fixture"));
        let mut devices = media::Devices::default();
        devices
            .outputs
            .insert("fixture-speakers".into(), "Output".into());
        assert!(prepare(&settings, preset, &devices, (false, false)).is_none());
        let use_default = prepare(&settings, preset, &devices, (true, false)).expect("fallback");
        assert!(use_default.input_device.is_none());
        assert_eq!(use_default.output_device, saved.output_device);
        assert_eq!(use_default.review_model, saved.review_model);
        assert_eq!(use_default.transcription_mode, TranscriptionMode::Deferred);
        assert_eq!(use_default.codec, "flac");
        devices
            .inputs
            .insert("fixture-input".into(), "Input".into());
        assert!(prepare(&settings, preset, &devices, (true, false)).is_none());
        assert_eq!(
            prepare(&settings, preset, &devices, (false, false))
                .expect("reconnected")
                .input_device,
            saved.input_device
        );
        assert_eq!(settings.transcription_mode, TranscriptionMode::Live);
        Ok(())
    }
}
