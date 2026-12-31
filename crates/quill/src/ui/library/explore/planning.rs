//! Private campaign planning. The host supplies only the active private book.
use super::*;
use quill_core::intelligence::{Evidence, review};
use quill_design::{planning, tools::Tool};
use view::{chip, choice, row, stack};

#[derive(Default, Clone, Copy, PartialEq)]
enum Panel {
    Stats,
    Alerts,
    #[default]
    Plan,
    Recap,
    Assets,
}

#[derive(Default)]
pub(super) struct Desk {
    panel: Panel,
    reviewing: bool,
    plan: Option<Uuid>,
    scan: Option<Uuid>,
    stats: Option<planning::Statistics>,
    recordings: Vec<(Uuid, String)>,
    recording_scan: Option<Uuid>,
    alerts: alerts::State,
    asset: Option<Uuid>,
    generation: u64,
    approved: std::collections::HashSet<Uuid>,
}

fn plan(item: &Material) -> bool {
    item.author.is_none()
        && item.kind == Kind::Note
        && item.tags.iter().any(|tag| tag.eq_ignore_ascii_case("prep"))
}
fn asset(m: &Material) -> bool {
    m.has_image || !m.images.is_empty() || !m.local_files.is_empty()
}
fn card() -> Div {
    stack()
        .flex_none()
        .rounded_lg()
        .border_1()
        .border_color(color(BORDER))
        .p_4()
        .bg(color(SIDEBAR))
}

