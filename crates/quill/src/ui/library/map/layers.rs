//! Reading controls are transient and campaign-local. Hiding a category or
//! isolating a tag affects only the map and its key, never the underlying links.
use super::*;

const MAP_LIMIT: usize = 16;
const TAG_PAGE: usize = 8;

#[derive(Default)]
pub(in crate::ui::library) struct Views(BTreeMap<Uuid, View>);

#[derive(Default)]
pub(super) struct View {
    open: bool,
    pub(super) labels: bool,
    muted: BTreeSet<usize>,
    tag: Option<String>,
    page: usize,
    pub(super) zoom: u8,
}

impl Views {
    pub(super) fn get(&self, key: Uuid) -> Option<&View> {
        self.0.get(&key)
    }

    fn edit(&mut self, key: Uuid) -> &mut View {
        if self.0.len() >= MAP_LIMIT && !self.0.contains_key(&key) {
            self.0.pop_first();
        }
        self.0.entry(key).or_default()
    }
}

impl View {
    pub(super) fn visible(&self, target: &Material) -> bool {
        !self.muted.contains(&board::collection_index(target))
            && self
                .tag
                .as_ref()
                .is_none_or(|tag| target.tags.iter().any(|t| t.to_lowercase() == *tag))
    }

    fn filtered(&self) -> bool {
        self.tag.is_some() || !self.muted.is_empty()
    }
}

#[derive(Default)]
pub(super) struct Legend<'a> {
    collections: BTreeMap<usize, usize>,
    tags: BTreeMap<String, &'a str>,
    total: usize,
    visible: usize,
}

impl<'a> Legend<'a> {
    pub(super) fn add(&mut self, item: &'a Material, view: &View) -> bool {
        self.total += 1;
        if view.open {
            *self
                .collections
                .entry(board::collection_index(item))
                .or_default() += 1;
            for tag in &item.tags {
                self.tags.entry(tag.to_lowercase()).or_insert(tag);
            }
        }
        let visible = view.visible(item);
        self.visible += usize::from(visible);
        visible
    }

    pub(super) fn controls(self, id: Uuid, view: &View, cx: &Context<Desktop>) -> Div {
        let filter = format!("{}  {}/{}", tr("Layers"), self.visible, self.total);
        let mut bar = row()
            .child(
                choice("atlas-layers", filter, view.open || view.filtered())
                    .aria_expanded(view.open)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let state = app.materials.journal.maps.edit(id);
                        state.open = !state.open;
                        cx.notify();
                    })),
            )
            .child(
                choice("atlas-labels", tr("Pin labels"), view.labels)
                    .aria_selected(view.labels)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let state = app.materials.journal.maps.edit(id);
                        state.labels = !state.labels;
                        cx.notify();
                    })),
            )
            .child(div().flex_1());
        for level in 1u8..=3 {
            let selected = view.zoom.max(1) == level;
            bar = bar.child(
                choice(
                    ("atlas-zoom", level as usize),
                    format!("{level}×"),
                    selected,
                )
                .aria_selected(selected)
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.materials.journal.maps.edit(id).zoom = level;
                    cx.notify();
                })),
            );
        }
        let mut pane = stack().gap_2().child(bar);
        if view.filtered() {
            let active = view.tag.as_ref().map_or_else(
                || tr("Reset").to_owned(),
                |tag| format!("{} · #{tag}", tr("Reset")),
            );
            pane = pane.child(
                row().child(
                    button("atlas-reset", active)
                        .max_w(px(240.))
                        .truncate()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let state = app.materials.journal.maps.edit(id);
                            state.tag = None;
                            state.page = 0;
                            state.muted.clear();
                            cx.notify();
                        })),
                ),
            );
        }
        if !view.open {
            return pane;
        }
        let mut categories = row();
        for (index, count) in self.collections {
            let name = collection(index).0;
            let visible = !view.muted.contains(&index);
            let mark = if visible { "✓" } else { "–" };
            categories = categories.child(
                choice(
                    ("atlas-layer", index),
                    format!("{mark} {name} · {count}"),
                    visible,
                )
                .aria_selected(visible)
                .on_click(cx.listener(move |app, _, _, cx| {
                    let muted = &mut app.materials.journal.maps.edit(id).muted;
                    if !muted.remove(&index) {
                        muted.insert(index);
                    }
                    cx.notify();
                })),
            );
        }
        pane = pane.child(categories);
        if !self.tags.is_empty() {
            let pages = self.tags.len().div_ceil(TAG_PAGE);
            let page = view.page.min(pages - 1);
            let mut tags = row();
            for (i, (key, name)) in self
                .tags
                .into_iter()
                .skip(page * TAG_PAGE)
                .take(TAG_PAGE)
                .enumerate()
            {
                let active = view.tag.as_ref() == Some(&key);
                tags = tags.child(
                    choice(("atlas-tag", i), format!("#{name}"), active)
                        .max_w(px(180.))
                        .truncate()
                        .aria_selected(active)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let tag = &mut app.materials.journal.maps.edit(id).tag;
                            *tag = (tag.as_ref() != Some(&key)).then(|| key.clone());
                            cx.notify();
                        })),
                );
            }
            if pages > 1 {
                tags = tags.child(
                    button(
                        "atlas-more",
                        format!("{} {}/{} ›", tr("Next"), page + 1, pages),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.materials.journal.maps.edit(id).page = (page + 1) % pages;
                        cx.notify();
                    })),
                );
            }
            pane = pane.child(tags);
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_collection_layers_combine_without_hiding_reset_controls() {
        let mut town = Material::new(Kind::Knowledge, "Town".into(), "".into());
        town.category = "Location".into();
        town.tags = vec!["Market".into(), "Dock".into()];
        let mut note = Material::new(Kind::Note, "Boats".into(), "".into());
        note.tags = vec!["dock".into()];
        let mut state = View {
            open: true,
            tag: Some("dock".into()),
            ..Default::default()
        };
        state.muted.insert(board::collection_index(&note));
        let mut legend = Legend::default();
        assert!(legend.add(&town, &state));
        assert!(!legend.add(&note, &state));
        assert_eq!((legend.visible, legend.total), (1, 2));
        assert_eq!(legend.tags.len(), 2);
        assert_eq!(legend.collections.len(), 2);
        state.tag = Some("stale".into());
        assert!(!state.visible(&town));
        assert!(state.filtered());
    }

    #[test]
    fn map_views_are_isolated_and_bounded() {
        let mut views = Views::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        views.edit(a).labels = true;
        assert!(!views.edit(b).labels);
        for _ in 0..MAP_LIMIT {
            views.edit(Uuid::new_v4()).open = true;
        }
        assert_eq!(views.0.len(), MAP_LIMIT);
    }
}
