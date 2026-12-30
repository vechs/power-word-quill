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
    pub(super) pins_hidden: bool,
    muted: BTreeSet<usize>,
    tag: Option<String>,
    page: usize,
    pub(super) zoom: u8,
    pub(super) overlay: Option<Uuid>,
    opacity: Option<u8>,
}

impl Views {
    pub(in crate::ui::library) fn invalidate(&mut self, id: Uuid) {
        self.0.remove(&id);
        for view in self.0.values_mut() {
            if view.overlay == Some(id) {
                view.overlay = None;
            }
        }
    }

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
    pub(super) fn opacity(&self) -> u8 {
        self.opacity.unwrap_or(50)
    }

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
    covers: Vec<&'a Material>,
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

    pub(super) fn cover(&mut self, target: &'a Material, id: Uuid, ratio: f32, view: &View) {
        if view.open && target.compatible_cover(id, ratio) {
            self.covers.push(target);
        }
    }

    pub(super) fn controls(
        self,
        id: Uuid,
        view: &View,
        overlay: Option<&Material>,
        cx: &Context<Desktop>,
    ) -> Div {
        let filter = format!("{}  {}/{}", tr("Layers"), self.visible, self.total);
        let mut bar = row();
        if self.total > 0 || view.filtered() {
            bar = bar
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
                    visibility_button("atlas-pins", !view.pins_hidden)
                        .aria_label(format!(
                            "{} · {}",
                            if view.pins_hidden {
                                tr("Reveal")
                            } else {
                                tr("Hide")
                            },
                            tr("Pin")
                        ))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let state = app.materials.journal.maps.edit(id);
                            state.pins_hidden = !state.pins_hidden;
                            cx.notify();
                        })),
                )
                .child(
                    choice(
                        "atlas-labels",
                        tr("Pin labels"),
                        view.labels && !view.pins_hidden,
                    )
                    .aria_selected(view.labels && !view.pins_hidden)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let state = app.materials.journal.maps.edit(id);
                        state.labels = state.pins_hidden || !state.labels;
                        state.pins_hidden = false;
                        cx.notify();
                    })),
                );
        }
        bar = bar.child(div().flex_1());
        for level in quill_design::journal::MAP_ZOOM {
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
                            state.pins_hidden = false;
                            cx.notify();
                        })),
                ),
            );
        }
        if let Some(layer) = overlay {
            let mut opacity = row()
                .child(
                    button("clear-overlay", format!("{} ×", layer.title))
                        .max_w(px(190.))
                        .truncate()
                        .aria_label(format!("{} · {}", tr("Hide overlay"), layer.title))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.materials.journal.maps.edit(id).overlay = None;
                            cx.notify();
                        })),
                )
                .child(label(tr("Opacity")));
            for value in [25u8, 50, 75, 100] {
                let selected = value == view.opacity();
                opacity = opacity.child(
                    choice(
                        ("atlas-alpha", value as usize),
                        format!("{value}%"),
                        selected,
                    )
                    .aria_selected(selected)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.materials.journal.maps.edit(id).opacity = Some(value);
                        cx.notify();
                    })),
                );
            }
            pane = pane.child(opacity);
        } else if view.overlay.is_some() {
            pane = pane.child(
                button("clear-stale-overlay", tr("Could not open this image.")).on_click(
                    cx.listener(move |app, _, _, cx| {
                        app.materials.journal.maps.edit(id).overlay = None;
                        cx.notify();
                    }),
                ),
            );
        }
        if !self.covers.is_empty() {
            let mut covers = row().child(label(tr("Image overlay")));
            for (i, layer) in self.covers.into_iter().enumerate() {
                let target = layer.id;
                let active = view.overlay == Some(target);
                covers = covers.child(
                    choice(("atlas-overlay", i), layer.title.clone(), active)
                        .max_w(px(190.))
                        .truncate()
                        .aria_selected(active)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let state = app.materials.journal.maps.edit(id);
                            state.overlay = (state.overlay != Some(target)).then_some(target);
                            cx.notify();
                        })),
                );
            }
            pane = pane.child(covers);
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
        views.edit(a).overlay = Some(b);
        assert_eq!(views.edit(a).opacity(), 50);
        views.invalidate(b);
        assert!(views.get(b).is_none());
        assert!(views.edit(a).overlay.is_none());
        for _ in 0..MAP_LIMIT {
            views.edit(Uuid::new_v4()).open = true;
        }
        assert_eq!(views.0.len(), MAP_LIMIT);
    }
}
