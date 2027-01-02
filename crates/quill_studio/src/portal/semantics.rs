//! Browser semantics for the authorised Rust view. Build the actual login form
//! and canvas fallback controls directly. No HTML parsing, JavaScript model,
//! controller action strings, secrets or application keys enter attributes.
use base64::{Engine, engine::general_purpose::STANDARD};
use quill_design::Glyph;
use quill_portal::Node;

use wasm_bindgen::prelude::*;
use web_sys::{Document, Element};

#[cfg(all(feature = "hybrid", not(feature = "portal")))]
#[path = "semantics/hybrid.rs"]
mod hybrid;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = pwqPresent, catch)]
    fn present(
        surface: Element,
        login: bool,
        focus: u32,
        route: &str,
        scope: u32,
    ) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = pwqNavigationHeight)]
    pub(super) fn navigation_height() -> f32;
    #[wasm_bindgen(js_name = pwqPositionNavigation)]
    pub(super) fn position_navigation(top: f32, theme: usize);
}

pub(super) fn publish(root: &Node) -> Result<(), JsValue> {
    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or(JsValue::NULL)?;
    present(
        element(&doc, root, false)?,
        root.children.iter().any(|n| n.key == "gate"),
        root.focus,
        root.route,
        root.route_scope,
    )
}

// SVG bytes are exclusively from the design catalogue. Cache the masks so
// repeated row actions never build the catalogue or encode the same SVG twice.
fn icon(el: &Element, glyph: Glyph) -> Result<(), JsValue> {
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static ICONS: LazyLock<HashMap<&str, &[u8]>> = LazyLock::new(quill_design::icons);
    thread_local! {
        static MASKS: std::cell::RefCell<HashMap<Glyph, String>> = std::cell::RefCell::default();
    }
    if let Some(bytes) = ICONS.get(glyph.path()) {
        el.set_attribute("data-glyph", "")?;
        MASKS.with_borrow_mut(|cache| {
            let css = cache.entry(glyph).or_insert_with(|| {
                format!(
                    "--glyph:url(data:image/svg+xml;base64,{})",
                    STANDARD.encode(bytes)
                )
            });
            el.set_attribute("style", css)
        })?;
    }
    Ok(())
}

// Use the same options, selection and change binding as the canvas. Only
// the browser's transient listbox focus belongs to the native event host.
fn preference_picker(doc: &Document, n: &Node, label: &str) -> Result<Element, JsValue> {
    let wrapper = doc.create_element("span")?;
    wrapper.set_attribute("data-pref-picker", "")?;
    let trigger = doc.create_element("button")?;
    let menu = doc.create_element("span")?;
    let id = format!("pref-options-{}", n.id);
    trigger.set_attribute("data-control", &n.id.to_string())?;
    trigger.set_attribute("type", "button")?;
    trigger.set_attribute("role", "combobox")?;
    trigger.set_attribute("aria-label", label)?;
    trigger.set_attribute("aria-haspopup", "listbox")?;
    trigger.set_attribute("aria-controls", &id)?;
    trigger.set_attribute("aria-expanded", "false")?;
    if n.disabled || n.readonly {
        trigger.set_attribute("disabled", "")?;
    }
    icon(&trigger, Glyph::ChevronDown)?;
    menu.set_attribute("role", "listbox")?;
    menu.set_attribute("id", &id)?;
    menu.set_attribute("aria-label", label)?;
    menu.set_attribute("hidden", "")?;
    for (index, choice) in n.options.iter().enumerate() {
        let option = doc.create_element("span")?;
        option.set_attribute("role", "option")?;
        option.set_attribute("id", &format!("{id}-{index}"))?;
        option.set_attribute("data-option-value", &choice.value)?;
        option.set_attribute(
            "aria-selected",
            if choice.selected { "true" } else { "false" },
        )?;
        if choice.disabled {
            option.set_attribute("aria-disabled", "true")?;
        }
        option.set_text_content(Some(&choice.label));
        menu.append_child(&option)?;
        if choice.selected {
            trigger.set_attribute("value", &choice.value)?;
            trigger.set_text_content(Some(&choice.label));
        }
    }
    wrapper.append_child(&trigger)?;
    wrapper.append_child(&menu)?;
    Ok(wrapper)
}

