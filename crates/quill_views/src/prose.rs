//! Inert, line-oriented formatting for the prototype. No HTML, image or URL
//! evaluation. Keep source bytes intact for the editor and transfer.
use gpui::{Div, FontStyle, FontWeight, HighlightStyle, StyledText, div, prelude::*, px, rgb};
use quill_design::Palette;
use quill_ui::Controls;
use std::ops::Range;

#[derive(Debug, PartialEq)]
enum Block {
    Heading,
    Subheading,
    Bullet,
    Quote,
    Paragraph,
}

fn block(line: &str) -> (Block, &str) {
    for (prefix, kind) in [
        ("# ", Block::Heading),
        ("## ", Block::Heading),
        ("### ", Block::Subheading),
        ("> ", Block::Quote),
        ("- ", Block::Bullet),
    ] {
        if let Some(content) = line.strip_prefix(prefix) {
            return (kind, content);
        }
    }
    (Block::Paragraph, line)
}

fn inline(mut text: &str) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let mut plain = String::new();
    let mut styles = Vec::new();
    while let Some((before, rest)) = text.split_once('*') {
        plain.push_str(before);
        let bold = rest.starts_with('*');
        let mark = if bold { "**" } else { "*" };
        let Some((span, tail)) = rest[usize::from(bold)..].split_once(mark) else {
            plain.push('*');
            text = rest;
            break;
        };
        let start = plain.len();
        if span.is_empty() {
            plain.push_str(mark);
            plain.push_str(mark);
        } else {
            plain.push_str(span);
            styles.push((
                start..plain.len(),
                HighlightStyle {
                    font_weight: bold.then_some(FontWeight::BOLD),
                    font_style: (!bold).then_some(FontStyle::Italic),
                    ..Default::default()
                },
            ));
        }
        text = tail;
    }
    plain.push_str(text);
    (plain, styles)
}

pub(super) fn preview(text: &str, limit: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let mut plain = inline(block(line).1).0;
    if let Some((offset, _)) = plain.char_indices().nth(limit) {
        plain.truncate(offset);
        plain.push('…');
    }
    plain
}

pub(super) fn article(text: &str, p: Palette) -> Div {
    let controls = Controls::new(p, 1.);
    let lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
    div()
        .flex()
        .flex_col()
        .gap_3()
        .line_height(px(24.))
        .children(lines.map(|line| {
            let (kind, content) = block(line);
            let base = match kind {
                Block::Heading => controls
                    .heading_style()
                    .mt_2()
                    .text_size(px(21.))
                    .line_height(px(27.)),
                Block::Subheading => controls.heading_style().mt_1(),
                Block::Bullet => div().flex().gap_2().pl_2().child("•"),
                Block::Quote => div()
                    .bg(rgb(p.sidebar))
                    .border_l_2()
                    .border_color(rgb(p.secondary))
                    .p_3()
                    .italic(),
                Block::Paragraph => div(),
            };
            let (plain, styles) = inline(content);
            base.child(StyledText::new(plain).with_highlights(styles))
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn styles_utf8_without_touching_the_source() {
        assert_eq!(block("## Docks"), (Block::Heading, "Docks"));
        assert_eq!(block("> First"), (Block::Quote, "First"));
        assert_eq!(block("- Second"), (Block::Bullet, "Second"));
        let (plain, styles) = inline("Échos **bleus** and *silver*.");
        assert_eq!(plain, "Échos bleus and silver.");
        assert_eq!(&plain[styles[0].0.clone()], "bleus");
        assert_eq!(&plain[styles[1].0.clone()], "silver");
        assert_eq!(inline("open **").0, "open **");
        assert_eq!(preview("Échos **bleus**\n\n## Heading", 100), "Échos bleus");
        assert_eq!(preview("## Échos", 2), "Éc…");
    }
}
