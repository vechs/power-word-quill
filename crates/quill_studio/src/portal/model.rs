//! A host may supply only visible presentation data. No callback code, routes
//! or credentials belong in a snapshot. Ids expire with the host document.
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Choice {
    pub(super) label: String,
    pub(super) value: String,
    pub(super) disabled: bool,
    pub(super) selected: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Node {
    pub(super) kind: String,
    pub(super) id: u32,
    pub(super) class: String,
    pub(super) key: String,
    pub(super) text: String,
    pub(super) hint: String,
    pub(super) glyph: String,
    pub(super) value: String,
    pub(super) checked: bool,
    pub(super) disabled: bool,
    pub(super) readonly: bool,
    pub(super) multiple: bool,
    pub(super) submit: bool,
    pub(super) shift: bool,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) min: String,
    pub(super) max: String,
    pub(super) step: String,
    pub(super) focus: u32,
    pub(super) options: Vec<Choice>,
    pub(super) children: Vec<Node>,
    #[serde(skip)]
    pub(super) image: std::cell::OnceCell<Option<std::sync::Arc<gpui::Image>>>,
}

impl Node {
    pub(super) fn has(&self, name: &str) -> bool {
        self.class.split_ascii_whitespace().any(|v| v == name)
    }
}
