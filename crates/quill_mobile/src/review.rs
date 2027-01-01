//! Private filters over the currently visible session. No scoring or writes.
mod search;
use super::*;
use crate::knowledge::{action, row};
use quill_sync::Line;
use std::{collections::BTreeSet, sync::Weak};

#[derive(Clone, Default, PartialEq, Eq)]
enum Actor {
    #[default]
    Any,
    Missing,
    Assigned,
    Named(String),
}

#[derive(Default)]
struct Filters {
    query: String,
    speaker: Option<String>,
    microphone: Option<bool>,
    tag: Option<&'static str>,
    actor: Actor,
    highlighted: Option<bool>,
}

fn actor(line: &Line) -> Option<&str> {
    line.actor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

impl Filters {
    fn matches(&self, line: &Line) -> bool {
        self.tag.is_none_or(|t| t == search::tag(line))
            && self
                .speaker
                .as_deref()
                .is_none_or(|name| line.speaker.trim() == name)
            && self
                .microphone
                .is_none_or(|mic| line.microphone == Some(mic))
            && self
                .highlighted
                .is_none_or(|yes| yes != line.notes.is_empty())
            && match &self.actor {
                Actor::Any => true,
                Actor::Missing => actor(line).is_none(),
                Actor::Assigned => actor(line).is_some(),
                Actor::Named(name) => actor(line) == Some(name.as_str()),
            }
    }
}

pub(super) struct Review {
    pub(super) filters_open: bool,
    filters: Filters,
    pub(super) pending: Option<u64>,
    error: Option<&'static str>,
    session_name: String,
    sources: bool,
    source: Weak<Vec<Line>>,
    matches: Arc<Vec<usize>>,
    list: ListState,
}

impl Default for Review {
    fn default() -> Self {
        Self {
            filters_open: false,
            filters: Filters::default(),
            pending: None,
            error: None,
            session_name: String::new(),
            sources: false,
            source: Weak::new(),
            matches: Arc::default(),
            list: ListState::new(0, ListAlignment::Top, px(180.)),
        }
    }
}

impl Review {
    // Index only on entry, a changed snapshot or a changed filter. No transcript
    // text is copied into the index or retained after leaving the session.
    fn refresh(&mut self, lines: &Arc<Vec<Line>>, session: &str) {
        if self.source.ptr_eq(&Arc::downgrade(lines)) && self.session_name == session {
            return;
        }
        session.clone_into(&mut self.session_name);
        self.sources = lines.iter().any(|line| line.microphone.is_some());
        let find = search::Find::compile(&self.filters.query, session, self.sources);
        self.error = if self.filters.microphone.is_some() && !self.sources {
            Some("Source unavailable")
        } else {
            find.as_ref().err().copied()
        };
        let previous = self.source.upgrade();
        let anchor = self.list.logical_scroll_top();
        let selected = previous
            .as_ref()
            .and_then(|old| old.get(*self.matches.get(anchor.item_ix)?));
        let indices: Vec<_> = match find {
            Err(_) => Vec::new(),
            Ok(find) => lines
                .iter()
                .enumerate()
                .filter(|(_, line)| self.filters.matches(line) && find.matches(line))
                .map(|(i, _)| i)
                .collect(),
        };
        self.list.reset(indices.len());
        if let Some(before) = selected
            && !indices.is_empty()
        {
            let item_ix = indices
                .iter()
                .position(|&index| lines[index].id == before.id);
            self.list.scroll_to(ListOffset {
                item_ix: item_ix.unwrap_or_else(|| anchor.item_ix.min(indices.len() - 1)),
                offset_in_item: if item_ix.is_some() {
                    anchor.offset_in_item
                } else {
                    px(0.)
                },
            });
        }
        self.matches = Arc::new(indices);
        self.source = Arc::downgrade(lines);
    }
}

impl Reader {
    pub(super) fn refresh_review(&mut self) {
        if let Some(session) = self.session() {
            let name = session.name.clone();
            self.review.refresh(&self.state.lines, &name);
        }
    }

    pub(super) fn prompt_review(&mut self) {
        #[cfg(target_os = "android")]
        {
            let token = uuid::Uuid::new_v4().as_u128() as u64;
            if android::edit(
                token,
                tr("Search transcript"),
                &self.review.filters.query,
                false,
            ) {
                self.review.pending = Some(token);
            }
        }
    }

    pub(super) fn accept_review_search(&mut self, token: u64, text: Option<&str>) -> bool {
        if self.review.pending != Some(token) {
            return false;
        }
        self.review.pending = None;
        if let Some(text) = text {
            self.filter_review(|f| text.trim().clone_into(&mut f.query));
        }
        true
    }

    fn filter_review(&mut self, apply: impl FnOnce(&mut Filters)) {
        if self.page != Page::Review
            || !self.review.filters_open
            || self.session().is_none()
            || self.drawer
            || self.dialog.is_some()
            || self.intelligence.is_some()
        {
            return;
        }
        self.review.pending = None;
        apply(&mut self.review.filters);
        self.review.source = Weak::new();
        self.refresh_review();
    }

    fn review_filters(&self, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let filters = &self.review.filters;
        let actors: BTreeSet<_> = self.state.lines.iter().filter_map(actor).collect();
        let speakers: BTreeSet<_> = self
            .state
            .lines
            .iter()
            .map(|l| l.speaker.trim())
            .filter(|name| !name.is_empty())
            .collect();
        let mut people = row();
        for (i, name) in std::iter::once(None)
            .chain(speakers.into_iter().map(Some))
            .enumerate()
        {
            let active = filters.speaker.as_deref() == name;
            let key = name.map(str::to_owned);
            let label = name.unwrap_or_else(|| tr("All"));
            people = people.child(
                action(("review-speaker", i), label, active, cx, move |r| {
                    r.filter_review(|f| f.speaker.clone_from(&key))
                })
                .aria_label(format!("{} · {label}", tr("Speaker")))
                .aria_selected(active),
            );
        }
        let mut sources = row();
        for (i, (key, name)) in [
            (None, "All"),
            (Some(true), "Microphone"),
            (Some(false), "Speaker"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = filters.microphone == key;
            sources = sources.child(
                action(("review-source", i), tr(name), active, cx, move |r| {
                    r.filter_review(|f| f.microphone = key)
                })
                .aria_label(format!("{} · {}", tr("Source"), tr(name)))
                .aria_selected(active),
            );
        }
        let mut tags = row();
        for (i, (wire, name)) in std::iter::once((None, "All"))
            .chain(corrections::TAGS.map(|(wire, name)| (Some(wire), name)))
            .enumerate()
        {
            let active = filters.tag == wire;
            tags = tags.child(
                action(("review-tag", i), tr(name), active, cx, move |r| {
                    r.filter_review(|f| f.tag = wire)
                })
                .aria_selected(active),
            );
        }
        let mut names = row();
        for (i, (key, name)) in [
            (Actor::Any, tr("All")),
            (Actor::Missing, tr("No actor")),
            (Actor::Assigned, tr("With actor")),
        ]
        .into_iter()
        .chain(
            actors
                .into_iter()
                .map(|name| (Actor::Named(name.into()), name)),
        )
        .enumerate()
        {
            let active = key == filters.actor;
            names = names.child(
                action(("review-actor", i), name, active, cx, move |r| {
                    r.filter_review(|f| f.actor = key.clone())
                })
                .aria_selected(active),
            );
        }
        let mut notes = row();
        for (i, (key, name)) in [
            (None, "All"),
            (Some(true), "With highlights"),
            (Some(false), "Without highlights"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = filters.highlighted == key;
            notes = notes.child(
                action(("review-note", i), tr(name), active, cx, move |r| {
                    r.filter_review(|f| f.highlighted = key)
                })
                .aria_selected(active),
            );
        }
        div()
            .id("review-filters")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        row()
                            .child(action(
                                "review-search",
                                tr("Search transcript"),
                                !filters.query.is_empty(),
                                cx,
                                Self::prompt_review,
                            ))
                            .when(!filters.query.is_empty(), |bar| {
                                bar.child(action(
                                    "review-clear-search",
                                    tr("Clear search"),
                                    false,
                                    cx,
                                    |r| r.filter_review(|f| f.query.clear()),
                                ))
                            })
                            .child(action(
                                "clear-review",
                                tr("Clear filters"),
                                false,
                                cx,
                                |r| r.filter_review(|f| *f = Filters::default()),
                            )),
                    )
                    .when(!filters.query.is_empty(), |panel| {
                        panel.child(
                            div()
                                .id("review-query")
                                .role(Role::Label)
                                .aria_label(filters.query.clone())
                                .child(filters.query.clone()),
                        )
                    })
                    .when_some(self.review.error, |panel, error| {
                        panel.child(label(tr(error)))
                    })
                    .when(
                        self.review.sources || filters.microphone.is_some(),
                        |panel| panel.child(label(tr("Source"))).child(sources),
                    )
                    .child(label(tr("Classification")))
                    .child(tags)
                    .child(label(tr("Highlights")))
                    .child(notes)
                    .child(label(tr("Speaker")))
                    .child(people)
                    .child(label(tr("Actor")))
                    .child(names),
            )
    }

    pub(super) fn review_panel(&self, cx: &Context<Self>) -> Div {
        if let Some(panel) = self.intelligence_view(cx) {
            return panel;
        }
        let review = &self.review;
        let entries = Arc::clone(&self.state.lines);
        let matched = Arc::clone(&review.matches);
        let label_text = format!(
            "{} · {} / {}",
            tr("Review session"),
            matched.len(),
            entries.len()
        );
        let body = div().flex().flex_col().flex_1().min_h_0().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .p_3()
                .flex_none()
                .child(
                    div()
                        .id("review-count")
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(label_text.clone())
                        .flex_1()
                        .min_w_0()
                        .child(label_text),
                )
                .when(
                    self.remote && self.state.intelligence_version().is_some(),
                    |bar| {
                        bar.child(
                            action(
                                "server-intelligence",
                                "✦",
                                false,
                                cx,
                                Self::open_intelligence,
                            )
                            .aria_label(tr("Campaign intelligence")),
                        )
                    },
                )
                .child(Self::button(
                    "review-controls",
                    tr(if review.filters_open {
                        "Show results"
                    } else {
                        "Filters"
                    }),
                    true,
                    cx,
                    |r| {
                        r.review.pending = None;
                        r.review.filters_open = !r.review.filters_open;
                    },
                )),
        );
        if review.filters_open {
            return body.child(self.review_filters(cx));
        }
        if matched.is_empty() {
            return body.child(label(tr(review.error.unwrap_or("No matches"))).px_3());
        }
        let owner = cx.entity();
        let state = Arc::clone(&self.state);
        let size = self.prefs.text_size();
        body.child(
            list(review.list.clone(), move |row, _, _| {
                let Some(&index) = matched.get(row) else {
                    return div().into_any_element();
                };
                let Some(line) = entries.get(index) else {
                    return div().into_any_element();
                };
                let tag = corrections::classification(&line.tag);
                let mut info = format!(
                    "{} · {} · {} {}",
                    actor(line).unwrap_or_else(|| tr("No actor")),
                    if tag.is_empty() {
                        tr("Unclassified")
                    } else {
                        tag
                    },
                    tr("Highlights"),
                    line.notes.len()
                );
                if let Some(mic) = line.microphone {
                    info.push_str(" · ");
                    info.push_str(tr(if mic { "Microphone" } else { "Speaker" }));
                }
                let accessible = format!(
                    "{} · {}",
                    tr("Jump to transcript entry"),
                    library::row_summary(line, &info)
                );
                let snapshot = Arc::clone(&entries);
                let view = owner.clone();
                div()
                    .px_3()
                    .pb_2()
                    .child(
                        card()
                            .child(
                                library::heading(&line.speaker, &line.time).when(
                                    state.can_draft_speech(&line.id),
                                    |header| {
                                        header.child(Self::edit_pencil(index, &entries, &owner))
                                    },
                                ),
                            )
                            .when(state.has_draft(&line.id), |row| {
                                row.child(
                                    label(tr("Private draft")).text_color(rgb(colours().accent)),
                                )
                            })
                            .child(
                                div()
                                    .id(("review-jump", index))
                                    .role(Role::Button)
                                    .aria_label(accessible)
                                    .min_h(px(48.))
                                    .child(label(info))
                                    .child(div().text_size(px(size)).child(line.text.clone()))
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |r, cx| {
                                            if r.page == Page::Review
                                                && !r.drawer
                                                && !r.review.filters_open
                                                && r.dialog.is_none()
                                                && Arc::ptr_eq(&snapshot, &r.state.lines)
                                            {
                                                r.reveal(index);
                                                cx.notify();
                                            }
                                        })
                                    }),
                            ),
                    )
                    .into_any_element()
            })
            .w_full()
            .flex_1()
            .min_h_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Reader {
        let mut reader = crate::tests::live();
        let mut state = (*reader.state).clone();
        let lines = Arc::make_mut(&mut state.lines);
        lines[0].speaker = "Robin".into();
        lines[0].microphone = Some(true);
        lines[0].text = "The harbour light".into();
        lines[1].speaker = "Alex Vale".into();
        lines[1].microphone = Some(false);
        lines[1].text = "A harbour bell".into();
        lines[2].speaker = "Robin".into();
        lines[2].text = "The ferry".into();
        lines[0].tag = "ic".into();
        lines[0].actor = Some("  ".into());
        lines[0].notes.push(Note {
            id: "mark".into(),
            text: "first".into(),
            colour: 1,
        });
        lines[1].tag = "ic".into();
        lines[1].actor = Some("Captain".into());
        lines[2].actor = Some("Captain".into());
        reader.apply(Arc::new(state));
        reader.goto(Page::Review);
        reader.review.filters_open = true;
        reader
    }

    fn search(reader: &mut Reader, query: &str) {
        reader.review.pending = Some(17);
        assert!(reader.accept_review_search(17, Some(query)));
    }

    #[test]
    fn desktop_expressions_and_chips_intersect_on_published_fields_only() {
        let mut r = fixture();
        search(
            &mut r,
            r#"session:Dawn (speaker:"Alex Vale" OR speaker:Robin) tag:(ic rules) HARBOUR"#,
        );
        assert_eq!(&*r.review.matches, &[0, 1]);
        r.filter_review(|f| f.speaker = Some("Robin".into()));
        assert_eq!(&*r.review.matches, &[0]);
        r.filter_review(|f| f.microphone = Some(false));
        assert!(r.review.matches.is_empty());
        r.filter_review(|f| f.speaker = None);
        assert_eq!(&*r.review.matches, &[1]);
        r.filter_review(|f| f.query.clear());
        assert_eq!(&*r.review.matches, &[1]);
        r.filter_review(|f| *f = Filters::default());
        assert_eq!(&*r.review.matches, &[0, 1, 2]);
        search(
            &mut r,
            "source:microphone has:highlight colour:yellow -has:actor",
        );
        assert_eq!(&*r.review.matches, &[0]);
        search(&mut r, "source:speaker actor:captain -has:highlight");
        assert_eq!(&*r.review.matches, &[1]);
        search(&mut r, "first");
        assert!(r.review.matches.is_empty(), "note text is private");
        search(&mut r, "  The HARBOUR  ");
        assert_eq!(&*r.review.matches, &[0]);
        assert_eq!(r.review.filters.query, "The HARBOUR");
        let mut next = (*r.state).clone();
        Arc::make_mut(&mut next.lines)[0].text = "Corrected".into();
        r.apply(Arc::new(next));
        assert!(r.review.matches.is_empty());
    }

    #[test]
    fn unavailable_or_invalid_queries_never_expand_results() {
        let mut r = fixture();
        for query in [
            "-speaker:@gm",
            "tag:ic OR -has:reference",
            "-confidence:<0.6",
            "-is:flagged",
            "-before:2026-01-01",
            "-chapter:One",
            "actor:(Captain",
            "colour:11",
            &"x".repeat(513),
        ] {
            search(&mut r, query);
            assert!(r.review.error.is_some());
            assert!(r.review.matches.is_empty());
        }
        search(&mut r, "source:speaker");
        assert_eq!(&*r.review.matches, &[1]);
        let mut next = (*r.state).clone();
        for line in Arc::make_mut(&mut next.lines) {
            line.microphone = None;
        }
        r.apply(Arc::new(next));
        assert!(!r.review.sources);
        assert!(r.review.matches.is_empty());
        search(&mut r, "-source:microphone OR actor:Captain");
        assert_eq!(r.review.error, Some("Search unavailable"));
        assert!(r.review.matches.is_empty());
        search(&mut r, "tag:unclassified");
        assert_eq!(&*r.review.matches, &[2]);
        assert!(r.review.error.is_none());
    }

    #[test]
    fn late_cancelled_and_out_of_scope_keyboard_results_cannot_replace_search() {
        let mut r = fixture();
        search(&mut r, "ferry");
        r.review.pending = Some(18);
        assert!(!r.accept_review_search(17, Some("harbour")));
        assert!(r.accept_review_search(18, None));
        assert_eq!(&*r.review.matches, &[2]);
        r.review.pending = Some(19);
        assert!(r.back());
        r.review.filters_open = true;
        assert!(!r.accept_review_search(19, Some("harbour")));
        assert_eq!(&*r.review.matches, &[2]);
        r.review.pending = Some(20);
        r.campaign = Some("b".into());
        r.goto(Page::Sessions);
        assert!(!r.accept_review_search(20, Some("harbour")));
        assert!(r.review.filters.query.is_empty());
    }

    #[test]
    fn filters_combine_and_jump_to_original_rows_even_after_insertions() {
        let mut reader = fixture();
        reader.filter_review(|f| {
            f.tag = Some("ic");
            f.actor = Actor::Missing;
            f.highlighted = Some(true);
        });
        assert_eq!(&*reader.review.matches, &[0]);
        reader.filter_review(|f| f.actor = Actor::Assigned);
        assert!(reader.review.matches.is_empty());
        reader.filter_review(|f| {
            f.highlighted = Some(false);
            f.actor = Actor::Named("Captain".into());
        });
        assert_eq!(&*reader.review.matches, &[1]);
        reader.filter_review(|f| f.tag = Some("unclassified"));
        assert_eq!(&*reader.review.matches, &[2]);
        assert!(reader.back());
        assert!(!reader.review.filters_open);
        reader.reveal(reader.review.matches[0]);
        assert_eq!(reader.selected.as_deref(), Some("z"));
        let mut state = (*reader.state).clone();
        Arc::make_mut(&mut state.lines).insert(0, Line::default());
        reader.apply(Arc::new(state));
        assert!(reader.back());
        assert_eq!(reader.page, Page::Review);
        assert_eq!(&*reader.review.matches, &[3]);
    }

    #[test]
    fn review_keeps_visible_anchor_and_does_not_reindex_unchanged_lines() {
        let mut reader = fixture();
        reader.review.list.scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(7.),
        });
        let cached = Arc::clone(&reader.review.matches);
        let mut state = (*reader.state).clone();
        state.status = Status::Offline;
        reader.apply(Arc::new(state.clone()));
        assert!(Arc::ptr_eq(&cached, &reader.review.matches));
        Arc::make_mut(&mut state.lines).insert(0, Line::default());
        reader.apply(Arc::new(state));
        assert_eq!(reader.review.list.logical_scroll_top().item_ix, 2);
        assert_eq!(
            reader.review.list.logical_scroll_top().offset_in_item,
            px(7.)
        );
        assert_eq!(&*reader.review.matches, &[0, 1, 2, 3]);
    }

    #[test]
    fn filters_clear_on_account_change_revocation_and_session_switch() {
        for mode in 0..3 {
            let mut reader = fixture();
            reader.filter_review(|f| f.actor = Actor::Named("Captain".into()));
            search(&mut reader, "ferry");
            reader.review.pending = Some(21);
            let mut state = (*reader.state).clone();
            match mode {
                0 => state.account_id = "another".into(),
                1 => state.catalog = None,
                _ => state.session = Some("s2".into()),
            }
            reader.apply(Arc::new(state));
            assert!(!reader.accept_review_search(21, Some("harbour")));
            assert!(reader.review.filters.query.is_empty());
            assert!(matches!(reader.review.filters.actor, Actor::Any));
            assert!(!reader.review.filters_open);
            if mode == 0 {
                assert_eq!(&*reader.review.matches, &[0, 1, 2]);
            } else {
                assert!(reader.review.matches.is_empty());
                assert_ne!(reader.page, Page::Review);
            }
        }
    }
}
