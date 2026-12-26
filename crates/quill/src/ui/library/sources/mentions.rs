//! Reverse lookup of unlinked mentions, confined to one generation of the private journal.
use super::*;

const PAGE: usize = 4;

pub(in crate::ui::library) struct Mentions {
    target: Uuid,
    generation: u64,
    matches: Vec<(Uuid, String)>,
    page: usize,
    job: Option<Task<()>>,
}

fn private(m: &Material) -> bool {
    m.author.is_none() && m.visibility == Audience::Private
}

fn matches(book: &Book, target: Uuid) -> Option<Vec<(Uuid, String)>> {
    let to = book.items.iter().find(|m| m.id == target && private(m))?;
    let names: Vec<_> = book
        .items
        .iter()
        .filter(|m| private(m))
        .flat_map(|m| m.names().map(move |name| (name, m.id)))
        .collect();
    // Match against the same complete set of titles as Find links. A shorter
    // alias cannot claim another entry's longer name or an ambiguous title.
    Some(
        book.items
            .iter()
            .filter(|m| m.id != target && private(m) && !m.private_backlink_to(to))
            .filter(|m| {
                to.names()
                    .any(|name| !name.is_empty() && m.text.contains(name))
            })
            .filter_map(|m| {
                LinkReview::scan(&m.text, &names, m.id, &m.links)
                    .matches
                    .into_iter()
                    .find(|(id, _)| *id == target)
                    .map(|(_, text)| (m.id, text))
            })
            .collect(),
    )
}

impl Mentions {
    fn staged(&self, book: &Book, source: Uuid) -> Option<Material> {
        if self.generation != book.generation()
            || self.job.is_some()
            || !self.matches.iter().any(|(id, _)| *id == source)
        {
            return None;
        }
        let to = book
            .items
            .iter()
            .find(|m| m.id == self.target && private(m))?;
        let from = book.items.iter().find(|m| m.id == source && private(m))?;
        if source == self.target || from.private_backlink_to(to) {
            return None;
        }
        let mut draft = from.clone();
        draft.links.push(self.target);
        Some(draft)
    }
}

