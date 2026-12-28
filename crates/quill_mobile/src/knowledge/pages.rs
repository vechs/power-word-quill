//! Touch-sized views over the same campaign entries as the journal.
use super::*;
mod routes;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Pages {
    by_collection: bool,
    lane: Option<usize>,
    newest: bool,
    updates: bool,
    moment: Option<String>,
    pub(super) focus: Option<String>,
    trail: Vec<String>,
    show_routes: bool,
    offsets: [usize; 6],
}

#[derive(Clone, Copy)]
enum List {
    Board,
    Neighbours,
    Routes,
    Evidence,
    Index,
    Timeline,
}

impl Pages {
    pub(super) fn center(&mut self, id: Option<String>) {
        self.trail.clear();
        self.focus_on(id);
    }

    fn focus_on(&mut self, id: Option<String>) {
        self.focus = id;
        self.show_routes = false;
        self.offsets[List::Routes as usize] = 0;
        self.offsets[List::Neighbours as usize] = 0;
        self.offsets[List::Evidence as usize] = 0;
    }

    // Clamp when a filter, edit or revocation shortens the results.
    fn slice<'a, T>(
        &self,
        items: &'a [T],
        list: List,
        size: usize,
        cx: &Context<Reader>,
    ) -> (&'a [T], Option<Div>) {
        let count = items.len().div_ceil(size);
        let slot = list as usize;
        let page = self.offsets[slot].min(count.saturating_sub(1));
        let start = page * size;
        let pager = (count > 1).then(|| {
            let go = |name: &'static str, to: usize| {
                action((name, slot), tr(name), false, cx, move |r| {
                    r.knowledge.pages.offsets[slot] = to;
                })
            };
            row()
                .justify_center()
                .when(page > 0, |v| v.child(go("Previous", page - 1)))
                .child(label(format!("{} / {}", page + 1, count)))
                .when(page + 1 < count, |v| v.child(go("Next", page + 1)))
        });
        (&items[start..items.len().min(start + size)], pager)
    }
}

fn group(entry: &Entry, by_collection: bool) -> usize {
    if by_collection {
        rules::collection_index(&entry.category)
    } else {
        ClaimStatus::from_label(&entry.status).lane()
    }
}

impl Reader {
    fn entry_card(&self, entry: &Entry) -> Div {
        let mut metadata = vec![entry.status.clone()];
        if entry.shared {
            metadata.push("Server".into());
        }
        let links = entry.sources.len() + entry.links.len();
        if links > 0 {
            metadata.push(format!("Links {links}"));
        }
        if !entry.comments.is_empty() {
            metadata.push(format!("Comments {}", entry.comments.len()));
        }
        card()
            .min_w_0()
            .gap_2()
            .children(self.cover(entry, 96.))
            .child(label(entry.category.clone()).text_color(rgb(entry.tint())))
            .child(title(entry.title.clone()).text_size(px(18.)).line_clamp(2))
            .child(
                div()
                    .text_size(px(15.))
                    .line_clamp(3)
                    .child(entry.preview()),
            )
            .child(label(metadata.join(" · ")).text_size(px(13.)))
    }

