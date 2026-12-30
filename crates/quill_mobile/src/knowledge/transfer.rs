//! Explicit snapshots. Selecting a route never writes or posts a document.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    #[default]
    Journal,
    Notebook,
    Markdown,
    Foundry,
}
impl Place {
    fn label(self) -> &'static str {
        match self {
            Self::Journal => "PWQ",
            Self::Notebook => "Notebook",
            Self::Markdown => "Obsidian",
            Self::Foundry => "VTT",
        }
    }
    fn local(self) -> bool {
        matches!(self, Self::Journal | Self::Notebook)
    }
    fn supports(self, to: Place) -> bool {
        self.local() || to.local()
    }
    fn for_entry(e: &Entry) -> Self {
        if e.category == "Notebook" {
            Self::Notebook
        } else {
            Self::Journal
        }
    }
}
pub(super) struct Transfer {
    from: Place,
    to: Place,
    selected: Option<String>,
    pub(super) imported: Option<Entry>,
    choosing: bool,
    start: usize,
}
impl Default for Transfer {
    fn default() -> Self {
        Self {
            from: Place::Journal,
            to: Place::Notebook,
            selected: None,
            imported: None,
            choosing: false,
            start: 0,
        }
    }
}
impl Transfer {
    pub(super) fn from_entry(item: Option<&Entry>) -> Self {
        let mut t = Self::default();
        if let Some(e) = item {
            t.from = Place::for_entry(e);
            t.selected = Some(e.id.clone());
            if t.from == Place::Notebook {
                t.to = Place::Journal;
            }
        }
        t
    }
    fn change(&mut self, source: bool, p: Place) {
        if source && p != self.from {
            let to = if p == self.to && p.supports(self.from) {
                self.from
            } else if p.supports(self.to) {
                self.to
            } else {
                Place::Journal
            };
            *self = Self {
                from: p,
                to,
                ..Default::default()
            }
        } else if !source && self.from.supports(p) {
            self.to = p;
        }
    }
}
fn snapshot(e: &Entry, to: Place) -> Entry {
    let category = if to == Place::Notebook {
        "Notebook"
    } else if e.category == "Notebook" {
        "Lore"
    } else {
        &e.category
    };
    let mut draft = Entry::new(category, "Unverified");
    draft.title = e.title.clone();
    draft.text = e.text.clone();
    draft
}
impl Reader {
    pub(super) fn can_copy(&self, e: &Entry) -> bool {
        let share = &self.state.shared;
        !e.shared
            || (self.remote
                && self.campaign.as_ref() == Some(&share.campaign)
                && !share.user_id.is_empty()
                && share.items.iter().any(|item| {
                    item.author == share.user_id
                        && item.id == e.id.trim_start_matches("shared:")
                        && e.version == item.version
                }))
    }
    fn endpoint(&self, source: bool, cx: &Context<Self>) -> Div {
        let t = &self.knowledge.transfer;
        let current = if source { t.from } else { t.to };
        let all = [
            Place::Journal,
            Place::Notebook,
            Place::Markdown,
            Place::Foundry,
        ];
        row().children(
            all.into_iter()
                .filter(|&p| source || t.from.supports(p))
                .enumerate()
                .map(|(i, p)| {
                    action(
                        (if source { "from" } else { "to" }, i),
                        p.label(),
                        p == current,
                        cx,
                        move |r| {
                            let k = &mut r.knowledge;
                            k.transfer.change(source, p);
                            if k.transfer.from != Place::Foundry && k.transfer.to != Place::Foundry
                            {
                                k.world = Default::default();
                            }
                            k.notice.clear();
                        },
                    )
                }),
        )
    }
    fn candidates(&self) -> Vec<&Entry> {
        self.filtered()
            .into_iter()
            .filter(|e| self.can_copy(e) && self.knowledge.transfer.from == Place::for_entry(e))
            .collect()
    }
    fn transfer_item(&self) -> Option<&Entry> {
        let t = &self.knowledge.transfer;
        if !t.from.local() {
            return t.imported.as_ref();
        }
        self.candidates()
            .into_iter()
            .find(|e| t.selected.as_ref().is_none_or(|id| id == &e.id))
    }
    pub(super) fn transfer(&self, cx: &Context<Self>) -> Div {
        let t = &self.knowledge.transfer;
        let mut out = stack()
            .child(title("Copy between libraries"))
            .child(
                card()
                    .child(label("01   SOURCE"))
                    .child(self.endpoint(true, cx)),
            )
            .child(action(
                "swap",
                "⇅   Swap source and destination",
                false,
                cx,
                |r| {
                    r.knowledge.world.preview.clear();
                    let t = &mut r.knowledge.transfer;
                    let (from, to) = (t.from, t.to);
                    *t = Transfer {
                        from: to,
                        to: from,
                        ..Default::default()
                    };
                },
            ))
            .child(
                card()
                    .child(label("02   DESTINATION"))
                    .child(self.endpoint(false, cx)),
            );
        if t.from == Place::Foundry {
            out = out.child(self.world_panel(None, cx));
        } else if t.from == Place::Markdown {
            out = out.child(action("import-md", "Import Markdown", false, cx, |r| {
                r.prompt(Input::Markdown)
            }));
        } else {
            out = out.child(action(
                "choose-another",
                if t.choosing {
                    "Close list"
                } else {
                    "Choose another entry"
                },
                false,
                cx,
                |r| {
                    let t = &mut r.knowledge.transfer;
                    t.choosing = !t.choosing;
                    t.start = 0;
                },
            ));
            if t.choosing {
                let items = self.candidates();
                let start = t.start.min(items.len().saturating_sub(1) / 20 * 20);
                return out
                    .child(
                        row()
                            .when(start > 0, |p| {
                                p.child(action("earlier", "Previous", false, cx, move |r| {
                                    r.knowledge.transfer.start = start.saturating_sub(20)
                                }))
                            })
                            .child(label(format!("{} entries", items.len())))
                            .when(start + 20 < items.len(), |p| {
                                p.child(action("later", "Next", false, cx, move |r| {
                                    r.knowledge.transfer.start = start + 20
                                }))
                            }),
                    )
                    .children(
                        items
                            .into_iter()
                            .skip(start)
                            .take(20)
                            .enumerate()
                            .map(|(i, e)| {
                                let key = e.id.clone();
                                action(("choice", i), &e.title, false, cx, move |r| {
                                    let t = &mut r.knowledge.transfer;
                                    t.selected = Some(key.clone());
                                    t.choosing = false;
                                })
                            }),
                    );
            }
        }
        let Some(e) = self.transfer_item() else {
            return out.when(t.from.local(), |v| {
                v.child(label("No matching entries you can copy."))
            });
        };
        out=out.child(card().child(label(format!("{} → {}",t.from.label(),t.to.label()))).child(title(&e.title)).child(e.preview())
            .child(label("Title and body only. Covers, links, replies, reactions and sharing settings stay with the original.")));
        match t.to {
            Place::Foundry => out.child(self.world_panel(Some(e), cx)),
            Place::Markdown => out
                .child(label("Choose a new Markdown document in your vault."))
                .child(action("export-md", "Save Markdown as…", true, cx, |r| {
                    if let Some(e) = r.transfer_item() {
                        r.prompt(Input::Export(
                            e.title.clone(),
                            format!("# {}\n\n{}\n", e.title, e.text),
                        ));
                    }
                })),
            to => out.child(action("review-copy", "Review copy", true, cx, move |r| {
                r.poll_world();
                if let Some(e) = r.transfer_item() {
                    r.knowledge.draft = Some(snapshot(e, to));
                    r.knowledge.suggestions = None;
                    r.knowledge.picking = false;
                }
            })),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_entries_have_no_audience_or_provenance() {
        let mut e = Entry::new("Event", "Confirmed");
        e.title = "Beacon".into();
        e.shared = true;
        e.links.push("link".into());
        e.comments.push(Comment::default());
        e.png = "data".into();
        e.date = "2026-10-15".into();
        let copy = snapshot(&e, Place::Notebook);
        assert!(
            copy.id != e.id
                && !copy.shared
                && copy.links.is_empty()
                && copy.png.is_empty()
                && copy.comments.is_empty()
                && copy.date.is_empty()
        );
        assert_eq!(copy.status, "Unverified");
        assert_eq!(copy.category, "Notebook");
    }
    #[test]
    fn external_routes_always_include_pwq() {
        let mut t = Transfer::default();
        t.change(false, Place::Foundry);
        t.change(true, Place::Markdown);
        assert!(t.to.local() && t.imported.is_none());
        t.change(false, Place::Foundry);
        assert!(t.to.local());
    }
}
