//! Field selection is private, disposable UI state. Never derive a saved
//! value from highlighted text or use a title to find the destination.
use super::*;
use crate::ui::comparison::Comparison;

struct Change {
    diff: Comparison,
    incoming: String,
}

impl Change {
    fn new(before: &str, incoming: &str) -> Option<Self> {
        (before != incoming).then(|| Self {
            diff: Comparison::new(before.to_owned(), incoming),
            incoming: incoming.to_owned(),
        })
    }
}

pub(super) struct Review {
    request: Uuid,
    route: Route,
    campaign: Uuid,
    generation: u64,
    folder: bool,
    source: Key,
    target: Uuid,
    changes: [Option<Change>; 2],
    take: [bool; 2],
}

impl Materials {
    fn update_source(&self, query: &str) -> Option<&Material> {
        if self.failed || self.transfer.pending.is_some() {
            return None;
        }
        match &self.transfer.folder {
            Some(folder) => folder.review_item(self.book.generation()),
            None => self.transfer_item(query),
        }
    }
}

impl Review {
    fn start(
        materials: &Materials,
        query: &str,
        key: Key,
        target: Uuid,
        take: [bool; 2],
    ) -> Option<Self> {
        let route = materials.transfer.route;
        let source = materials
            .update_source(query)
            .filter(|item| item.key() == key)?;
        let plan = Plan::new(source, route, &materials.book);
        let previous = plan.previous.filter(|item| item.id == target)?;
        let changes = [
            Change::new(&previous.title, &source.title),
            Change::new(&previous.transfer_body(), &source.transfer_body()),
        ];
        if changes.iter().all(Option::is_none) {
            return None;
        }
        Some(Self {
            request: Uuid::new_v4(),
            route,
            campaign: materials.campaign?,
            generation: materials.book.generation(),
            folder: materials.transfer.folder.is_some(),
            source: key,
            target,
            take: std::array::from_fn(|i| changes[i].is_some() && take[i]),
            changes,
        })
    }

    fn current<'a>(&self, materials: &'a Materials, query: &str) -> Option<Plan<'a>> {
        if Some(self.campaign) != materials.campaign
            || self.generation != materials.book.generation()
            || self.route != materials.transfer.route
            || self.folder != materials.transfer.folder.is_some()
        {
            return None;
        }
        let source = materials
            .update_source(query)
            .filter(|item| item.key() == self.source)?;
        let plan = Plan::new(source, self.route, &materials.book);
        let previous = plan.previous.filter(|item| item.id == self.target)?;
        for (recorded, (before, after)) in self.changes.iter().zip([
            (previous.title.as_str(), source.title.as_str()),
            (&previous.transfer_body(), &source.transfer_body()),
        ]) {
            if !match recorded {
                Some(field) => field.diff.before == before && field.incoming == after,
                None => before == after,
            } {
                return None;
            }
        }
        Some(plan)
    }
}

impl Desktop {
    pub(super) fn review_transfer_update(
        &mut self,
        key: Key,
        target: Uuid,
        take: [bool; 2],
        cx: &mut Context<Self>,
    ) {
        let review = Review::start(&self.materials, &self.campaign_query(cx), key, target, take);
        if let Some(review) = review.filter(|review| Some(review.campaign) == self.active) {
            self.materials.transfer.revision = Some(review);
            cx.notify();
        } else {
            self.inform(tr("Source unavailable"), cx);
        }
    }

    fn stage_transfer_update(&mut self, request: Uuid, cx: &mut Context<Self>) {
        if self
            .materials
            .transfer
            .revision
            .as_ref()
            .is_none_or(|review| review.request != request)
        {
            return;
        }
        let Some(review) = self.materials.transfer.revision.take() else {
            return;
        };
        let Some(draft) = review
            .current(&self.materials, &self.campaign_query(cx))
            .and_then(|plan| plan.update(review.take))
            .filter(|draft| Some(review.campaign) == self.active && draft.id == review.target)
        else {
            self.inform(tr("Source unavailable"), cx);
            return;
        };
        if let Some(folder) = &mut self.materials.transfer.folder {
            folder.stage_update(review.source, review.target, review.take);
        } else {
            self.new_material(draft, cx);
        }
        cx.notify();
    }

