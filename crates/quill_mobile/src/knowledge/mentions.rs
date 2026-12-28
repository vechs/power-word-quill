//! Private title mentions. A reverse scan reads only candidate text, never
//! image bytes or server copies. Dropping its receiver discards stale results.
use super::*;
use std::sync::mpsc::{self, Receiver};

pub(super) struct Links {
    pub(super) items: Vec<(String, String)>,
    cursor: usize,
}
impl Links {
    pub(super) fn new(items: Vec<(String, String)>) -> Self {
        Self { items, cursor: 0 }
    }
    fn current(&self) -> Option<&(String, String)> {
        self.items.get(self.cursor)
    }
}

pub(super) struct Reverse {
    target: String,
    pending: Option<Receiver<Links>>,
    found: Links,
}

struct Scan {
    titles: Vec<(String, String)>,
    sources: Vec<(String, String)>,
}
impl Scan {
    fn prepare(entries: &[Entry], target: &Entry) -> Self {
        let mut titles = vec![];
        let mut sources = vec![];
        for e in entries.iter().filter(|e| !e.shared) {
            titles.push((e.title.clone(), e.id.clone()));
            if e.id != target.id && !e.links.contains(&target.id) && e.text.contains(&target.title)
            {
                sources.push((e.id.clone(), e.text.clone()));
            }
        }
        Self { titles, sources }
    }
    fn run(self, target: &str) -> Links {
        let names: Vec<_> = self
            .titles
            .iter()
            .map(|(name, id)| (name.as_str(), id.as_str()))
            .collect();
        Links::new(
            self.sources
                .into_iter()
                .filter_map(|(id, text)| {
                    let (_, passage) = rules::mention_excerpts(&text, &names, &id, &[])
                        .into_iter()
                        .find(|(key, _)| *key == target)?;
                    Some((id, passage))
                })
                .collect(),
        )
    }
}

impl Reader {
    fn toggle_mentions(&mut self, id: &str) {
        if self.knowledge.scope != self.scope() || self.knowledge_dirty() || self.knowledge.sharing
        {
            return;
        }
        if self.knowledge.mentions.take().is_some() {
            return;
        }
        let Some(target) = self
            .selected_entry()
            .filter(|e| !e.shared && e.id == id && !e.title.is_empty())
        else {
            return;
        };
        let input = Scan::prepare(&self.knowledge.entries, target);
        let target_id = id.to_owned();
        let (send, receive) = mpsc::channel();
        if std::thread::Builder::new()
            .spawn(move || {
                let _ = send.send(input.run(&target_id));
            })
            .is_err()
        {
            self.knowledge.notice = tr("Source unavailable").into();
            return;
        }
        self.knowledge.mentions = Some(Reverse {
            target: id.into(),
            pending: Some(receive),
            found: Links::new(vec![]),
        });
    }

    pub(super) fn poll_mentions(&mut self) -> bool {
        let Some(scan) = &mut self.knowledge.mentions else {
            return false;
        };
        let Some(receiver) = &scan.pending else {
            return false;
        };
        match receiver.try_recv() {
            Ok(links) => {
                scan.found = links;
                scan.pending = None;
            }
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => {
                self.knowledge.mentions = None;
                self.knowledge.notice = tr("Source unavailable").into();
            }
        }
        true
    }

    pub(super) fn toggle_suggestion(&mut self, draft: &str, target: &str, linked: bool) {
        if !self.knowledge_dirty() {
            return;
        }
        let k = &mut self.knowledge;
        if k.suggestions
            .as_ref()
            .and_then(Links::current)
            .is_some_and(|(id, _)| id == target)
            && k.entries.iter().any(|e| !e.shared && e.id == target)
            && let Some(d) = &mut k.draft
            && !d.shared
            && d.id == draft
            && target != draft
            && d.links.iter().any(|id| id == target) == linked
        {
            if linked {
                d.links.retain(|id| id != target);
            } else {
                d.links.push(target.to_owned());
            }
        }
    }

    fn stage_mention(&mut self, target: &str, source: &str) {
        let k = &self.knowledge;
        if self.page != Page::Knowledge
            || k.scope != self.scope()
            || k.tab != Tab::Journal
            || k.sharing
            || self.knowledge_dirty()
            || !self
                .selected_entry()
                .is_some_and(|e| !e.shared && e.id == target)
            || source == target
        {
            return;
        }
        let Some((current, passage)) = k
            .mentions
            .as_ref()
            .filter(|v| v.target == target)
            .and_then(|v| v.found.current())
        else {
            return;
        };
        let Some(from) = k.entries.iter().find(|e| {
            !e.shared
                && e.id == source
                && current == source
                && !e.links.iter().any(|id| id == target)
        }) else {
            return;
        };
        let mut draft = from.clone();
        draft.links.push(target.to_owned());
        let links = Links::new(vec![(target.into(), passage.clone())]);
        let k = &mut self.knowledge;
        k.deleting = false;
        k.picking = false;
        k.draft = Some(draft);
        k.suggestions = Some(links);
    }

