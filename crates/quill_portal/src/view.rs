//! Lightweight display values and control constructors shared by host renderers.
#[derive(Default, Debug, Clone)]
/// Selection in a list.
pub struct Choice {
    /// Display label.
    pub label: String,
    /// Current value or selection identifier.
    pub value: String,
    /// Disable activation.
    pub disabled: bool,
    /// Whether the option is selected.
    pub selected: bool,
}

#[derive(Default, Debug, Clone)]
/// Portable presentation element with no platform handles.
pub struct Node {
    /// Semantic control type.
    pub kind: String,
    /// Static browser destination on the root only. Empty outside a signed-in view.
    pub route: &'static str,
    /// Opaque document-local counter invalidated on access and selection changes.
    pub route_scope: u32,
    /// Opaque live interaction target.
    pub id: u32,
    /// Space-separated presentation roles.
    pub class: String,
    /// Stable application field or region key.
    pub key: String,
    /// User-visible text.
    pub text: String,
    /// Structured visual fields for a single authorised card action.
    pub card: Option<Box<quill_design::knowledge::KnowledgeCard>>,
    /// Author-provided percentages on the visible cover, without private links.
    pub atlas_position: Option<(u8, u8)>,
    /// Visible graph positions and indexed edges, with no record identifiers.
    pub graph: Option<Box<quill_design::graph::Scene>>,
    /// A self-contained sample of a draft palette, independent of the host theme.
    pub preview: Option<Box<quill_design::Palette>>,
    /// Catalogue key for fixed interface text only. Never set on user content.
    pub message: Option<&'static str>,
    /// Accessible description or placeholder.
    pub hint: String,
    /// Optional action cost beside a PF2e action heading.
    pub action_pips: Option<quill_design::pf2e_editor::ActionPips>,
    /// Optional shared glyph name.
    pub glyph: String,
    /// Current value or selection identifier.
    pub value: String,
    /// Toggle state or presence of a masked value.
    pub checked: bool,
    /// Disable activation.
    pub disabled: bool,
    /// Prevent editing.
    pub readonly: bool,
    /// Allow more than one selection.
    pub multiple: bool,
    /// Handle the comment submission chord.
    pub submit: bool,
    /// Require Shift for submission.
    pub shift: bool,
    /// Selection start in UTF-16 units.
    pub start: usize,
    /// Selection end in UTF-16 units.
    pub end: usize,
    /// Lower bound.
    pub min: String,
    /// Upper bound.
    pub max: String,
    /// Step for a numeric control.
    pub step: String,
    /// Current keyboard or scroll target.
    pub focus: u32,
    /// Available selection choices.
    pub options: Vec<Choice>,
    /// Nested content in presentation order.
    pub children: Vec<Node>,
    /// Intent to emit on activation.
    pub action: String,
    /// Request focus on presentation.
    pub focused: bool,
}

