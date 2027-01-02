//! Only static export pages. Recording choices depend on live session state.
use super::*;
use crate::ui::exports::CopyTarget;
use store::exports::reviewed::{Audience, CopyFormat};

fn reviewed_choice(audience: Audience, target: CopyTarget) -> Choice {
    Choice {
        separator: audience == Audience::Players,
        ..Choice::new(audience.label(), move |app, _, cx| {
            app.review_copy(audience, target, cx)
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum ExportPage {
    Root,
    Browser { lan: bool },
    File,
    Subtitle,
}

pub(super) fn export_choices(menu: ExportPage) -> Vec<Choice> {
    match menu {
        ExportPage::Root => {
            let mut file = Choice::submenu("Export to File", &Menu::ExportFile);
            file.separator = true;
            vec![
                Choice::submenu("Open in Browser", &Menu::OpenBrowser),
                Choice::export(tr("Export to ZIP"), Format::Zip),
                file,
                Choice::submenu("Export to Subtitle", &Menu::ExportSubtitle),
                Choice::submenu("Export Audio", &Menu::ExportAudio),
            ]
        }
        ExportPage::Browser { lan } => {
            let mut choices = Vec::new();
            for (title, audio) in [("Transcript only", false), ("Transcript with audio", true)] {
                choices.push(Choice::new(tr(title), move |v, _, cx| {
                    v.share_web(lan, audio, cx)
                }));
            }
            for audience in [Audience::Players, Audience::Public] {
                choices.push(reviewed_choice(audience, CopyTarget::Browser { lan }));
            }
            if !lan {
                choices.push(Choice::submenu("Local network", &Menu::ExportLan));
            }
            choices
        }
        ExportPage::File => vec![
            Choice::export(tr("Markdown (.md)"), Format::Markdown),
            Choice::export(tr("Plain text (.txt)"), Format::Text),
            Choice::export(tr("CSV (.csv)"), Format::Csv),
            Choice::export(tr("PDF (.pdf)"), Format::Pdf),
            Choice::export(tr("HTML transcript"), Format::Html(false)),
            Choice::export(tr("HTML transcript with audio"), Format::Html(true)),
            reviewed_choice(Audience::Players, CopyTarget::File(CopyFormat::Text)),
            reviewed_choice(Audience::Public, CopyTarget::File(CopyFormat::Text)),
        ],
        ExportPage::Subtitle => vec![
            Choice::export(tr("SRT (.srt)"), Format::Srt),
            Choice::export(tr("WebVTT (.vtt)"), Format::WebVtt),
            reviewed_choice(Audience::Players, CopyTarget::File(CopyFormat::Srt)),
            reviewed_choice(Audience::Public, CopyTarget::File(CopyFormat::Srt)),
        ],
    }
}
