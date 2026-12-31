//! Numbered hotspots are private annotations on a journal cover. A pin only
//! points at a linked private record and never contains a URL or a file path.
mod layers;
use super::*;
use gpui::{Bounds, Pixels, Point, relative};
pub(super) use layers::Views;
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Pin {
    x: u16,
    y: u16,
}
pub(in crate::ui) enum SceneDraft {
    Handout,
    Location(Vec<(Uuid, f32, f32)>),
}

impl SceneDraft {
    pub(super) fn material(self, name: String, png: String, book: &Book) -> Material {
        let kind = match self {
            Self::Handout => Kind::Handout,
            Self::Location(_) => Kind::Knowledge,
        };
        let mut item = Material::new(kind, name.clone(), name.clone());
        item.sources.push(Source {
            label: name,
            target: SourceTarget::Foundry,
        });
        item.has_image = true;
        item.png = Some(png);
        if let Self::Location(points) = self {
            item.category = "Location".into();
            let notes: BTreeSet<_> = book
                .items
                .iter()
                .filter(|target| {
                    matches!(target.kind, Kind::Note | Kind::Knowledge)
                        && target.author.is_none()
                        && target.visibility == Audience::Private
                        && target
                            .sources
                            .iter()
                            .any(|s| s.target == SourceTarget::Foundry)
                })
                .map(|m| m.id)
                .collect();
            for (id, x, y) in points {
                if notes.contains(&id)
                    && let Some(pin) = Pin::from_fraction(x, y)
                {
                    item.links.push(id);
                    item.pins.insert(id, pin);
                }
            }
        }
        item
    }
}

impl Pin {
    fn place(bounds: Bounds<Pixels>, point: Point<Pixels>) -> Option<Self> {
        let local = point - bounds.origin;
        Self::from_fraction(
            f32::from(local.x) / f32::from(bounds.size.width),
            f32::from(local.y) / f32::from(bounds.size.height),
        )
    }

    pub(super) fn from_fraction(x: f32, y: f32) -> Option<Self> {
        let coordinate = |value: f32| {
            (0.0..=1.0)
                .contains(&value)
                .then(|| (value * f32::from(u16::MAX)).round() as u16)
        };
        Some(Self {
            x: coordinate(x)?,
            y: coordinate(y)?,
        })
    }

    fn fraction(self) -> (f32, f32) {
        let n = f32::from(u16::MAX);
        (f32::from(self.x) / n, f32::from(self.y) / n)
    }
}

fn aspect(bytes: &[u8]) -> Option<f32> {
    if bytes.get(..16)? != b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    ((1..=2048).contains(&width) && (1..=2048).contains(&height))
        .then(|| width as f32 / height as f32)
}

impl Material {
    pub(super) fn shared_atlas_map(&self) -> bool {
        self.author.is_some()
            && self.has_image
            && (self.kind == Kind::Handout
                || (self.kind == Kind::Knowledge
                    && quill_design::journal::location(&self.category)))
    }

    pub(super) fn is_map(&self) -> bool {
        self.author.is_none()
            && self.has_image
            && self.png.is_some()
            && (self.kind == Kind::Handout
                || (self.kind == Kind::Knowledge
                    && (!self.pins.is_empty() || quill_design::journal::location(&self.category))))
    }

    // Check only the 24-byte header when listing candidates. The selected
    // overlay must also pass the bounded decoder used for the original cover.
    fn compatible_cover(&self, base: Uuid, ratio: f32) -> bool {
        if self.id == base
            || self.author.is_some()
            || self.visibility != Audience::Private
            || !self.has_image
        {
            return false;
        }
        self.png
            .as_deref()
            .and_then(|s| s.get(..32))
            .and_then(|prefix| STANDARD.decode(prefix).ok())
            .and_then(|bytes| aspect(&bytes))
            == Some(ratio)
    }

    fn maps(&self, target: Uuid) -> bool {
        self.is_map() && self.links.contains(&target) && self.pins.contains_key(&target)
    }

    fn mark(&mut self, target: Uuid, pin: Pin) -> bool {
        if self.author.is_some()
            || self.kind != Kind::Knowledge
            || !self.has_image
            || !self.links.contains(&target)
        {
            return false;
        }
        self.pins.insert(target, pin);
        true
    }
}

impl Editor {
    pub(super) fn change_cover(&mut self, image: Option<&Arc<gpui::Image>>) {
        self.item.pins.clear();
        self.pin_target = None;
        self.cover = image.map(Arc::clone);
    }
}