    pub(super) fn board(&self, cx: &Context<Self>) -> Div {
        let state = &self.knowledge.pages;
        let by_collection = state.by_collection;
        let names: &[&str] = if by_collection {
            &CATEGORIES
        } else {
            &ClaimStatus::LANES
        };
        let mut lanes = vec![Vec::new(); names.len()];
        for entry in self.filtered() {
            lanes[group(entry, by_collection)].push(entry);
        }
        // A phone shows one column at a time. Keep empty columns reachable for creation.
        let shown = state
            .lane
            .filter(|&i| i < names.len())
            .or_else(|| lanes.iter().position(|lane| !lane.is_empty()))
            .unwrap_or(1);
        let (items, pager) = state.slice(&lanes[shown], List::Board, 10, cx);
        let grouping = |name, collection| {
            action(
                ("board-group", collection as usize),
                name,
                by_collection == collection,
                cx,
                move |r| {
                    let view = &mut r.knowledge.pages;
                    view.by_collection = collection;
                    view.lane = None;
                    view.offsets[List::Board as usize] = 0;
                },
            )
        };
        let category = if by_collection {
            CATEGORIES[shown]
        } else {
            "Lore"
        };
        let status = if by_collection {
            STATUSES[0]
        } else {
            ClaimStatus::DEFAULTS[shown].label_key()
        };
        stack()
            .child(
                row()
                    .child(grouping("By status", false))
                    .child(grouping("By collection", true)),
            )
            .child(row().children(names.iter().enumerate().map(|(i, name)| {
                action(
                    ("board-lane", i),
                    format!("{name}  {}", lanes[i].len()),
                    i == shown,
                    cx,
                    move |r| {
                        r.knowledge.pages.lane = Some(i);
                        r.knowledge.pages.offsets[List::Board as usize] = 0;
                    },
                )
            })))
            .child(
                row()
                    .child(title(names[shown]).text_size(px(18.)).flex_1())
                    .child(Self::button("board-add", "+ Add", false, cx, move |r| {
                        r.new_entry(category, status);
                    })),
            )
            .when(items.is_empty(), |v| {
                v.child(label("No matching entries in this group."))
            })
            .children(pager)
            .children(items.iter().enumerate().map(|(i, e)| {
                let id = e.id.clone();
                div()
                    .id(("board-card", i))
                    .role(Role::Button)
                    .aria_label(e.title.clone())
                    .flex_none()
                    .child(self.entry_card(e))
                    .on_click(cx.listener(move |r, _, _, cx| {
                        r.read_entry(id.clone());
                        cx.notify();
                    }))
            }))
    }

    fn inspect_actions(entry: &Entry, timeline: bool, cx: &Context<Self>) -> Div {
        let id = entry.id.clone();
        let focus = id.clone();
        row()
            .child(Self::button(
                "story-read",
                tr("Read entry"),
                true,
                cx,
                move |r| r.read_entry(id.clone()),
            ))
            .when(timeline, |v| {
                v.child(Self::button(
                    "story-links",
                    tr("Explore links"),
                    false,
                    cx,
                    move |r| {
                        r.knowledge.pages.center(Some(focus.clone()));
                        r.knowledge.tab = Tab::Graph;
                    },
                ))
            })
    }

