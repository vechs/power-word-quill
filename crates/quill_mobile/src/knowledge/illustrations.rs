//! Authorised server images stay out of private journal entries. A plain line
//! can place an image in the text only when this revision lists its UUID.
use super::*;
use quill_sync::MaterialImage;

pub(super) fn marker(line: &str) -> Option<&str> {
    line.trim().strip_prefix("![[image:")?.strip_suffix("]]")
}

pub(super) fn image_key(id: &str, version: u64, key: &str) -> String {
    format!("shared:{id}:{version}:{key}")
}

pub(super) struct Layout<'a> {
    images: &'a [MaterialImage],
    placed: [bool; 4],
}

impl<'a> Layout<'a> {
    pub(super) fn new(images: &'a [MaterialImage], before: &[&str]) -> Self {
        let mut layout = Self {
            images,
            placed: [false; 4],
        };
        if !images.is_empty() {
            for line in before.iter().flat_map(|section| section.lines()) {
                let _ = layout.take(line);
            }
        }
        layout
    }

    // Distinguish a repeated placement from unrelated text. Never repeat a
    // decoder, texture or button ID if a document repeats the same marker.
    pub(super) fn take(&mut self, line: &str) -> Option<(usize, Option<&'a MaterialImage>)> {
        let key = marker(line)?;
        let index = self.images.iter().position(|i| i.id == key)?;
        let previous = std::mem::replace(self.placed.get_mut(index)?, true);
        Some((index, (!previous).then_some(&self.images[index])))
    }

    pub(super) fn remaining(&self) -> impl Iterator<Item = (usize, &MaterialImage)> {
        self.images
            .iter()
            .enumerate()
            .filter(|(i, _)| self.placed.get(*i) == Some(&false))
    }
}

impl Reader {
    pub(super) fn illustration(
        &self,
        entry: &Entry,
        index: usize,
        picture: &MaterialImage,
        cx: &Context<Self>,
    ) -> Div {
        let mut view = card().child(label(picture.alt.clone()).text_color(rgb(INK)));
        let Some(id) = entry.id.strip_prefix("shared:") else {
            return view;
        };
        let version = entry.version;
        if let Some(bytes) = &picture.data {
            let mut cache = self.knowledge.covers.borrow_mut();
            let key = image_key(id, version, &picture.id);
            let image = cache.entry(key).or_insert_with(|| {
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    bytes.as_ref().clone(),
                ))
            });
            view = view.child(
                gpui::img(Arc::clone(image))
                    .w_full()
                    .h(px(240.))
                    .object_fit(gpui::ObjectFit::Contain)
                    .rounded_lg(),
            );
        } else if !self.state.shared.busy {
            let id = id.to_owned();
            let key = picture.id.clone();
            let scope = self.knowledge.scope.clone();
            view = view.child(
                action(
                    ("load-illustration", index),
                    tr("View image"),
                    false,
                    cx,
                    move |r| {
                        if r.knowledge.scope == scope
                            && r.visible_campaign()
                            && r.selected_entry().is_some_and(|e| {
                                e.id.strip_prefix("shared:") == Some(&id) && e.version == version
                            })
                            && let Some(c) = &r.client
                        {
                            c.material_illustration(&id, version, &key);
                        }
                    },
                )
                .aria_label(format!("{} · {}", tr("View image"), picture.alt)),
            );
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_placements_render_once_even_across_pages() {
        let pictures = ["one", "two", "three"].map(|id| MaterialImage {
            id: id.into(),
            ..Default::default()
        });
        let mut layout = Layout::new(&pictures, &["![[image:one]]\r\ntext"]);
        assert!(layout.take("![[image:one]]").expect("repeat").1.is_none());
        assert!(layout.take("![[image:https://example.invalid]]").is_none());
        assert!(layout.take("not a link ![[image:two]]").is_none());
        assert_eq!(
            layout
                .take("  ![[image:two]]  ")
                .expect("placement")
                .1
                .expect("picture")
                .id,
            "two"
        );
        assert_eq!(
            layout
                .remaining()
                .map(|(_, v)| v.id.as_str())
                .collect::<Vec<_>>(),
            ["three"]
        );
    }
}