    pub(super) fn unlinked_mentions(&self, e: &Entry, cx: &Context<Self>) -> Option<Div> {
        if e.shared {
            return None;
        }
        let id = e.id.clone();
        let active = self
            .knowledge
            .mentions
            .as_ref()
            .filter(|m| m.target == e.id);
        let mut panel = stack().child(row().child(action(
            "unlinked",
            tr("Unlinked mentions"),
            active.is_some(),
            cx,
            move |r| r.toggle_mentions(&id),
        )));
        if let Some(scan) = active {
            panel = if scan.pending.is_some() {
                panel.child(label(tr("Searching…")))
            } else {
                panel.child(self.link_card(e, &scan.found, true, cx))
            };
        }
        Some(panel)
    }

    pub(super) fn link_preview(&self, e: &Entry, cx: &Context<Self>) -> Option<Div> {
        self.knowledge
            .suggestions
            .as_ref()
            .map(|links| self.link_card(e, links, false, cx))
    }

    fn link_card(&self, e: &Entry, links: &Links, reverse: bool, cx: &Context<Self>) -> Div {
        let Some((id, passage)) = links.current() else {
            return label(tr("No new links found"));
        };
        let Some(peer) = self
            .knowledge
            .entries
            .iter()
            .find(|v| !v.shared && v.id == *id)
        else {
            return label(tr("Source unavailable"));
        };
        let linked = e.links.contains(id);
        let target = id.clone();
        let current = e.id.clone();
        let caption = tr(if reverse {
            "Add link to draft"
        } else if linked {
            "Remove link"
        } else {
            "Link"
        });
        let mut controls = row().child(
            action("mention-choice", caption, linked, cx, move |r| {
                if reverse {
                    r.stage_mention(&current, &target);
                } else {
                    r.toggle_suggestion(&current, &target, linked);
                }
            })
            .aria_label(format!("{caption} · {}", peer.title)),
        );
        let count = links.items.len();
        if count > 1 {
            let cursor = links.cursor;
            controls = controls.child(label(format!("{} / {count}", cursor + 1)));
            for (delta, icon, name) in [(count - 1, "‹", "Previous match"), (1, "›", "Next match")]
            {
                controls = controls.child(
                    action(name, icon, false, cx, move |r| {
                        let k = &mut r.knowledge;
                        let selected = if reverse {
                            k.mentions.as_mut().map(|m| &mut m.found)
                        } else {
                            k.suggestions.as_mut()
                        };
                        if let Some(list) =
                            selected.filter(|l| l.items.len() == count && l.cursor == cursor)
                        {
                            list.cursor = (cursor + delta) % count;
                        }
                    })
                    .aria_label(tr(name)),
                );
            }
        }
        card()
            .child(
                label(format!("{} · {}", peer.category, peer.title))
                    .text_color(rgb(colours().accent)),
            )
            .child(gpui::text!(id = "mention-passage", passage.clone()))
            .child(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_mentions_respect_boundaries_alias_labels_and_private_scope() {
        let mut r = Reader::new(Preferences::default());
        r.page = Page::Knowledge;
        r.knowledge.scope = r.scope();
        let mut entries = Vec::new();
        for (id, title, text) in [
            ("p", "Pier", "Pier"),
            ("n", "North Pier", ""),
            ("f", "First", "North Pier and Pierced."),
            ("s", "Second", "Meet at [[Pier|灯台]]."),
            ("x", "Server", "Pier"),
            ("l", "Linked", "Pier"),
        ] {
            entries.push(Entry {
                id: id.into(),
                title: title.into(),
                text: text.into(),
                shared: id == "x",
                links: if id == "l" { vec!["p".into()] } else { vec![] },
                ..Default::default()
            });
        }
        let input = Scan::prepare(&entries, &entries[0]);
        let found = input.run("p");
        assert_eq!(
            found.items,
            [("s".to_owned(), "Meet at “灯台”.".to_owned())]
        );
        r.knowledge.entries = entries;
        r.read_entry("p".into());
        r.knowledge.mentions = Some(Reverse {
            target: "p".into(),
            pending: None,
            found,
        });
        r.stage_mention("p", "x");
        assert!(!r.knowledge_dirty());
        r.stage_mention("p", "s");
        assert_eq!(r.knowledge.draft.as_ref().expect("draft").links, ["p"]);
        assert!(r.knowledge.entries[3].links.is_empty());
        r.toggle_suggestion("s", "p", true);
        assert!(r.knowledge.draft.as_ref().expect("draft").links.is_empty());
        r.knowledge.draft = None;
        r.read_entry("n".into());
        r.stage_mention("p", "s");
        assert!(!r.knowledge_dirty());
    }
}
