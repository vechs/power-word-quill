//! A point-in-time report over the selected session's saved, visible entries.
use super::*;
use quill_core::assistant::{SessionStatistics, Speech, session_statistics};

const PAGE: usize = 20;

pub(super) struct View {
    request: Uuid,
    report: Option<SessionStatistics>,
    actors: bool,
    page: usize,
}

impl Desktop {
    pub(super) fn open_statistics(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.menu = None;
        let (Some(campaign), Some(library)) = (self.active, self.library()) else {
            return;
        };
        if self.session != Some(id) {
            return;
        }
        let request = Uuid::new_v4();
        self.dialog = Some(Dialog::Statistics(Box::new(View {
            request,
            report: None,
            actors: false,
            page: 0,
        })));
        let folder = library.folder;
        let source = folder.clone();
        let task = self
            .runtime
            .spawn_blocking(move || session_statistics(&source, id).ok());
        cx.spawn(async move |this, cx| {
            let result = task.await.ok().flatten();
            let _ = this.update(cx, |app, cx| {
                if !matches!(&app.dialog, Some(Dialog::Statistics(view)) if view.request == request)
                {
                    return;
                }
                if app.active != Some(campaign)
                    || app.session != Some(id)
                    || app.library().is_none_or(|lib| lib.folder != folder)
                {
                    app.dialog = None;
                } else if let Some(report) = result {
                    if let Some(Dialog::Statistics(view)) = &mut app.dialog {
                        view.report = Some(report);
                    }
                } else {
                    app.dialog = None;
                    app.error = Some(tr("Could not read session statistics.").into());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn duration(speech: &Speech) -> String {
    if speech.timed_entries == 0 {
        return "—".into();
    }
    let seconds = (speech.attributed_ms / 1000) + u64::from(speech.attributed_ms % 1000 >= 500);
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn line(name: &str, values: [String; 4]) -> Div {
    div()
        .flex()
        .gap_2()
        .items_center()
        .flex_none()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .child(name.to_owned()),
        )
        .children(
            values
                .into_iter()
                .map(|v| label(v).w(px(86.)).text_right().whitespace_normal()),
        )
}

fn counts(name: &str, s: &Speech) -> Div {
    line(
        name,
        [
            s.words.to_string(),
            s.entries.to_string(),
            duration(s),
            s.overlap_entries.to_string(),
        ],
    )
}

impl View {
    pub(super) fn render(&self, cx: &Context<Desktop>) -> Div {
        let Some(report) = &self.report else {
            return div().child(tr("Loading…"));
        };
        let mut bar = div().flex().items_center().gap_2().flex_wrap();
        for (actors, title) in [(false, tr("Speakers")), (true, tr("Actors"))] {
            bar = bar.child(
                button(("stats-person", usize::from(actors)), title)
                    .when(self.actors == actors, |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(Dialog::Statistics(state)) = &mut app.dialog {
                            state.actors = actors;
                            state.page = 0;
                            cx.notify();
                        }
                    })),
            );
        }
        let mut people: Vec<_> = if self.actors {
            &report.actors
        } else {
            &report.speakers
        }
        .iter()
        .collect();
        people.sort_by_key(|(_, s)| std::cmp::Reverse(s.words));
        let pages = people.len().div_ceil(PAGE);
        if pages > 1 {
            bar = bar
                .child(div().flex_1())
                .child(label(format!("{} / {pages}", self.page + 1)));
            for (back, next) in [
                (true, self.page.checked_sub(1)),
                (false, (self.page + 1 < pages).then_some(self.page + 1)),
            ] {
                if let Some(page) = next {
                    bar = bar.child(
                        button(
                            ("stats-page", page),
                            if back { tr("Previous") } else { tr("Next") },
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(Dialog::Statistics(state)) = &mut app.dialog {
                                state.page = page;
                                cx.notify();
                            }
                        })),
                    );
                }
            }
        }
        let mut form = div()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(ui_px(13.))
            .child(bar)
            .child(line(
                "",
                [tr("Words"), tr("Entries"), tr("Speech time"), tr("Overlap")].map(str::to_owned),
            ))
            .child(
                counts(tr("All speech"), &report.speech)
                    .text_color(color(ACCENT))
                    .font_weight(gpui::FontWeight::BOLD),
            );
        for (name, info) in people.into_iter().skip(self.page * PAGE).take(PAGE) {
            let proportion = info.words as f32 / report.speech.words.max(1) as f32;
            form = form.child(counts(name, info)).child(
                div().h(px(3.)).bg(color(BORDER)).child(
                    div()
                        .h_full()
                        .w(gpui::relative(proportion))
                        .bg(color(ACCENT)),
                ),
            );
        }
        let mut breakdown = div().flex().gap_2().flex_wrap();
        for tag in quill_core::classification::TAGS {
            if let Some(n) = report.tags.get(tag) {
                breakdown = breakdown.child(
                    card()
                        .px_2()
                        .py_1()
                        .child(format!("{} · {n}", tags::name(tag))),
                );
            }
        }
        form = form.child(breakdown);
        if !report.foundry.is_empty() {
            let mut events = div().flex().gap_2().flex_wrap().child(label("Foundry VTT"));
            for (kind, n) in &report.foundry {
                let title = match kind.as_str() {
                    "encounter_start" => tr("Encounter start"),
                    "encounter_end" => tr("Encounter end"),
                    _ => foundry::event_label(kind),
                };
                events = events.child(label(format!("{title} · {n}")));
            }
            form = form.child(events);
        }
        form.child(label(format!("{} · {} / {}", tr("Timed entries"), report.speech.timed_entries, report.speech.entries)))
            .child(label(tr("Saved speech only. Times can overlap. Multiple speaker labels suggest overlap, not necessarily interruption.")).whitespace_normal())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn untimed_is_distinct_from_zero_and_hours_do_not_wrap() {
        let mut s = Speech::default();
        assert_eq!(duration(&s), "—");
        s.timed_entries = 1;
        assert_eq!(duration(&s), "0:00:00");
        s.attributed_ms = 90_061_600;
        assert_eq!(duration(&s), "25:01:02");
    }
}
