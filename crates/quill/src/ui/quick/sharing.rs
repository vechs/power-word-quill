//! The recording bookmark stays private. An explicit confirmation creates
//! one annotation at an already published line, without an update capability.
use super::*;
use crate::server::{Api, Profile};
use quill_core::storage::{EntryHeader, session_revision};
use std::sync::atomic::AtomicBool;

#[derive(Default)]
pub(in crate::ui) struct Sharing {
    anchors: Vec<Option<Uuid>>,
    revision: String,
    generation: Option<Arc<AtomicBool>>,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    List,
    Checking(Uuid),
    Review(Box<Proposal>),
    Finished(bool),
}

impl Sharing {
    pub(super) fn has_anchor(&self, i: usize) -> bool {
        self.anchors.get(i).is_some_and(Option::is_some)
    }
}

fn anchors(
    points: &[Point],
    session: Uuid,
    rows: impl Iterator<Item = EntryHeader>,
    hidden: &BTreeSet<Uuid>,
) -> Vec<Option<Uuid>> {
    // Points are sorted by Point::load. Distinct speakers can overlap, so
    // retain a candidate only when exactly one interval contains the click.
    let mut candidates = vec![None; points.len()];
    for row in rows.filter(|h| {
        h.session == session
            && !h.foundry
            && !hidden.contains(&h.id)
            && h.audio_session_id.is_none_or(|id| id == session)
    }) {
        let (Some(offset), Some(duration)) = (row.recording_offset, row.duration_ms) else {
            continue;
        };
        if !offset.is_finite() || offset < 0. || duration == 0 {
            continue;
        }
        let start = (offset * 1000.).round() as u64;
        let end = start.saturating_add(duration);
        let first = points.partition_point(|p| p.recording_offset_ms < start);
        let last = points.partition_point(|p| p.recording_offset_ms < end);
        for i in first..last {
            let eligible = matches!(points[i].action, Action::Scene | Action::Review)
                && row.origin_line_id.is_none()
                && row.absorbed_ids.is_empty()
                && candidates[i].is_none();
            candidates[i] = Some(if eligible { row.id } else { Uuid::nil() });
        }
    }
    candidates
        .into_iter()
        .map(|id| id.filter(|line| !line.is_nil()))
        .collect()
}

#[derive(Deserialize)]
struct Inventory {
    version: u64,
    annotations: Vec<Existing>,
    reviewers: BTreeMap<Uuid, String>,
}

#[derive(Deserialize)]
struct Existing {
    line: Uuid,
    kind: String,
}

impl Inventory {
    fn available(&self, line: Uuid, action: Action) -> Vec<&'static str> {
        let kinds: &[&str] = match action {
            Action::Scene => &["chapter", "scene"],
            Action::Review => &["flag"],
            _ => &[],
        };
        kinds
            .iter()
            .copied()
            .filter(|kind| {
                !self
                    .annotations
                    .iter()
                    .any(|a| a.line == line && a.kind == *kind)
            })
            .collect()
    }
}

#[derive(Clone)]
struct Proposal {
    review_id: Uuid,
    session: Uuid,
    line: Uuid,
    point: Point,
    index: usize,
    revision: String,
    folder: PathBuf,
    title: String,
    version: u64,
    excerpt: String,
    kinds: Vec<&'static str>,
}

impl Proposal {
    fn body(&self, kind: &str) -> serde_json::Value {
        json!({"base":self.version,"line":self.line,"kind":kind,"title":self.title,"revision":null})
    }

