use super::*;
use quill_core::health::Incident;

impl Desktop {
    pub(super) fn open_health(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(library) = self.library() else {
            return;
        };
        if let Some(incidents) =
            self.result(Incident::load(&archive::package(&library.folder, id)), cx)
        {
            self.dialog = Some(Dialog::Health { id, incidents });
        }
        cx.notify();
    }

    pub(super) fn play_marker(&mut self, id: Uuid, offset: f64, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        if self.live.as_ref().is_some_and(|l| l.id == id) {
            return;
        }
        let Some(recording) = self.result(library.recording(id, false), cx) else {
            return;
        };
        if let Some((path, _)) = recording {
            self.dialog = None;
            self.pause_playback();
            self.set_recording(id, path, cx);
            self.seek_recording(offset - 1.);
            self.toggle_playback(cx);
        } else {
            self.error = Some(tr("No recording available for this session.").into());
            cx.notify();
        }
    }

    pub(super) fn health_report(
        &self,
        id: Uuid,
        incidents: &[Incident],
        cx: &Context<Self>,
    ) -> Div {
        let live = self.live.as_ref().is_some_and(|l| l.id == id);
        let guidance = label(tr(
            "Possible gaps include noise mistaken for speech. Play a saved recording just before a marker to check it.",
        ));
        let markers = incidents.iter().enumerate().map(|(index, issue)| {
            let at = issue.offset;
            let time = format!("{:02}:{:02}", at as u64 / 60, at as u64 % 60);
            let row = div().flex().gap_2().items_center().flex_none();
            let row = if live {
                row.child(label(time))
            } else {
                let marker = button(
                    SharedString::from(format!("marker-{index}")),
                    format!("▶  {time}"),
                );
                row.child(
                    marker.on_click(cx.listener(move |v, _, _, cx| v.play_marker(id, at, cx))),
                )
            };
            row.child(
                div()
                    .flex_1()
                    .child(tr(&issue.reason).to_owned())
                    .whitespace_normal(),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(guidance.whitespace_normal())
            .when(incidents.is_empty(), |form| {
                form.child(label(tr("No incidents recorded for this session.")))
            })
            .children(markers)
    }
}
