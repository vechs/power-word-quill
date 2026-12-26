//! Inline images are scoped to one material. Only the document's own IDs
//! resolve. No URI, path or link to a different note is a picture source.
use super::*;
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Illustration {
    pub id: Uuid,
    pub alt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<Arc<str>>,
}

impl Illustration {
    fn valid(&self) -> bool {
        !self.id.is_nil()
            && !self.alt.trim().is_empty()
            && self.alt.len() <= 240
            && !self.alt.contains(char::is_control)
    }
}

impl Material {
    pub(super) fn valid_images(&self) -> bool {
        self.images.is_empty()
            || (self.kind != Kind::Knowledge
                && self.images.len() <= 4
                && self.images.iter().enumerate().all(|(i, image)| {
                    image.valid() && self.images[..i].iter().all(|other| other.id != image.id)
                }))
    }
}

// Keep only one document's decoded illustrations. Do not keep a pixel
// buffer per entry in the campaign, or put decoded images in drafts.
#[derive(Default)]
pub(super) struct Gallery {
    scope: Option<(Key, u64)>,
    images: BTreeMap<Uuid, Arc<gpui::Image>>,
}

impl Gallery {
    pub(super) fn put(&mut self, key: Key, version: u64, id: Uuid, image: Arc<gpui::Image>) {
        if self.scope != Some((key, version)) {
            self.scope = Some((key, version));
            self.images.clear();
        }
        if self.images.len() >= 4 && !self.images.contains_key(&id) {
            self.images.clear();
        }
        self.images.insert(id, image);
    }

    pub(super) fn retain_visible(&mut self, data: Option<&Snapshot>) {
        if let Some(((true, id), version)) = self.scope
            && !data.is_some_and(|s| s.items.iter().any(|i| i.id == id && i.version == version))
        {
            *self = Self::default();
        }
    }

    pub(super) fn copy_into(&self, item: &mut Material) -> bool {
        let scope = (item.key(), item.version);
        for image in &mut item.images {
            if image.png.is_none() {
                let Some(loaded) = self
                    .images
                    .get(&image.id)
                    .filter(|_| self.scope == Some(scope))
                else {
                    return false;
                };
                image.png = Some(STANDARD.encode(&loaded.bytes).into());
            }
        }
        true
    }
}

pub(super) fn marker(line: &str) -> Option<Uuid> {
    line.trim()
        .strip_prefix("![[image:")?
        .strip_suffix("]]")?
        .parse()
        .ok()
}

fn remove(text: &str, id: Uuid) -> String {
    text.split_inclusive('\n')
        .filter(|line| marker(line) != Some(id))
        .collect()
}

fn place(text: &str, caret: usize, id: Uuid) -> String {
    // Keep the current paragraph and move only this illustration, even when
    // the cursor is inside a selection or after a surrogate pair.
    let mut offset = 0;
    let mut out = String::new();
    let mut placed = false;
    for line in text.split_inclusive('\n') {
        offset += line.encode_utf16().count();
        if marker(line) != Some(id) {
            out.push_str(line);
        }
        if !placed && (caret < offset || (caret == offset && !line.ends_with('\n'))) {
            insert(&mut out, id);
            placed = true;
        }
    }
    if !placed {
        insert(&mut out, id);
    }
    out
}

fn insert(text: &mut String, id: Uuid) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("![[image:{id}]]\n"));
}