impl Desktop {
    fn toggle_mentions(&mut self, target: Uuid, cx: &mut Context<Self>) {
        let m = &mut self.materials;
        let Some(path) = m.path.clone() else {
            return;
        };
        let generation = m.book.generation();
        if m.mentions
            .take()
            .is_some_and(|v| v.target == target && v.generation == generation)
        {
            cx.notify();
            return;
        }
        let campaign = self.active;
        let job = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let book = Book::read(&path).ok()?;
                    if book.generation() != generation {
                        return None;
                    }
                    matches(&book, target)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let m = &mut app.materials;
                if app.active != campaign
                    || m.campaign != campaign
                    || !m
                        .mentions
                        .as_ref()
                        .is_some_and(|v| v.target == target && v.generation == generation)
                {
                    return;
                }
                if let Some(found) = result
                    && m.book.generation() == generation
                {
                    if let Some(v) = &mut m.mentions {
                        v.matches = found;
                        v.job = None;
                    }
                } else {
                    m.mentions = None;
                    app.error = Some(tr("Source unavailable").into());
                }
                cx.notify();
            });
        });
        m.mentions = Some(Mentions {
            target,
            generation,
            matches: Vec::new(),
            page: 0,
            job: Some(job),
        });
        cx.notify();
    }

    pub(in crate::ui::library) fn mentions_button(
        &self,
        item: &Material,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let target = item.id;
        private(item).then(|| {
            tool_button("journal-mentions", "search.svg", tr("Unlinked mentions"))
                .on_click(cx.listener(move |app, _, _, cx| app.toggle_mentions(target, cx)))
        })
    }

    pub(in crate::ui::library) fn mentions_panel(
        &self,
        item: &Material,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !private(item) {
            return None;
        }
        let target = item.id;
        let m = &self.materials;
        let scan = m
            .mentions
            .as_ref()
            .filter(|v| v.target == target && v.generation == m.book.generation())?;
        let mut title = row()
            .child(heading(tr("Unlinked mentions")))
            .child(div().flex_1());
        let pages = scan.matches.len().div_ceil(PAGE);
        if pages > 1 {
            title = title.child(label(format!("{} / {pages}", scan.page + 1)));
            for (next, icon, tip) in [
                (false, "previous.svg", "Previous page"),
                (true, "next.svg", "Next page"),
            ] {
                title = title.child(
                    tool_button(("mention-page", usize::from(next)), icon, tr(tip)).on_click(
                        cx.listener(move |app, _, _, cx| {
                            if let Some(v) = &mut app.materials.mentions
                                && v.target == target
                            {
                                v.page = (v.page + if next { 1 } else { pages - 1 }) % pages;
                                cx.notify();
                            }
                        }),
                    ),
                );
            }
        }
        let mut page = stack()
            .gap_2()
            .bg(color(PANEL))
            .rounded_lg()
            .p_3()
            .child(title);
        if scan.job.is_some() {
            return Some(page.child(label(tr("Searching…"))));
        }
        if scan.matches.is_empty() {
            return Some(page.child(label(tr("No new links found"))));
        }
        for (i, &(source, ref context)) in scan
            .matches
            .iter()
            .skip(scan.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let Some(entry) = m.find((false, source)).filter(|m| private(m)) else {
                continue;
            };
            page = page
                .child(
                    row()
                        .child(
                            glyph(collection_icon(entry), 16., TEXT)
                                .text_color(rgb(collection_color(entry))),
                        )
                        .child(
                            button(("mention-open", i), entry.title.clone())
                                .truncate()
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.open_material_link((false, source), cx)
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            tool_button(("mention-draft", i), "add.svg", tr("Add link to draft"))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    let m = &app.materials;
                                    if app.active == m.campaign
                                        && let Some(v) = &m.mentions
                                        && v.target == target
                                        && let Some(draft) = v.staged(&m.book, source)
                                    {
                                        app.new_material(draft, cx);
                                    }
                                })),
                        ),
                )
                .child(label(context.clone()));
        }
        Some(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_lookup_excludes_ambiguous_linked_and_non_body_mentions() {
        let mut target = Material::new(Kind::Knowledge, "Beacon".into(), "Beacon".into());
        target.profile.aliases = vec!["East lighthouse".into(), "Bell".into()];
        let mut linked = Material::new(Kind::Note, "Linked".into(), "Beacon".into());
        linked.links.push(target.id);
        let mut hidden = Material::new(Kind::Handout, "Secret".into(), "Open".into());
        hidden.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Beacon".into(),
            revealed: true,
        });
        let mut online = Material::new(Kind::Knowledge, "Server".into(), "Beacon".into());
        online.author = Some(Uuid::new_v4());
        let longer = Material::new(
            Kind::Knowledge,
            "North Beacon".into(),
            "North Beacon".into(),
        );
        let ambiguous = Material::new(Kind::Knowledge, "Bell".into(), "Bell".into());
        let note = Material::new(
            Kind::Note,
            "Journey".into(),
            "Visit [[East lighthouse|the coast]]".into(),
        );
        let mut book = Book::default();
        book.items = vec![
            target.clone(),
            longer,
            ambiguous,
            linked,
            hidden,
            online.clone(),
            note.clone(),
        ];
        let results = matches(&book, target.id).expect("private target");
        assert_eq!(results, [(note.id, "Visit “the coast”".into())]);
        assert!(matches(&book, online.id).is_none());
        let mut scan = Mentions {
            target: target.id,
            generation: book.generation(),
            matches: results,
            page: 0,
            job: None,
        };
        assert!(scan.staged(&book, online.id).is_none());
        let draft = scan.staged(&book, note.id).expect("stage one source");
        assert_eq!(draft.links, [target.id]);
        assert_eq!(draft.text, note.text);
        assert!(book.items.last().expect("note").links.is_empty());
        scan.generation += 1;
        assert!(scan.staged(&book, note.id).is_none());
    }
}
