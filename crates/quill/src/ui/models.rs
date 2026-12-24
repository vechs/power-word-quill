//! Model selections stay in the Settings draft. Downloads are shared by both
//! decoders, but each picker owns its own selection and cancellation handle.
use super::*;
use quill_core::models::{Model, presets};
use std::path::Path;

struct Download {
    name: &'static str,
    percent: u8,
    // Dropping the draft or cancelling closes the worker's progress channel.
    _task: Task<()>,
}

pub(super) struct ModelChoice {
    pub file: Field,
    pub preset: Option<&'static Model>,
    path: PathBuf,
    pending: Option<Download>,
}

impl ModelChoice {
    pub fn new(path: &Path, primary: bool, cx: &mut Context<Desktop>) -> Self {
        let known = presets()
            .iter()
            .find(|m| store::installed_model(m).as_deref() == Some(path));
        let preset = known.or_else(|| primary.then(|| &presets()[0]));
        let custom = if known.is_none() {
            path.to_string_lossy().into_owned()
        } else {
            String::new()
        };
        Self {
            file: field(custom, cx),
            preset,
            path: preset.and_then(store::installed_model).unwrap_or_default(),
            pending: None,
        }
    }

    pub fn selection(&self, cx: &gpui::App) -> (PathBuf, Option<String>) {
        let file = self.file.read(cx).as_str();
        if file.is_empty() {
            (self.path.clone(), self.preset.map(|m| m.name.clone()))
        } else {
            (PathBuf::from(file), None)
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
}

impl PathTarget {
    fn choice_mut(self, dialog: &mut Dialog) -> Option<&mut ModelChoice> {
        match dialog {
            Dialog::Settings {
                model,
                review_model,
                ..
            } => match self {
                Self::Model => Some(model),
                Self::ReviewModel => Some(review_model),
                _ => None,
            },
            Dialog::Foundry { parent, .. } => self.choice_mut(parent),
            Dialog::About(about) => self.choice_mut(about.parent.as_deref_mut()?),
            Dialog::Shortcuts(guide) => self.choice_mut(guide.parent.as_deref_mut()?),
            Dialog::Campaign { parent, .. } => self.choice_mut(parent.as_deref_mut()?),
            _ => None,
        }
    }
}

impl Desktop {
    pub(super) fn select_model(
        &mut self,
        target: PathTarget,
        preset: Option<&'static Model>,
        cx: &mut Context<Self>,
    ) {
        // A second picker can reuse the same verified file as soon as the first finishes.
        if let Some(model) = preset
            && let Some(Dialog::Settings {
                model: primary,
                review_model,
                ..
            }) = &self.dialog
            && [primary, review_model].iter().any(|choice| {
                choice
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.name == model.name)
            })
        {
            self.error = Some(tr("This model is already downloading.").into());
            cx.notify();
            return;
        }
        let Some(choice) = self.dialog.as_mut().and_then(|d| target.choice_mut(d)) else {
            return;
        };
        if choice.busy() {
            return;
        }
        cx.notify();
        let Some(model) = preset else {
            choice.preset = None;
            choice.path.clear();
            return;
        };
        if let Some(path) = store::installed_model(model) {
            choice.preset = preset;
            choice.path = path;
            return;
        }
        let original = choice.file.entity_id();
        let (send, mut progress) = mpsc::unbounded_channel();
        let job = self.runtime.spawn_blocking(move || {
            let mut previous = 0;
            model.download(|percent| {
                if percent != previous {
                    previous = percent;
                    return send.send(percent).is_ok();
                }
                !send.is_closed()
            })
        });
        let task = cx.spawn(async move |this, cx| {
            while let Some(percent) = progress.recv().await {
                let _ = this.update(cx, |view, cx| {
                    if let Some(choice) = view.dialog.as_mut().and_then(|d| target.choice_mut(d))
                        && choice.file.entity_id() == original
                        && let Some(download) = &mut choice.pending {
                        download.percent = percent;
                        cx.notify();
                    }
                });
            }
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                let Some(choice) = view.dialog.as_mut().and_then(|d| target.choice_mut(d))
                    .filter(|c| c.file.entity_id() == original) else { return };
                choice.pending = None;
                match result {
                    Ok(Ok(path)) => {
                        choice.preset = preset;
                        choice.path = path;
                    }
                    _ => view.error = Some(tr("Could not download or verify the Whisper model. Check your connection and free disk space, or choose a file.").into()),
                }
                cx.notify();
            });
        });
        choice.pending = Some(Download {
            name: &model.name,
            percent: 0,
            _task: task,
        });
    }

    pub(super) fn model_row(
        &self,
        target: PathTarget,
        choice: &ModelChoice,
        cx: &Context<Self>,
    ) -> Div {
        let (id, browse, clear) = if target == PathTarget::Model {
            ("whisper-model", "browse-model", "clear-model")
        } else {
            (
                "rewhisper-model",
                "browse-review-model",
                "clear-review-model",
            )
        };
        let row = div().flex().items_center().gap_2().min_w_0();
        if let Some(download) = &choice.pending {
            return row
                .child(label(format!("{} · {}%", download.name, download.percent)).flex_1())
                .child(
                    tool_button(clear, "close.svg", tr("Cancel")).on_click(cx.listener(
                        move |v, _, _, cx| {
                            if let Some(choice) =
                                v.dialog.as_mut().and_then(|d| target.choice_mut(d))
                            {
                                choice.pending = None;
                                cx.notify();
                            }
                        },
                    )),
                );
        }
        let path = choice.file.read(cx).as_str();
        let row = if path.is_empty() {
            let title = choice
                .preset
                .map_or_else(|| tr("Use primary model"), |m| m.name.as_str());
            row.child(
                self.picker(
                    Menu::WhisperModel(target),
                    picker_button(id, title.to_owned())
                        .min_w_0()
                        .flex_1()
                        .justify_between(),
                    cx,
                ),
            )
        } else {
            let name = Path::new(path)
                .file_name()
                .and_then(|p| p.to_str())
                .unwrap_or(path)
                .to_owned();
            let full = path.to_owned();
            let file = choice.file.clone();
            row.child(
                div()
                    .id(id)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(name)
                    .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(full.clone())).into()),
            )
            .child(
                tool_button(clear, "close.svg", tr("Remove model file selection")).on_click(
                    cx.listener(move |_, _, _, cx| {
                        file.update(cx, |text, cx| text.emplace("", cx));
                        cx.notify();
                    }),
                ),
            )
        };
        row.child(
            action_button(browse, "folder.svg", tr("Choose file…"))
                .on_click(cx.listener(move |v, _, _, cx| v.choose_path(target, cx))),
        )
    }
}