/// Only keep IDs. A breadcrumb is usable while all its links still exist in
/// this campaign, even if an earlier map has been unlinked or deleted.
#[derive(Default)]
pub(super) struct Trail(Vec<Uuid>);

impl Trail {
    fn path(&self, book: &Book, target: Uuid) -> Vec<Uuid> {
        let mut path = vec![target];
        if self.0.last() == Some(&target) {
            let mut next = target;
            for &id in self.0.iter().rev().skip(1) {
                if !book.items.iter().any(|m| m.id == id && m.maps(next)) {
                    break;
                }
                path.push(id);
                next = id;
            }
        }
        path.reverse();
        path
    }

    fn follow(&mut self, book: &Book, from: Uuid, to: Uuid) -> bool {
        if !book.items.iter().any(|m| m.id == from && m.maps(to))
            || !book.items.iter().any(|m| m.id == to && m.author.is_none())
        {
            return false;
        }
        self.0 = self.path(book, from);
        quill_design::journal::visit_map(&mut self.0, to);
        true
    }
}

impl Desktop {
    fn follow_pin(&mut self, from: Uuid, to: Uuid, cx: &mut Context<Self>) {
        let m = &mut self.materials;
        if m.edit.is_none() && m.share.is_none() && m.journal.trail.follow(&m.book, from, to) {
            self.knowledge_read((false, to), cx);
        }
    }

