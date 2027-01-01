//! Optional changes to historical labels after a catalogue or roster rename.
//! Dialogue, events, recording offsets and earlier JSONL bytes are immutable.
use super::*;

pub(super) struct Member {
    pub original: String,
    pub aliases: Vec<String>,
    pub speaker: Field,
    pub actor: Field,
    pub level: Field,
    pub existing: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Label {
    Actor,
    Speaker,
}

impl Label {
    fn name(self, line: &Line) -> Option<&str> {
        match self {
            Self::Actor => line.actor.as_deref(),
            Self::Speaker => Some(&line.speaker),
        }
    }
    fn field(self) -> &'static str {
        match self {
            Self::Actor => "actor",
            Self::Speaker => "speaker",
        }
    }
}

pub(super) struct Plan {
    pub parent: Option<Box<Dialog>>,
    campaign: Uuid,
    library: Library,
    label: Label,
    changes: Vec<(String, String)>,
    targets: BTreeMap<(Uuid, Uuid), usize>,
}

fn targets(
    data: &Transcript,
    label: Label,
    changes: &[(String, String)],
) -> BTreeMap<(Uuid, Uuid), usize> {
    let lookup: BTreeMap<_, _> = changes
        .iter()
        .enumerate()
        .map(|(i, (old, _))| (old.to_lowercase(), i))
        .collect();
    data.lines
        .iter()
        .filter(|l| l.foundry.is_none() && !data.binned.contains(&l.id))
        .filter_map(|l| {
            let value = label.name(l)?;
            let &i = lookup.get(&value.trim().to_lowercase())?;
            (value != changes[i].1).then_some(((l.session, l.id), i))
        })
        .collect()
}

impl Plan {
    fn apply(&self) -> StorageResult<()> {
        let data = self.library.load_view()?;
        // Revalidate the entire batch before appending anything. In particular,
        // swapped speaker names must be resolved against the original snapshot.
        if targets(&data, self.label, &self.changes) != self.targets {
            return Err(io::Error::other(tr(
                "Transcript labels changed. No updates were applied.",
            ))
            .into());
        }
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for line in &data.lines {
            if let Some(&index) = self.targets.get(&(line.session, line.id)) {
                groups.entry((line.session, index)).or_default().push(line);
            }
        }
        let _edits = archive::session_edits(&self.library.folder, groups.keys().map(|k| k.0))?;
        for ((session, index), lines) in groups {
            self.library.correct_many(
                session,
                &lines,
                json!({(self.label.field()):self.changes[index].1,"edit_source":"Rename"}),
            )?;
        }
        Ok(())
    }

    pub(super) fn form(&self) -> Div {
        let mut counts = vec![0; self.changes.len()];
        for &index in self.targets.values() {
            counts[index] += 1;
        }
        let mut form = div().flex().flex_col().gap_2()
            .child(label(tr("Name saved. Updating earlier transcript labels is optional. Dialogue, the Bin and Foundry events stay unchanged.")).whitespace_normal());
        for ((old, new), count) in self.changes.iter().zip(counts) {
            if count > 0 {
                form = form.child(
                    div()
                        .whitespace_normal()
                        .child(format!("{old} → {new}  ·  {count}")),
                );
            }
        }
        let count = self.targets.len();
        form.child(label(crate::i18n::tr_format!(
            "Matching entries: {count}",
            [count]
        )))
    }
}

impl Desktop {
    pub(super) fn offer_rename(
        &mut self,
        campaign: &Campaign,
        label: Label,
        changes: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        if changes.is_empty() {
            return;
        }
        let library = Library {
            folder: self.settings.root.join(&campaign.name).join(".callnotes"),
        };
        let loaded;
        let data = if self.active == Some(campaign.id)
            && let Some(data) = &self.transcript
            && data.pages.is_none()
        {
            data
        } else {
            let Some(data) = self.result(library.load_view(), cx) else {
                return;
            };
            loaded = data;
            &loaded
        };
        let targets = targets(data, label, &changes);
        if !targets.is_empty() {
            self.dialog = Some(Dialog::UpdateNames(Plan {
                parent: self.dialog.take().map(Box::new),
                campaign: campaign.id,
                library,
                label,
                changes,
                targets,
            }));
            cx.notify();
        }
    }

    pub(super) fn apply_rename(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::UpdateNames(plan)) = &self.dialog else {
            return;
        };
        if !self.campaigns.iter().any(|c| {
            c.id == plan.campaign
                && self.settings.root.join(&c.name).join(".callnotes") == plan.library.folder
        }) {
            self.dismiss_dialog();
            cx.notify();
            return;
        }
        let active = self.active == Some(plan.campaign);
        let result = plan.apply();
        self.dismiss_dialog();
        if active {
            self.reload(cx);
        }
        self.result(result, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_rename_is_exact_opt_in_and_reversible_by_correction() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let mut sessions = vec![];
        for _ in 0..2 {
            let session = Uuid::new_v4();
            library.package(session)?;
            let mut feed = Feed::open(&library, session)?;
            for (i, actor) in ["Guide", "guide", "Guide dog", "Guide"].iter().enumerate() {
                let line: Line = serde_json::from_value(
                    json!({"id":Uuid::new_v4(),"session":session,"sessionStart":1.,
                    "time":2.+i as f64,"speaker":"Taylor","source":"Discord","actor":actor,"text":"The Guide","recordingOffset":10.+i as f64}),
                )?;
                feed.speech(&line, 0.)?;
                if i == 3 {
                    library.set_line_bin(&line, true)?;
                }
            }
            feed.publish_due(100.)?;
            sessions.push((session, std::fs::read(library.feed_path(session))?));
        }
        let changes = vec![("Guide".into(), "Robin".into())];
        let data = library.load(false)?;
        let targets = targets(&data, Label::Actor, &changes);
        assert_eq!(targets.len(), 4);
        let plan = Plan {
            parent: None,
            campaign: Uuid::new_v4(),
            library,
            label: Label::Actor,
            changes,
            targets,
        };
        for (session, prefix) in &sessions {
            assert_eq!(std::fs::read(plan.library.feed_path(*session))?, *prefix);
        }
        plan.apply()?;
        assert!(plan.apply().is_err());
        let after = plan.library.load(false)?;
        for (session, prefix) in &sessions {
            assert!(std::fs::read(plan.library.feed_path(*session))?.starts_with(prefix));
            let labels: Vec<_> = after
                .display_rows(Some(*session))
                .map(|l| l.actor.as_deref().expect("actor"))
                .collect();
            assert_eq!(labels, ["Robin", "Robin", "Guide dog", "Guide"]);
        }
        let changes = vec![("Taylor".into(), "River".into())];
        let targets = self::targets(&after, Label::Speaker, &changes);
        assert_eq!(targets.len(), 6);
        let plan = Plan {
            label: Label::Speaker,
            changes,
            targets,
            ..plan
        };
        plan.apply()?;
        let final_data = plan.library.load(false)?;
        for l in final_data.lines {
            assert_eq!(
                l.speaker,
                if final_data.binned.contains(&l.id) {
                    "Taylor"
                } else {
                    "River"
                }
            );
            assert_eq!(l.text, "The Guide");
            assert_eq!(l.recording_offset, Some(l.time + 8.));
        }
        Ok(())
    }
}
