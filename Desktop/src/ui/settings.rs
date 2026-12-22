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
    Budgets,
    Mcp,
}

impl SettingsPage {
    fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Theme => "Theme",
            Self::Hotkeys => "Hotkeys",
            Self::Audio => "Audio",
            Self::Discord => "Discord",
            Self::Assistant => "Assistant",
            Self::Budgets => "Budgets",
            Self::Mcp => "MCP",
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
            Self::Budgets => "budget-fields",
            Self::Mcp => "mcp-fields",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PathTarget {
    Transcripts,
    Vault,
    Model,
}

impl PathTarget {
    fn options(self) -> PathPromptOptions {
        PathPromptOptions {
            files: self == Self::Model,
            directories: self != Self::Model,
            multiple: false,
            prompt: Some(
                if self == Self::Model {
                    "Choose model"
                } else {
                    "Choose folder"
                }
                .into(),
            ),
        }
    }

    fn field(self, dialog: &Dialog) -> Option<&Field> {
        match (self, dialog) {
            (Self::Vault, Dialog::Campaign { vault, .. }) => Some(vault),
            (Self::Transcripts, Dialog::Settings { root, .. }) => Some(root),
            (Self::Model, Dialog::Settings { model, .. }) => Some(model),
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

pub(super) fn setting_group(title: &'static str) -> Div {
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

pub(super) fn setting_row(title: &'static str, content: impl IntoElement) -> Div {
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

impl Desktop {
    pub(super) fn dismiss_dialog(&mut self) {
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
                    .whisper_vaults
                    .clone_from(&self.settings.whisper_vaults);
            }
            self.dialog = Some(*parent);
        }
    }

    fn choose_path(&mut self, target: PathTarget, cx: &mut Context<Self>) {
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
                            view.error = Some("Choose a path with a valid Unicode name.".into());
                        }
                    }
                    Ok(None) => return,
                    Err(error) => {
                        view.error = Some(format!("Could not open the system picker. {error}"))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn path_row(&self, target: PathTarget, value: &Field, cx: &Context<Self>) -> Div {
        let (id, hint, title) = match target {
            PathTarget::Transcripts => ("transcript-path", "Transcripts folder", "Choose folder…"),
            PathTarget::Vault => ("vault-path", "Optional vault folder", "Choose folder…"),
            PathTarget::Model => ("model-path", "Bundled Whisper model", "Choose file…"),
        };
        let clear = value.clone();
        let browse = if target == PathTarget::Model {
            "browse-model"
        } else {
            "browse-folder"
        };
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
                action_button(browse, "folder.svg", title)
                    .on_click(cx.listener(move |v, _, _, cx| v.choose_path(target, cx))),
            )
            .when(target != PathTarget::Transcripts, |row| {
                row.child(
                    tool_button(
                        "clear-path",
                        "close.svg",
                        if target == PathTarget::Vault {
                            "Disconnect vault on save"
                        } else {
                            "Use the bundled model"
                        },
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        clear.update(cx, |f, cx| f.emplace("", cx));
                        cx.notify();
                    })),
                )
            })
    }