    pub(super) fn map_trail(&self, item: &Material, cx: &Context<Self>) -> Option<Div> {
        if item.author.is_some() {
            return None;
        }
        let m = &self.materials;
        let id = item.id;
        let mut path = m.journal.trail.path(&m.book, id);
        path.pop();
        let mut trail = row().child(glyph("pin.svg", 16., ACCENT));
        if path.is_empty() {
            let mut parents = m.book.items.iter().filter(|v| v.maps(id)).peekable();
            parents.peek()?;
            trail = trail.child(label(tr("Pinned on")));
            for (i, parent) in parents.enumerate() {
                let target = parent.id;
                trail = trail.child(
                    button(("parent-map", i), parent.title.clone())
                        .max_w(px(175.))
                        .truncate()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if app
                                .materials
                                .find((false, target))
                                .is_some_and(|v| v.maps(id))
                            {
                                app.knowledge_read((false, target), cx);
                            }
                        })),
                );
            }
        } else {
            for (i, target) in path.into_iter().enumerate() {
                let source = m.find((false, target))?;
                trail = trail
                    .child(
                        button(("map-trail", i), source.title.clone())
                            .max_w(px(175.))
                            .truncate()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let m = &mut app.materials;
                                let mut path = m.journal.trail.path(&m.book, id);
                                if path.get(i) == Some(&target)
                                    && m.edit.is_none()
                                    && m.share.is_none()
                                {
                                    path.truncate(i + 1);
                                    m.journal.trail.0 = path;
                                    app.knowledge_read((false, target), cx);
                                }
                            })),
                    )
                    .child(label("›"));
            }
            trail = trail.child(label(item.title.clone()).truncate());
        }
        Some(trail)
    }

    pub(super) fn journal_map(
        &self,
        item: &Material,
        editor: Option<&Editor>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if editor.is_none() && item.shared_atlas_map() {
            // Only a deliberately requested cover of this exact revision.
            // Shared maps never consult the private pin or overlay stores.
            let (_, _, image) = self
                .materials
                .image
                .as_ref()
                .filter(|(key, version, _)| *key == item.key() && *version == item.version)?;
            let ratio = aspect(&image.bytes)?;
            let map = div()
                .relative()
                .w_full()
                .aspect_ratio(ratio)
                .max_w(px(470. * ratio))
                .flex_none()
                .self_center()
                .child(
                    gpui::img(Arc::clone(image))
                        .absolute()
                        .size_full()
                        .rounded_md()
                        .object_fit(gpui::ObjectFit::Fill),
                );
            let (map, labels) = annotate(map, &item.text);
            return Some(stack().child(map).children(labels));
        }
        if editor.is_none() && !item.is_map()
            || editor.is_some()
                && (item.author.is_some() || item.kind != Kind::Knowledge || !item.has_image)
        {
            return None;
        }
        let image = match editor {
            Some(edit) => Arc::clone(edit.cover.as_ref()?),
            None => self.knowledge_image(item)?,
        };
        let ratio = aspect(&image.bytes)?;
        let editing = editor.is_some();
        let id = item.id;
        let defaults = layers::View::default();
        let view = self
            .materials
            .journal
            .maps
            .get(id)
            .filter(|_| !editing)
            .unwrap_or(&defaults);
        let zoom = f32::from(view.zoom.max(1));
        let mut legend = layers::Legend::default();
        let selected = editor
            .and_then(|e| e.pin_target)
            .filter(|target| item.links.contains(target));
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measure = Rc::clone(&bounds);
        let mut map = div()
            .id("journal-map")
            .relative()
            .w(relative(zoom))
            .aspect_ratio(ratio)
            .max_w(px(470. * ratio * zoom))
            .flex_none()
            .my_3()
            .self_center()
            .child(
                gpui::img(image)
                    .absolute()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Fill)
                    .rounded_md(),
            )
            .child(
                gpui::canvas(move |area, _, _| measure.set(area), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .when_some(selected, |map, target| {
                map.cursor_pointer()
                    .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
                        if !event.is_keyboard()
                            && let Some(pin) = Pin::place(bounds.get(), event.position())
                            && app.materials.find((false, target)).is_some()
                            && let Some(edit) = &mut app.materials.edit
                            && edit.item.id == id
                            && edit.pin_target == Some(target)
                            && edit.item.mark(target, pin)
                        {
                            edit.pin_target = None;
                            app.material_changed(cx);
                        }
                    }))
            });
        let overlay = view.overlay.and_then(|target| {
            let layer = self.materials.find((false, target))?;
            if !item.links.contains(&target) || !layer.compatible_cover(id, ratio) {
                return None;
            }
            let image = self.knowledge_image(layer)?;
            (aspect(&image.bytes) == Some(ratio)).then_some((layer, image))
        });
        if let Some((_, image)) = &overlay {
            map = map.child(
                gpui::img(Arc::clone(image))
                    .absolute()
                    .size_full()
                    .rounded_md()
                    .object_fit(gpui::ObjectFit::Fill)
                    .opacity(f32::from(view.opacity()) / 100.),
            );
        }
        let mut key = row();
        let mut count = 0;
        for (i, target) in item.links.iter().copied().enumerate() {
            let Some(link) = self.materials.find((false, target)) else {
                continue;
            };
            if !editing {
                legend.cover(link, id, ratio, view);
            }
            let position = item.pins.get(&target);
            if !editing && position.is_none() {
                continue;
            }
            count = i + 1;
            if !editing && !legend.add(link, view) {
                continue;
            }
            let title = link.title.clone();
            let choose = || {
                cx.listener(move |app, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if !editing {
                        app.follow_pin(id, target, cx);
                    } else if let Some(edit) = &mut app.materials.edit
                        && edit.item.id == id
                    {
                        edit.pin_target = (edit.pin_target != Some(target)).then_some(target);
                        cx.notify();
                    }
                })
            };
            let active = selected == Some(target);
            if let Some(pin) = position.filter(|_| !view.pins_hidden) {
                let (x, y) = pin.fraction();
                let tip = title.clone();
                map = map.child(
                    control(("map-pin", count))
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .mt(px(-12.))
                        .ml(px(-12.))
                        .h(px(24.))
                        .when(!view.labels, |v| v.w(px(24.)))
                        .when(view.labels, |v| {
                            v.min_w(px(24.)).max_w(px(140.)).when(x > 0.5, |v| {
                                v.ml(px(0.))
                                    .left(gpui::auto())
                                    .right(relative(1. - x))
                                    .mr(px(-12.))
                            })
                        })
                        .p_0()
                        .rounded_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .border_2()
                        .border_color(color(BACKGROUND))
                        .bg(if active {
                            color(ACCENT)
                        } else {
                            rgb(collection_color(link))
                        })
                        .text_color(color(PANEL))
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .aria_label(format!("{count} · {title}"))
                        .child(count.to_string())
                        .when(view.labels, |v| {
                            v.px_2()
                                .gap_1()
                                .child(div().min_w_0().truncate().child(title.clone()))
                        })
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(tip.clone())).into())
                        .on_click(choose()),
                );
            }
            let caption = if position.is_some() && link.is_map() {
                format!("{count} · {title}  › {}", tr("Atlas"))
            } else if position.is_some() {
                format!("{count} · {title}")
            } else {
                format!("+ {title}")
            };
            key = key.child(
                choice(("map-target", count), caption, active)
                    .max_w(px(248.))
                    .truncate()
                    .on_click(choose()),
            );
        }
        let (map, labels) = if editing || view.pins_hidden {
            (map, None)
        } else {
            annotate(map, &item.text)
        };
        let mut pane = stack().gap_1();
        if !editing {
            pane = pane.child(legend.controls(id, view, overlay.map(|(layer, _)| layer), cx));
        }
        pane = if zoom > 1. {
            pane.child(
                div()
                    .id(SharedString::from(format!("atlas-zoom-{id}")))
                    .overflow_scroll()
                    .min_w_0()
                    .w_full()
                    .max_h(px(498.))
                    .px_3()
                    .child(map),
            )
        } else {
            pane.child(map)
        };
        if editing {
            pane = pane.child(
                label(if count == 0 {
                    tr("Link an entry to place a map pin.")
                } else if selected.is_some() {
                    tr("Click the map to place or move the pin.")
                } else {
                    tr("Select a linked entry to pin it on this map.")
                })
                .whitespace_normal(),
            );
        }
        if let Some(target) = selected.filter(|t| item.pins.contains_key(t)) {
            key = key.child(button("remove-pin", tr("Remove pin")).on_click(cx.listener(
                move |app, _, _, cx| {
                    if let Some(edit) = &mut app.materials.edit
                        && edit.item.id == id
                        && edit.pin_target == Some(target)
                    {
                        edit.item.pins.remove(&target);
                        edit.pin_target = None;
                        app.material_changed(cx);
                    }
                },
            )));
        }
        Some(pane.child(key).children(labels))
    }
}

