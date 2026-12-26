//! User-carried single-entry proposals. Files are untrusted and carry neither
//! authority to edit nor any path, session credentials or original recording.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{Read, Write},
    path::Path,
};

const MAX_BYTES: u64 = 128 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proposal {
    format: String,
    session: Uuid,
    entry: Uuid,
    revision: String,
    fields: Value,
}

fn invalid() -> io::Error {
    io::Error::other(tr("Invalid or outdated correction file."))
}

pub(super) fn revision(line: &Line) -> String {
    let bytes = json!([
        line.session,
        line.id,
        line.source,
        line.speaker,
        line.actor,
        line.tag,
        line.text,
        line.duration_ms,
        line.recording_offset.map(|s| (s * 1000.).round() as u64),
        line.audio_session_id
    ]);
    quill_sync::digest(bytes.to_string().as_bytes())
}

impl Proposal {
    fn new(line: &Line, content: &EntryContent) -> StorageResult<Self> {
        let proposal = Self {
            format: "pwq-correction-1".into(),
            session: line.session,
            entry: line.id,
            revision: revision(line),
            fields: content.patch(line),
        };
        proposal.check(line)?;
        Ok(proposal)
    }

    fn check(&self, line: &Line) -> StorageResult<()> {
        if self.format != "pwq-correction-1"
            || self.entry != line.id
            || self.session != line.session
            || line.foundry.is_some()
            || self.revision != revision(line)
        {
            return Err(invalid().into());
        }
        let fields = self
            .fields
            .as_object()
            .filter(|m| !m.is_empty())
            .ok_or_else(invalid)?;
        let before = json!(EntryContent::for_line(line, line.text.clone()));
        for (key, value) in fields {
            let valid = match key.as_str() {
                "actor" if value.is_null() => true,
                "speaker" | "actor" => value.as_str().is_some_and(|s| {
                    !s.trim().is_empty()
                        && s.trim() == s
                        && s.len() <= 240
                        && !s.chars().any(char::is_control)
                }),
                "tag" => value
                    .as_str()
                    .is_some_and(|s| quill_core::classification::TAGS.contains(&s)),
                "text" => value.as_str().is_some_and(|s| {
                    !s.trim().is_empty()
                        && s.len() <= 65536
                        && !s
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                }),
                _ => false,
            };
            if !valid || before[key] == *value {
                return Err(invalid().into());
            }
        }
        Ok(())
    }

    fn save(&self, path: &Path) -> StorageResult<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid().into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
        tmp.write_all(&bytes)?;
        tmp.as_file_mut().sync_all()?;
        tmp.persist_noclobber(path)?;
        Ok(())
    }

    fn load(path: &Path) -> StorageResult<Self> {
        if !std::fs::symlink_metadata(path)?.is_file() {
            return Err(invalid().into());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid().into());
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn apply(&self, library: &Library) -> StorageResult<store::Revision> {
        let _guard = archive::session_edit(&library.folder, self.session)?;
        let view = library.load_session_view(self.session)?;
        let line = view
            .lookup(self.entry)
            .filter(|line| !view.binned.contains(&line.id))
            .ok_or_else(invalid)?;
        self.check(&line)?;
        let mut patch = self.fields.clone();
        patch["edit_source"] = json!("Offline correction");
        library
            .correct_entry(&line, patch)?
            .ok_or_else(|| invalid().into())
    }
}

