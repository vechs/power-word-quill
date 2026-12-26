//! Saved templates are allow-listed audio preferences, keyed by campaign UUID
//! in device settings. Applying one never overwrites the desktop defaults.
use super::*;
use store::{SessionTemplate, TranscriptionMode};

pub(super) struct Active {
    pub(super) name: String,
    campaign: Uuid,
    settings: Box<Settings>,
}

pub(super) struct Editor {
    campaign: Uuid,
    pub(super) name: String,
    replacing: bool,
    pub(super) parent: Option<Box<Dialog>>,
}

fn valid_name(name: &str, entries: Option<&BTreeMap<String, SessionTemplate>>) -> bool {
    !name.is_empty()
        && name.chars().count() <= 64
        && !name.chars().any(char::is_control)
        && !entries.is_some_and(|saved| {
            saved
                .keys()
                .any(|k| k.to_lowercase() == name.to_lowercase())
        })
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
    let mut draft = overlay(settings, template);
    if defaults.0 {
        draft.input_device = None;
    }
    if defaults.1 {
        draft.output_device = None;
    }
    Some(draft)
}

// Always start a worker with the latest campaign and privacy choices. Only
// the selected audio fields may outlive their original Settings snapshot.
fn overlay(settings: &Settings, template: &SessionTemplate) -> Settings {
    let mut draft = settings.clone();
    draft.transcription_mode = template.transcription_mode;
    draft.input_device.clone_from(&template.input_device);
    draft.output_device.clone_from(&template.output_device);
    draft.processing = template.processing;
    draft.codec.clone_from(&template.codec);
    draft.acceleration.clone_from(&template.acceleration);
    draft.model.clone_from(&template.model);
    draft.review_model.clone_from(&template.review_model);
    draft.model_preset.clone_from(&template.model_preset);
    draft
        .review_model_preset
        .clone_from(&template.review_model_preset);
    draft
}

fn validate(template: &SessionTemplate) -> Result<(), &'static str> {
    if !media::CODECS.contains(&template.codec.as_str()) {
        return Err(tr("Unknown recording codec"));
    }
    if !media::ACCELERATORS.contains(&template.acceleration.as_str()) {
        return Err(tr("Choose an available accelerator in the template."));
    }
    if !template.model.is_file()
        || ((!template.review_model.as_os_str().is_empty()
            || template.review_model_preset.is_some())
            && !template.review_model.is_file())
    {
        return Err(tr("The selected Whisper model file does not exist."));
    }
    Ok(())
}