fn annotate<T: ParentElement>(mut map: T, body: &str) -> (T, Option<Div>) {
    let mut labels = row();
    let mut any = false;
    for (i, point) in quill_design::journal::map_annotations(body).enumerate() {
        any = true;
        let name = format!("M{}", i + 1);
        let description = format!("{name} · {}", point.label);
        labels = labels.child(label(description.clone()).whitespace_normal());
        map = map.child(
            div()
                .id(("atlas-note", i))
                .absolute()
                .left(relative(f32::from(point.x) / 100.))
                .top(relative(f32::from(point.y) / 100.))
                .mt(px(-12.))
                .ml(px(-15.))
                .w(px(30.))
                .h(px(24.))
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(color(BACKGROUND))
                .bg(color(ACCENT))
                .text_color(color(BACKGROUND))
                .text_size(px(12.))
                .child(name)
                .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(description.clone())).into()),
        );
    }
    (map, any.then_some(labels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn foundry_location_keeps_only_private_local_notes_at_the_projected_positions() {
        let note = || {
            let mut material = Material::new(Kind::Note, "Pier".into(), "Text".into());
            material.sources.push(Source {
                label: "Pier".into(),
                target: SourceTarget::Foundry,
            });
            material
        };
        let mut book = Book::default();
        let target = note();
        let id = target.id;
        let mut linked_location = note();
        linked_location.kind = Kind::Knowledge;
        let town = linked_location.id;
        let mut shared = note();
        shared.author = Some(Uuid::new_v4());
        let mut plain = note();
        plain.sources.clear();
        let points = vec![
            (id, 0.25, 1.),
            (town, 0.5, 0.25),
            (shared.id, 0.7, 0.),
            (plain.id, 0.3, 0.5),
            (Uuid::new_v4(), 0.5, 0.6),
        ];
        book.items = vec![target, linked_location, shared, plain];
        let location = SceneDraft::Location(points).material("Coast".into(), "PNG".into(), &book);
        assert!(location.kind == Kind::Knowledge && location.visibility == Audience::Private);
        assert_eq!(location.category, "Location");
        assert_eq!(location.links, [id, town]);
        assert!(location.maps(id));
        assert_eq!(location.pins.len(), 2);
        let (x, y) = location.pins[&id].fraction();
        assert!((x - 0.25).abs() < 0.0001 && (y - 1.).abs() < f32::EPSILON);
        assert!(Pin::from_fraction(f32::NAN, 0.5).is_none());
        let handout = SceneDraft::Handout.material("Coast".into(), "PNG".into(), &book);
        assert!(handout.kind == Kind::Handout && handout.visibility == Audience::Private);
        assert!(handout.links.is_empty() && handout.pins.is_empty());
        assert!(handout.is_map());
        let mut coast = SceneDraft::Location(vec![]).material("Coast".into(), "PNG".into(), &book);
        assert!(coast.is_map());
        coast.category = "Locations".into();
        assert!(coast.is_map());
        coast.author = Some(Uuid::new_v4());
        assert!(!coast.is_map());
        assert!(coast.shared_atlas_map());
        coast.has_image = false;
        assert!(!coast.shared_atlas_map());
    }

    #[test]
    fn atlas_route_follows_nested_maps_without_cycles_or_stale_targets() {
        let map = |name: &str| {
            let mut m = Material::new(Kind::Knowledge, name.into(), "Map".into());
            m.has_image = true;
            m.png = Some(String::new());
            m
        };
        let mut book = Book::default();
        let [mut coast, mut city, inn] = ["Coast", "Town", "Inn"].map(map);
        let (a, b, c) = (coast.id, city.id, inn.id);
        let pin = Pin { x: 1, y: 2 };
        coast.links = vec![b];
        city.links = vec![a, c];
        assert!(coast.mark(b, pin));
        assert!(city.mark(a, pin));
        assert!(city.mark(c, pin));
        assert!(coast.is_map());
        assert!(!inn.is_map());
        book.items = vec![coast, city, inn];
        let mut trail = Trail::default();
        assert!(trail.follow(&book, a, b));
        assert!(trail.follow(&book, b, a));
        assert_eq!(trail.path(&book, a), [a]);
        assert!(trail.follow(&book, a, b));
        assert!(trail.follow(&book, b, c));
        assert_eq!(trail.path(&book, c), [a, b, c]);
        assert_eq!(trail.path(&book, b), [b]);
        book.items[0].unlink(b);
        assert_eq!(trail.path(&book, c), [b, c]);
        assert!(!trail.follow(&book, a, b));
        book.items[1].author = Some(Uuid::new_v4());
        assert_eq!(trail.path(&book, c), [c]);
        assert!(!trail.follow(&book, b, c));
    }

    #[test]
    fn overlays_require_proportional_private_static_covers() {
        let base = Uuid::new_v4();
        let mut layer = Material::new(Kind::Knowledge, "Old roads".into(), String::new());
        layer.has_image = true;
        let mut bytes = Vec::new();
        let encoder = png::Encoder::new(&mut bytes, 4, 2);
        encoder
            .write_header()
            .expect("header")
            .write_image_data(&[0; 8])
            .expect("pixels");
        let img = clean_png(bytes).expect("static layer");
        let ratio = aspect(&img.bytes).expect("bounds");
        layer.png = Some(STANDARD.encode(&img.bytes));
        assert!(layer.compatible_cover(base, ratio));
        assert!(!layer.compatible_cover(base, 1.));
        assert!(!layer.compatible_cover(layer.id, ratio));
        layer.author = Some(Uuid::new_v4());
        assert!(!layer.compatible_cover(base, ratio));
        layer.author = None;
        layer.png = Some(STANDARD.encode([0; 24]));
        assert!(!layer.compatible_cover(base, ratio));
    }

    #[test]
    fn pin_coordinates_scale_and_reject_outside_clicks() {
        let area = Bounds::new(point(px(100.), px(20.)), size(px(400.), px(250.)));
        let spot = Pin::place(area, point(px(400.), px(145.))).expect("inside");
        let (x, y) = spot.fraction();
        assert!((x - 0.75).abs() < 0.00001 && (y - 0.5).abs() < 0.00001);
        assert!(Pin::place(area, point(px(90.), px(145.))).is_none());
        assert!(Pin::place(Bounds::default(), point(px(0.), px(0.))).is_none());
    }

    #[test]
    fn only_private_linked_destinations_can_be_pinned() -> Result<(), serde_json::Error> {
        let mut map = Material::new(Kind::Knowledge, "Bay".into(), "Coast".into());
        let target = Uuid::new_v4();
        let pin = Pin { x: 19, y: 38 };
        map.has_image = true;
        assert!(!map.mark(target, pin));
        map.links.push(target);
        assert!(map.mark(target, pin));
        let mut map: Material = serde_json::from_value(serde_json::to_value(map)?)?;
        assert!(map.pins.get(&target) == Some(&pin));
        map.unlink(target);
        assert!(map.pins.is_empty());
        map.links.push(target);
        map.author = Some(Uuid::new_v4());
        assert!(!map.mark(target, pin));
        Ok(())
    }
}
