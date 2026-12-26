//! A point-in-time report over the selected session's saved, visible entries.
use super::*;
use quill_core::assistant::{SessionStatistics, Speech, session_statistics};

const PAGE: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Speakers,
    Actors,
    Turns,
    Dice,
}

pub(super) struct View {
    request: Uuid,
    report: Option<SessionStatistics>,
    group: Group,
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
            group: Group::Speakers,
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
    clock(speech.attributed_ms)
}

fn clock(ms: u64) -> String {
    let seconds = ms / 1000 + u64::from(ms % 1000 >= 500);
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
        .children(values.into_iter().enumerate().map(|(column, v)| {
            let width = [72., 90., 120., 136.][column];
            label(v).w(px(width)).text_right().whitespace_normal()
        }))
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

fn dice_row(name: &str, faces: &[usize; 20]) -> Div {
    let total = faces.iter().sum::<usize>();
    let sum = faces
        .iter()
        .enumerate()
        .map(|(index, n)| (index + 1) * n)
        .sum::<usize>();
    line(
        name,
        [
            total.to_string(),
            format!("{:.2}", sum as f64 / total.max(1) as f64),
            faces[0].to_string(),
            faces[19].to_string(),
        ],
    )
}

impl View {
    pub(super) fn render(&self, cx: &Context<Desktop>) -> Div {
        let Some(report) = &self.report else {
            return div().child(tr("Loading…"));
        };
        let mut bar = div().flex().items_center().gap_2().flex_wrap();
        for (group, title) in [
            (Group::Speakers, tr("Speakers")),
            (Group::Actors, tr("Actors")),
            (Group::Turns, tr("Turn timing")),
            (Group::Dice, tr("D20 rolls")),
        ] {
            if group == Group::Dice && report.d20_faces.is_empty() {
                continue;
            }
            bar = bar.child(
                button(("stats-person", group as usize), title)
                    .when(self.group == group, |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(Dialog::Statistics(state)) = &mut app.dialog {
                            state.group = group;
                            state.page = 0;
                            cx.notify();
                        }
                    })),
            );
        }
        let mut people: Vec<_> = if self.group == Group::Actors {
            &report.actors
        } else {
            &report.speakers
        }
        .iter()
        .collect();
        people.sort_by_key(|(_, s)| std::cmp::Reverse(s.words));
        let pages = if self.group == Group::Dice {
            report.d20_faces.len()
        } else if self.group == Group::Turns {
            report.turns.len()
        } else {
            people.len()
        }
        .div_ceil(PAGE);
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
            .child(bar);
        if self.group == Group::Turns {
            let mut rows = report.turns.iter().collect::<Vec<_>>();
            rows.sort_by_key(|(_, stats)| std::cmp::Reverse(stats.duration_ms));
            if rows.is_empty() {
                form = form
                    .child(label(tr("No named turns with recording times.")).whitespace_normal());
            } else {
                form = form.child(line(
                    "",
                    [
                        tr("Turns"),
                        tr("Speech time"),
                        tr("Starts during speech"),
                        tr("Possible cut-ins"),
                    ]
                    .map(str::to_owned),
                ));
                for (name, counts) in rows.into_iter().skip(self.page * PAGE).take(PAGE) {
                    form = form.child(line(
                        name,
                        [
                            counts.turns.to_string(),
                            clock(counts.duration_ms),
                            counts.crossings.to_string(),
                            counts.possible_interruptions.to_string(),
                        ],
                    ));
                }
            }
            let missing = format!(
                "{} · {}   {} · {}",
                tr("Unidentified entries"),
                report.unidentified,
                tr("Missing recording times"),
                report.no_clock
            );
            return form.child(label(missing).whitespace_normal())
                .child(label(tr("A possible cut-in starts at least 250 ms after another speaker, overlaps for 250 ms or more and continues at least 250 ms after they stop. Timing alone cannot establish intent.")).whitespace_normal());
        }
        if self.group == Group::Dice {
            let mut combined = [0; 20];
            for faces in report.d20_faces.values() {
                for (sum, n) in combined.iter_mut().zip(faces) {
                    *sum += n;
                }
            }
            return form
                .child(line("Foundry VTT",[tr("Kept dice"),tr("Mean"),tr("Natural 1"),tr("Natural 20")].map(str::to_owned)))
                .child(dice_row(tr("All rolls"), &combined).text_color(color(ACCENT)).font_weight(gpui::FontWeight::BOLD))
                .children(report.d20_faces.iter().skip(self.page*PAGE).take(PAGE).map(|(user,faces)| dice_row(user,faces)))
                .child(label(tr("Only recorded, kept d20 faces count. Modifiers are excluded. Matching Foundry display names are combined.")).whitespace_normal());
        }
        form = form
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