fn resolve(draft: &mut Settings) {
    // Re-resolve named presets after package moves. Never substitute a
    // bundled file for a missing custom path.
    if draft.model_preset.is_some() || draft.model.is_file() {
        draft.resolve_model();
    }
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
    let primary = t.model_preset.clone().unwrap_or_else(|| {
        if t.model.as_os_str().is_empty() {
            tr("Unavailable").into()
        } else {
            file(&t.model)
        }
    });
    let review = t
        .review_model_preset
        .clone()
        .unwrap_or_else(|| file(&t.review_model));
    format!(
        "{} · {input}   /   {} · {output}\n{mode} · {} · {primary}   /   {} · {review}\n{} · {}   /   {} · {}",
        tr("Microphone input"),
        tr("Playback output"),
        tr("Whisper model"),
        tr("Rewhisper model"),
        tr("Acceleration"),
        tr(&t.acceleration),
        tr("ZIP mix format"),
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

    pub(super) fn job_settings(&self) -> Settings {
        match self
            .template
            .as_ref()
            .filter(|t| Some(t.campaign) == self.active)
        {
            Some(active) => overlay(
                &self.settings,
                &SessionTemplate::from(active.settings.as_ref()),
            ),
            None => self.settings.clone(),
        }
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
        resolve(&mut draft);
        if let Err(error) = validate(&SessionTemplate::from(&draft)) {
            self.error = Some(error.into());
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

    fn customise_template(&mut self, selected: Option<&str>, cx: &mut Context<Self>) {
        let Some(Dialog::Templates { campaign, name, .. }) = &self.dialog else {
            return;
        };
        let campaign = *campaign;
        if self.live.is_some() || self.active != Some(campaign) {
            return;
        }
        let entries = self.settings.session_templates.get(&campaign);
        let name = selected
            .unwrap_or_else(|| name.read(cx).as_str().trim())
            .to_owned();
        let mut settings = if selected.is_some() {
            let Some(saved) = entries.and_then(|m| m.get(&name)) else {
                return;
            };
            overlay(&self.settings, saved)
        } else {
            if !valid_name(&name, entries) {
                self.error =
                    Some(tr("Enter a unique template name of up to 64 characters.").into());
                cx.notify();
                return;
            }
            self.settings.clone()
        };
        resolve(&mut settings);
        let parent = self.dialog.take().map(Box::new);
        self.settings_at(SettingsPage::Audio, cx);
        if let Some(Dialog::Settings {
            template,
            draft,
            model,
            review_model,
            ..
        }) = &mut self.dialog
        {
            *template = Some(Editor {
                campaign,
                name,
                replacing: selected.is_some(),
                parent,
            });
            *model = models::ModelChoice::new(&settings.model, true, cx);
            *review_model = models::ModelChoice::new(&settings.review_model, false, cx);
            **draft = settings;
        }
        self.error = None;
        cx.notify();
    }

    pub(super) fn save_template_editor(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Settings {
            template: Some(editor),
            model,
            review_model,
            draft,
            ..
        }) = &self.dialog
        else {
            return;
        };
        let campaign = editor.campaign;
        if self.active != Some(campaign) || self.live.is_some() {
            return;
        }
        if model.busy() || review_model.busy() {
            self.error = Some(tr("Wait for the model download or cancel it before saving.").into());
            cx.notify();
            return;
        }
        let name = editor.name.clone();
        let mut audio = SessionTemplate::from(draft.as_ref());
        (audio.model, audio.model_preset) = model.selection(cx);
        (audio.review_model, audio.review_model_preset) = review_model.selection(cx);
        if let Err(error) = validate(&audio) {
            self.error = Some(error.into());
            cx.notify();
            return;
        }
        let mut current = self.settings.clone();
        let entries = current.session_templates.entry(campaign).or_default();
        if (editor.replacing && !entries.contains_key(&name))
            || (!editor.replacing && !valid_name(&name, Some(entries)))
        {
            self.error = Some(tr("Enter a unique template name of up to 64 characters.").into());
            cx.notify();
            return;
        }
        entries.insert(name.clone(), audio);
        self.persist_templates(current, Some(&name), cx);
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
            if !valid_name(name, Some(entries)) {
                self.error =
                    Some(tr("Enter a unique template name of up to 64 characters.").into());
                cx.notify();
                return;
            }
            entries.insert(name.to_owned(), SessionTemplate::from(&self.settings));
        }
        self.persist_templates(draft, remove, cx);
    }

    fn persist_templates(
        &mut self,
        draft: Settings,
        changed: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.result(draft.save(), cx).is_some() {
            if changed.is_some_and(|key| self.template.as_ref().is_some_and(|t| t.name == key)) {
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
                .flex_wrap()
                .child(
                    input("template-name", name, tr("Template name"))
                        .min_w_0()
                        .flex_1(),
                )
                .child(
                    button("template-customise", tr("Customise…"))
                        .on_click(cx.listener(|v, _, _, cx| v.customise_template(None, cx))),
                )
                .child(
                    button("template-save", tr("Save"))
                        .bg(color(ACCENT))
                        .text_color(color(BACKGROUND))
                        .on_click(cx.listener(|v, _, _, cx| v.edit_templates(None, cx))),
                ),
        );
        let unavailable = media::Devices::default();
        let ready = self.devices.is_some() && self.device_error.is_none();
        let devices = self.devices.as_ref().unwrap_or(&unavailable);
        if !ready {
            form = form.child(label(if self.device_error.is_some() {
                tr("Unavailable")
            } else {
                tr("Loading…")
            }));
        }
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
            let edit = key.clone();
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
                            .when(ready, |row| {
                                row.child(button(("template-use", i), apply).on_click(cx.listener(
                                    move |v, _, _, cx| {
                                        v.apply_template(campaign, &selected, defaults, cx)
                                    },
                                )))
                            })
                            .child(
                                button(("template-edit", i), tr("Edit")).on_click(cx.listener(
                                    move |v, _, _, cx| v.customise_template(Some(&edit), cx),
                                )),
                            )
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

    #[test]
    fn editing_changes_only_the_audio_allowlist() -> StorageResult<()> {
        let campaign = Uuid::new_v4();
        let mut old = Settings {
            assistant_model: "previous".into(),
            codec: "flac".into(),
            transcription_mode: TranscriptionMode::Hybrid,
            input_device: Some("hidden-device-id".into()),
            model: "/fixture/primary.bin".into(),
            review_model: "/fixture/review.bin".into(),
            ..Default::default()
        };
        old.processing.microphone.high_pass = true;
        old.processing.discord.noise_gate = true;
        old.processing.suppress_echo = true;
        let preset = SessionTemplate::from(&old);
        let current = Settings {
            assistant_model: "latest".into(),
            codec: "wav".into(),
            ignored: vec!["Observer".into()],
            whisper_vaults: [(campaign, PathBuf::from("new-vault"))].into(),
            ..Default::default()
        };
        let applied = overlay(&current, &preset);
        assert_eq!(applied.assistant_model, "latest");
        assert_eq!(applied.ignored, current.ignored);
        assert_eq!(applied.whisper_vaults, current.whisper_vaults);
        assert_eq!(current.codec, "wav");
        assert_eq!(applied.codec, "flac");
        assert_eq!(applied.transcription_mode, TranscriptionMode::Hybrid);
        assert!(
            applied.processing.suppress_echo
                && applied.processing.discord.noise_gate
                && applied.processing.microphone.high_pass
        );
        assert_eq!(
            serde_json::to_value(SessionTemplate::from(&applied))?,
            serde_json::to_value(&preset)?
        );
        let caption = summary(&preset, &media::Devices::default());
        assert!(!caption.contains("/fixture") && !caption.contains("hidden-device-id"));
        assert!(
            caption.contains("primary.bin")
                && caption.contains("review.bin")
                && caption.contains("FLAC")
        );
        let entries = [("Weeknight".into(), preset)].into();
        for name in ["weeknight", "Weeknight", "", "test\nname", &"x".repeat(65)] {
            assert!(!valid_name(name, Some(&entries)));
        }
        assert!(valid_name("Weekend", Some(&entries)));
        Ok(())
    }

    #[test]
    fn template_validation_rejects_missing_models_and_malformed_export_choices() -> StorageResult<()>
    {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("primary.bin");
        std::fs::write(&model, b"fixture")?;
        let mut audio = SessionTemplate::from(&Settings {
            model,
            ..Default::default()
        });
        assert!(validate(&audio).is_ok());
        audio.review_model = dir.path().join("review.bin");
        assert!(validate(&audio).is_err());
        std::fs::write(&audio.review_model, b"review")?;
        assert!(validate(&audio).is_ok());
        audio.codec = "../untrusted".into();
        assert!(validate(&audio).is_err());
        audio.codec = "wav".into();
        audio.acceleration = "Other".into();
        assert!(validate(&audio).is_err());
        Ok(())
    }
}