mod alerts;
impl Desktop {
    fn index_recordings(&mut self, cx: &Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let sessions: Vec<_> = self
            .transcript
            .iter()
            .flat_map(|t| t.sessions.iter())
            .map(|s| (s.id, s.label()))
            .collect();
        let desk = &mut self.materials.explore.desk;
        if desk.recording_scan.is_some() {
            return;
        }
        let token = Uuid::new_v4();
        desk.recording_scan = Some(token);
        let campaign = self.active;
        let work = self.runtime.spawn_blocking(move || {
            sessions
                .into_iter()
                .filter(|(id, _)| matches!(library.recording(*id, false), Ok(Some(_))))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |weak, cx| {
            let rows = work.await.unwrap_or_default();
            let _ = weak.update(cx, |v, cx| {
                let d = &mut v.materials.explore.desk;
                if campaign == v.active && d.recording_scan == Some(token) {
                    d.recordings = rows;
                    d.recording_scan = None;
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn refresh_statistics(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let campaign = self.active;
        let token = Uuid::new_v4();
        let desk = &mut self.materials.explore.desk;
        if desk.scan.is_some() {
            return;
        }
        desk.scan = Some(token);
        desk.stats = None;
        let job = self
            .runtime
            .spawn_blocking(move || library.campaign_statistics().ok());
        cx.spawn(async move |weak, cx| {
            let stats = job.await.ok().flatten();
            let _ = weak.update(cx, |v, cx| {
                let desk = &mut v.materials.explore.desk;
                if campaign == v.active && desk.scan == Some(token) {
                    desk.stats = stats;
                    desk.scan = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify()
    }

    fn start_plan(&mut self, cx: &mut Context<Self>) {
        let members = self
            .current_campaign()
            .into_iter()
            .flat_map(|c| c.channel_members.iter().map(String::as_str));
        let mut note = Material::new(
            Kind::Note,
            tr("Next session").into(),
            planning::draft(members),
        );
        note.tags.push("prep".into());
        self.plan_editor(note, cx);
    }

    fn plan_editor(&mut self, note: Material, cx: &mut Context<Self>) {
        if self.materials.edit.is_some()
            || self.materials.share.is_some()
            || self.materials.book.drafts[0].is_some()
        {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
            cx.notify();
            return;
        }
        self.open_notebook(cx);
        self.edit_material(note, cx);
    }

    fn check_plan(&mut self, id: Uuid, generation: u64, index: usize, cx: &mut Context<Self>) {
        let m = &mut self.materials;
        let Some(path) = &m.path else { return };
        let Some(mut note) = m.book.items.iter().find(|v| v.id == id && plan(v)).cloned() else {
            return;
        };
        if generation != m.book.generation() || m.book.drafts[0].is_some() || m.edit.is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
        } else if let Some(updated) = planning::toggle(&note.text, index) {
            note.text = updated;
            if m.book.save(path, note, 0).is_err() {
                self.error =
                    Some(tr("Could not save the draft. Check the campaign folder.").into());
            }
        }
        cx.notify();
    }

    fn reviewed_recap(&self) -> Option<(Vec<&Material>, quill_core::intelligence::Report)> {
        let book = &self.materials.book;
        let desk = &self.materials.explore.desk;
        if desk.generation != book.generation() {
            return None;
        }
        let mut docs: Vec<_> = book
            .items
            .iter()
            .filter(|m| m.kind == Kind::Knowledge && desk.approved.contains(&m.id))
            .collect();
        if docs.len() != desk.approved.len()
            || docs.is_empty()
            || docs.len() > planning::RECAP_LIMIT
        {
            return None;
        }
        docs.sort_by_key(|m| m.created);
        let ids: Vec<_> = docs.iter().map(|m| m.id.to_string()).collect();
        let aliases: Vec<Vec<_>> = docs
            .iter()
            .map(|m| m.profile.aliases.iter().map(String::as_str).collect())
            .collect();
        let entries: Vec<_> = docs
            .iter()
            .enumerate()
            .map(|(i, m)| Evidence {
                id: &ids[i],
                title: &m.title,
                text: &m.text,
                category: &m.category,
                status: Status::WIRE[m.status as usize],
                aliases: &aliases[i],
            })
            .collect();
        let report = review(&entries);
        Some((docs, report))
    }
    fn make_recap(&mut self, cx: &mut Context<Self>) {
        let Some((docs, report)) = self.reviewed_recap() else {
            return;
        };
        if report.recap.is_empty() {
            return;
        }
        let mut note = Material::new(Kind::Note, tr("Campaign recap").into(), String::new());
        for i in report.recap {
            let m = docs[i];
            note.text
                .push_str(&planning::account(&m.title, m.status.label(), &m.text));
            note.links.push(m.id);
        }
        note.tags.push("recap".into());
        self.plan_editor(note, cx);
    }

    pub(super) fn campaign_dashboard(&self, cx: &Context<Self>) -> AnyElement {
        let book = &self.materials.book;
        let generation = book.generation();
        let desk = &self.materials.explore.desk;
        let query = self.campaign_query(cx);
        let hits = |m: &&Material| {
            query.is_empty()
                || m.title.to_lowercase().contains(&query)
                || m.tags.iter().any(|s| s.to_lowercase().contains(&query))
        };
        let mut bar = row()
            .child(display_heading(tr("Prepare")))
            .child(div().flex_1());
        for (i, (panel, title)) in [
            (Panel::Plan, tr("Session plan")),
            (Panel::Recap, tr("Campaign recap")),
            (Panel::Assets, tr("Assets")),
            (Panel::Stats, tr("Statistics")),
            (Panel::Alerts, tr("Announcements")),
        ]
        .into_iter()
        .enumerate()
        {
            if panel == Panel::Alerts
                && !self.materials.server().is_some_and(Snapshot::gm)
                && !cfg!(pwq_knowledge_capture)
            {
                continue;
            }
            bar = bar.child(
                choice(("desk-panel", i), title, desk.panel == panel).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.materials.explore.desk.panel = panel;
                        v.materials.explore.desk.alerts = alerts::State::default();
                        if panel == Panel::Assets {
                            v.index_recordings(cx);
                        }
                        if panel == Panel::Stats {
                            v.refresh_statistics(cx);
                        }
                        if panel == Panel::Alerts {
                            v.load_announcements(cx);
                        }
                        cx.notify()
                    },
                )),
            );
        }
        let mut main = stack().flex_1().min_w_0().child(bar).child(divider());
        let mut aside = sidebar("desk-index".into()).child(heading(tr("Knowledge")));
        let mut attendance = (0, 0);
        let mut objectives = (0, 0);
        for m in book.items.iter().filter(|m| plan(m)).filter(hits) {
            for t in planning::tasks(&m.text) {
                let counter = if t.attendance {
                    &mut attendance
                } else {
                    &mut objectives
                };
                counter.0 += usize::from(t.checked);
                counter.1 += 1;
            }
        }
        for (name, number, icon) in [
            (
                tr("Objectives"),
                format!("{} / {}", objectives.0, objectives.1),
                "bookmark.svg",
            ),
            (
                tr("Attendance"),
                format!("{} / {}", attendance.0, attendance.1),
                "group.svg",
            ),
            (
                tr("Assets"),
                book.items
                    .iter()
                    .filter(|m| asset(m))
                    .filter(hits)
                    .count()
                    .to_string(),
                "book.svg",
            ),
            (
                tr("Confirmed"),
                book.items
                    .iter()
                    .filter(|m| m.kind == Kind::Knowledge && m.status == Status::Confirmed)
                    .filter(hits)
                    .count()
                    .to_string(),
                "knowledge.svg",
            ),
        ] {
            aside = aside.child(
                row()
                    .child(glyph(icon, 16., ACCENT))
                    .child(name)
                    .child(div().flex_1())
                    .child(chip(number)),
            );
        }
        aside = aside.child(divider());
        match desk.panel {
            Panel::Plan => {
                let mut plans: Vec<_> =
                    book.items.iter().filter(|m| plan(m)).filter(hits).collect();
                let now = jiff::Timestamp::now().as_second();
                plans.sort_by_cached_key(|m| planning::schedule_order(&m.text, now));
                let current = plans
                    .iter()
                    .find(|m| Some(m.id) == desk.plan)
                    .or_else(|| plans.first());
                aside = aside.child(heading(tr("Session plan"))).child(
                    named_tool("desk-new", Tool::NextSession)
                        .on_click(cx.listener(|v, _, _, cx| v.start_plan(cx))),
                );
                for (i, m) in plans.iter().enumerate() {
                    let id = m.id;
                    aside = aside.child(
                        choice(
                            ("desk-plan", i),
                            m.title.clone(),
                            current.is_some_and(|p| p.id == id),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.materials.explore.desk.plan = Some(id);
                            cx.notify()
                        })),
                    );
                }
                if let Some(m) = current {
                    let id = m.id;
                    main = main.child(
                        row()
                            .child(heading(m.title.clone()))
                            .child(div().flex_1())
                            .child(named_tool("desk-template", Tool::UseTemplate).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    let book = &v.materials.book;
                                    if book.generation() != generation {
                                        return;
                                    }
                                    let Some(source) =
                                        book.items.iter().find(|m| m.id == id && plan(m))
                                    else {
                                        return;
                                    };
                                    let mut next = Material::new(
                                        Kind::Note,
                                        tr("Next session").into(),
                                        planning::from_plan(&source.text),
                                    );
                                    next.tags.push("prep".into());
                                    v.plan_editor(next, cx);
                                }),
                            ))
                            .when(planning::reminder(&m.text).is_some(), |bar| {
                                let key = m.key();
                                bar.child(
                                    named_tool("desk-calendar", Tool::AddToCalendar).on_click(
                                        cx.listener(move |v, _, _, cx| {
                                            if v.materials.book.generation() != generation {
                                                return;
                                            }
                                            let now = jiff::Timestamp::now();
                                            let nonce = Uuid::new_v4().to_string();
                                            v.export_private_file(
                                                key,
                                                false,
                                                "ics",
                                                move |note| {
                                                    if !plan(note) {
                                                        return None;
                                                    }
                                                    planning::calendar_event(
                                                        &note.text, now, &nonce,
                                                    )
                                                },
                                                cx,
                                            );
                                        }),
                                    ),
                                )
                            })
                            .child(named_tool("desk-edit", Tool::Edit).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    if let Some(note) = v
                                        .materials
                                        .book
                                        .items
                                        .iter()
                                        .find(|m| m.id == id && plan(m))
                                        .cloned()
                                    {
                                        v.plan_editor(note, cx)
                                    }
                                },
                            ))),
                    );
                    if let Some((date, _)) = planning::schedule(&m.text) {
                        main = main.child(label(date.to_owned()).text_color(color(ACCENT)));
                    }
                    let tasks = planning::tasks(&m.text);
                    main = main.child(summary(planning::readiness(&m.text, &tasks, tr)));
                    for (roster, name) in [(false, tr("Objectives")), (true, tr("Attendance"))] {
                        let mut section =
                            card().child(row().child(heading(name)).child(div().flex_1()).child(
                                label(planning::progress(&tasks, roster)).text_color(color(ACCENT)),
                            ));
                        for (index, t) in tasks
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| t.attendance == roster)
                        {
                            section = section.child(
                                choice(
                                    ("desk-row", index),
                                    format!("{}   {}", if t.checked { "✓" } else { "□" }, t.label),
                                    t.checked,
                                )
                                .on_click(cx.listener(
                                    move |v, _, _, cx| v.check_plan(id, generation, index, cx),
                                )),
                            );
                        }
                        main = main.child(section);
                    }
                } else {
                    let (label, glyph) = Tool::NextSession.presentation();
                    main = main.child(
                        card()
                            .child(heading(tr("Session plan")))
                            .child(summary(
                                tr("Start a private plan with objectives and attendance.").into(),
                            ))
                            .child(
                                explore_action("desk-start", glyph.path(), tr(label))
                                    .on_click(cx.listener(|v, _, _, cx| v.start_plan(cx))),
                            ),
                    );
                }
            }
            Panel::Stats => {
                main = main.child(
                    row()
                        .child(heading(tr("Statistics")))
                        .child(div().flex_1())
                        .child(
                            refresh_button("refresh-stats")
                                .on_click(cx.listener(|v, _, _, cx| v.refresh_statistics(cx))),
                        ),
                );
                if let Some(stats) = desk.stats.as_ref() {
                    let mut speakers = card().child(heading(tr("Speaking time · lines")));
                    for (name, info) in stats.speakers() {
                        speakers = speakers.child(
                            row()
                                .child(name.to_owned())
                                .child(div().flex_1())
                                .child(chip(info)),
                        );
                    }
                    let mut actors = card().child(heading(tr("Actors · sessions")));
                    for (name, n) in stats.actors() {
                        actors = actors.child(
                            row()
                                .child(name.to_owned())
                                .child(div().flex_1())
                                .child(chip(n.to_string())),
                        );
                    }
                    main = main.child(speakers).child(actors);
                } else {
                    main = main.child(label(if desk.scan.is_some() {
                        tr("Loading…")
                    } else {
                        tr("Unavailable")
                    }));
                }
            }
            Panel::Alerts => {
                main = main.child(self.announcements(cx));
            }
            Panel::Recap => {
                let n = if desk.generation == generation {
                    desk.approved.len()
                } else {
                    0
                };
                main = main.child(summary(
                    tr("Choose evidence for a private draft. Review it before sharing.").into(),
                ));
                aside = aside
                    .child(heading(tr("Campaign recap")))
                    .child(label(format!("{n} / {}", planning::RECAP_LIMIT)));
                if n > 0 {
                    aside = aside.child(
                        explore_action(
                            "desk-review",
                            quill_design::Glyph::Eye.path(),
                            tr("Review evidence"),
                        )
                        .when(desk.reviewing, |b| b.bg(color(SELECTED)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            let d = &mut v.materials.explore.desk;
                            d.reviewing = !d.reviewing;
                            cx.notify();
                        })),
                    );
                    aside = aside.child(
                        explore_action("desk-generate", "spark.svg", tr("Create draft"))
                            .bg(color(SELECTED))
                            .on_click(cx.listener(|v, _, _, cx| v.make_recap(cx))),
                    );
                }
                let preview = desk.reviewing.then(|| self.reviewed_recap()).flatten();
                let entries = if let Some((docs, _)) = &preview {
                    docs.clone()
                } else {
                    book.items
                        .iter()
                        .filter(|m| m.kind == Kind::Knowledge)
                        .filter(hits)
                        .collect()
                };
                for (i, m) in entries.into_iter().enumerate() {
                    let id = m.id;
                    let included = n > 0 && desk.approved.contains(&id);
                    main = main.child(
                        card()
                            .child(
                                row()
                                    .child(
                                        choice(
                                            ("approve", i),
                                            format!(
                                                "{}  {}",
                                                if included { "✓" } else { "□" },
                                                m.title
                                            ),
                                            included,
                                        )
                                        .on_click(
                                            cx.listener(move |v, _, _, cx| {
                                                if v.materials.book.generation() != generation {
                                                    return;
                                                }
                                                let d = &mut v.materials.explore.desk;
                                                if d.generation != generation {
                                                    d.approved.clear();
                                                    d.reviewing = false;
                                                    d.generation = generation;
                                                }
                                                if !d.approved.remove(&id)
                                                    && d.approved.len() < planning::RECAP_LIMIT
                                                {
                                                    d.approved.insert(id);
                                                }
                                                d.reviewing &= !d.approved.is_empty();
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(div().flex_1())
                                    .child(chip(m.status.label())),
                            )
                            .when_some(preview.as_ref(), |b, (_, report)| {
                                b.child(label(tr(planning::recap_status(
                                    i,
                                    &report.recap,
                                    &report.unresolved,
                                ))))
                            })
                            .child(summary(if preview.is_some() {
                                planning::account_excerpt(&m.text)
                            } else {
                                quill_design::journal::preview_text(&m.text, 150)
                            })),
                    );
                }
            }
            Panel::Assets => {
                let assets: Vec<_> = book
                    .items
                    .iter()
                    .filter(|m| asset(m))
                    .filter(hits)
                    .collect();
                let current = assets
                    .iter()
                    .find(|m| Some(m.id) == desk.asset)
                    .or_else(|| assets.first());
                aside = aside.child(heading(tr("Assets")));
                for (i, m) in assets.iter().enumerate() {
                    let id = m.id;
                    aside = aside.child(
                        choice(
                            ("desk-asset", i),
                            m.title.clone(),
                            current.is_some_and(|p| p.id == id),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.materials.explore.desk.asset = Some(id);
                            cx.notify()
                        })),
                    );
                }
                if !desk.recordings.is_empty() {
                    aside = aside.child(divider()).child(heading(tr("Audio")));
                    for (i, (id, title)) in desk
                        .recordings
                        .iter()
                        .filter(|(_, name)| name.to_lowercase().contains(&query))
                        .enumerate()
                    {
                        let id = *id;
                        aside =
                            aside.child(choice(("asset-audio", i), title.clone(), false).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    if v.transcript
                                        .as_ref()
                                        .is_some_and(|t| t.sessions.iter().any(|s| s.id == id))
                                    {
                                        v.go_to(Workspace::Sessions, cx);
                                        v.pick_session(Some(id), cx);
                                        cx.notify();
                                    }
                                }),
                            ));
                    }
                }
                if let Some(m) = current {
                    let id = m.id;
                    main = main.child(
                        row()
                            .child(heading(m.title.clone()))
                            .child(div().flex_1())
                            .child(
                                explore_action("desk-open", "book.svg", tr("Read entry")).on_click(
                                    cx.listener(move |v, _, _, cx| {
                                        v.open_material_link((false, id), cx)
                                    }),
                                ),
                            ),
                    );
                    if m.png.is_some() {
                        main=main.child(row().child(explore_action("use-cover","add.svg",tr("Reuse cover")).on_click(cx.listener(move|v,_,_,cx|{
                            if v.materials.edit.is_some()||v.materials.share.is_some()||v.materials.book.drafts[1].is_some(){
                                v.error=Some(tr("Finish the current notebook or knowledge draft first.").into());
                                cx.notify();return;
                            }
                            let Some(m)=v.materials.book.items.iter().find(|m|m.id==id)else{return;};
                            let mut entry=Material::new(Kind::Knowledge,String::new(),String::new());
                            entry.png=m.png.clone();
                            entry.has_image=entry.png.is_some();
                            if m.kind==Kind::Knowledge{entry.links.push(id);}
                            v.knowledge_journal();
                            v.edit_material(entry,cx);
                        }))));
                    }
                    if let Some(map) = self.journal_map(m, None, cx) {
                        main = main.child(map);
                    } else if let Some(cover) = self.knowledge_cover(m, 300.) {
                        main = main.child(cover);
                    }
                    main = main
                        .child(summary(m.text.chars().take(500).collect()))
                        .children(m.images.iter().map(|image| self.illustration(m, image, cx)))
                        .children(m.local_files.iter().map(|f| chip(f.description.clone())));
                } else {
                    main = main.child(label(tr("No results")));
                }
            }
        }
        row()
            .flex_nowrap()
            .size_full()
            .items_stretch()
            .child(
                div()
                    .id("desk-scroll")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_w_0()
                    .p_6()
                    .child(main),
            )
            .child(aside)
            .into_any_element()
    }

    #[cfg(pwq_knowledge_capture)]
    pub(in crate::ui) fn capture_desk(&mut self, name: &str, cx: &mut Context<Self>) {
        let library = self.library();
        let m = &mut self.materials;
        m.explore.tab = Tab::Prepare;
        m.explore.desk.panel = match name {
            "Statistics" => {
                m.explore.desk.stats = library.and_then(|l| l.campaign_statistics().ok());
                Panel::Stats
            }
            "Announcements" => {
                m.explore.desk.alerts = alerts::State::fixture();
                Panel::Alerts
            }
            "Atlas" => {
                let targets: Vec<_> = m
                    .book
                    .items
                    .iter()
                    .filter(|i| i.kind == Kind::Knowledge && !i.has_image)
                    .take(3)
                    .map(|i| i.id)
                    .collect();
                if let Some(chart) = m
                    .book
                    .items
                    .iter_mut()
                    .find(|i| i.title == "The harbour chart")
                {
                    chart.kind = Kind::Knowledge;
                    chart.category = "Location".into();
                    chart.links = targets.clone();
                    for (target, (x, y)) in
                        targets
                            .into_iter()
                            .zip([(0.28, 0.48), (0.68, 0.34), (0.54, 0.74)])
                    {
                        chart.pins.insert(
                            target,
                            map::Pin::from_fraction(x, y).expect("synthetic pin"),
                        );
                    }
                    m.explore.desk.asset = Some(chart.id);
                }
                Panel::Assets
            }
            "Assets" => Panel::Assets,
            "Recap" | "Evidence" => {
                m.explore.desk.reviewing = name == "Evidence";
                m.explore.desk.generation = m.book.generation();
                m.explore.desk.approved.extend(
                    m.book
                        .items
                        .iter()
                        .filter(|m| m.kind == Kind::Knowledge)
                        .take(2)
                        .map(|m| m.id),
                );
                Panel::Recap
            }
            _ => {
                let mut note=Material::new(Kind::Note,"The midnight crossing".into(),"When: 2027-02-07 19:30 +11:00\n## Objectives\n- [x] Trace the seal of the Lantern Guild\n- [ ] Prepare the chart of Glass Harbour\n- [ ] Follow the light to the old pier\n## Attendance\n- [x] Robin\n- [x] Alex\n- [ ] Sam\n- [x] Drew".into());
                note.tags.push("prep".into());
                m.book.items.push(note);
                Panel::Plan
            }
        };
        cx.notify()
    }
}