    pub(super) fn timeline(&self, cx: &Context<Self>) -> Div {
        let state = &self.knowledge.pages;
        let linked: BTreeSet<_> = self
            .knowledge
            .entries
            .iter()
            .flat_map(|e| e.links.iter().map(move |id| (e.shared, id)))
            .collect();
        let mut events: Vec<_> = self
            .filtered()
            .into_iter()
            .filter(|e| {
                if state.updates {
                    e.shared && !updated_day(e).is_empty()
                } else {
                    e.category != "Notebook"
                        || linked.contains(&(e.shared, &e.id))
                        || !e.links.is_empty()
                }
            })
            .collect();
        if state.updates {
            events.sort_by(|a, b| {
                let order = a.changed_at.cmp(&b.changed_at);
                if state.newest { order.reverse() } else { order }
            });
        } else {
            sort_events(&mut events, state.newest);
        }
        let (events, pager) = state.slice(&events, List::Timeline, 14, cx);
        let order = |name, newest| {
            action(
                ("story-order", newest as usize),
                name,
                newest == state.newest,
                cx,
                move |r| {
                    let state = &mut r.knowledge.pages;
                    state.newest = newest;
                    state.offsets[List::Timeline as usize] = 0;
                    state.moment = None;
                },
            )
        };
        stack()
            .when(
                state.updates
                    || self
                        .knowledge
                        .entries
                        .iter()
                        .any(|e| e.shared && !updated_day(e).is_empty()),
                |v| {
                    v.child(
                        row().children(
                            [(false, "Story"), (true, "Server updates")]
                                .into_iter()
                                .map(|(updates, name)| {
                                    action(
                                        ("timeline-mode", usize::from(updates)),
                                        name,
                                        state.updates == updates,
                                        cx,
                                        move |r| {
                                            let pages = &mut r.knowledge.pages;
                                            pages.updates = updates;
                                            pages.newest = updates;
                                            pages.offsets[List::Timeline as usize] = 0;
                                            pages.moment = None;
                                        },
                                    )
                                }),
                        ),
                    )
                },
            )
            .child(
                row()
                    .child(order("Oldest first", false))
                    .child(order("Newest first", true)),
            )
            .when(events.is_empty(), |v| {
                v.child(label("No matching journal entries or linked notes."))
            })
            .children(pager)
            .child(
                stack()
                    .gap_0()
                    .children(events.iter().enumerate().map(|(i, entry)| {
                        let id = entry.id.clone();
                        let selected = state.moment.as_ref() == Some(&id);
                        let (date, source) = if state.updates {
                            (updated_day(entry), "Updated")
                        } else {
                            date_of(entry)
                        };
                        let caption = if date.is_empty() {
                            "Undated".to_owned()
                        } else {
                            format!("{date}  ·  {source}")
                        };
                        let tint = rgb(entry.tint());
                        let rail = div()
                            .flex_none()
                            .relative()
                            .w(px(18.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(
                                div()
                                    .absolute()
                                    .w(px(1.))
                                    .h_full()
                                    .bg(rgb(colours().border)),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .size(px(13.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(tint)
                                    .bg(if selected { tint } else { rgb(colours().paper) }),
                            );
                        let moment = div()
                            .id(("story-moment", i))
                            .role(Role::Button)
                            .aria_label(format!("{caption} · {}", entry.title))
                            .aria_expanded(selected)
                            .flex_none()
                            .child(label(caption).text_color(tint).mb_1())
                            .child(
                                self.entry_card(entry)
                                    .when(selected, |c| c.border_color(tint)),
                            )
                            .on_click(cx.listener(move |r, _, _, cx| {
                                r.knowledge.pages.moment = (!selected).then(|| id.clone());
                                cx.notify();
                            }));
                        div().flex().flex_none().gap_2().child(rail).child(
                            stack().pb_3().flex_1().child(moment).when(selected, |v| {
                                v.child(Self::inspect_actions(entry, true, cx))
                            }),
                        )
                    })),
            )
    }
}

fn updated_day(entry: &Entry) -> &str {
    entry
        .changed_at
        .get(..10)
        .filter(|day| rules::valid_date(day))
        .unwrap_or_default()
}

// The date fields are ISO days. Ignore time-only labels as ordering evidence.
fn date_of(entry: &Entry) -> (&str, &'static str) {
    let day = |s: &&str| rules::valid_date(s);
    if let Some(date) = entry.date.get(..10).filter(day) {
        (date, "Event date")
    } else if let Some(date) = entry
        .sources
        .iter()
        .find_map(|s| s.date.get(..10).filter(day))
    {
        (date, "Source")
    } else if let Some(date) = entry.created.get(..10).filter(day) {
        (date, "Created")
    } else {
        ("", "")
    }
}

fn sort_events(events: &mut [&Entry], newest: bool) {
    events.sort_by(|a, b| {
        let left = date_of(a).0;
        let right = date_of(b).0;
        let dates = left.cmp(right);
        left.is_empty()
            .cmp(&right.is_empty())
            .then(if newest { dates.reverse() } else { dates })
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.id.cmp(&b.id))
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    To,
    From,
    Both,
}

impl Direction {
    fn label(self) -> &'static str {
        match self {
            Self::To => tr("Links to"),
            Self::From => tr("Linked from"),
            Self::Both => tr("Both ways"),
        }
    }
}

// A shared copy can reuse the UUID of a private entry. Never join them.
fn connections<'a>(
    center: &Entry,
    entries: &'a [Entry],
) -> (Vec<(&'a Entry, Direction)>, Vec<&'a Entry>) {
    let mut edges = Vec::new();
    let mut evidence = Vec::new();
    let targets: BTreeSet<_> = center.links.iter().collect();
    let sources: BTreeSet<_> = center
        .sources
        .iter()
        .map(|s| &s.key)
        .filter(|k| !k.is_empty())
        .collect();
    for other in entries
        .iter()
        .filter(|e| e.shared == center.shared && e.id != center.id)
    {
        let outbound = targets.contains(&other.id);
        let inbound = other.links.contains(&center.id);
        match (outbound, inbound) {
            (true, true) => edges.push((other, Direction::Both)),
            (true, false) => edges.push((other, Direction::To)),
            (false, true) => edges.push((other, Direction::From)),
            _ => {}
        }
        if !sources.is_empty() && other.sources.iter().any(|s| sources.contains(&s.key)) {
            evidence.push(other);
        }
    }
    edges.sort_by_cached_key(|(e, _)| e.title.to_lowercase());
    evidence.sort_by_cached_key(|e| e.title.to_lowercase());
    (edges, evidence)
}

impl Reader {
    pub(super) fn graph(&self, cx: &Context<Self>) -> Div {
        let state = &self.knowledge.pages;
        let mut choices = self.filtered();
        choices.sort_by_cached_key(|e| e.title.to_lowercase());
        let Some(center) = self
            .knowledge
            .entries
            .iter()
            .find(|e| state.focus.as_ref() == Some(&e.id))
            .or_else(|| {
                choices
                    .iter()
                    .copied()
                    .find(|e| self.knowledge.selected.as_ref() == Some(&e.id))
            })
            .or_else(|| choices.iter().copied().find(|e| !e.links.is_empty()))
            .or_else(|| choices.first().copied())
        else {
            return stack().child(label(tr("No matching journal entries.")));
        };
        let (edges, evidence) = connections(center, &self.knowledge.entries);
        let (visible, pager) = state.slice(&edges, List::Neighbours, 4, cx);
        let mut body = stack()
            .child(
                row()
                    .child(title(tr("Connections")).text_size(px(18.)).flex_1())
                    .when(!state.trail.is_empty(), |controls| {
                        controls.child(action("graph-back", tr("Back"), false, cx, |r| {
                            r.knowledge.pages.previous(&r.knowledge.entries);
                        }))
                    })
                    .child(Self::button(
                        "graph-reset",
                        tr("Recenter"),
                        false,
                        cx,
                        |r| r.knowledge.pages.center(None),
                    )),
            )
            .when(!visible.is_empty(), |v| {
                v.child(graph_chart(center, visible, cx))
            })
            .when(visible.is_empty(), |v| {
                v.child(label(if center.shared {
                    "No visible links in this campaign."
                } else {
                    "No links yet. Edit this entry to add a source."
                }))
            })
            .children(pager)
            .child(self.entry_card(center))
            .child(Self::inspect_actions(center, false, cx))
            .when(!edges.is_empty(), |body| {
                body.child(self.routes(center, &edges, cx))
            });
        for (name, list, items) in [
            ("Shared evidence", List::Evidence, evidence.as_slice()),
            ("Explore entries", List::Index, choices.as_slice()),
        ] {
            if items.is_empty() {
                continue;
            }
            let (visible, pager) = state.slice(items, list, 8, cx);
            body = body
                .child(title(tr(name)).text_size(px(18.)).mt_2())
                .children(pager)
                .child(row().children(visible.iter().enumerate().map(|(i, e)| {
                    let key = e.id.clone();
                    let from = center.id.clone();
                    let title = if e.shared {
                        format!("{} · {}", e.title, tr("Server"))
                    } else {
                        e.title.clone()
                    };
                    action((name, i), title, center.id == key, cx, move |r| {
                        r.knowledge.follow_link(&from, &key)
                    })
                })));
        }
        body
    }
}

const NODE_HEIGHT: f32 = 62.;
const GAP: f32 = 38.;

fn graph_node(
    center: &Entry,
    entry: &Entry,
    index: usize,
    relation: Option<Direction>,
    cx: &Context<Reader>,
) -> impl IntoElement {
    let id = entry.id.clone();
    let from = center.id.clone();
    let caption = relation
        .map(Direction::label)
        .unwrap_or(entry.category.as_str());
    card()
        .id(("graph-node", index))
        .role(Role::Button)
        .aria_label(format!("{caption} · {}", entry.title))
        .justify_center()
        .min_w_0()
        .flex_1()
        .h(px(NODE_HEIGHT))
        .p_2()
        .when(relation.is_none(), |v| {
            v.border_color(rgb(colours().accent))
        })
        .child(
            label(caption.to_owned())
                .text_color(rgb(entry.tint()))
                .truncate(),
        )
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .truncate()
                .child(entry.title.clone()),
        )
        .on_click(cx.listener(move |r, _, _, cx| {
            if relation.is_none() {
                r.read_entry(id.clone());
            } else {
                r.knowledge.follow_link(&from, &id);
            }
            cx.notify();
        }))
}

// Draw between rows so narrow screens do not need a horizontally panning canvas.
// Each half of the chart has at most two endpoints and its own touch targets.
fn graph_chart(center: &Entry, neighbours: &[(&Entry, Direction)], cx: &Context<Reader>) -> Div {
    let split = neighbours.len().div_ceil(2);
    let side = |offset: usize, items: &[(&Entry, Direction)]| {
        div()
            .flex()
            .flex_none()
            .gap_2()
            .w_full()
            .children(items.iter().enumerate().map(|(i, (entry, direction))| {
                graph_node(center, entry, offset + i + 1, Some(*direction), cx)
            }))
    };
    let (above, below) = neighbours.split_at(split);
    stack()
        .gap_0()
        .child(side(0, above))
        .child(connectors(above, true))
        .child(
            div()
                .flex()
                .flex_none()
                .w(gpui::relative(0.76))
                .self_center()
                .child(graph_node(center, center, 0, None, cx)),
        )
        .when(!below.is_empty(), |v| {
            v.child(connectors(below, false)).child(side(split, below))
        })
}

fn connectors(entries: &[(&Entry, Direction)], above: bool) -> impl IntoElement + use<> {
    use gpui::{PathBuilder, point};
    let directions: Vec<_> = entries.iter().map(|(_, d)| *d).collect();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let at = |x, y| bounds.origin + point(px(x), px(y));
            for (i, direction) in directions.iter().enumerate() {
                let side = if directions.len() == 1 {
                    0.
                } else if i == 0 {
                    -1.
                } else {
                    1.
                };
                let (x0, y0) = (w * (0.5 + side * 0.11), if above { h - 1. } else { 1. });
                let (x1, y1) = (w * (0.5 + side * 0.25), if above { 1. } else { h - 1. });
                let mut edge = PathBuilder::stroke(px(1.6));
                if *direction == Direction::From {
                    edge = edge.dash_array(&[px(5.), px(4.)]);
                }
                edge.move_to(at(x0, y0));
                edge.line_to(at(x1, y1));
                if let Ok(path) = edge.build() {
                    window.paint_path(path, rgb(colours().accent));
                }
                let length = (x1 - x0).hypot(y1 - y0).max(1.);
                let (dx, dy) = ((x1 - x0) / length, (y1 - y0) / length);
                for (x, y, sign, draw) in [
                    (x0, y0, -1., *direction != Direction::To),
                    (x1, y1, 1., *direction != Direction::From),
                ] {
                    if draw {
                        let mut arrow = PathBuilder::fill();
                        arrow.move_to(at(x, y));
                        arrow.line_to(at(
                            x - sign * dx * 9. + dy * 4.,
                            y - sign * dy * 9. - dx * 4.,
                        ));
                        arrow.line_to(at(
                            x - sign * dx * 9. - dy * 4.,
                            y - sign * dy * 9. + dx * 4.,
                        ));
                        arrow.close();
                        if let Ok(path) = arrow.build() {
                            window.paint_path(path, rgb(colours().accent));
                        }
                    }
                }
            }
        },
    )
    .w_full()
    .h(px(GAP))
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, links: &[&str]) -> Entry {
        Entry {
            id: id.into(),
            links: links.iter().copied().map(str::to_owned).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn only_verified_entries_are_confirmed() {
        for (i, status) in STATUSES.iter().enumerate() {
            let e = Entry {
                status: (*status).into(),
                category: "Notebook".into(),
                ..Default::default()
            };
            assert_eq!(group(&e, false), [1, 2, 1, 1, 0][i]);
            assert_eq!(group(&e, true), 9);
        }
    }

    #[test]
    fn graph_distinguishes_reciprocal_links_and_ignores_remote_lookalikes() {
        let root = entry("root", &["root", "both", "both", "to", "missing", "server"]);
        let entries = [
            entry("both", &["root"]),
            entry("to", &[]),
            entry("from", &["root"]),
            Entry {
                shared: true,
                ..entry("server", &["root"])
            },
            root,
        ];
        let (edges, _) = connections(&entries[4], &entries);
        assert_eq!(
            edges
                .iter()
                .map(|(e, d)| (e.id.as_str(), *d))
                .collect::<Vec<_>>(),
            [
                ("both", Direction::Both),
                ("to", Direction::To),
                ("from", Direction::From)
            ]
        );
        assert!(connections(&entries[3], &entries).0.is_empty());
    }

    #[test]
    fn server_relations_and_dates_never_join_private_lookalikes_or_change_story_dates() {
        let center = Entry {
            shared: true,
            changed_at: "2026-12-10T12:00:00Z".into(),
            ..entry("shared:one", &["shared:two"])
        };
        let target = Entry {
            shared: true,
            ..entry("shared:two", &["shared:one"])
        };
        let private = entry("two", &["shared:one"]);
        let entries = [target, private];
        let (edges, _) = connections(&center, &entries);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].1, Direction::Both);
        assert_eq!(updated_day(&center), "2026-12-10");
        assert_eq!(date_of(&center).0, "");
        assert!(connections(&center, &entries[1..]).0.is_empty());
    }

