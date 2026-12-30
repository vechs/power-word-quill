//! User bookmarks are on the compacted audio clock. They deliberately have
//! no dependency on OCR, a particular transcript row or a completed decode.
use super::*;
mod sharing;
use serde::{Deserialize, Serialize};
pub(super) use sharing::Sharing;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action {
    Scene,
    Highlight,
    Review,
    #[serde(skip)]
    Actor,
    #[serde(skip)]
    ClearActor,
    #[serde(skip)]
    Pause,
    #[serde(skip)]
    Resume,
}

impl Action {
    pub(super) fn title(self) -> &'static str {
        tr(match self {
            Self::Scene => "Mark scene",
            Self::Highlight => "Highlight",
            Self::Review => "Review later",
            Self::Actor => "Next GM actor",
            Self::ClearActor => "Clear GM actor",
            Self::Pause => "Pause",
            Self::Resume => "Resume",
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Point {
    action: Action,
    recording_offset_ms: u64,
}

fn path(folder: &std::path::Path, session: Uuid) -> PathBuf {
    archive::package(folder, session).join("quick-markers.jsonl")
}

impl Point {
    fn save(&self, folder: &std::path::Path, session: Uuid) -> StorageResult<()> {
        let _edit = archive::session_edit(folder, session)?;
        let path = path(folder, session);
        if path.is_symlink() || !archive::package(folder, session).is_dir() {
            return Err(io::Error::other(tr("This session is no longer available.")).into());
        }
        let mut bytes = serde_json::to_vec(self)?;
        bytes.push(b'\n');
        archive::append(&path, &bytes, true)
    }

    fn load(folder: &std::path::Path, session: Uuid) -> StorageResult<Vec<Self>> {
        let mut points = Vec::new();
        for line in archive::read_complete_lines(&path(folder, session))? {
            points.push(serde_json::from_str::<Self>(&line)?);
        }
        points.sort_by_key(|p| p.recording_offset_ms);
        Ok(points)
    }

    fn time(&self) -> String {
        let t = self.recording_offset_ms / 1000;
        format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    }
}

impl Desktop {
    pub(super) fn capture_action(&mut self, id: Uuid, action: Action, cx: &mut Context<Self>) {
        let Some(live) = self
            .live
            .as_mut()
            .filter(|l| l.started && !l.stopping && id == l.id)
        else {
            return;
        };
        let now = Instant::now();
        match action {
            Action::Pause | Action::Resume => {
                let pause = action == Action::Pause;
                if live.control.paused != pause {
                    live.control.toggle_pause(now);
                    live.foundry.pause(pause, now);
                    live.timer.pause(pause, now);
                    self.mic_voice = None;
                }
            }
            Action::ClearActor => self.set_gm_actor(id, None),
            Action::Actor => {
                let Some(gm) = &live.gm_actor else { return };
                let current = gm.current().map(str::to_owned);
                let options = self.gm_options(id);
                let next = current
                    .and_then(|name| options.iter().position(|v| *v == name))
                    .map_or(0, |i| i + 1);
                self.set_gm_actor(id, options.get(next).cloned());
            }
            _ if live.control.paused => self.inform(tr("Recording paused"), cx),
            _ => {
                let point = Point {
                    action,
                    recording_offset_ms: live.timer.elapsed(now).as_millis() as u64,
                };
                if let Err(error) = point.save(&live.library.folder, id) {
                    self.error = Some(i18n::diagnostic(&error.to_string()));
                } else {
                    self.inform(format!("{} · {}", action.title(), point.time()), cx);
                    if let Some(Dialog::Quick {
                        session, points, ..
                    }) = &mut self.dialog
                        && *session == id
                    {
                        points.push(point);
                    }
                }
            }
        }
        cx.notify();
    }

    pub(super) fn quick_choices(&self, id: Uuid) -> Vec<pickers::Choice> {
        let mut choices = Vec::new();
        if let Some(live) = self
            .live
            .as_ref()
            .filter(|l| l.id == id && l.started && !l.stopping)
        {
            if !live.control.paused {
                for action in [Action::Scene, Action::Highlight, Action::Review] {
                    choices.push(pickers::Choice::new(action.title(), move |v, _, cx| {
                        v.capture_action(id, action, cx)
                    }));
                }
            }
            if live.gm_actor.is_some() {
                choices.push(pickers::Choice::new(
                    Action::Actor.title(),
                    move |v, _, cx| v.capture_action(id, Action::Actor, cx),
                ));
            }
        }
        choices.push(pickers::Choice::new(
            tr("Quick markers"),
            move |v, _, cx| v.open_quick(id, cx),
        ));
        choices
    }

    pub(super) fn open_quick(&mut self, session: Uuid, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        if let Some(points) = self.result(Point::load(&library.folder, session), cx) {
            self.dialog = Some(Dialog::Quick {
                sharing: self.quick_sharing(session, &points),
                folder: library.folder,
                session,
                points,
            });
            cx.notify();
        }
    }

    pub(super) fn quick_list(
        &self,
        folder: &std::path::Path,
        id: Uuid,
        points: &[Point],
        sharing: &Sharing,
        cx: &Context<Self>,
    ) -> Div {
        let live = self.live.as_ref().is_some_and(|l| l.id == id);
        let valid = self.library().is_some_and(|l| l.folder == folder);
        if let Some(review) = self.marker_review(sharing, cx) {
            return review;
        }
        let can_share = valid && !live && self.can_review_markers(id, sharing);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(points.is_empty(), |d| {
                d.child(label(tr("No quick markers yet.")))
            })
            .children(points.iter().enumerate().map(|(i, point)| {
                let at = point.recording_offset_ms as f64 / 1000.;
                let row = div().flex().items_center().gap_2();
                let row = if live || !valid {
                    row.child(label(point.time()))
                } else {
                    let scope = folder.to_owned();
                    row.child(
                        button(("play-quick", i), format!("▶  {}", point.time())).on_click(
                            cx.listener(move |v, _, _, cx| {
                                if v.library().is_some_and(|l| l.folder == scope) {
                                    v.play_marker(id, at, cx);
                                }
                            }),
                        ),
                    )
                };
                row.child(point.action.title())
                    .when(can_share && sharing.has_anchor(i), |row| {
                        row.child(
                            tool_button(
                                ("share-quick", i),
                                "cloud-upload.svg",
                                tr("Review marker for sharing"),
                            )
                            .on_click(
                                cx.listener(move |app, _, _, cx| app.check_quick_marker(i, cx)),
                            ),
                        )
                    })
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_before_first_line_exclude_pauses_and_are_local() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let session = Uuid::new_v4();
        let package = archive::package(root.path(), session);
        std::fs::create_dir_all(&package)?;
        let mut timer = shell::Timer::default();
        let now = Instant::now();
        timer.start(now, false);
        timer.pause(true, now + Duration::from_secs(2));
        timer.pause(false, now + Duration::from_secs(10));
        let point = Point {
            action: Action::Review,
            recording_offset_ms: timer
                .elapsed(now + Duration::from_millis(11234))
                .as_millis() as u64,
        };
        point.save(root.path(), session)?;
        assert_eq!(
            Point::load(root.path(), session)?[0].recording_offset_ms,
            3234
        );
        assert!(!package.join("feed-journal.jsonl").exists());
        archive::set_session_locked(root.path(), session, true)?;
        assert!(point.save(root.path(), session).is_err());
        Ok(())
    }
}
