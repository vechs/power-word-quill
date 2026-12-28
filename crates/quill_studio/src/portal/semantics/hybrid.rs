//! The browser skin consumes the same authorised controls, colour rules,
//! geometry tokens and glyph choices as the full GPUI portal.
use super::super::{controls, ink, theme};
use quill_design::{Glyph, knowledge::KnowledgeCard, metrics};
use quill_portal::Node;
use wasm_bindgen::JsValue;
use web_sys::{Document, Element};

pub(super) fn decorate(el: &Element, n: &Node) -> Result<(), JsValue> {
    // Node::class holds presentation roles assigned by Rust view builders.
    // Never put application keys, action payloads or arbitrary values in CSS.
    if !n.class.is_empty() {
        el.set_attribute("class", &n.class)?;
    }
    if n.kind == "root" {
        let mode = theme();
        let palette = crate::palette(mode);
        let mut css = palette.css_variables();
        for (token, px) in [
            ("control", metrics::CONTROL),
            ("touch", metrics::TOUCH),
            ("icon", metrics::ICON),
            ("body", metrics::BODY),
            ("caption", metrics::CAPTION),
            ("title", metrics::TITLE),
            ("gap", metrics::GAP),
            ("radius", metrics::RADIUS),
        ] {
            use std::fmt::Write;
            write!(css, "--pwq-{token}:{px}px;").expect("writing to a string");
        }
        el.set_attribute("style", &css)?;
        el.set_attribute(
            "data-theme",
            match mode {
                1 => "light",
                2 => "contrast",
                _ => "dark",
            },
        )?;
    } else if n.has("sticky") {
        let (ink, background) = ink::sticky_colours(n, crate::palette(theme()));
        el.set_attribute(
            "style",
            &format!("--ink:#{ink:06x};background:#{background:06x}"),
        )?;
    } else if n.has("classification") {
        let colour = ink::classification(n, crate::palette(theme()));
        el.set_attribute("style", &format!("color:#{colour:06x}"))?;
    } else if let Some(glyph) = controls::symbol(n).filter(|_| n.kind == "button") {
        super::icon(el, glyph)?;
        if n.has("line-action") || n.has("format-tool") || n.key == "close" {
            el.set_attribute("data-compact", "")?;
            let label = if n.text.is_empty() { &n.hint } else { &n.text };
            el.set_attribute("title", label)?;
            el.set_attribute("aria-label", label)?;
        }
    }
    if n.key == "account-menu" {
        el.set_attribute("data-account-menu", "")?;
    }
    if n.has("section-tabs") || n.has("knowledge-nav") {
        el.set_attribute("role", "navigation")?;
        el.set_attribute(
            "aria-label",
            if n.has("section-tabs") {
                "Campaign"
            } else {
                "Knowledge"
            },
        )?;
    }
    Ok(())
}

pub(super) fn theme_button(doc: &Document, header: &Element) -> Result<(), JsValue> {
    let button = doc.create_element("button")?;
    button.set_attribute("type", "button")?;
    button.set_attribute("data-theme-cycle", "")?;
    button.set_attribute("title", "Change colour scheme")?;
    button.set_attribute("aria-label", "Change colour scheme")?;
    super::icon(
        &button,
        if theme() == 1 {
            Glyph::Sun
        } else {
            Glyph::Moon
        },
    )?;
    header.append_child(&button)?;
    Ok(())
}

pub(super) fn tile(
    doc: &Document,
    el: &Element,
    card: &KnowledgeCard,
    label: &str,
) -> Result<(), JsValue> {
    el.set_attribute("aria-label", label)?;
    el.set_attribute("data-tile", "")?;
    let links = card.links.map(|x| x.to_string()).unwrap_or_default();
    for (role, field, glyph) in [
        ("category", &card.category, Some(card.glyph)),
        ("origin", &card.origin, None),
        ("title", &card.title, None),
        ("excerpt", &card.excerpt, None),
        ("date", &card.date, None),
        ("links", &links, Some(Glyph::Link)),
    ] {
        if field.is_empty() {
            continue;
        }
        let part = doc.create_element("span")?;
        part.set_attribute("class", role)?;
        if let Some(glyph) = glyph {
            super::icon(&part, glyph)?;
        }
        part.set_text_content(Some(field));
        el.append_child(&part)?;
    }
    Ok(())
}
