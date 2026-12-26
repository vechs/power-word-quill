//! Full exports that go beyond the current selection, and private archives,
//! get a scope check before the native save sheet. Keep the original request.
use super::*;

pub(in crate::ui) struct FileConsent {
    pub(super) id: Uuid,
    pub(super) campaign: Uuid,
    pub(super) folder: PathBuf,
    pub(super) name: String,
    pub(super) request: Request,
    pub(super) offer_text: bool,
    pub(super) offer_mutes: bool,
}

impl FileConsent {
    pub(super) fn required(format: Format, partial: bool, audio_selection: bool) -> bool {
        matches!(format, Format::Zip | Format::Html(true))
            || (partial && format != Format::Clips)
            || (format.needs_audio() && audio_selection)
    }

    fn current(&self, app: &Desktop) -> bool {
        app.active == Some(self.campaign)
            && app.session == self.request.session
            && app.library().is_some_and(|l| l.folder == self.folder)
            && (!self.request.format.needs_audio() || app.copy_ready())
    }

    pub(in crate::ui) fn dialog(
        &self,
        cx: &Context<Desktop>,
    ) -> (String, Div, Option<Stateful<Div>>) {
        let id = self.id;
        let format = self.request.format;
        let warning = match format {
            Format::Zip => backup_warning(),
            Format::Recording | Format::Html(true) => tr(
                "This shares complete recordings, including hidden dialogue and audio from linked sessions. Waveform mutes do not apply.",
            ),
            Format::Chapter(_) | Format::Clips => tr(
                "Clips and chapters can include hidden or overlapping speech. Waveform mutes and range selections do not apply.",
            ),
            _ => tr("Search filters and selected entries do not limit this export."),
        };
        let limited = match format {
            Format::Markdown => CopyFormat::Markdown,
            Format::Csv => CopyFormat::Csv,
            Format::Html(_) => CopyFormat::Html,
            Format::Pdf => CopyFormat::Pdf,
            Format::Srt => CopyFormat::Srt,
            Format::WebVtt => CopyFormat::WebVtt,
            _ => CopyFormat::Text,
        };
        let mut form = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                label(self.name.clone())
                    .whitespace_normal()
                    .text_color(color(ACCENT)),
            )
            .child(
                div()
                    .whitespace_normal()
                    .text_color(color(DANGER))
                    .child(warning),
            );
        if format.needs_audio() && format != Format::Clips {
            form = form.child(
                label(tr(
                    "Search filters and selected entries do not limit this export.",
                ))
                .whitespace_normal(),
            );
        }
        if self.offer_mutes {
            form = form.child(div().flex().child(button("review-mutes", tr("Review muted ranges"))
                .on_click(cx.listener(move |app, _, _, cx| {
                    if matches!(&app.dialog, Some(Dialog::FileConsent(p)) if p.id == id && p.current(app)) {
                        app.dialog = None;
                        app.preview_mute(cx);
                    }
                }))));
        }
        if self.offer_text {
            form = form.child(label(tr("For a limited text-only copy, review the pages first.")).whitespace_normal())
                .child(div().flex().gap_2().flex_wrap().children([Audience::Players, Audience::Public].map(|audience| {
                    button(("limited-file", usize::from(audience == Audience::Public)), audience.label())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if matches!(&app.dialog, Some(Dialog::FileConsent(p)) if p.id == id && p.current(app)) {
                                app.dialog = None;
                                app.review_copy(audience, CopyTarget::File(limited), cx);
                            }
                        }))
                })));
        }
        let action = button("save-full-copy", tr("Choose export file…")).on_click(cx.listener(
            move |app, _, _, cx| {
                if !matches!(&app.dialog, Some(Dialog::FileConsent(p)) if p.id == id) {
                    return;
                }
                if let Some(Dialog::FileConsent(p)) = app.dialog.take() {
                    if p.current(app) {
                        app.save_standard_export(p.request, cx);
                    } else {
                        app.inform(
                            tr("The campaign or session changed. Choose the session again."),
                            cx,
                        );
                    }
                    cx.notify();
                }
            },
        ));
        (
            format!(
                "{} · {}",
                tr("Review export"),
                self.request.extension().to_ascii_uppercase()
            ),
            form,
            Some(action),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_full_exports_but_keep_normal_selected_clips_direct() {
        for format in [Format::Html(true), Format::Zip] {
            assert!(FileConsent::required(format, false, false));
        }
        for format in [
            Format::Markdown,
            Format::Text,
            Format::Csv,
            Format::Pdf,
            Format::Html(false),
            Format::Srt,
            Format::WebVtt,
        ] {
            assert!(!FileConsent::required(format, false, true));
            assert!(FileConsent::required(format, true, false));
        }
        for format in [
            Format::Recording,
            Format::Clips,
            Format::Chapter(Uuid::new_v4()),
        ] {
            assert!(FileConsent::required(format, false, true));
            assert!(!FileConsent::required(format, false, false));
        }
        assert!(!FileConsent::required(Format::Clips, true, false));
    }
}