impl Node {
    /// Check one semantic style token.
    pub fn has(&self, name: &str) -> bool {
        self.class.split_ascii_whitespace().any(|v| v == name)
    }
    pub(crate) fn key(mut self, v: impl Into<String>) -> Self {
        self.key = v.into();
        self
    }
    pub(crate) fn class(mut self, v: impl Into<String>) -> Self {
        self.class = v.into();
        self
    }
    pub(crate) fn glyph(mut self, v: impl Into<String>) -> Self {
        self.glyph = v.into();
        self
    }
    pub(crate) fn hint(mut self, v: impl Into<String>) -> Self {
        self.hint = v.into();
        self
    }
    pub(crate) fn value(mut self, v: impl Into<String>) -> Self {
        self.value = v.into();
        self
    }
    pub(crate) fn action(mut self, v: impl Into<String>) -> Self {
        self.action = v.into();
        self
    }
    pub(crate) fn checked(mut self, v: bool) -> Self {
        self.checked = v;
        self
    }
    pub(crate) fn disabled(mut self, v: bool) -> Self {
        self.disabled = v;
        self
    }
    pub(crate) fn child(mut self, v: Node) -> Self {
        self.children.push(v);
        self
    }
    pub(crate) fn children(mut self, v: Vec<Node>) -> Self {
        self.children.extend(v);
        self
    }
}
pub(crate) fn node(kind: &str) -> Node {
    Node {
        kind: kind.into(),
        ..Node::default()
    }
}
pub(crate) fn text(kind: &str, label: impl Into<String>) -> Node {
    Node {
        text: label.into(),
        ..node(kind)
    }
}
pub(crate) fn group(class: &str, children: Vec<Node>) -> Node {
    node("div").class(class).children(children)
}
pub(crate) fn row(children: Vec<Node>) -> Node {
    group("row", children)
}
pub(crate) fn button(label: impl Into<String>, action: impl Into<String>) -> Node {
    text("button", label).action(action)
}
/// State belongs to the draft. The label summarises the current settings.
pub(crate) fn disclosure(label: impl Into<String>, action: &str, expanded: bool) -> Node {
    button(label, action)
        .class("disclosure")
        .glyph(quill_design::navigation::disclosure_glyph(expanded).path())
        .checked(expanded)
}

/// A named command with a compact glyph and a textual reading fallback.
pub(crate) fn tool_icon(
    label: &'static str,
    action: impl Into<String>,
    glyph: quill_design::Glyph,
) -> Node {
    command(label, action)
        .glyph(glyph.path())
        .class("tool-icon")
}

/// Use fixed names for translation, keyboard reading, tooltips and the glyph.
pub(crate) fn named_tool(tool: quill_design::tools::Tool, action: impl Into<String>) -> Node {
    tool_command(tool, action).class("tool-icon")
}

/// Keep the visible caption on primary actions and in the text-only reader.
pub(crate) fn tool_command(tool: quill_design::tools::Tool, action: impl Into<String>) -> Node {
    let (label, glyph) = tool.presentation();
    command(label, action).glyph(glyph.path())
}

pub(crate) fn field(kind: &str, key: &str, value: impl Into<String>) -> Node {
    node(kind).key(key).value(value)
}
pub(crate) fn select(key: &str, value: &str, options: Vec<(String, String)>) -> Node {
    Node {
        options: options
            .into_iter()
            .map(|(v, label)| Choice {
                selected: v == value,
                value: v,
                label,
                disabled: false,
            })
            .collect(),
        ..field("select", key, value)
    }
}
pub(crate) fn label(title: &str, child: Node) -> Node {
    node("label").child(text("span", title)).child(child)
}
pub(crate) fn dialog(title: &str, children: Vec<Node>) -> Node {
    dialog_with_heading(text("h2", title), children)
}
fn dialog_with_heading(heading: Node, children: Vec<Node>) -> Node {
    node("dialog")
        .key("popup")
        .child(row(vec![
            heading,
            node("div").class("spacer"),
            named_tool(quill_design::tools::Tool::Close, "close").key("close"),
        ]))
        .child(group("", children).key("draft"))
}

pub(crate) fn caption(kind: &str, message: &'static str) -> Node {
    Node {
        message: Some(message),
        ..text(kind, message)
    }
}
pub(crate) fn command(message: &'static str, action: impl Into<String>) -> Node {
    caption("button", message).action(action)
}
/// One named action for the GPUI toolbar, HTML button and text-only reader.
pub(crate) fn refresh_button(label: &'static str, action: impl Into<String>) -> Node {
    command(label, action)
        .glyph(quill_design::tools::Tool::Refresh.presentation().1.path())
        .class("tool-icon refresh-action")
        .hint(label)
}
pub(crate) fn labelled(title: &'static str, child: Node) -> Node {
    node("label").child(caption("span", title)).child(child)
}
pub(crate) fn sheet(title: &'static str, children: Vec<Node>) -> Node {
    dialog_with_heading(caption("h2", title), children)
}
