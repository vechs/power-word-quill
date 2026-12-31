//! The browser skin consumes the same authorised controls, colour rules,
//! geometry tokens and glyph choices as the full GPUI portal.
use super::super::{controls, ink, theme};
use quill_design::{Glyph, knowledge::KnowledgeCard};
use quill_portal::Node;
use wasm_bindgen::JsValue;
use web_sys::{Document, Element};

// Build a bounded, decorative envelope alongside the accessible seek slider.
// Pool maxima before scaling so a narrow screen retains short transients.
fn overview(el: &Element, hex: &str) -> Result<(), JsValue> {
    use std::fmt::Write;
    let Some(doc) = el.owner_document() else {
        return Ok(());
    };
    let ns = Some("http://www.w3.org/2000/svg");
    let svg = doc.create_element_ns(ns, "svg")?;
    svg.set_attribute("viewBox", "0 0 1024 512")?;
    svg.set_attribute("preserveAspectRatio", "none")?;
    svg.set_attribute("aria-hidden", "true")?;
    let peaks = hex
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| {
            std::str::from_utf8(chunk)
                .ok()
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .unwrap_or(0)
        })
        .collect::<Vec<_>>();
    for scale in [1, 2, 4] {
        let mut d = String::new();
        for (i, bin) in peaks.chunks_exact(scale).enumerate() {
            let height = usize::from(bin.iter().copied().max().unwrap_or_default()).max(8);
            write!(d, "M{} {}V{}", i * scale, 256 - height, 256 + height)
                .map_err(|_| JsValue::NULL)?;
        }
        let path = doc.create_element_ns(ns, "path")?;
        path.set_attribute("d", &d)?;
        path.set_attribute("stroke-width", &scale.to_string())?;
        svg.append_child(&path)?;
    }
    el.append_child(&svg)?;
    Ok(())
}

pub(super) fn decorate(el: &Element, n: &Node) -> Result<(), JsValue> {
    // Node::class holds presentation roles assigned by Rust view builders.
    // Never put application keys, action payloads or arbitrary values in CSS.
    if !n.class.is_empty() {
        el.set_attribute("class", &n.class)?;
    }
    if n.has("audio-overview") {
        overview(el, &n.value)?;
    } else if n.has("audio-playhead") || n.has("audio-marked") {
        // These decorative spans mirror the accessible seek and marker controls.
        let percent = |v: &str| v.parse::<f64>().unwrap_or_default().clamp(0., 100.);
        let style = if n.has("audio-playhead") {
            format!("left:{}%", percent(&n.value))
        } else {
            let left = percent(&n.min);
            format!("left:{left}%;width:{}%", (percent(&n.max) - left).max(0.))
        };
        el.set_attribute("aria-hidden", "true")?;
        el.set_attribute("style", &style)?;
    }
    if let Some(graph) = &n.graph {
        let geometry = serde_json::to_string(graph).map_err(|_| JsValue::NULL)?;
        el.set_attribute("data-geometry", &geometry)?;
    }
    if n.kind == "root" {
        el.set_attribute("lang", &n.value)?;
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
        let (ink, background) = ink::sticky_colours(n, crate::portal::appearance::palette());
        el.set_attribute(
            "style",
            &format!("--ink:#{ink:06x};background:#{background:06x}"),
        )?;
    } else if n.has("classification") {
        let colour = ink::classification(n, crate::portal::appearance::palette());
        el.set_attribute("style", &format!("color:#{colour:06x}"))?;
    } else if n.has("tag-tab") {
        let colour = ink::classification(n, crate::portal::appearance::palette());
        el.set_attribute("style", &format!("--tab-ink:#{colour:06x}"))?;
        el.set_attribute("title", &n.text)?;
        if n.kind != "button" {
            el.set_attribute("aria-hidden", "true")?;
        }
    } else if (n.kind == "button"
        || n.has("graph-badge")
        || n.has("line-source")
        || n.has("track-state")
        || n.has("library-notice")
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
    if let Some(avatar) = header.query_selector("[data-avatar]")?
        && let Some(parent) = avatar.parent_node()
    {
        parent.insert_before(&button, Some(&avatar))?;
    } else {
        header.append_child(&button)?;
    }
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
        let palette = crate::portal::appearance::palette();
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

// Reparent existing controls without duplicating intents or changing the
// action tree used for canvas and keyboard navigation.
pub(super) fn session_disclosure(doc: &Document, el: &Element, node: &Node) -> Result<(), JsValue> {
    let toolbar = node.has("transcript-actions");
    let menu = doc.create_element("div")?;
    for action in &node.children {
        let secondary = if toolbar {
            action.kind == "button" && !action.has("review-trigger")
        } else {
            action.has("line-action") && !action.has("line-edit")
        };
        if secondary
            && let Some(button) = el.query_selector(&format!("[data-control='{}']", action.id))?
        {
            menu.append_child(&button)?;
        }
    }
    if toolbar {
        let find = doc.create_element("button")?;
        find.set_attribute("type", "button")?;
        find.set_attribute("class", "open-find")?;
        find.set_attribute("aria-label", "Find in session")?;
        super::icon(&find, Glyph::Search)?;
        el.append_child(&find)?;
    }
    if menu.has_child_nodes() {
        let id = format!("pwq-more-{}", node.id);
        let trigger = doc.create_element("button")?;
        trigger.set_attribute("type", "button")?;
        trigger.set_attribute(
            "aria-label",
            if toolbar {
                "More session actions"
            } else {
                "More entry actions"
            },
        )?;
        trigger.set_attribute("popovertarget", &id)?;
        trigger.set_attribute("class", "open-actions")?;
        super::icon(&trigger, Glyph::Ellipsis)?;
        menu.set_attribute("id", &id)?;
        menu.set_attribute("popover", "auto")?;
        menu.set_attribute("class", "session-extras")?;
        el.append_child(&trigger)?;
        el.append_child(&menu)?;
    }
    Ok(())
}