fn element(doc: &Document, n: &Node, preferences: bool) -> Result<Element, JsValue> {
    let kind = n.kind.as_str();
    let tag = match kind {
        "table" | "thead" | "tbody" | "tr" | "th" | "td" | "header" | "main" | "nav"
        | "article" | "section" | "form" | "label" | "textarea" | "select" | "h1" | "h2" | "h3"
        | "small" | "span" | "strong" | "em" | "p" | "ul" | "ol" | "li" | "br" | "button"
        | "fieldset" | "legend" | "blockquote" | "mark" | "hr" | "progress" => kind,
        "timestamp" => "time",
        "file" => "button",
        "text" => "span",
        "img"
            if n.value.starts_with("data:image/png;base64,")
                || matches!(n.value.as_str(), "/demo/chart.png" | "/demo/beacon.png") =>
        {
            "img"
        }
        "color" => "input",
        _ if super::fields::is_field(kind) => "input",
        _ => "div",
    };
    let el = doc.create_element(tag)?;
    let attr = |key: &str, value: &str| el.set_attribute(key, value);
    attr("data-control", &n.id.to_string())?;
    #[cfg(all(feature = "hybrid", not(feature = "portal")))]
    hybrid::decorate(&el, n)?;
    #[cfg(not(all(feature = "hybrid", not(feature = "portal"))))]
    if n.has("library-notice") || n.has("audio-state") {
        attr("role", "status")?;
    }
    if preferences && !n.class.is_empty() {
        attr("class", &n.class)?;
    }
    for name in [
        "row",
        "actions",
        "primary",
        "kicker",
        "active",
        "section-tabs",
        "knowledge-nav",
        "plugin-link",
        "card",
        "line-action",
        "intro",
        "spacer",
        "signup",
        "separator",
        "licenses",
        "license-title",
        "license-text",
        "preferences",
        "pref-fields",
        "pref-tabs",
        "shortcut",
    ] {
        if n.has(name) {
            attr(&format!("data-{name}"), "")?;
        }
    }
    if tag == "th" {
        let axis = if n.has("column") { "col" } else { "row" };
        attr("scope", axis)?;
        if !n.has("prose-head") {
            attr("id", &format!("binding-{axis}-{}", n.value))?;
        }
    }
    if n.has("pref-tabs") {
        attr("role", "tablist")?;
        attr("aria-labelledby", "preferences-title")?;
    } else if n.has("pref-tab") {
        attr("role", "tab")?;
        attr("aria-selected", if n.checked { "true" } else { "false" })?;
        attr("tabindex", if n.checked { "0" } else { "-1" })?;
        attr("aria-controls", "preferences-panel")?;
        if n.checked {
            attr("id", "preferences-active")?;
        }
    } else if n.has("plugin-body") {
        attr("role", "group")?;
    } else if n.has("pref-fields") {
        attr("role", "tabpanel")?;
        attr("id", "preferences-panel")?;
        attr("aria-labelledby", "preferences-active")?;
    } else if n.has("pref-title") {
        attr("id", "preferences-title")?;
    }
    if let Some((x, y)) = n.atlas_position {
        attr(
            "style",
            &format!("left:clamp(15px,{x}%,100% - 15px);top:clamp(12px,{y}%,100% - 12px)"),
        )?;
        attr("title", &n.hint)?;
        attr("aria-hidden", "true")?;
    }
    if let Some(palette) = &n.preview {
        attr("data-theme-preview", "")?;
        attr("style", &palette.css_variables())?;
        if n.checked {
            attr("data-current", "")?;
            attr("aria-current", "true")?;
        }
    }
    if n.has("theme-light") || n.has("theme-dark") {
        icon(
            &el,
            if n.has("theme-light") {
                Glyph::Sun
            } else {
                Glyph::Moon
            },
        )?;
    }
    if n.has("provider")
        && let Some(name) = n.action.strip_prefix("a:provider:")
    {
        attr("data-provider", name)?;
    }
    if n.kind == "root" {
        attr("style", &super::appearance::css())?;
        if super::appearance::large() {
            attr("data-large-tags", "")?;
        }
        if super::appearance::reduced() {
            attr("data-reduce-motion", "")?;
        }
    }
    if n.has("campaign-name") {
        attr("aria-expanded", if n.checked { "true" } else { "false" })?;
    }
    if n.has("avatar") {
        attr("data-avatar", "")?;
        attr("aria-expanded", if n.checked { "true" } else { "false" })?;
    }
    if n.key == "account-menu" {
        attr("data-account-menu", "")?;
    }
    if n.disabled {
        attr("disabled", "")?;
    }
    if n.readonly {
        attr("readonly", "")?;
    }
    if n.has("speech") && !n.has("continuation") {
        attr("data-turn-start", "")?;
        attr("tabindex", "-1")?;
    }
    if n.focused {
        attr("tabindex", "-1")?;
    }
    if n.key == "notice" || n.key == "problem" {
        attr("role", "alert")?;
    }
    if let Some(cost) = n.action_pips {
        let (glyph, width, label) = cost.display();
        attr("role", "img")?;
        attr("aria-label", &n.hint)?;
        attr("title", label)?;
        attr("data-action-pips", "")?;
        icon(&el, glyph)?;
        let mask = el.get_attribute("style").unwrap_or_default();
        attr("style", &format!("{mask};--pip-width:{width}px"))?;
    }
    if n.has("swatch-grid") {
        attr("data-swatch-grid", "")?;
        attr("role", "group")?;
    }
    if n.key == "view" {
        attr("data-page-view", "")?;
    }
    if n.key == "clock" {
        attr("data-clock", "")?;
    }
    if tag == "progress" {
        attr("max", "100")?;
        attr("value", &n.value)?;
    }
    if tag == "form" {
        // Never allow credentials to fall through to a default GET.
        attr("method", "post")?;
    }
    if kind == "dialog" {
        attr("role", "dialog")?;
        attr("aria-modal", "true")?;
        if let Some(heading) = n.children.first().and_then(|row| row.children.first()) {
            attr("aria-label", &heading.text)?;
        }
    }
    if !n.hint.is_empty() && (n.text.is_empty() || tag == "button") {
        attr("aria-label", &n.hint)?;
    }
    if n.kind == "button" && !n.hint.is_empty() {
        attr("title", &n.hint)?;
    }
    if tag == "img" {
        attr("alt", &n.text)?;
        if let Some(asset) = n.value.strip_prefix("/demo/") {
            let prefix = doc
                .query_selector("body")?
                .and_then(|body| body.get_attribute("data-base"))
                .unwrap_or_else(|| "/demo".into());
            attr("src", &format!("{prefix}/{asset}"))?;
        } else {
            attr("src", &n.value)?;
        }
    } else if tag == "button" {
        attr(
            "type",
            if matches!(
                n.action.as_str(),
                "a:login" | "a:register" | "a:request-reset" | "a:reset"
            ) {
                "submit"
            } else {
                "button"
            },
        )?;
        let swatch = n.has("swatch") || n.has("swatch-reset");
        if swatch {
            attr("data-swatch", &n.value)?;
        }
        if n.has("menu-destination") {
            if n.checked {
                attr("aria-current", "page")?;
            }
        } else if n.has("license-title") || n.has("disclosure") {
            attr("aria-expanded", if n.checked { "true" } else { "false" })?;
        } else if swatch
            || (n.checked && !n.has("pref-tab"))
            || n.has("active")
            || n.has("tag-tab")
            || n.has("plan-period")
            || n.has("template-component")
            || n.action.starts_with("collection:")
            || n.action.starts_with("tab:")
        {
            attr(
                "aria-pressed",
                if n.checked || n.has("active") {
                    "true"
                } else {
                    "false"
                },
            )?;
        }
        #[cfg(all(feature = "hybrid", not(feature = "portal")))]
        if let Some(card) = &n.card {
            hybrid::tile(doc, &el, card, &n.text)?;
            return Ok(el);
        }
        if n.has("swatch") {
            // Use Rust's display palette. The DOM paints a border in the local theme.
            let chip = n
                .value
                .parse()
                .ok()
                .and_then(|number| {
                    quill_design::transcript::Swatch::new(number, super::vision_profile(), 0)
                })
                .ok_or(JsValue::NULL)?;
            attr(
                "style",
                &format!("--fill:#{:06x};--fg:#{:06x}", chip.fill, chip.foreground),
            )?;
            if chip.numbered {
                attr("data-numbered", "")?;
                el.set_text_content(Some(&n.value));
            }
        } else {
            el.set_text_content(Some(if n.text.is_empty() { &n.hint } else { &n.text }));
        }
        if swatch && n.checked {
            let mark = doc.create_element("span")?;
            icon(&mark, Glyph::Check)?;
            mark.set_attribute("aria-hidden", "true")?;
            el.append_child(&mark)?;
        }
    } else if tag == "select" {
        if n.multiple {
            attr("multiple", "")?;
        }
        for choice in &n.options {
            let option = doc.create_element("option")?;
            option.set_attribute("value", &choice.value)?;
            if choice.selected {
                option.set_attribute("selected", "")?;
            }
            if choice.disabled {
                option.set_attribute("disabled", "")?;
            }
            option.set_text_content(Some(&choice.label));
            el.append_child(&option)?;
        }
    } else if matches!(tag, "input" | "textarea") {
        if tag == "input" {
            if n.has("binding")
                && let Some(slot) = n
                    .key
                    .strip_prefix("shortcut")
                    .and_then(|s| s.parse::<usize>().ok())
            {
                attr(
                    "aria-labelledby",
                    &format!("binding-row-{} binding-col-{}", slot / 2, slot % 2 + 1),
                )?;
                attr("autocomplete", "off")?;
                attr("spellcheck", "false")?;
                attr("autocapitalize", "off")?;
            }
            attr("type", if kind == "textinput" { "text" } else { kind })?;
            if kind != "password" {
                attr("value", &n.value)?;
            }
            if matches!(kind, "checkbox" | "radio") && n.checked {
                attr("checked", "")?;
            }
            if preferences && kind == "checkbox" {
                icon(&el, Glyph::Check)?;
            }
            if kind == "password" && n.checked {
                attr("data-retain", "")?;
            }
            match n.key.as_str() {
                "username" => {
                    attr("name", "username")?;
                    attr("autocomplete", "username")?;
                }
                "password" => {
                    attr("name", "password")?;
                    attr(
                        "autocomplete",
                        if n.has("new-password") {
                            "new-password"
                        } else {
                            "current-password"
                        },
                    )?;
                }
                "factor" | "reset-code" | "verify-code" => attr("autocomplete", "one-time-code")?,
                "next" | "again" if n.has("new-password") => attr("autocomplete", "new-password")?,
                "invite-email" | "wizard-token" => attr("autocomplete", "off")?,
                _ => {}
            }
            for (k, v) in [("min", &n.min), ("max", &n.max), ("step", &n.step)] {
                if !v.is_empty() {
                    attr(k, v)?;
                }
            }
        } else {
            el.set_text_content(Some(&n.value));
            if n.submit {
                attr("data-submit", if n.shift { "shift-enter" } else { "enter" })?;
            }
        }
        if !n.hint.is_empty() {
            attr("placeholder", &n.hint)?;
        }
    } else if tag == "time" && n.has("local-time") {
        let date = web_sys::js_sys::Date::new(&JsValue::from_str(&n.text));
        if date.get_time().is_finite() {
            attr("datetime", &n.text)?;
            attr("title", &n.text)?;
            let local: String = date.to_locale_string("default", &JsValue::UNDEFINED).into();
            el.set_text_content(Some(&local));
        } else {
            el.set_text_content(Some(&n.text));
        }
    } else if !n.text.is_empty() {
        el.set_text_content(Some(&n.text));
    }
    for child in &n.children {
        if child.has("app-logo") {
            // Use the same bundled asset as GPUI. The server favicon route
            // intentionally does not have a content hash.
            let logo = doc.create_element("img")?;
            logo.set_attribute("alt", "")?;
            logo.set_attribute("width", "36")?;
            logo.set_attribute("height", "36")?;
            let svg = include_bytes!("../../../quill/assets/power-word-quill.svg");
            logo.set_attribute(
                "src",
                &format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg)),
            )?;
            el.append_child(&logo)?;
        } else {
            let part =
                if preferences && kind == "label" && child.kind == "select" && !child.multiple {
                    let title = n.children.first().map_or("", |first| first.text.as_str());
                    preference_picker(doc, child, title)?
                } else {
                    element(doc, child, preferences || n.has("pref-fields"))?
                };
            #[cfg(not(all(feature = "hybrid", not(feature = "portal"))))]
            if (n.has("section-tabs") || n.has("knowledge-nav") || n.has("pref-tabs"))
                && child.kind == "button"
                && let Some(icon) = super::controls::symbol(child)
            {
                self::icon(&part, icon)?;
            }
            el.append_child(&part)?;
        }
    }
    if n.preview.is_some() && n.checked {
        let mark = doc.create_element("span")?;
        icon(&mark, Glyph::Check)?;
        mark.set_attribute("aria-hidden", "true")?;
        el.append_child(&mark)?;
    }
    if n.has("theme-grid") {
        attr("data-theme-grid", "")?;
    } else if n.has("theme-column") {
        attr("data-theme-column", "")?;
        attr("role", "group")?;
        let id = format!("mode-{}", n.id);
        el.query_selector("strong")?
            .ok_or(JsValue::NULL)?
            .set_attribute("id", &id)?;
        attr("aria-labelledby", &id)?;
    } else if n.has("theme-ink") {
        attr("data-theme-ink", "")?;
        let label = el.query_selector("label span")?.ok_or(JsValue::NULL)?;
        let id = format!("ink-{}", n.id);
        label.set_attribute("id", &id)?;
        let hex = el
            .query_selector("input[type=text]")?
            .ok_or(JsValue::NULL)?;
        hex.set_attribute("placeholder", "#RRGGBB")?;
        hex.set_attribute("pattern", r"\s*#?[0-9A-Fa-f]{6}\s*")?;
        hex.set_attribute("required", "")?;
        hex.set_attribute("spellcheck", "false")?;
        el.query_selector("input[type=color]")?
            .ok_or(JsValue::NULL)?
            .set_attribute("aria-labelledby", &id)?;
    }
    if n.has("session-find") {
        return find_menu(doc, &el, n);
    }
    #[cfg(all(feature = "hybrid", not(feature = "portal")))]
    match kind {
        _ if n.has("transcript-actions") || n.has("line-meta") => {
            hybrid::session_disclosure(doc, &el, n)?
        }
        "header" => hybrid::theme_button(doc, &el)?,
        "search" => return hybrid::search_field(doc, &el),
        _ => (),
    }
    Ok(el)
}