    pub(super) fn settings_tabs(&self, cx: &Context<Self>) -> Option<Div> {
        let Some(Dialog::Settings { page, .. }) = &self.dialog else {
            return None;
        };
        Some(
            div()
                .flex()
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
                        SettingsPage::Budgets,
                        SettingsPage::Mcp,
                    ]
                    .into_iter()
                    .map(|tab| {
                        button(tab.title(), tab.title())
                            .px_1()
                            .flex_1()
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
                                    v.cancel_recording_key(cx);
                                    cx.notify();
                                }
                            }))
                    }),
                ),
        )
    }

    pub(super) fn settings_form(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Settings {
            page,
            root,
            model,
            ignored,
            forward,
            backward,
            assistant_model,
            mcp_port,
            custom_fields,
            recorder,
            draft,
        }) = &self.dialog
        else {
            return div();
        };
        let form = div().flex().flex_col().gap_2();
        match page {
            SettingsPage::Hotkeys => self.hotkey_settings(draft, recorder, cx),
            SettingsPage::Theme => self.theme_settings(draft, custom_fields, cx),
            SettingsPage::General => form
                .child(
                    setting_group("Transcript folder")
                        .child(self.path_row(PathTarget::Transcripts, root, cx))
                        .child(label("Saving a new location moves your campaign folders there.").whitespace_normal()),
                )
                .child(
                    setting_group("Campaigns")
                        .when(self.campaigns.is_empty(), |g| g.child(label("Create a campaign from the Campaigns menu.")))
                        .when(!self.campaigns.is_empty(), |g| {
                            g.child(setting_row(
                                "Campaign settings",
                                self.picker(
                                    Menu::EditCampaign,
                                    picker_button("edit-any-campaign", "Edit campaign…").w_full().justify_between(),
                                    cx,
                                ),
                            ))
                        })
                        .child(label("Manage Discord members, the Obsidian vault and FoundryVTT for each campaign.").whitespace_normal()),
                )
                .child(
                    setting_group("Editing")
                        .child(setting_row(
                            "Submit edits with",
                            self.picker(
                                Menu::SubmitKey,
                                picker_button("submit-key", if draft.shift_submits { "Shift+Enter" } else { "Enter" })
                                    .w_full()
                                    .justify_between(),
                                cx,
                            ),
                        ))
                        .child(label(if draft.shift_submits {
                            "Enter adds a new line."
                        } else {
                            "Shift+Enter adds a new line."
                        })),
                ),
            SettingsPage::Audio => form
                .child(
                    setting_group("Audio devices")
                        .child(self.device_picker(true, draft, cx))
                        .child(self.device_picker(false, draft, cx))
                        .when_some(self.device_prompt().filter(|_|self.dismissed_device.is_none()), |g, error| {
                            g.child(Banner::render("dismiss-settings-device",error,true,cx,|v| {
                                v.dismissed_device = v.device_prompt();
                            }))
                        })
                        .child(setting_row(
                            "Recording format",
                            self.picker(
                                Menu::Codec,
                                picker_button("audio-codec", draft.codec.to_uppercase()).w_full().justify_between(),
                                cx,
                            ),
                        ))
                        .child(label("Output controls Power Word Quill playback. Existing recordings keep their format.").whitespace_normal()),
                )
                .child(
                    setting_group("Playback").child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child("Skip back")
                            .child(input("playback-backward", backward, "10").w(px(58.)))
                            .child(label("seconds"))
                            .child(div().flex_1())
                            .child("Skip forward")
                            .child(input("playback-forward", forward, "30").w(px(58.)))
                            .child(label("seconds")),
                    ),
                )
                .child(
                    setting_group("Whisper")
                        .child(setting_row(
                            "Acceleration",
                            self.picker(
                                Menu::Acceleration,
                                picker_button("whisper-backend", draft.acceleration.clone()).w_full().justify_between(),
                                cx,
                            ),
                        ))
                        .child(self.path_row(PathTarget::Model, model, cx)),
                ),
            SettingsPage::Discord => form.child(
                setting_group("Ignored Discord speakers")
                    .child(label("Use the exact Discord display name. Ignored voices remain audible in the recording.").whitespace_normal())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(input("ignored-name", ignored, "Discord display name").flex_1().min_w_0())
                            .child(tool_button("add-ignored", "add.svg", "Ignore speaker").on_click(cx.listener(|v, _, _, cx| v.add_ignored(cx)))),
                    )
                    .when(draft.ignored.is_empty(), |g| g.child(label("No ignored speakers")))
                    .children(draft.ignored.iter().enumerate().map(|(index, name)| {
                        div().flex().items_center().justify_between().child(name.clone()).child(
                            tool_button(("remove-ignored", index), "remove.svg", "Stop ignoring this speaker").on_click(cx.listener(move |v, _, _, cx| {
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
                        option_switch("skip-unidentified", "Skip unidentified Discord audio", draft.skip_unidentified).on_click(cx.listener(
                            |v, _, _, cx| {
                                if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                    draft.skip_unidentified = !draft.skip_unidentified;
                                    cx.notify();
                                }
                            },
                        )),
                    )
                    .child(label("Applies while the ignore list has names.").whitespace_normal()),
            ),
            SettingsPage::Assistant => self.assistant_settings(draft, assistant_model, cx),
            SettingsPage::Budgets => self.budget_settings(draft, cx),
            SettingsPage::Mcp => self.mcp_settings(mcp_port, cx),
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

    pub(super) fn submit_name_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let focused = |f: &Field| f.focus_handle(cx).is_focused(window);
        match &self.dialog {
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
            None if self.review_queue.is_none()
                && !self.assistant.open
                && self.inspector == Page::Actors
                && focused(&self.actor) =>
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
        ] {
            let options = target.options();
            assert!(!options.multiple);
            assert_eq!(options.files, target == PathTarget::Model);
            assert_eq!(options.directories, target != PathTarget::Model);
        }
    }
}
