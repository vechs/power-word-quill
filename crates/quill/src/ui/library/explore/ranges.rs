//! Display a single chronological scale per page, independent of list order.
use super::*;
use chrono::NaiveDateTime;

pub(super) struct Scale {
    first: NaiveDateTime,
    last: NaiveDateTime,
}

impl Moment {
    pub(super) fn times(&self, start: NaiveTime) -> String {
        if let Some(&(last, _, _)) = self.anchors.last()
            && last > start
        {
            return format!("{start} – {last}");
        }
        start.to_string()
    }
    pub(super) fn dates(&self) -> Option<(NaiveDateTime, NaiveDateTime)> {
        let day = self.day?;
        let first = day.and_time(self.time.unwrap_or_default());
        let last = match self.time {
            Some(t) => day.and_time(self.anchors.last().map_or(t, |v| v.0)),
            None => self.end.unwrap_or(day).and_hms_opt(23, 59, 59)?,
        };
        Some((first, last))
    }
    fn title(&self) -> String {
        let Some(day) = self.day else {
            return tr("Undated").into();
        };
        if let Some(end) = self.end {
            return format!("{day} – {end}");
        }
        if let Some(time) = self.time {
            return format!("{day} · {}", self.times(time));
        }
        day.to_string()
    }
}

impl Scale {
    pub(super) fn new(
        events: &[(Moment, &Material)],
        window: Option<(NaiveDate, NaiveDate)>,
    ) -> Option<Self> {
        let mut dates = events.iter().filter_map(|(m, _)| m.dates());
        let (first, last) = dates.next()?;
        let (mut first, mut last) =
            dates.fold((first, last), |(a, b), (x, y)| (a.min(x), b.max(y)));
        if let Some((start, end)) = window {
            first = first.max(start.and_time(NaiveTime::default()));
            last = last.min(end.and_hms_opt(23, 59, 59)?);
        }
        (first <= last).then_some(Self { first, last })
    }
    fn position(&self, date: NaiveDateTime) -> f32 {
        if self.first == self.last {
            return 0.5;
        }
        let offset = (date - self.first).num_seconds();
        (offset as f32 / (self.last - self.first).num_seconds() as f32).clamp(0., 1.)
    }
    pub(super) fn heading(&self) -> Div {
        let format = if self.first.date() == self.last.date() {
            "%H:%M:%S"
        } else {
            "%Y-%m-%d"
        };
        view::row()
            .flex_none()
            .justify_between()
            .mb_2()
            .child(label(self.first.format(format).to_string()))
            .child(label(self.last.format(format).to_string()))
    }
    pub(super) fn row(
        &self,
        index: usize,
        item: &Material,
        moment: &Moment,
        selected: bool,
    ) -> Stateful<Div> {
        let tint = rgb(collection_color(item));
        let date = moment.title();
        let mut row = control(("timeline-bars", index))
            .flex_none()
            .mb_1()
            .p_2()
            .aria_label(format!("{} · {date} · {}", item.title, moment.label))
            .aria_selected(selected)
            .when(selected, |s| {
                s.bg(color(SELECTED)).border_1().border_color(tint)
            })
            .child(
                view::row()
                    .child(heading(item.title.clone()).min_w_0().flex_1().truncate())
                    .child(label(date)),
            );
        if let Some((a, b)) = moment.dates() {
            let first = self.position(a);
            let last = self.position(b);
            let rail = div()
                .mt_1()
                .relative()
                .h(px(10.))
                .rounded_full()
                .bg(color(BACKGROUND))
                .child(
                    div()
                        .absolute()
                        .left(gpui::relative(first))
                        .w(gpui::relative(last - first))
                        .min_w(px(5.))
                        .h_full()
                        .rounded_full()
                        .bg(tint)
                        .when(!moment.anchors.is_empty(), |d| d.opacity(0.45)),
                )
                .children(moment.anchors.iter().map(|(t, _, _)| {
                    let pos = self.position(a.date().and_time(*t));
                    div()
                        .absolute()
                        .left(gpui::relative(pos))
                        .ml(px(-2.))
                        .w(px(5.))
                        .h_full()
                        .rounded_full()
                        .bg(tint)
                }));
            row = row.child(rail);
        }
        row
    }
}

impl Desktop {
    pub(super) fn citation_time(&self, session: Uuid, id: Uuid) -> Option<f64> {
        let data = self.transcript.as_ref()?;
        let header = data.header(*self.timeline.by_id.get(&id)?)?;
        (session == header.session
            && header.id == id
            && !data.binned.contains(&id)
            && header.time.is_finite())
        .then_some(header.time)
    }
    pub(super) fn recording_links(&self, moment: &Moment, cx: &Context<Self>) -> Div {
        let campaign = self.materials.campaign;
        view::row().child(label(tr("Source transcript"))).children(
            moment
                .anchors
                .iter()
                .enumerate()
                .map(|(i, &(time, session, id))| {
                    button(("cited-passage", i), time.to_string()).on_click(cx.listener(
                        move |app, _, _, cx| {
                            if app.materials.campaign == campaign
                                && app.citation_time(session, id).is_some()
                            {
                                app.jump_to_entry(id, cx);
                            } else {
                                app.inform(tr("Source unavailable"), cx);
                            }
                        },
                    ))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_story_bars_clip_without_changing_the_actual_date_range() {
        let mut record = Material::new(Kind::Knowledge, "Journey".into(), "Two weeks".into());
        record.event_date = Some("2024-02-24".into());
        record.event_end = Some("2024-03-08".into());
        let mut waypoint = record.clone();
        waypoint.event_date = Some("2024-02-29".into());
        waypoint.event_end = None;
        let records = [&record, &waypoint].map(|item| (Moment::new(item, None), item));
        let axis = Scale::new(
            &records,
            Some((
                "2024-02-01".parse().expect("start"),
                "2024-02-29".parse().expect("end"),
            )),
        )
        .expect("axis");
        let (start, end) = records[0].0.dates().expect("journey");
        assert_eq!(axis.position(start), 0.);
        assert_eq!(axis.position(end), 1.);
        assert_eq!(axis.last.date().to_string(), "2024-02-29");
        assert_eq!(records[0].0.title(), "2024-02-24 – 2024-03-08");
        let (first, last) = records[1].0.dates().expect("point");
        assert!((axis.position(first) - 5. / 6.).abs() < 0.001);
        assert_eq!(axis.position(last), 1.);
    }
    #[test]
    fn a_single_recording_point_is_centered_and_undated_entries_are_unplotted() {
        let item = Material::new(Kind::Knowledge, "Voyage".into(), "Clue".into());
        let mut m = Moment::new(&item, None);
        m.day = None;
        assert!(Scale::new(&[(m, &item)], None).is_none());
        let events = [(Moment::new(&item, Some(100.)), &item)];
        let axis = Scale::new(&events, None).expect("point");
        assert_eq!(axis.position(axis.first), 0.5);
    }
}
