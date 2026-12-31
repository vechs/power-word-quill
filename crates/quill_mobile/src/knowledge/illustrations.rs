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
        let mut view = card().child(label(picture.alt.clone()).text_color(rgb(colours().text)));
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

// A paragraph is a non-empty source line other than an image placement. The
// editor never rewrites other lines or changes their original line endings.
fn paragraph(line: &str) -> bool {
    !line.trim().is_empty() && marker(line).is_none()
}

fn position(text: &str, id: &str) -> Option<usize> {
    let mut n = 0;
    for line in text.lines() {
        if marker(line) == Some(id) {
            return Some(n);
        }
        n += usize::from(paragraph(line));
    }
    None
}

fn place(text: &mut String, id: &str, after: Option<usize>) -> bool {
    let mut updated = String::new();
    let mut n = 0;
    let mut placed = false;
    for line in text.split_inclusive('\n') {
        if marker(line) == Some(id) {
            continue;
        }
        updated.push_str(line);
        if paragraph(line) {
            n += 1;
            if Some(n) == after {
                if !line.ends_with('\n') {
                    updated.push('\n');
                }
                updated.push_str(&format!("![[image:{id}]]\n"));
                placed = true;
            }
        }
    }
    if after.is_some() && !placed {
        return false;
    }
    *text = updated;
    true
}

pub(super) fn described(images: &[MaterialImage]) -> bool {
    images.len() <= 4
        && images.iter().all(|v| {
            !v.alt.trim().is_empty() && v.alt.len() <= 240 && !v.alt.chars().any(char::is_control)
        })
}

// Number real paragraphs the same way as the placement control, including
// after page breaks in a single very long paragraph.
fn numbered_text(text: &str, offset: usize, length: usize, images: &[MaterialImage]) -> String {
    use std::fmt::Write;
    let prefix = &text[..offset];
    let mut number = prefix.lines().filter(|line| paragraph(line)).count();
    let mut result = String::new();
    for (index, line) in text[offset..offset + length].lines().enumerate() {
        if let Some(id) = marker(line)
            && let Some((slot, image)) = images.iter().enumerate().find(|(_, i)| i.id == id)
        {
            let desc = if image.alt.is_empty() {
                tr("Image description")
            } else {
                &image.alt
            };
            writeln!(result, "▧ {} · {}", slot + 1, desc).expect("String");
        } else if paragraph(line) && (index > 0 || offset == 0 || prefix.ends_with('\n')) {
            number += 1;
            writeln!(result, "{number}  {line}").expect("String");
        } else {
            writeln!(result, "{line}").expect("String");
        }
    }
    result
}

