//! Shared Knowledge presentation. The host retains navigation and image loading.
use super::*;
use quill_design::knowledge::KnowledgeCard;

impl Controls {
    /// Display the category, title and optional excerpt, plus a link count when supplied.
    /// The outer control owns keyboard behaviour and the accessible name.
    pub fn knowledge_body(self, card: &KnowledgeCard, tint: u32) -> Div {
        let meta = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap_1()
            .child(self.glyph(card.glyph.path(), 15., tint))
            .child(
                self.caption(card.category.clone())
                    .truncate()
                    .text_color(rgb(tint)),
            )
            .when(!card.origin.is_empty(), |el| {
                el.child(div().flex_1())
                    .child(self.caption(card.origin.clone()).truncate())
            });
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(if card.links.is_some() { 8. } else { 4. }))
            .child(meta)
            .child(self.heading(card.title.clone()).truncate())
            .when(!card.excerpt.is_empty(), |el| {
                el.child(
                    div()
                        .whitespace_normal()
                        .text_size(px(metrics::BODY * self.scale))
                        .line_height(px(22. * self.scale))
                        .line_clamp(3)
                        .child(card.excerpt.clone()),
                )
            })
            .when_some(card.links, |el, count| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_color(rgb(self.palette.muted))
                        .child(self.caption(card.date.clone()).truncate())
                        .child(div().flex_1())
                        .child(self.glyph(Glyph::Link.path(), 15., self.palette.muted))
                        .child(self.caption(count.to_string())),
                )
            })
    }
}
