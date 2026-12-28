//! Explore one extra explicit link without conflating private and server notes.
use super::*;
use std::collections::BTreeMap;

struct Route<'a> {
    via: &'a Entry,
    first: Direction,
    end: &'a Entry,
    second: Direction,
}

impl Direction {
    fn arrow(self) -> &'static str {
        match self {
            Self::To => "→",
            Self::From => "←",
            Self::Both => "↔",
        }
    }
}

fn two_steps<'a>(
    center: &Entry,
    direct: &[(&'a Entry, Direction)],
    entries: &'a [Entry],
) -> Vec<Route<'a>> {
    let neighbours: BTreeMap<_, _> = direct
        .iter()
        .filter(|(via, _)| via.shared == center.shared)
        .map(|&(via, direction)| (via.id.as_str(), (via, direction)))
        .collect();
    let others: BTreeMap<_, _> = entries
        .iter()
        .filter(|e| {
            e.shared == center.shared
                && e.id != center.id
                && !neighbours.contains_key(e.id.as_str())
        })
        .map(|e| (e.id.as_str(), e))
        .collect();
    // Visit each visible edge once. Duplicate IDs in a link list do not
    // manufacture a reverse edge. Separate genuine routes remain discoverable.
    let mut links = BTreeMap::new();
    let mut connect = |via: &'a Entry, first, end: &'a Entry, second| {
        links
            .entry((via.id.as_str(), end.id.as_str()))
            .and_modify(|r: &mut Route<'a>| {
                if r.second != second {
                    r.second = Direction::Both;
                }
            })
            .or_insert(Route {
                via,
                first,
                end,
                second,
            });
    };
    for (via, first) in neighbours.values() {
        for id in &via.links {
            if let Some(end) = others.get(id.as_str()) {
                connect(via, *first, end, Direction::To);
            }
        }
    }
    for end in others.values() {
        for id in &end.links {
            if let Some((via, first)) = neighbours.get(id.as_str()) {
                connect(via, *first, end, Direction::From);
            }
        }
    }
    let mut routes: Vec<_> = links.into_values().collect();
    routes.sort_by_cached_key(|r| (r.end.title.to_lowercase(), r.via.title.to_lowercase()));
    routes
}

impl Pages {
    pub(in crate::knowledge) fn previous(&mut self, entries: &[Entry]) -> bool {
        while let Some(id) = self.trail.pop() {
            if entries.iter().any(|e| e.id == id) {
                self.focus_on(Some(id));
                return true;
            }
        }
        false
    }
}

impl Knowledge {
    pub(super) fn follow_link(&mut self, from: &str, to: &str) {
        if from == to || self.tab != Tab::Graph {
            return;
        }
        let Some(origin) = self.entries.iter().find(|e| e.id == from) else {
            return;
        };
        let Some(target) = self.entries.iter().find(|e| e.id == to) else {
            return;
        };
        if origin.shared != target.shared {
            // The explorer can switch libraries. Never imply a link across them.
            self.pages.center(Some(to.into()));
            return;
        }
        if self.pages.trail.len() >= 32 {
            self.pages.trail.remove(0);
        }
        self.pages.trail.push(from.into());
        self.pages.focus_on(Some(to.into()));
    }
}

impl Reader {
    pub(super) fn routes(
        &self,
        center: &Entry,
        edges: &[(&Entry, Direction)],
        cx: &Context<Self>,
    ) -> Div {
        let k = &self.knowledge;
        let open = k.pages.show_routes;
        let panel = stack().child(
            action("graph-routes", tr("Two links away"), open, cx, |r| {
                r.knowledge.pages.show_routes = !r.knowledge.pages.show_routes;
            })
            .aria_expanded(open),
        );
        if !open {
            return panel;
        }
        let routes = two_steps(center, edges, &k.entries);
        if routes.is_empty() {
            return panel.child(label(tr("No further visible links.")));
        }
        let (visible, pager) = k.pages.slice(&routes, List::Routes, 4, cx);
        panel
            .children(pager)
            .children(visible.iter().enumerate().map(|(i, r)| {
                let from = center.id.clone();
                let target = r.end.id.clone();
                let caption = format!(
                    "{} {} {} {}",
                    center.title,
                    r.first.arrow(),
                    r.via.title,
                    r.second.arrow()
                );
                let spoken = format!(
                    "{} · {} · {} · {} · {}",
                    center.title,
                    r.first.label(),
                    r.via.title,
                    r.second.label(),
                    r.end.title
                );
                card()
                    .id(("route", i))
                    .role(Role::Button)
                    .aria_label(spoken)
                    .min_h(px(48.))
                    .child(label(caption).line_clamp(2))
                    .child(
                        div()
                            .text_color(rgb(colours().accent))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(r.end.title.clone()),
                    )
                    .on_click(cx.listener(move |r, _, _, cx| {
                        r.knowledge.follow_link(&from, &target);
                        cx.notify();
                    }))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(id: &str, links: &[&str]) -> Entry {
        Entry {
            id: id.into(),
            title: id.into(),
            links: links.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn two_steps_preserve_arrows_exclude_direct_cycles_and_deduplicate() {
        let entries = vec![
            note("center", &["to", "both"]),
            note("to", &["end", "end", "both", "to", "unknown"]),
            note("from", &["center", "back"]),
            note("both", &["center", "mutual"]),
            note("end", &[]),
            note("back", &["to", "to"]),
            note("mutual", &["both"]),
        ];
        let (direct, _) = connections(&entries[0], &entries);
        let routes = two_steps(&entries[0], &direct, &entries);
        assert_eq!(
            routes
                .iter()
                .map(|r| (r.via.id.as_str(), r.first, r.end.id.as_str(), r.second))
                .collect::<Vec<_>>(),
            [
                ("from", Direction::From, "back", Direction::To),
                ("to", Direction::To, "back", Direction::From),
                ("to", Direction::To, "end", Direction::To),
                ("both", Direction::Both, "mutual", Direction::Both),
            ]
        );
    }

    #[test]
    fn never_join_through_a_private_or_revoked_intermediate() {
        let mut entries = vec![note("a", &["b"]), note("b", &["c"]), note("c", &[])];
        entries[0].shared = true;
        entries[2].shared = true;
        let count = |items: &[Entry]| {
            let (direct, _) = connections(&items[0], items);
            two_steps(&items[0], &direct, items).len()
        };
        assert_eq!(count(&entries), 0);
        entries[1].shared = true;
        assert_eq!(count(&entries), 1);
        entries.remove(1);
        assert_eq!(count(&entries), 0);
    }

    #[test]
    fn back_rechecks_visibility_and_reset_clears_trail() {
        let mut k = Knowledge {
            entries: vec![note("a", &[]), note("b", &[]), note("c", &[])],
            tab: Tab::Graph,
            ..Default::default()
        };
        k.follow_link("a", "b");
        k.follow_link("b", "c");
        k.entries.remove(1);
        assert!(k.pages.previous(&k.entries));
        assert_eq!(k.pages.focus.as_deref(), Some("a"));
        assert!(!k.pages.previous(&k.entries));
        k.follow_link("a", "c");
        k.pages.center(None);
        assert!(!k.pages.previous(&k.entries));
        k.entries[1].shared = true;
        k.follow_link("a", "c");
        assert!(!k.pages.previous(&k.entries));
    }
}