impl Reader {
    pub(super) fn preview_png(&self, key: String, png: &str) -> Option<AnyElement> {
        let mut cache = self.knowledge.covers.borrow_mut();
        if !cache.contains_key(&key) {
            let bytes = STANDARD.decode(png).ok()?;
            cache.insert(
                key.clone(),
                Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes)),
            );
        }
        Some(
            gpui::img(Arc::clone(cache.get(&key)?))
                .w_full()
                .h(px(150.))
                .object_fit(gpui::ObjectFit::Contain)
                .rounded_lg()
                .into_any_element(),
        )
    }

    pub(super) fn review_text(&self, item: &quill_sync::SharedMaterial, cx: &Context<Self>) -> Div {
        if item.images.is_empty() {
            return self.draft_text(&item.text, cx);
        }
        // Placement edits need literal paragraph numbers and image order.
        let pages = journal::sections(&item.text);
        let page = self.knowledge.body_page.min(pages.len().saturating_sub(1));
        let Some(section) = pages.get(page) else {
            return div();
        };
        let offset = pages[..page].iter().map(|p| p.len()).sum();
        let preview = numbered_text(&item.text, offset, section.len(), &item.images);
        stack()
            .children(journal::page_controls(page, pages.len(), cx, |k, page| {
                k.body_page = page
            }))
            .child(preview)
    }

    pub(super) fn edit_illustrations(
        &self,
        item: &quill_sync::SharedMaterial,
        cx: &Context<Self>,
    ) -> Div {
        let mut panel = stack();
        if !item.images.is_empty() {
            panel = panel.child(label(tr("All readers can see every attached image.")));
        }
        for (index, image) in item.images.iter().enumerate() {
            let mut section = card();
            if let Some(png) = &image.png {
                section =
                    section.children(self.preview_png(format!("shared:preview:{}", image.id), png));
            } else if let Some(entry) = self.selected_entry().filter(|e| e.shared)
                && let Some(source) = self
                    .state
                    .shared
                    .items
                    .iter()
                    .find(|m| m.id == item.id && m.version == item.version)
                && let Some(existing) = source.images.iter().find(|i| i.id == image.id)
            {
                section = section.child(self.illustration(entry, index, existing, cx));
            }
            let key = image.id.clone();
            let pos = position(&item.text, &key);
            let name = if image.alt.is_empty() {
                tr("Image description")
            } else {
                &image.alt
            };
            let heading = format!("{} · {}", index + 1, name);
            let alt = key.clone();
            let place_id = key.clone();
            let position_label = match pos {
                Some(n) => format!("{} · {n}", tr("Place after paragraph")),
                None => tr("Place after paragraph").to_owned(),
            };
            panel = panel.child(
                section
                    .child(label(heading).text_color(rgb(colours().text)))
                    .child(
                        row()
                            .child(
                                action(
                                    ("describe-picture", index),
                                    tr("Image description"),
                                    image.alt.is_empty(),
                                    cx,
                                    move |r| r.prompt(Input::Description(alt.clone())),
                                )
                                .aria_label(format!(
                                    "{} {}",
                                    tr("Image description"),
                                    index + 1
                                )),
                            )
                            .child(action(
                                ("place-picture", index),
                                position_label,
                                false,
                                cx,
                                move |r| r.prompt(Input::Placement(place_id.clone())),
                            ))
                            .child(
                                action(
                                    ("remove-picture", index),
                                    tr("Remove image"),
                                    false,
                                    cx,
                                    move |r| {
                                        if let Some(draft) = &mut r.knowledge.update
                                            && draft.images.iter().any(|i| i.id == key)
                                        {
                                            draft.images.retain(|i| i.id != key);
                                            draft.replace_images = true;
                                            place(&mut draft.text, &key, None);
                                            r.knowledge
                                                .covers
                                                .borrow_mut()
                                                .remove(&format!("shared:preview:{key}"));
                                        }
                                    },
                                )
                                .aria_label(format!(
                                    "{} {}",
                                    tr("Remove image"),
                                    index + 1
                                )),
                            ),
                    ),
            );
        }
        if item.images.len() < 4 {
            panel = panel.child(action(
                "add-illustration",
                format!("{} · {}/4", tr("Add inline PNG"), item.images.len()),
                false,
                cx,
                |r| r.prompt(Input::Illustration),
            ));
        }
        panel
    }

    pub(super) fn illustration_prompt(&self, op: &Input) -> Option<(&'static str, String)> {
        let item = self.knowledge.update.as_ref()?;
        match op {
            Input::Description(id) => Some((
                tr("Image description"),
                item.images.iter().find(|v| &v.id == id)?.alt.clone(),
            )),
            Input::Placement(id) => Some((
                tr("Place after paragraph"),
                position(&item.text, id)
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
            )),
            _ => None,
        }
    }

    pub(super) fn stage_illustration(&mut self, op: Input, value: &str, bytes: Vec<u8>) {
        let k = &mut self.knowledge;
        if !k.sharing || k.scope.is_empty() {
            return;
        }
        let Some(item) = &mut k.update else { return };
        if item.version > 0
            && self.state.status != Status::Offline
            && !self.state.shared.can_update(&item.id, item.version)
        {
            return;
        }
        match op {
            Input::Illustration => {
                if item.images.len() >= 4 || bytes.is_empty() || bytes.len() > 512 * 1024 {
                    k.notice = tr("Choose a static PNG up to 2048 × 2048 and 512 KiB.").into();
                    return;
                }
                item.images.push(MaterialImage {
                    id: Uuid::new_v4().to_string(),
                    png: Some(Arc::new(STANDARD.encode(bytes))),
                    ..Default::default()
                });
                item.replace_images = true;
            }
            Input::Description(id) => {
                if let Some(image) = item.images.iter_mut().find(|i| i.id == id) {
                    image.alt = value.to_owned();
                    item.replace_images = true;
                }
            }
            Input::Placement(id) => {
                let count = item.text.lines().filter(|line| paragraph(line)).count();
                if !item.images.iter().any(|i| i.id == id) {
                    return;
                }
                let after = if value.is_empty() {
                    None
                } else {
                    Some(value.parse::<usize>().unwrap_or_default())
                };
                if !place(&mut item.text, &id, after) {
                    k.notice = format!("{} · 1–{count}", tr("Place after paragraph"));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod position_tests {
    use super::*;
    #[test]
    fn paragraph_numbers_survive_page_and_unicode_breaks() {
        let first = "Prologue\n\n![[image:one]]\n海";
        let text = format!("{first}港\nFinale\n");
        let images = [MaterialImage {
            id: "one".into(),
            alt: "A map".into(),
            ..Default::default()
        }];
        assert_eq!(
            numbered_text(&text, 0, first.len(), &images),
            "1  Prologue\n\n▧ 1 · A map\n2  海\n"
        );
        assert_eq!(
            numbered_text(&text, first.len(), text.len() - first.len(), &images),
            "港\n3  Finale\n"
        );
    }

    #[test]
    fn placement_preserves_unrelated_text_and_allows_removal() {
        let mut text = String::from("# 港\r\n\r\nAdventure\n![[image:other]]\nLast");
        let original = text.clone();
        assert!(!place(&mut text, "one", Some(4)));
        assert_eq!(text, original);
        assert!(place(&mut text, "one", Some(1)));
        assert_eq!(position(&text, "one"), Some(1));
        assert!(place(&mut text, "one", Some(2)));
        assert_eq!(position(&text, "one"), Some(2));
        assert_eq!(position(&text, "other"), Some(2));
        assert_eq!(text.matches("![[image:one]]").count(), 1);
        assert!(place(&mut text, "one", None));
        assert_eq!(text, original);
    }
}