impl Desktop {
    pub(super) fn illustration(
        &self,
        item: &Material,
        picture: &Illustration,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let key = item.key();
        let id = picture.id;
        let version = item.version;
        let name = picture.alt.clone();
        let mut card = stack()
            .gap_1()
            .id(format!("illustration-{id}"))
            .aria_label(name.clone());
        let cache = &self.materials.gallery;
        if let Some(bytes) = cache
            .images
            .get(&id)
            .filter(|_| cache.scope == Some((key, version)))
        {
            card = card.child(
                gpui::img(Arc::clone(bytes))
                    .w_full()
                    .h(px(270.))
                    .object_fit(gpui::ObjectFit::Contain),
            );
        } else {
            let png = picture.png.clone();
            card = card.child(
                row().child(
                    button(format!("image-{id}"), tr("View image"))
                        .aria_label(format!("{} · {}", tr("View image"), name))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(bytes) = png.as_deref() {
                                if let Some(image) = decode_image(bytes) {
                                    app.materials.gallery.put(key, version, id, image);
                                } else {
                                    app.error = Some(tr("Could not open this image.").into());
                                }
                            } else if key.0 {
                                app.request_materials(Action::Image(key.1, version, Some(id)), cx);
                            }
                            cx.notify();
                        })),
                ),
            );
        }
        card.child(label(name).whitespace_normal())
    }

    pub(super) fn illustration_editor(&self, edit: &Editor, cx: &Context<Self>) -> Div {
        let mut panel = stack().gap_2();
        for (i, (id, alt, _)) in edit.descriptions.iter().enumerate() {
            let id = *id;
            let body = edit.body.clone();
            panel = panel.child(
                row()
                    .child(label(format!("{}", i + 1)))
                    .child(
                        input(("image-alt", i), alt, tr("Image description"))
                            .flex_1()
                            .min_w(px(140.)),
                    )
                    .child(
                        button(("place-image", i), tr("Place after paragraph")).on_click(
                            cx.listener(move |_, _, window, cx| {
                                body.update(cx, |state, cx| {
                                    let caret = state
                                        .selected_range(window, cx)
                                        .map_or(usize::MAX, |sel| sel.end);
                                    state.emplace(&place(state.as_str(), caret, id), cx);
                                });
                            }),
                        ),
                    )
                    .child(
                        tool_button(("remove-image", i), "remove.svg", tr("Remove image"))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(e) = &mut app.materials.edit {
                                    e.item.images.retain(|p| p.id != id);
                                    e.descriptions.retain(|p| p.0 != id);
                                    e.body.update(cx, |state, cx| {
                                        state.emplace(&remove(state.as_str(), id), cx)
                                    });
                                    app.materials.gallery.images.remove(&id);
                                    app.material_changed(cx);
                                }
                            })),
                    ),
            );
        }
        if edit.item.images.len() < 4 {
            panel = panel.child(
                row().child(
                    button("add-illustration", tr("Add inline PNG"))
                        .on_click(cx.listener(|app, _, _, cx| app.attach_handout(true, cx))),
                ),
            );
        }
        if !edit.item.images.is_empty() {
            panel = panel
                .child(label(tr("All readers can see every attached image.")).whitespace_normal());
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_an_image_between_paragraphs_without_replacing_selected_text() {
        let id = Uuid::new_v4();
        let text = "🗺\nHarbour\nPier";
        let first = place(text, 2, id);
        assert_eq!(first, format!("🗺\n![[image:{id}]]\nHarbour\nPier"));
        let moved = place(&first, first.encode_utf16().count(), id);
        assert_eq!(moved, format!("{text}\n![[image:{id}]]\n"));
        assert_eq!(remove(&first, id), text);
        assert!(marker("![[image:https://example.org/a]]").is_none());
        assert!(marker(&format!("caption ![[image:{id}]]")).is_none());
    }

    #[test]
    fn label_and_byte_lifecycle() {
        let mut note = Material::new(Kind::Note, "Test".into(), "Map".into());
        let id = Uuid::new_v4();
        let image = Illustration {
            id,
            alt: "Ferry".into(),
            png: Some("bytes".into()),
        };
        note.images.push(image.clone());
        assert!(note.valid_images());
        let saved = serde_json::to_value(&note).expect("note");
        let mut copy: Material = serde_json::from_value(saved).expect("round trip");
        assert_eq!(copy.images[0].png.as_deref(), Some("bytes"));
        copy.images[0].png = None;
        assert!(!Gallery::default().copy_into(&mut copy));
        assert!(
            serde_json::to_value(&copy).expect("note")["images"][0]
                .get("png")
                .is_none()
        );
        copy.images.push(image);
        assert!(!copy.valid_images());
        note.images[0].alt = "   ".into();
        assert!(!note.valid_images());
    }
}