    #[test]
    fn shared_evidence_requires_the_same_source_identity() {
        let source = |key: &str| Source {
            key: key.into(),
            label: "Same".into(),
            date: "2025-12-12".into(),
            ..Default::default()
        };
        let mut root = entry("root", &[]);
        root.sources.push(source("session/passage"));
        root.created = "2026-01-13".into();
        assert_eq!(date_of(&root), ("2025-12-12", "Source"));
        let others = [
            Entry {
                sources: vec![source("session/passage")],
                ..entry("same", &[])
            },
            Entry {
                sources: vec![source("other/passage")],
                ..entry("different", &[])
            },
            Entry {
                shared: true,
                sources: vec![source("session/passage")],
                ..entry("server", &[])
            },
        ];
        let (edges, shared) = connections(&root, &others);
        assert!(edges.is_empty());
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].id, "same");
    }

    #[test]
    fn event_dates_override_creation_and_undated_always_sorts_last() {
        let early = Entry {
            date: "2026-09-30".into(),
            created: "2026-11-17".into(),
            ..entry("early", &[])
        };
        let late = Entry {
            created: "2026-10-15".into(),
            ..entry("late", &[])
        };
        let undated = entry("unknown", &[]);
        let mut events = [&undated, &late, &early];
        sort_events(&mut events, false);
        assert_eq!(events.map(|e| e.id.as_str()), ["early", "late", "unknown"]);
        sort_events(&mut events, true);
        assert_eq!(events.map(|e| e.id.as_str()), ["late", "early", "unknown"]);
    }
}
