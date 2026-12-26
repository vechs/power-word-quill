//! Numbered hotspots are private annotations on a journal cover. A pin only
//! points at a linked private record and never contains a URL or a file path.
use super::*;
use gpui::{Bounds, Pixels, Point, relative};
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Pin {
    x: u16,
    y: u16,
}
impl Pin {
    fn place(bounds: Bounds<Pixels>, point: Point<Pixels>) -> Option<Self> {
        let coordinate = |position: Pixels, length: Pixels| {
            let value = f32::from(position) / f32::from(length);
            (0.0..=1.0)
                .contains(&value)
                .then(|| (value * f32::from(u16::MAX)).round() as u16)
        };
        let local = point - bounds.origin;
        Some(Self {
            x: coordinate(local.x, bounds.size.width)?,
            y: coordinate(local.y, bounds.size.height)?,
        })
    }

    fn fraction(self) -> (f32, f32) {
        let n = f32::from(u16::MAX);
        (f32::from(self.x) / n, f32::from(self.y) / n)
    }
}

fn ratio(image: &gpui::Image) -> Option<f32> {
    // Only a private copy of a bounded, decoded and re-encoded PNG reaches here.
    let width = u32::from_be_bytes(image.bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(image.bytes.get(20..24)?.try_into().ok()?);
    (width > 0 && height > 0).then(|| width as f32 / height as f32)
}

impl Material {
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

impl Desktop {
    pub(super) fn journal_map(
        &self,
        item: &Material,
        editor: Option<&Editor>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if item.author.is_some()
            || item.kind != Kind::Knowledge
            || (!item.has_image)
            || (editor.is_none() && item.pins.is_empty())
        {
            return None;
        }
        let image = match editor {
            Some(edit) => Arc::clone(edit.cover.as_ref()?),
            None => self.knowledge_image(item)?,
        };
        let ratio = ratio(&image)?;
        let editing = editor.is_some();
        let id = item.id;
        let selected = editor
            .and_then(|e| e.pin_target)
            .filter(|target| item.links.contains(target));
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measure = Rc::clone(&bounds);
        let mut map = div()
            .id("journal-map")
            .relative()
            .w_full()
            .aspect_ratio(ratio)
            .max_w(px(470. * ratio))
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
        let mut key = row();
        let mut count = 0;
        for (i, target) in item.links.iter().copied().enumerate() {
            let Some(link) = self.materials.find((false, target)) else {
                continue;
            };
            let position = item.pins.get(&target);
            if !editing && position.is_none() {
                continue;
            }
            count = i + 1;
            let title = link.title.clone();
            let choose = || {
                cx.listener(move |app, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if !editing {
                        app.open_material_link((false, target), cx);
                    } else if let Some(edit) = &mut app.materials.edit
                        && edit.item.id == id
                    {
                        edit.pin_target = (edit.pin_target != Some(target)).then_some(target);
                        cx.notify();
                    }
                })
            };
            let active = selected == Some(target);
            if let Some(pin) = position {
                let (x, y) = pin.fraction();
                let tip = title.clone();
                map = map.child(
                    control(("map-pin", count))
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .mt(px(-12.))
                        .ml(px(-12.))
                        .size(px(24.))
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
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(tip.clone())).into())
                        .on_click(choose()),
                );
            }
            let caption = if position.is_some() {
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
        if count == 0 && !editing {
            return None;
        }
        let mut pane = stack().gap_1().child(map);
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
        Some(pane.child(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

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