    fn check(
        mut self,
        api: &Api,
        p: &Profile,
        confirm: Option<&str>,
    ) -> StorageResult<Option<Self>> {
        let invalid = || io::Error::other("Marker unavailable");
        let user = p.workspace.user_id.ok_or_else(invalid)?;
        let wid = p.workspace.id;
        if !api.workspaces()?.iter().any(|w| {
            w.id == wid && w.user_id == Some(user) && !w.departed_campaigns.contains(&p.campaign)
        }) {
            return Err(invalid().into());
        }
        let path = format!(
            "workspaces/{wid}/sessions/{}/{}/annotations",
            p.campaign, self.session
        );
        let inventory: Inventory = api.get(&path)?;
        let kinds = inventory.available(self.line, self.point.action);
        if !inventory.reviewers.contains_key(&user)
            || kinds.is_empty()
            || p.marker_version(self.session)? != inventory.version
            || Point::load(&self.folder, self.session)?.get(self.index) != Some(&self.point)
            || session_revision(&self.folder, self.session)? != self.revision
        {
            return Err(invalid().into());
        }
        if let Some(kind) = confirm {
            if self.version != inventory.version
                || !self.kinds.contains(&kind)
                || !kinds.contains(&kind)
            {
                return Err(invalid().into());
            }
            // Null revision means insert-only. A concurrent assignment or
            // resolution wins the unique key and must never be retried.
            let receipt: serde_json::Value = api.put_json(&path, &self.body(kind))?;
            if !receipt["revision"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .is_some_and(|id| !id.is_nil())
            {
                return Err(invalid().into());
            }
            return Ok(None);
        }
        let transcript = Library {
            folder: self.folder.clone(),
        }
        .session_snapshot(self.session, &self.revision)?;
        let row = transcript.lookup(self.line).ok_or_else(invalid)?;
        if row.session != self.session
            || row.text.trim().is_empty()
            || session_revision(&self.folder, self.session)? != self.revision
        {
            return Err(invalid().into());
        }
        self.excerpt = format!(
            "{} · {}",
            row.speaker,
            row.text.chars().take(300).collect::<String>()
        );
        self.version = inventory.version;
        self.kinds = kinds;
        Ok(Some(self))
    }
}

impl Desktop {
    pub(super) fn quick_sharing(&self, id: Uuid, points: &[Point]) -> Sharing {
        if !points.is_empty()
            && self.session == Some(id)
            && self.live.is_none()
            && let Some((_, _, generation)) = self.marker_destination(id)
            && let Some(data) = &self.transcript
            && let Some(revision) = data.revisions.get(&id)
            && data
                .sessions
                .iter()
                .any(|s| s.id == id && !s.read_only && s.merged_name.is_none())
        {
            return Sharing {
                anchors: anchors(points, id, data.headers(), &data.binned),
                revision: revision.clone(),
                generation: Some(generation),
                state: State::List,
            };
        }
        Sharing::default()
    }

    pub(super) fn can_review_markers(&self, id: Uuid, share: &Sharing) -> bool {
        self.live.is_none()
            && self.session == Some(id)
            && self.archive_load.is_none()
            && self.transcript.as_ref().and_then(|t| t.revisions.get(&id)) == Some(&share.revision)
            && share.generation.as_ref().is_some_and(|token| {
                self.marker_destination(id)
                    .is_some_and(|(_, _, current)| Arc::ptr_eq(token, &current))
            })
    }

    pub(super) fn check_quick_marker(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Dialog::Quick {
            folder,
            session,
            points,
            sharing,
        }) = &self.dialog
        else {
            return;
        };
        let Some(&point) = points.get(index) else {
            return;
        };
        let Some(&Some(line)) = sharing.anchors.get(index) else {
            return;
        };
        if !matches!(sharing.state, State::List) {
            return;
        }
        let proposal = Proposal {
            review_id: Uuid::new_v4(),
            session: *session,
            line,
            point,
            index,
            revision: sharing.revision.clone(),
            folder: folder.clone(),
            title: format!("{} · {}", point.action.title(), point.time()),
            version: 0,
            excerpt: String::new(),
            kinds: vec![],
        };
        self.run_marker(proposal, None, cx);
    }

