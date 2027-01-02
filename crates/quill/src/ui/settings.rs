//! Settings are drafted independently of the running session. In particular a
//! native picker must never change a different sheet that happened to open later.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsPage {
    General,
    Theme,
    Hotkeys,
    Audio,
    Discord,
    Assistant,
    Devices,
}

impl SettingsPage {
    fn title(self) -> &'static str {
        match self {
            Self::General => tr("General"),
            Self::Theme => tr("Theme"),
            Self::Hotkeys => tr("Hotkeys"),
            Self::Audio => tr("Audio"),
            Self::Discord => "Discord",
            Self::Assistant => tr("Assistant"),
            Self::Devices => tr("Connected Devices"),
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general-fields",
            Self::Theme => "theme-fields",
            Self::Hotkeys => "hotkey-fields",
            Self::Audio => "audio-fields",
            Self::Discord => "discord-fields",
            Self::Assistant => "assistant-fields",
            Self::Devices => "connected-fields",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PathTarget {
    Transcripts,
    Vault,
    Model,
    ReviewModel,
}

#[derive(Clone, Copy)]
pub(super) enum Folder {
    Transcripts,
    Vault,
}

impl PathTarget {
    fn is_model(self) -> bool {
        matches!(self, Self::Model | Self::ReviewModel)
    }

    fn options(self) -> PathPromptOptions {
        PathPromptOptions {
            files: self.is_model(),
            directories: !self.is_model(),
            multiple: false,
            prompt: Some(
                if self.is_model() {
                    tr("Choose model")
                } else {
                    tr("Choose folder")
                }
                .into(),
            ),
        }
    }

    fn field(self, dialog: &Dialog) -> Option<&Field> {
        match (self, dialog) {
            (Self::Vault, Dialog::Campaign { vault, .. }) => Some(vault),
            (Self::Transcripts, Dialog::Settings { root, .. }) => Some(root),
            (Self::Model, Dialog::Settings { model, .. }) => Some(&model.file),
            (Self::ReviewModel, Dialog::Settings { review_model, .. }) => Some(&review_model.file),
            _ => None,
        }
    }
}

pub(super) fn action_button(
    id: &'static str,
    icon: &'static str,
    title: &'static str,
) -> Stateful<Div> {
    control(id)
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .bg(color(SELECTED))
        .border_1()
        .border_color(color(ACCENT))
        .text_color(color(ACCENT))
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(glyph(icon, 14., ACCENT))
        .child(title)
}

pub(super) fn setting_group(title: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_2()
        .p_3()
        .rounded_lg()
        .bg(color(BACKGROUND))
        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
}

pub(super) fn setting_row(title: impl IntoElement, content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .child(div().w(px(150.)).flex_none().child(title))
        .child(div().min_w_0().flex_1().child(content))
}

pub(super) fn option_switch(id: &'static str, title: &'static str, enabled: bool) -> Stateful<Div> {
    control(id)
        .w_full()
        .px_0()
        .bg(color(BACKGROUND))
        .flex()
        .justify_between()
        .items_center()
        .gap_2()
        .role(Role::Switch)
        .aria_label(title)
        .aria_toggled(enabled.into())
        .child(title)
        .child(
            div()
                .flex()
                .rounded_full()
                .w(px(30.))
                .p(px(2.))
                .bg(color(BORDER))
                .when(enabled, |track| track.bg(color(ACCENT)).justify_end())
                .child(div().size(px(14.)).rounded_full().bg(color(if enabled {
                    BACKGROUND
                } else {
                    MUTED
                }))),
        )
}

fn zoom_row(draft: &Settings, interface: bool, cx: &Context<Desktop>) -> Div {
    let (title, id, percent, min, max) = if interface {
        (
            tr("Interface text zoom"),
            "interface-zoom",
            draft.interface_percent(),
            100,
            130,
        )
    } else {
        (
            tr("Transcript text zoom"),
            "dialogue-zoom",
            draft.dialogue_zoom(),
            75,
            200,
        )
    };
    let step = |increase: bool| {
        let next = if increase { percent + 5 } else { percent - 5 }.clamp(min, max);
        let help = if increase {
            tr("Zoom in")
        } else {
            tr("Zoom out")
        };
        button(
            (id, usize::from(increase)),
            if increase { "+" } else { "−" },
        )
        .aria_label(format!("{title} · {help} · {next}%"))
        .aria_disabled(next == percent)
        .tab_stop(next != percent)
        .when(next == percent, |b| b.opacity(0.45).cursor_default())
        .when(next != percent, |b| {
            b.on_click(cx.listener(move |app, _, _, cx| {
                if let Some(Dialog::Settings { draft, .. }) = &mut app.dialog {
                    if interface {
                        draft.interface_zoom = next;
                    } else {
                        draft.transcript_zoom = Some(next);
                        draft.large_dialogue = false;
                    }
                    cx.notify();
                }
            }))
        })
    };
    setting_row(
        title,
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .child(step(false))
            .child(
                div()
                    .w(ui_px(52.))
                    .text_center()
                    .child(format!("{percent}%")),
            )
            .child(step(true)),
    )
}

impl Desktop {
    pub(super) fn dismiss_dialog(&mut self) {
        if let Some(Dialog::SpeakerIdentities(editor)) = &mut self.dialog {
            self.dialog = editor.parent.take().map(|dialog| *dialog);
            return;
        }
        if let Some(Dialog::Developer(panel)) = &mut self.dialog {
            self.dialog = panel.parent.take().map(|d| *d);
            return;
        }
        if let Some(Dialog::SignOut(parent)) = &mut self.dialog {
            self.dialog = parent.take().map(|d| *d);
            return;
        }
        self.connected.cancel();
        if let Some(Dialog::Settings {
            template: Some(editor),
            ..
        }) = &mut self.dialog
        {
            self.dialog = editor.parent.take().map(|p| *p);
            return;
        }
        if let Some(Dialog::UpdateNames(plan)) = &mut self.dialog {
            self.dialog = plan.parent.take().map(|p| *p);
            return;
        }
        if let Some(Dialog::About(about)) = &mut self.dialog {
            self.dialog = about.parent.take().map(|p| *p);
            return;
        }
        if let Some(Dialog::Shortcuts(guide)) = &mut self.dialog {
            self.dialog = guide.parent.take().map(|p| *p);
            return;
        }
        if let Some(Dialog::Campaign {
            parent: Some(mut parent),
            ..
        }) = self.dialog.take()
        {
            // Campaign Save may have just written a new vault mapping. Keep
            // unsaved preferences but do not let them roll that mapping back.
            if let Dialog::Settings { draft, .. } = &mut *parent {
                draft
                    .speaker_bindings
                    .clone_from(&self.settings.speaker_bindings);
                draft
                    .whisper_vaults
                    .clone_from(&self.settings.whisper_vaults);
            }
            self.dialog = Some(*parent);
        }
    }

    pub(super) fn choose_path(&self, target: PathTarget, cx: &Context<Self>) {
        let Some(field) = self.dialog.as_ref().and_then(|d| target.field(d)) else {
            return;
        };
        let original = field.entity_id();
        let prompt = cx.prompt_for_paths(target.options());
        cx.spawn(async move |this, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|v| v.map_err(|e| e.to_string()));
            let _ = this.update(cx, |view, cx| {
                let Some(field) = view
                    .dialog
                    .as_ref()
                    .and_then(|d| target.field(d))
                    .filter(|f| f.entity_id() == original)
                else {
                    return;
                };
                match result {
                    Ok(Some(paths)) => {
                        let Some(path) = paths.first() else { return };
                        if let Some(path) = path.to_str() {
                            field.update(cx, |f, cx| f.emplace(path, cx));
                            view.error = None;
                        } else {
                            view.error =
                                Some(tr("Choose a path with a valid Unicode name.").into());
                        }
                    }
                    Ok(None) => return,
                    Err(error) => {
                        view.error = Some(crate::i18n::tr_format!(
                            "Could not open the system picker. {error}",
                            [error]
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn path_row(&self, folder: Folder, value: &Field, cx: &Context<Self>) -> Div {
        let (target, id, hint, title) = match folder {
            Folder::Transcripts => (
                PathTarget::Transcripts,
                "transcript-path",
                tr("Transcripts folder"),
                tr("Choose folder…"),
            ),
            Folder::Vault => (
                PathTarget::Vault,
                "vault-path",
                tr("Optional vault folder"),
                tr("Choose folder…"),
            ),
        };
        let clear = value.clone();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(input(id, value, hint).min_w_0().flex_1().tooltip({
                let value = value.clone();
                move |_, cx| {
                    let path = value.read(cx).as_str().to_owned();
                    cx.new(|_| ReferenceTooltip(if path.is_empty() { hint.into() } else { path }))
                        .into()
                }
            }))
            .child(
                action_button("browse-folder", "folder.svg", title)
                    .on_click(cx.listener(move |v, _, _, cx| v.choose_path(target, cx))),
            )
            .when(target != PathTarget::Transcripts, |row| {
                row.child(
                    tool_button("clear-path", "close.svg", tr("Disconnect vault on save"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            clear.update(cx, |f, cx| f.emplace("", cx));
                            cx.notify();
                        })),
                )
            })
    }

    pub(super) fn settings_tabs(&self, cx: &Context<Self>) -> Option<Div> {
        let Some(Dialog::Settings {
            page,
            template: None,
            ..
        }) = &self.dialog
        else {
            return None;
        };
        Some(
            div().flex_none().child(
                div()
                    .id("settings-tabs")
                    .role(Role::TabList)
                    .flex()
                    .flex_wrap()
                    .flex_none()
                    .p_1()
                    .gap_1()
                    .rounded_lg()
                    .bg(color(BACKGROUND))
                    .children(
                        [
                            SettingsPage::General,
                            SettingsPage::Theme,
                            SettingsPage::Hotkeys,
                            SettingsPage::Audio,
                            SettingsPage::Discord,
                            SettingsPage::Assistant,
                            SettingsPage::Devices,
                        ]
                        .into_iter()
                        .map(|tab| {
                            button(tab.id(), tab.title())
                                .role(Role::Tab)
                                .px_2()
                                .flex_auto()
                                .text_center()
                                .text_color(color(MUTED))
                                .bg(color(BACKGROUND))
                                .aria_selected(tab == *page)
                                .when(tab == *page, |b| {
                                    b.bg(color(BORDER)).text_color(color(TEXT))
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(Dialog::Settings { page, .. }) = &mut v.dialog {
                                        *page = tab;
                                        v.devices_tab(tab, cx);
                                        v.cancel_recording_key(cx);
                                        cx.notify();
                                    }
                                }))
                        }),
                    ),
            ),
        )
    }

    fn accessibility_settings(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        type Toggle = fn(&mut Settings) -> &mut bool;
        let options: [(&str, &str, bool, Toggle); 5] = [
            (
                "confidence",
                tr("Show confidence"),
                draft.show_confidence,
                |s| &mut s.show_confidence,
            ),
            (
                "large-classifications",
                tr("Larger classification buttons"),
                draft.large_classification_targets,
                |s| &mut s.large_classification_targets,
            ),
            ("contrast", tr("High contrast"), draft.high_contrast, |s| {
                &mut s.high_contrast
            }),
            (
                "keep-notices",
                tr("Keep notices visible"),
                draft.keep_notices,
                |s| &mut s.keep_notices,
            ),
            (
                "reduce-motion",
                tr("Reduce motion"),
                draft.reduce_motion,
                |s| &mut s.reduce_motion,
            ),
        ];
        setting_group(tr("Accessibility"))
            .child(setting_row(
                tr("Colour vision"),
                div().flex().justify_end().child(self.picker(
                    Menu::VisionProfile,
                    picker_button("vision-profile", vision::profile_name(&draft.colour_vision)),
                    cx,
                )),
            ))
            .child(vision::preview())
            .child(zoom_row(draft, true, cx))
            .child(zoom_row(draft, false, cx))
            .children(options.into_iter().map(|(id, label, enabled, toggle)| {
                option_switch(id, label, enabled).on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                        let value = toggle(draft);
                        *value = !*value;
                        cx.notify();
                    }
                }))
            }))
    }

    fn waveform_delay(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        let ms = draft.waveform_debounce_ms.clamp(100, 2000);
        let step = |up: bool| {
            let next = if up { ms + 100 } else { ms - 100 }.clamp(100, 2000);
            button(("wave-delay", usize::from(up)), if up { "+" } else { "−" })
                .aria_label(format!("{} · {next} ms", tr("Waveform scroll delay")))
                .aria_disabled(next == ms)
                .tab_stop(next != ms)
                .when(next == ms, |b| b.opacity(0.45).cursor_default())
                .when(next != ms, |b| {
                    b.on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                            draft.waveform_debounce_ms = next;
                            cx.notify();
                        }
                    }))
                })
        };
        setting_row(
            tr("Waveform scroll delay"),
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(step(false))
                .child(label(format!("{ms} ms")).w(px(64.)).text_center())
                .child(step(true)),
        )
    }

    fn inference_filters(&self, draft: &Settings, mic: bool, cx: &Context<Self>) -> Div {
        let group = setting_group(if mic {
            tr("Microphone processing")
        } else {
            tr("Discord processing")
        })
        .child(
            label(tr(
                "These filters affect transcription only. Recordings stay unchanged.",
            ))
            .whitespace_normal(),
        );
        Self::filter_controls(group, draft.processing.source(mic), mic, cx, move |view| {
            if let Some(Dialog::Settings { draft, .. }) = &mut view.dialog {
                Some(draft.processing.source_mut(mic))
            } else {
                None
            }
        })
        .when(mic, |group| {
            group.child(
                option_switch(
                    "mic-echo",
                    tr("Suppress Discord echo"),
                    draft.processing.suppress_echo,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(Dialog::Settings { draft, .. }) = &mut view.dialog {
                        draft.processing.suppress_echo = !draft.processing.suppress_echo;
                        cx.notify();
                    }
                })),
            )
        })
    }

    // Keep the disposable comparison and the saved audio controls on the same
    // scale. Only the caller decides which draft receives an edit.
    pub(super) fn filter_controls(
        group: Div,
        filters: quill_core::processing::Filters,
        mic: bool,
        cx: &Context<Self>,
        target: impl Fn(&mut Self) -> Option<&mut quill_core::processing::Filters> + Copy + 'static,
    ) -> Div {
        use quill_core::processing::{Filters, NoiseFloor};
        type Toggle = fn(&mut Filters) -> &mut bool;
        let id = |local, remote| if mic { local } else { remote };
        let options: [(&str, &str, bool, Toggle); 3] = [
            (
                id("mic-high-pass", "remote-high-pass"),
                tr("High-pass filter (80 Hz)"),
                filters.high_pass,
                |f| &mut f.high_pass,
            ),
            (
                id("mic-gain", "remote-gain"),
                tr("Automatic gain"),
                filters.automatic_gain,
                |f| &mut f.automatic_gain,
            ),
            (
                id("mic-normalize", "remote-normalize"),
                tr("Normalize loudness"),
                filters.normalize,
                |f| &mut f.normalize,
            ),
        ];
        let percent = filters.sensitivity.clamp(50, 200);
        let threshold = quill_core::speech::threshold(mic) / filters.detection_level(1.);
        let levels = [
            (None, tr("Off")),
            (Some(NoiseFloor::Gentle), tr("Gentle")),
            (Some(NoiseFloor::Standard), tr("Standard")),
            (Some(NoiseFloor::Strong), tr("Strong")),
        ];
        let gate = div().flex().flex_wrap().justify_end().gap_1().children(
            levels.into_iter().enumerate().map(|(i, (floor, title))| {
                let selected = filters.noise_gate.then_some(filters.noise_floor) == floor;
                button((id("mic-gate", "remote-gate"), i), title)
                    .aria_selected(selected)
                    .when(selected, |b| {
                        b.bg(color(ACCENT)).text_color(color(BACKGROUND))
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(filters) = target(v) {
                            filters.noise_gate = floor.is_some();
                            if let Some(level) = floor {
                                filters.noise_floor = level;
                            }
                            cx.notify();
                        }
                    }))
            }),
        );
        let adjust = |increase: bool| {
            let value = if increase { percent + 25 } else { percent - 25 }.clamp(50, 200);
            let enabled = percent != value;
            button(
                (
                    id("mic-sensitivity", "remote-sensitivity"),
                    usize::from(increase),
                ),
                if increase { "+" } else { "−" },
            )
            .aria_label(if increase {
                tr("Increase sensitivity")
            } else {
                tr("Decrease sensitivity")
            })
            .aria_disabled(!enabled)
            .tab_stop(enabled)
            .when(!enabled, |b| b.opacity(0.45).cursor_default())
            .when(enabled, |b| {
                b.on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(filters) = target(v) {
                        filters.sensitivity = value;
                        cx.notify();
                    }
                }))
            })
        };
        group
            .child(setting_row(
                tr("Speech sensitivity"),
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .flex_wrap()
                    .child(label(format!("RMS {:.1} dBFS", 20. * threshold.log10())))
                    .child(adjust(false))
                    .child(div().w(px(52.)).text_center().child(format!("{percent}%")))
                    .child(adjust(true)),
            ))
            .child(setting_row(tr("Reduce quiet noise"), gate))
            .children(options.into_iter().map(|(id, label, enabled, toggle)| {
                option_switch(id, label, enabled).on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(filters) = target(v) {
                        let value = toggle(filters);
                        *value = !*value;
                        cx.notify();
                    }
                }))
            }))
    }

    pub(super) fn settings_form(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Settings {
            page,
            root,
            model,
            review_model,
            ignored,
            forward,
            backward,
            assistant_model,
            local_ports,
            mcp_port,
            custom_fields,
            recorder,
            draft,
            template,
            ..
        }) = &self.dialog
        else {
            return div();
        };
        let form = div().flex().flex_col().gap_2();
        match page {
            SettingsPage::Devices => self.connected_settings(cx),
            SettingsPage::Hotkeys => self.hotkey_settings(draft, recorder, cx),
            SettingsPage::Theme => self.theme_settings(draft, custom_fields, cx),
            SettingsPage::General => form
                .child(setting_group(tr("Localization"))
                .child(setting_row(tr("Language"),self.picker(
                    Menu::Language,
                    picker_button("language", i18n::name(&draft.language)).w_full().justify_between(),
                    cx,
                )))
                .child(setting_row(div().id("measurement-label").child(tr("Measurement units"))
                    .tooltip(|_, cx| cx.new(|_| ReferenceTooltip(tr("Used for in-person table layouts.").into())).into()),div().flex().flex_wrap().gap_1().children(
                    [(false,tr("Metric (cm)")),(true,tr("Imperial (in)"))].into_iter().map(|(imperial,title)|{
                        let selected=draft.imperial_units==imperial;
                        button(("units",usize::from(imperial)),title).aria_selected(selected)
                            .when(selected,|b|b.bg(color(ACCENT)).text_color(color(BACKGROUND)))
                            .on_click(cx.listener(move |v,_,_,cx|{
                                if let Some(Dialog::Settings{draft,..})=&mut v.dialog {
                                    draft.imperial_units=imperial;
                                    cx.notify();
                                }
                            }))
                    })
                )))
                )
                .child(self.accessibility_settings(draft,cx))
                .child(self.release_settings(draft,cx))
                .child(
                    setting_group(tr("Transcript folder"))
                        .child(self.path_row(Folder::Transcripts, root, cx))
                        .child(label(tr("Saving a new location moves your campaign folders there.")).whitespace_normal()),
                )
                .child(
                    setting_group(tr("Campaigns"))
                        .when(self.campaigns.is_empty(), |g| g.child(label(tr("Create a campaign from the Campaigns menu."))))
                        .when(!self.campaigns.is_empty(), |g| {
                            g.child(setting_row(
                                tr("Campaign settings"),
                                self.picker(
                                    Menu::EditCampaign,
                                    picker_button("edit-any-campaign", tr("Edit campaign…")).w_full().justify_between(),
                                    cx,
                                ),
                            ))
                        })
                        .child(label(tr("Manage Discord members, the Obsidian vault and FoundryVTT for each campaign.")).whitespace_normal()),
                )
                .child(
                    setting_group(tr("Editing"))
                        .child(setting_row(
                            tr("Submit edits with"),
                            self.picker(
                                Menu::SubmitKey,
                                picker_button("submit-key", if draft.shift_submits { "Shift+Enter" } else { "Enter" })
                                    .w_full()
                                    .justify_between(),
                                cx,
                            ),
                        ))
                        .child(label(if draft.shift_submits {
                            tr("Enter adds a new line.")
                        } else {
                            tr("Shift+Enter adds a new line.")
                        })),
                ),
            SettingsPage::Audio => form
                .when(template.is_some(),|form|form.child(label(tr("Save this campaign template without changing desktop defaults. Choose Use template to apply it.")).whitespace_normal()))
                .child(
                    setting_group(tr("Audio devices"))
                        .child(self.device_picker(true, draft, cx))
                        .child(self.device_picker(false, draft, cx))
                        .when_some(self.device_prompt().filter(|_|template.is_none() && self.dismissed_device.is_none()), |g, error| {
                            g.child(Banner::render("dismiss-settings-device",&error,true,cx,|v| {
                                v.dismissed_device = v.device_prompt();
                            }))
                        })
                        .child(setting_row(
                            tr("ZIP mix format"),
                            self.picker(
                                Menu::Codec,
                                picker_button("audio-codec", draft.codec.to_uppercase()).w_full().justify_between(),
                                cx,
                            ),
                        ))
                        .child(label(tr("Output selects the playback device. The mix format applies to ZIP exports of new sessions.")).whitespace_normal()),
                )
                .when(template.is_none(), |form|form.child(
                    setting_group(tr("Playback")).child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(tr("Skip back"))
                            .child(input("playback-backward", backward, "10").w(px(58.)))
                            .child(label("s"))
                            .child(div().flex_1())
                            .child(tr("Skip forward"))
                            .child(input("playback-forward", forward, "30").w(px(58.)))
                            .child(label("s")),
                    ).child(self.waveform_delay(draft, cx)),
                ))
                .child(
                    setting_group("Whisper")
                        .child(self.mode_settings(draft,cx))
                        .child(setting_row(
                            tr("Acceleration"),
                            self.picker(
                                Menu::Acceleration,
                                picker_button("whisper-backend", tr(&draft.acceleration).to_owned()).w_full().justify_between(),
                                cx,
                            ),
                        ))
                        .child(setting_row(tr("Whisper model"), self.model_row(PathTarget::Model, model, cx)))
                        .child(setting_row(tr("Rewhisper model"), self.model_row(PathTarget::ReviewModel, review_model, cx))),
                )
                .child(self.inference_filters(draft, true, cx))
                .child(self.inference_filters(draft, false, cx)),
            SettingsPage::Discord => form.child(
                setting_group(tr("Ignored Discord speakers"))
                    .child(label(tr("Use the exact Discord display name. Ignored voices remain audible in the recording.")).whitespace_normal())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(input("ignored-name", ignored, tr("Discord display name")).flex_1().min_w_0())
                            .child(tool_button("add-ignored", "add.svg", tr("Ignore speaker")).on_click(cx.listener(|v, _, _, cx| v.add_ignored(cx)))),
                    )
                    .when(draft.ignored.is_empty(), |g| g.child(label(tr("No ignored speakers"))))
                    .children(draft.ignored.iter().enumerate().map(|(index, name)| {
                        div().flex().items_center().justify_between().child(name.clone()).child(
                            tool_button(("remove-ignored", index), "remove.svg", tr("Stop ignoring this speaker")).on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog
                                    && index < draft.ignored.len()
                                {
                                    draft.ignored.remove(index);
                                    cx.notify();
                                }
                            })),
                        )
                    }))
                    .child(
                        option_switch("skip-unidentified", tr("Skip unidentified Discord audio"), draft.skip_unidentified).on_click(cx.listener(
                            |v, _, _, cx| {
                                if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                    draft.skip_unidentified = !draft.skip_unidentified;
                                    cx.notify();
                                }
                            },
                        )),
                    )
                    .child(label(tr("Applies while the ignore list has names.")).whitespace_normal()),
            ),
            SettingsPage::Assistant => self.assistant_settings(draft, assistant_model, local_ports, mcp_port, cx).child(self.mcp_settings(mcp_port, cx)),
        }
    }

    fn add_ignored(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Settings { draft, ignored, .. }) = &mut self.dialog {
            let name = ignored.read(cx).as_str().trim().to_owned();
            if !name.is_empty() && !draft.ignored.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                draft.ignored.push(name);
            }
            ignored.update(cx, |s, cx| s.emplace("", cx));
            cx.notify();
        }
    }

    pub(super) fn submit_name_field(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let focused = |f: &Field| f.focus_handle(cx).is_focused(window);
        match &self.dialog {
            Some(Dialog::RenameActor { name, .. }) if focused(name) => self.submit_actor_name(cx),
            Some(Dialog::NewActorGroup { name }) if focused(name) => self.submit_actor_group(cx),
            Some(Dialog::Settings {
                page: SettingsPage::Discord,
                ignored,
                ..
            }) if focused(ignored) => self.add_ignored(cx),
            Some(Dialog::RenameReference { title, .. }) if focused(title) => {
                self.rename_reference(cx)
            }
            Some(Dialog::RenameSession { name, .. }) if focused(name) => self.rename_session(cx),
            None if focused(&self.actor)
                && (self.knowledge_tool(Page::Actors)
                    || (self.workspace == Workspace::Sessions
                        && self.review_queue.is_none()
                        && !self.assistant.open
                        && self.nav.tools
                        && self.inspector == Page::Actors)) =>
            {
                let name = self.actor.read(cx).as_str().to_owned();
                self.actor_action("add", &name, "", cx);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_pickers_choose_a_single_directory_and_the_model_a_single_file() {
        for target in [
            PathTarget::Transcripts,
            PathTarget::Vault,
            PathTarget::Model,
            PathTarget::ReviewModel,
        ] {
            let options = target.options();
            assert!(!options.multiple);
            assert_eq!(options.files, target.is_model());
            assert_eq!(options.directories, !target.is_model());
        }
    }
}
