//! Private filters over the currently visible session. No scoring or writes.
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
        let tag = if line.tag.is_empty() {
            "unclassified"
        } else {
            &line.tag
        };
        self.tag.is_none_or(|t| t == tag)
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
    source: Weak<Vec<Line>>,
    matches: Arc<Vec<usize>>,
    list: ListState,
}

impl Default for Review {
    fn default() -> Self {
        Self {
            filters_open: false,
            filters: Filters::default(),
            source: Weak::new(),
            matches: Arc::default(),
            list: ListState::new(0, ListAlignment::Top, px(180.)),
        }
    }
}

impl Review {
    // Index only on entry, a changed snapshot or a changed filter. No transcript
    // text is copied into the index or retained after leaving the session.
    pub(super) fn refresh(&mut self, lines: &Arc<Vec<Line>>) {
        if self.source.ptr_eq(&Arc::downgrade(lines)) {
            return;
        }
        let previous = self.source.upgrade();
        let anchor = self.list.logical_scroll_top();
        let selected = previous
            .as_ref()
            .and_then(|old| old.get(*self.matches.get(anchor.item_ix)?));
        let indices: Vec<_> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| self.filters.matches(line))
            .map(|(i, _)| i)
            .collect();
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
    fn filter_review(&mut self, apply: impl FnOnce(&mut Filters)) {
        if self.page != Page::Review || !self.review.filters_open || self.session().is_none() {
            return;
        }
        apply(&mut self.review.filters);
        self.review.source = Weak::new();
        self.review.refresh(&self.state.lines);
    }

    fn review_filters(&self, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let filters = &self.review.filters;
        let actors: BTreeSet<_> = self.state.lines.iter().filter_map(actor).collect();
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
                    .child(label(tr("Classification")))
                    .child(tags)
                    .child(label(tr("Highlights")))
                    .child(notes)
                    .child(label(tr("Actor")))
                    .child(names)
                    .child(action(
                        "clear-review",
                        tr("Clear filters"),
                        false,
                        cx,
                        |r| r.filter_review(|f| *f = Filters::default()),
                    )),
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
                        r.review.filters_open = !r.review.filters_open;
                    },
                )),
        );
        if review.filters_open {
            return body.child(self.review_filters(cx));
        }
        if matched.is_empty() {
            return body.child(label(tr("No matches")).px_3());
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
                let info = format!(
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
            let mut state = (*reader.state).clone();
            match mode {
                0 => state.account_id = "another".into(),
                1 => state.catalog = None,
                _ => state.session = Some("s2".into()),
            }
            reader.apply(Arc::new(state));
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
