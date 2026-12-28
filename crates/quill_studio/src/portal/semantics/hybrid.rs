//! The browser skin consumes the same authorised controls, colour rules,
//! geometry tokens and glyph choices as the full GPUI portal.
use super::super::{controls, ink, theme};
use quill_design::{Glyph, knowledge::KnowledgeCard};
use quill_portal::Node;
use wasm_bindgen::JsValue;
use web_sys::{Document, Element};

pub(super) fn decorate(el: &Element, n: &Node) -> Result<(), JsValue> {
    // Node::class holds presentation roles assigned by Rust view builders.
    // Never put application keys, action payloads or arbitrary values in CSS.
    if !n.class.is_empty() {
        el.set_attribute("class", &n.class)?;
    }
    if let Some(graph) = &n.graph {
        let geometry = serde_json::to_string(graph).map_err(|_| JsValue::NULL)?;
        el.set_attribute("data-geometry", &geometry)?;
    }
    if n.kind == "root" {
        let mode = theme();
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
    } else if n.has("tag-tab") {
        let colour = ink::classification(n, crate::palette(theme()));
        el.set_attribute("style", &format!("--tab-ink:#{colour:06x}"))?;
        el.set_attribute("title", &n.text)?;
        if n.kind != "button" {
            el.set_attribute("aria-hidden", "true")?;
        }
    } else if (n.kind == "button"
        || n.has("graph-badge")
        || n.has("line-source")
        || n.has("roll-label"))
        && let Some(glyph) = controls::symbol(n)
    {
        super::icon(el, glyph)?;
        if n.has("tool-icon") || n.has("line-action") || n.has("format-tool") || n.key == "close" {
            el.set_attribute("data-compact", "")?;
            let label = if n.text.is_empty() { &n.hint } else { &n.text };
            el.set_attribute("title", label)?;
            el.set_attribute("aria-label", label)?;
        }
    }
    if n.has("line-source") {
        el.set_attribute("role", "img")?;
        el.set_attribute("title", &n.hint)?;
    }
    if n.has("tag-rail") {
        el.set_attribute("role", "group")?;
        el.set_attribute("aria-label", "Classification")?;
    }
    if n.has("avatar") {
        el.set_attribute("aria-expanded", if n.checked { "true" } else { "false" })?;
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

// Keep native search and clear behaviour. The wrapper paints the common
// catalogue glyph without modifying its SVG or intercepting pointer events.
pub(super) fn search_field(doc: &Document, input: &Element) -> Result<Element, JsValue> {
    let frame = doc.create_element("span")?;
    frame.set_attribute("class", "search-field")?;
    super::icon(&frame, Glyph::Search)?;
    frame.append_child(input)?;
    Ok(frame)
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
    if matches!(el.class_name().as_str(), "hub" | "neighbour") {
        let palette = crate::palette(theme());
        let index = quill_design::journal::COLLECTIONS
            .iter()
            .position(|v| *v == card.category)
            .unwrap_or(quill_design::journal::CATEGORIES.len());
        let colour = quill_design::journal::collection_ink(index, palette.panel, palette.text);
        el.set_attribute("style", &format!("--graph-ink:#{colour:06x}"))?;
    }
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