// Keep keyboard focus and native composition on the editable combobox. Its
// options carry a visible label and a transient index, never a record ID.
fn find_menu(doc: &Document, input: &Element, node: &Node) -> Result<Element, JsValue> {
    #[cfg(all(feature = "hybrid", not(feature = "portal")))]
    let wrapper = hybrid::search_field(doc, input)?;
    #[cfg(not(all(feature = "hybrid", not(feature = "portal"))))]
    let wrapper = {
        let frame = doc.create_element("span")?;
        frame.append_child(input)?;
        frame
    };
    wrapper.set_attribute("data-find", "")?;
    input.set_attribute("role", "combobox")?;
    input.set_attribute("autocomplete", "off")?;
    input.set_attribute("aria-autocomplete", "list")?;
    input.set_attribute("aria-expanded", "false")?;
    if node.options.is_empty() {
        return Ok(wrapper);
    }
    let id = format!("find-{}", node.id);
    let menu = doc.create_element("span")?;
    menu.set_attribute("role", "listbox")?;
    menu.set_attribute("aria-label", "Search suggestions")?;
    menu.set_attribute("id", &id)?;
    input.set_attribute("aria-controls", &id)?;
    for (index, choice) in node.options.iter().enumerate() {
        let option = doc.create_element("span")?;
        let row = format!("{id}-{index}");
        option.set_attribute("id", &row)?;
        option.set_attribute("role", "option")?;
        option.set_attribute(
            "aria-selected",
            if choice.selected { "true" } else { "false" },
        )?;
        if choice.selected {
            input.set_attribute("aria-activedescendant", &row)?;
        }
        option.set_attribute("data-choice", &index.to_string())?;
        let label = doc.create_element("span")?;
        label.set_text_content(Some(&choice.label));
        option.append_child(&label)?;
        if choice.label != choice.value && !choice.value.starts_with('"') {
            let value = doc.create_element("span")?;
            value.set_text_content(Some(&choice.value));
            option.append_child(&value)?;
        }
        menu.append_child(&option)?;
    }
    wrapper.append_child(&menu)?;
    Ok(wrapper)
}