impl Desktop {
    pub(super) fn save_proposal(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Edit {
            id,
            tag,
            speaker,
            actor,
            text,
            target: EditTarget::Entry,
            source,
            ..
        }) = &self.dialog
        else {
            return;
        };
        let Some(line) = self.line(*id).filter(|line| *source == revision(line)) else {
            self.error = Some(tr("This entry changed. Reopen its history.").into());
            cx.notify();
            return;
        };
        let content = EntryContent {
            tag: tag.clone(),
            speaker: speaker.clone(),
            actor: actor.clone(),
            text: text.read(cx).as_str().trim().into(),
        };
        let Ok(proposal) = Proposal::new(&line, &content) else {
            self.error = Some(tr("Change a field before saving a correction file.").into());
            cx.notify();
            return;
        };
        let campaign = self.active;
        let prompt = cx.prompt_for_new_path(
            &self.settings.root,
            Some(&format!("{}.pwq-change.json", proposal.entry)),
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = prompt.await else {
                return;
            };
            let _ = this.update(cx, |v, cx| {
                let Some(Dialog::Edit {
                    id,
                    source,
                    target: EditTarget::Entry,
                    ..
                }) = &v.dialog
                else {
                    return;
                };
                if v.active != campaign || *id != proposal.entry || *source != proposal.revision {
                    return;
                }
                if v.result(proposal.save(&path), cx).is_some() {
                    v.inform(
                        tr("Correction file saved. The transcript is unchanged."),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(super) fn import_proposals(&self, cx: &Context<Self>) {
        let Some(campaign) = self.active else { return };
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("Review correction files").into()),
        });
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            if paths.is_empty() {
                return;
            }
            let job = runtime.spawn_blocking(move || {
                if paths.len() > 64 {
                    return None;
                }
                paths
                    .iter()
                    .rev()
                    .map(|path| Proposal::load(path).ok())
                    .collect::<Option<Vec<_>>>()
            });
            let result = job.await.ok().flatten();
            let _ = this.update(cx, |v, cx| {
                if v.active != Some(campaign) || v.dialog.is_some() {
                    return;
                }
                if let Some(pending) = result {
                    v.dialog = Some(Dialog::Corrections(pending));
                } else {
                    v.error = Some(tr("Choose up to 64 valid correction files.").into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn resolve_file(&mut self, id: Uuid, accept: bool, cx: &mut Context<Self>) {
        let Some(Dialog::Corrections(list)) = &self.dialog else {
            return;
        };
        let Some(proposal) = list.last().filter(|p| p.entry == id) else {
            return;
        };
        let session = proposal.session;
        if accept {
            if self.live.is_some()
                || !self.feeds_idle()
                || self.merging
                || self.importing_zip
                || self.rewhispering.is_some()
            {
                self.inform(tr("Wait for session changes to finish and try again."), cx);
                return;
            }
            let Some(library) = self.library() else {
                return;
            };
            let result = proposal.apply(&library);
            let Some(edit) = self.result(result, cx) else {
                return;
            };
            self.record_revision(edit);
            self.refresh_sessions([session], cx);
        }
        if let Some(Dialog::Corrections(list)) = &mut self.dialog {
            list.pop();
            if list.is_empty() {
                self.dialog = None;
            }
        }
        cx.notify();
    }

    pub(super) fn proposal_review(&self, pending: &[Proposal], cx: &Context<Self>) -> Div {
        let Some(proposal) = pending.last() else {
            return div();
        };
        let id = proposal.entry;
        let mut body = div().flex().flex_col().gap_2().child(label(format!(
            "{} · {}",
            tr("Review correction files"),
            pending.len()
        )));
        let reject = button("reject-file", tr("Reject"))
            .on_click(cx.listener(move |app, _, _, cx| app.resolve_file(id, false, cx)));
        let Some(line) = self.line(id).filter(|line| {
            self.transcript
                .as_ref()
                .is_some_and(|t| !t.binned.contains(&id))
                && proposal.check(line).is_ok()
        }) else {
            return body
                .child(label(tr("Invalid or outdated correction file.")))
                .child(reject);
        };
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    tool_button("listen-file", "play.svg", tr("Play"))
                        .on_click(cx.listener(move |v, _, _, cx| v.play_line(id, cx))),
                )
                .child(label(format!(
                    "{} · {}",
                    line.speaker,
                    store::clock(line.time)
                ))),
        );
        let before = json!(EntryContent::for_line(&line, line.text.clone()));
        for (key, title) in [
            ("speaker", tr("Speaker")),
            ("actor", tr("Actor")),
            ("tag", tr("Classification")),
            ("text", tr("Transcript")),
        ] {
            if let Some(new) = proposal.fields.get(key) {
                let display = |value: &Value| match value.as_str() {
                    Some(tag) if key == "tag" => tags::name(tag).to_owned(),
                    Some(text) => text.to_owned(),
                    None => tr("None").into(),
                };
                body = body
                    .child(heading(title))
                    .child(
                        label(display(&before[key]))
                            .text_color(color(MUTED))
                            .whitespace_normal(),
                    )
                    .child(
                        label(display(new))
                            .text_color(color(ACCENT))
                            .whitespace_normal(),
                    );
            }
        }
        body.child(
            div().flex().justify_end().gap_2().child(reject).child(
                button("accept-file", tr("Accept"))
                    .on_click(cx.listener(move |app, _, _, cx| app.resolve_file(id, true, cx))),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample() -> StorageResult<Line> {
        Ok(serde_json::from_value(json!({
            "session":Uuid::new_v4(), "id":Uuid::new_v4(),
            "sessionStart":100., "time":103.25,
            "source":"Microphone", "speaker":"Robin",
            "text":"Lantern", "actor":"Harbour guard"
        }))?)
    }

    #[test]
    fn review_after_transport_checks_the_current_private_journal() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join("Game/.callnotes"),
        };
        let line = sample()?;
        let mut feed = store::Feed::open(&library, line.session)?;
        feed.speech(&line, 0.)?;
        feed.publish_due(store::now())?;
        drop(feed);
        let file = dir.path().join("change.json");
        let mut edit = EntryContent::for_line(&line, "Lighthouse 🌊".into());
        edit.actor = None;
        edit.tag = "table".into();
        edit.speaker = "Riley".into();
        let proposal = Proposal::new(&line, &edit)?;
        proposal.save(&file)?;
        assert!(proposal.save(&file).is_err());
        assert!(!fs::read_to_string(&file)?.contains("Lantern"));
        let received = Proposal::load(&file)?;
        library.set_line_bin(&line, true)?;
        assert!(received.apply(&library).is_err());
        library.set_line_bin(&line, false)?;
        let _undo = received.apply(&library)?;
        let saved = library.load_session_view(line.session)?;
        let actual = saved.lookup(line.id).ok_or_else(invalid)?;
        assert_eq!(actual.speaker, "Riley");
        assert_eq!(actual.actor, None);
        assert_eq!(actual.tag, "table");
        assert_eq!(actual.text, "Lighthouse 🌊");
        assert!(received.apply(&library).is_err());
        Ok(())
    }

    #[test]
    fn reject_unsupported_changes_and_foreign_sessions() -> StorageResult<()> {
        let line = sample()?;
        let mut edit = EntryContent::for_line(&line, line.text.clone());
        assert!(Proposal::new(&line, &edit).is_err());
        edit.actor = None;
        let mut proposal = Proposal::new(&line, &edit)?;
        let mut other = line.clone();
        other.session = Uuid::new_v4();
        assert!(proposal.check(&other).is_err());
        other = line.clone();
        other.foundry = Some(serde_json::from_value(
            json!({"id":"evt","kind":"chat","user":"Robin","text":"Hello"}),
        )?);
        assert!(proposal.check(&other).is_err());
        for fields in [
            json!({"text":"Lantern"}),
            json!({"speaker":"  "}),
            json!({"tag":"bad"}),
            json!({"actor":null,"merged_refs":[12]}),
            json!({"text":"\u{0000}"}),
            json!({"text":"a".repeat(65537)}),
        ] {
            proposal.fields = fields;
            assert!(proposal.check(&line).is_err());
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("change.json");
        fs::write(&path, vec![b' '; MAX_BYTES as usize + 1])?;
        assert!(Proposal::load(&path).is_err());
        Ok(())
    }
}