    pub(super) fn transfer_comparison(
        &self,
        review: &Review,
        query: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let request = review.request;
        let cancel = button("transfer-close-comparison", tr("Cancel")).on_click(cx.listener(
            move |app, _, _, cx| {
                let state = &mut app.materials.transfer;
                if state
                    .revision
                    .as_ref()
                    .is_some_and(|r| r.request == request)
                {
                    state.revision = None;
                    cx.notify();
                }
            },
        ));
        let mut bar = row()
            .child(heading(tr("Review update")))
            .child(label(format!(
                "{} → {}",
                review.route.from.label(),
                review.route.to.label()
            )))
            .child(div().flex_1())
            .child(cancel);
        let Some(previous) = review
            .current(&self.materials, query)
            .filter(|_| Some(review.campaign) == self.active)
            .and_then(|plan| plan.previous)
        else {
            return stack()
                .child(bar)
                .child(label(tr("Source unavailable")))
                .into_any_element();
        };
        if review.take.contains(&true) {
            bar = bar.child(
                button(
                    "transfer-stage-update",
                    if review.folder {
                        tr("Stage update")
                    } else {
                        tr("Prepare draft")
                    },
                )
                .on_click(cx.listener(move |app, _, _, cx| app.stage_transfer_update(request, cx))),
            );
        }
        let mut content = stack()
            .gap_3()
            .child(transfer_heading(previous.title.clone()))
            .child(tr("Update only the title and body. Keep local details and reset verification and tool access on save."))
            .when(review.take[1] && !previous.images.is_empty(), |d| d.child(tr("Existing illustrations move below the new text.")));
        for (i, change) in review.changes.iter().enumerate() {
            let Some(change) = change else {
                continue;
            };
            content = content
                .child(
                    row()
                        .child(heading(if i == 0 { tr("Title") } else { tr("Text") }))
                        .child(
                            choice(("transfer-field", i), tr("Use this change"), review.take[i])
                                .aria_toggled(review.take[i].into())
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if let Some(state) = &mut app.materials.transfer.revision
                                        && state.request == request
                                    {
                                        state.take[i] = !state.take[i];
                                        cx.notify();
                                    }
                                })),
                        ),
                )
                .child(
                    div().flex().flex_wrap().gap_3().children(
                        [
                            (tr("Current copy"), change.diff.text(None)),
                            (tr("Incoming"), change.diff.text(Some(&change.incoming))),
                        ]
                        .into_iter()
                        .map(|(name, body)| {
                            transfer_panel()
                                .min_w(px(180.))
                                .child(label(name))
                                .child(body)
                        }),
                    ),
                );
        }
        stack()
            .p_4()
            .flex_1()
            .min_h_0()
            .child(bar)
            .child(
                div()
                    .id("transfer-comparison")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_requires_an_explicit_field_and_the_same_reviewed_copy() {
        let mut m = Materials {
            campaign: Some(Uuid::new_v4()),
            ..Default::default()
        };
        let mut entry = Material::new(Kind::Knowledge, "Old pier".into(), "First boat".into());
        let mut copy = Plan::new(&entry, Route::default(), &m.book)
            .copy()
            .expect("copy");
        let photo = Uuid::new_v4();
        copy.text = format!("First boat\n![[image:{photo}]]");
        copy.tags.push("Keep".into());
        copy.status = Status::Confirmed;
        let id = copy.id;
        let key = entry.key();
        entry.title = "New pier".into();
        entry.text = "Last boat".into();
        m.transfer.select(key);
        m.book.items.extend([entry, copy]);
        let revision = Review::start(&m, "", key, id, [false; 2]).expect("changes");
        assert!(revision.changes.iter().all(Option::is_some));
        let body = revision.changes[1].as_ref().expect("body");
        assert!(!body.diff.before.contains(&photo.to_string()));
        let plan = revision.current(&m, "").expect("reviewed");
        assert!(plan.update(revision.take).is_none());
        let title = plan.update([true, false]).expect("title");
        assert_eq!(title.title, "New pier");
        assert_eq!(title.text, m.book.items[1].text);
        assert_eq!(title.tags, ["Keep"]);
        assert!(title.status == Status::Unverified);
        let body = plan.update([false, true]).expect("body");
        assert_eq!(body.title, "Old pier");
        assert_eq!(body.text, "Last boat");
        assert!(revision.current(&m, "missing").is_none());
        m.book.items[0].text = "Revised".into();
        assert!(revision.current(&m, "").is_none());
        m.book.items[0].text = "Last boat".into();
        m.campaign = Some(Uuid::new_v4());
        assert!(revision.current(&m, "").is_none());
        m.campaign = Some(revision.campaign);
        m.transfer.route.to = Journal;
        assert!(revision.current(&m, "").is_none());
    }
}