    fn run_marker(
        &mut self,
        proposal: Proposal,
        confirm: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Quick {
            session,
            sharing,
            folder,
            ..
        }) = &self.dialog
        else {
            return;
        };
        if *session != proposal.session
            || *folder != proposal.folder
            || !self.library().is_some_and(|l| l.folder == proposal.folder)
            || !self.can_review_markers(*session, sharing)
        {
            self.error =
                Some(tr("The campaign or session changed. Choose the session again.").into());
            cx.notify();
            return;
        }
        let Some((profile, api, _)) = self.marker_destination(*session) else {
            return;
        };
        let profile = profile.clone();
        let ticket = Uuid::new_v4();
        let Some(Dialog::Quick { sharing, .. }) = &mut self.dialog else {
            return;
        };
        sharing.state = State::Checking(ticket);
        cx.notify();
        let task = self
            .runtime
            .spawn_blocking(move || proposal.check(&api, &profile, confirm).map_err(|_| ()));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(Dialog::Quick { sharing, .. }) = &mut app.dialog
                    && matches!(sharing.state,State::Checking(id) if id==ticket)
                {
                    sharing.state = match result {
                        Ok(Ok(Some(proposal))) => State::Review(Box::new(proposal)),
                        Ok(Ok(None)) => State::Finished(true),
                        _ => State::Finished(false),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn marker_review(&self, sharing: &Sharing, cx: &Context<Self>) -> Option<Div> {
        let mut panel = div().flex().flex_col().gap_2();
        match &sharing.state {
            State::List => return None,
            State::Checking(_) => return Some(panel.child(label(tr("Working…")))),
            State::Finished(success) => {
                panel = panel.child(
                    label(if *success {
                        tr("Marker shared")
                    } else {
                        tr("Check sync, access and existing markers before trying again.")
                    })
                    .whitespace_normal(),
                )
            }
            State::Review(review) => {
                if self.can_review_markers(review.session, sharing)
                    && let Some(profile) = self.document_profile()
                {
                    let campaign = self.campaigns.iter().find(|c| c.id == profile.campaign)?;
                    let session = self
                        .transcript
                        .as_ref()?
                        .sessions
                        .iter()
                        .find(|s| s.id == review.session)?;
                    panel = panel
                        .child(
                            label(format!("{} · {}", profile.url, profile.workspace.name))
                                .whitespace_normal(),
                        )
                        .child(
                            label(format!(
                                "{} · {} · v{}",
                                campaign.name,
                                session.label(),
                                review.version
                            ))
                            .whitespace_normal(),
                        )
                        .child(label(review.excerpt.clone()).whitespace_normal())
                        .child(heading(review.title.clone()))
                        .child(
                            label(tr(
                                "Everyone with access to this session can see this marker.",
                            ))
                            .whitespace_normal(),
                        );
                    let review_id = review.review_id;
                    for &kind in &review.kinds {
                        let name = match kind {
                            "chapter" => tr("Chapter"),
                            "scene" => tr("Scene"),
                            _ => tr("Review flag"),
                        };
                        panel = panel.child(
                            button(kind, format!("{} · {name}", tr("Confirm"))).on_click(
                                cx.listener(move |app, _, _, cx| {
                                    if let Some(Dialog::Quick { sharing, .. }) = &app.dialog
                                        && let State::Review(proposal) = &sharing.state
                                        && proposal.review_id == review_id
                                        && proposal.kinds.contains(&kind)
                                    {
                                        app.run_marker((**proposal).clone(), Some(kind), cx);
                                    }
                                }),
                            ),
                        );
                    }
                } else {
                    panel = panel.child(label(tr(
                        "The campaign or session changed. Choose the session again.",
                    )));
                }
            }
        }
        Some(
            panel.child(button("marker-back", tr("Back")).on_click(cx.listener(
                |app, _, _, cx| {
                    if let Some(Dialog::Quick { sharing, .. }) = &mut app.dialog {
                        sharing.state = State::List;
                        cx.notify();
                    }
                },
            ))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speech(session: Uuid, offset: f64) -> EntryHeader {
        EntryHeader {
            id: Uuid::new_v4(),
            session,
            session_start: 0.,
            time: offset,
            panel: 0,
            foundry: false,
            discord: false,
            origin_line_id: None,
            absorbed_ids: vec![],
            duration_ms: Some(1000),
            recording_offset: Some(offset),
            audio_session_id: None,
        }
    }

    #[test]
    fn only_one_exact_interval_on_the_original_recording_can_be_shared() {
        let session = Uuid::new_v4();
        let a = speech(session, 1.);
        let b = speech(session, 1.5);
        let mut merged = speech(session, 3.);
        merged.absorbed_ids.push(Uuid::new_v4());
        let mut no_clock = speech(session, 4.);
        no_clock.recording_offset = None;
        let mut other = speech(session, 5.);
        other.audio_session_id = Some(Uuid::new_v4());
        let mut event = speech(session, 6.);
        event.foundry = true;
        let hidden = speech(session, 7.);
        let bin = BTreeSet::from([hidden.id]);
        let marks = [
            999, 1000, 1100, 1500, 2000, 2500, 3010, 4010, 5010, 6010, 7010,
        ];
        let mut points = marks.map(|recording_offset_ms| Point {
            recording_offset_ms,
            action: Action::Review,
        });
        points[2].action = Action::Highlight;
        let expected = [
            None,
            Some(a.id),
            None,
            None,
            Some(b.id),
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let rows = [a, b, merged, no_clock, other, event, hidden];
        assert_eq!(anchors(&points, session, rows.into_iter(), &bin), expected);
    }

    #[test]
    fn a_quick_marker_never_updates_or_reopens_an_existing_annotation() -> StorageResult<()> {
        let line = Uuid::new_v4();
        let current: Inventory = serde_json::from_value(json!({
            "version":3,"reviewers":{},
            "annotations":[
                {"line":line,"kind":"flag","assignee":Uuid::new_v4(),"resolved":true},
                {"line":line,"kind":"scene"},
                {"line":Uuid::new_v4(),"kind":"chapter"}
            ]
        }))?;
        assert!(current.available(line, Action::Review).is_empty());
        assert!(current.available(line, Action::Highlight).is_empty());
        assert_eq!(current.available(line, Action::Scene), ["chapter"]);
        let review = Proposal {
            review_id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            line,
            point: Point {
                recording_offset_ms: 1000,
                action: Action::Scene,
            },
            index: 0,
            revision: "local".into(),
            folder: PathBuf::from("private"),
            title: "Scene · 00:00:01".into(),
            version: 3,
            excerpt: "private".into(),
            kinds: vec!["chapter"],
        };
        assert_eq!(
            review.body("chapter"),
            json!({"base":3,"line":line,"kind":"chapter","title":"Scene · 00:00:01","revision":null})
        );
        Ok(())
    }
}
