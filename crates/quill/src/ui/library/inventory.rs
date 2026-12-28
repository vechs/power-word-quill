//! A GM can keep a private observation of an identified item. Copies are
//! independent snapshots. Moving an item may replace its Foundry UUID.
use super::*;

#[derive(PartialEq)]
pub(in crate::ui) struct FoundryItem {
    pub name: String,
    pub carrier: Option<String>,
    pub item_type: String,
    pub quantity: Option<u32>,
}

impl FoundryItem {
    pub(in crate::ui) fn fields(&self) -> String {
        let mut fields = vec![format!("{}: {}", tr("Type"), self.item_type)];
        if let Some(quantity) = self.quantity {
            fields.push(format!("{}: {quantity}", tr("Quantity")));
        }
        if let Some(actor) = &self.carrier {
            fields.push(format!("{}: {actor}", tr("Carried by")));
        }
        fields.join("\n")
    }

    fn observation(&self, book: &Book, prior: &BTreeSet<Uuid>) -> Material {
        let origin = self.carrier.as_ref().map_or_else(
            || tr("World item").to_owned(),
            |actor| format!("{} · {actor}", tr("Carried by")),
        );
        let now = jiff::ZonedDateTime::now()
            .strftime("%Y-%m-%d %H:%M:%S %:z")
            .to_string();
        let mut draft = Material::new(
            Kind::Knowledge,
            self.name.clone(),
            format!("{origin}\n\n{now}"),
        );
        draft.category = "Items".into();
        draft.sources.push(Source {
            label: self.name.clone(),
            target: SourceTarget::Foundry,
        });
        draft.profile.fields = self.fields();

        // The source pointer lives in the device-private scoped link file.
        // Only local saved records can be predecessors. Titles are not IDs.
        if let Some(previous) = book
            .items
            .iter()
            .filter(|item| {
                prior.contains(&item.id)
                    && item.author.is_none()
                    && item.visibility == Audience::Private
                    && item.kind == Kind::Knowledge
                    && item.category == "Items"
                    && item.created.is_some()
                    && item
                        .sources
                        .iter()
                        .any(|s| s.target == SourceTarget::Foundry)
            })
            .max_by_key(|item| item.created)
        {
            draft.links.push(previous.id);
        }
        draft
    }
}

impl Desktop {
    pub(in crate::ui) fn import_foundry_item(
        &mut self,
        item: &FoundryItem,
        prior: &BTreeSet<Uuid>,
        cx: &mut Context<Self>,
    ) -> Option<Uuid> {
        if !self.prepare_local_book(cx) {
            self.error = Some(tr("Open a writable campaign notebook first.").into());
            cx.notify();
            return None;
        }
        let draft = item.observation(&self.materials.book, prior);
        let id = draft.id;
        self.new_material(draft, cx).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_history_uses_only_previous_local_observations_of_the_exact_source() {
        let mut item = FoundryItem {
            name: "Compass".into(),
            item_type: "equipment".into(),
            carrier: Some("Scout".into()),
            quantity: Some(2),
        };
        let mut book = Book::default();
        let mut prior = BTreeSet::new();
        let mut first = item.observation(&book, &prior);
        assert!(first.valid() && first.links.is_empty());
        assert!(first.text.contains("Scout") && first.profile.fields.contains('2'));
        assert!(
            first.event_date.is_none()
                && first.visibility == Audience::Private
                && first.status == Status::Unverified
        );
        let id = first.id;
        first.created = Some(1);
        first.title = "Instrument".into();
        prior.insert(id);
        book.items.push(first);
        let mut shared = item.observation(&book, &prior);
        shared.author = Some(Uuid::new_v4());
        prior.insert(shared.id);
        book.items.push(shared);
        let other = item.observation(&book, &prior);
        book.items.push(other);
        item.quantity = Some(1);
        let latest = item.observation(&book, &prior);
        assert_eq!(latest.links, [id]);
        assert!(latest.profile.fields.contains('1'));
        let latest_id = latest.id;
        prior.insert(latest_id);
        book.items.push(latest);
        assert_eq!(item.observation(&book, &prior).links, [latest_id]);
        item.carrier = None;
        let world = item.observation(&book, &BTreeSet::new());
        assert!(world.links.is_empty() && !world.text.contains("Scout"));
    }
}
