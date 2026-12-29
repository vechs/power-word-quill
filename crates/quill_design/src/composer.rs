//! Document authoring controls shared by desktop and the browser.
//! Hosts supply localised labels, drafts and persistence.
use crate::Glyph;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Maximum number of secret blocks per note or handout.
pub const MAX_SECRETS: usize = 32;

/// The storage selector and audience are independent. A server document
/// shared with only the author is still stored on the server.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Destination {
    private: bool,
    demo: bool,
}
impl Destination {
    /// Demo mode keeps both simulated libraries within the current tab.
    pub const fn new(private: bool, demo: bool) -> Self {
        Self { private, demo }
    }
    /// Label for the currently selected storage location.
    pub const fn label_key(self) -> &'static str {
        match (self.demo, self.private) {
            (true, true) => "Demo · Private",
            (true, false) => "Demo · Campaign",
            (false, true) => "Private on this device",
            (false, false) => "PWQ Server",
        }
    }
    /// Default icon paired with the storage label.
    pub const fn glyph(self) -> Glyph {
        if self.private {
            Glyph::Home
        } else if self.demo {
            Glyph::Book
        } else {
            Glyph::Globe
        }
    }
}

/// Material types on the wire and in the desktop notebook.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Personal note.
    #[default]
    Note,
    /// Illustrated handout.
    Handout,
    /// Structured knowledge entry.
    Knowledge,
}

impl Kind {
    /// Hosts must separately verify that the current user may edit.
    pub fn choices(may_publish_handouts: bool) -> impl Iterator<Item = Self> {
        [Self::Note, Self::Handout, Self::Knowledge]
            .into_iter()
            .filter(move |kind| *kind != Self::Handout || may_publish_handouts)
    }
    /// Stored material type.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Handout => "handout",
            Self::Knowledge => "knowledge",
        }
    }
    /// Translatable type label.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Handout => "Handout",
            Self::Knowledge => "Knowledge",
        }
    }
    /// Editor title with the document type and current operation.
    pub const fn title_key(self, editing: bool) -> &'static str {
        match (self, editing) {
            (Self::Note, false) => "New note",
            (Self::Note, true) => "Edit note",
            (Self::Handout, false) => "New handout",
            (Self::Handout, true) => "Edit handout",
            (Self::Knowledge, false) => "New entry",
            (Self::Knowledge, true) => "Edit entry",
        }
    }
    /// Confirmation label for this document type.
    pub const fn save_key(self) -> &'static str {
        match self {
            Self::Note => "Save note",
            Self::Handout => "Save handout",
            Self::Knowledge => "Save entry",
        }
    }
}

/// Server publication scope, distinct from private device storage.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    /// Author only.
    #[default]
    Private,
    /// Everyone in the current campaign.
    Campaign,
    /// One or more eligible members.
    Selected,
    /// Available only to a campaign GM.
    Gm,
}

impl Audience {
    /// Display order for account preferences.
    pub const ALL: [Self; 4] = [Self::Private, Self::Selected, Self::Campaign, Self::Gm];

    /// Constrain the user's preferred audience when entering a campaign.
    pub fn for_role(self, gm: bool) -> Self {
        if self == Self::Gm && !gm {
            Self::Private
        } else {
            self
        }
    }
    /// Allowed choices when authoring in this campaign.
    pub fn choices(gm: bool) -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(move |a| a.for_role(gm) == *a)
    }
    /// Preview a non-author account already verified against the current campaign roster.
    /// Character and assignment identifiers never establish an audience.
    pub const fn includes_reader(self, campaign_gm: bool, selected_account: bool) -> bool {
        match self {
            Self::Private => false,
            Self::Selected => selected_account,
            Self::Campaign => true,
            Self::Gm => campaign_gm,
        }
    }
    /// Stored visibility value.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Campaign => "campaign",
            Self::Selected => "selected",
            Self::Gm => "gm",
        }
    }
    /// Translatable visibility label.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Private => "Only me",
            Self::Campaign => "Campaign members",
            Self::Selected => "Individual members",
            Self::Gm => "GM only",
        }
    }
}

/// One Markdown toolbar action, including a stable non-visual name.
#[derive(Clone, Copy, Debug)]
pub struct Format {
    /// Command used by keyboard and pointer dispatch.
    pub action: &'static str,
    /// Translation key and accessible name.
    pub label: &'static str,
    /// Default artwork.
    pub glyph: Glyph,
    mark: &'static str,
}

const fn tool(
    action: &'static str,
    label: &'static str,
    glyph: Glyph,
    mark: &'static str,
) -> Format {
    Format {
        action,
        label,
        glyph,
        mark,
    }
}

/// Toolbar order shared across notes, handouts and knowledge.
pub static FORMATS: &[Format] = &[
    tool("heading", "Heading", Glyph::TypeHeading, "## "),
    tool("bold", "Bold", Glyph::TypeBold, "**"),
    tool("italic", "Italic", Glyph::TypeItalic, "*"),
    tool("list", "List", Glyph::TypeList, "- "),
    tool("quote", "Callout", Glyph::TypeCallout, "> "),
];

/// Resolve only a known formatting action.
pub fn format_action(action: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|tool| tool.action == action)
}

impl Format {
    /// Toggle formatting over a UTF-16 selection. Block actions apply to whole
    /// lines. Never split a Unicode scalar or rewrite an illustration marker.
    pub fn apply(self, text: &str, range: Range<usize>, placeholder: &str) -> String {
        let (Some(start), Some(end)) = (offset(text, range.start), offset(text, range.end)) else {
            return text.to_owned();
        };
        let (mut a, mut b) = (start.min(end), start.max(end));
        let inline = self.mark.starts_with('*');
        if !inline {
            a = text[..a].rfind('\n').map_or(0, |i| i + 1);
            if a == b || !text[..b].ends_with('\n') {
                b += text[b..].find('\n').unwrap_or(text.len() - b);
            } else {
                b -= 1;
            }
        }
        let mut out = text[..a].to_owned();
        let suffix = if inline { self.mark } else { "" };
        let mut pos = a;
        for (i, line) in text[a..b].split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let start = text[..pos].rfind('\n').map_or(0, |j| j + 1);
            if text[start..]
                .trim_start_matches([' ', '\t'])
                .starts_with("![[image:")
            {
                out.push_str(line);
            } else if let Some(inner) = line
                .strip_prefix(self.mark)
                .and_then(|s| s.strip_suffix(suffix))
            {
                out.push_str(inner);
            } else if !line.is_empty() || a == b {
                out.push_str(self.mark);
                out.push_str(if line.is_empty() { placeholder } else { line });
                out.push_str(suffix);
            }
            pos += line.len() + 1;
        }
        out.push_str(&text[b..]);
        out
    }
}

fn offset(text: &str, index: usize) -> Option<usize> {
    let mut units = 0;
    for (i, ch) in text.char_indices() {
        if units == index {
            return Some(i);
        }
        units += ch.len_utf16();
        if units > index {
            return None;
        }
    }
    (units == index).then_some(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_gm_does_not_inherit_another_accounts_selected_claim() {
        for gm in [false, true] {
            for chosen in [false, true] {
                assert!(!Audience::Private.includes_reader(gm, chosen));
                assert!(Audience::Campaign.includes_reader(gm, chosen));
                assert_eq!(Audience::Gm.includes_reader(gm, chosen), gm);
                assert_eq!(Audience::Selected.includes_reader(gm, chosen), chosen);
            }
        }
    }
    #[test]
    fn writer_choices_match_persisted_keys() {
        for a in Audience::ALL {
            assert_eq!(serde_json::json!(a), a.key());
            assert!(Audience::choices(true).any(|v| v == a));
            assert_eq!(Audience::choices(false).any(|v| v == a), a != Audience::Gm);
        }
        assert_eq!(Audience::Gm.for_role(false), Audience::Private);
        for k in Kind::choices(true) {
            assert_eq!(serde_json::json!(k), k.key());
            assert_eq!(Kind::choices(false).any(|v| v == k), k != Kind::Handout);
        }
    }
    #[test]
    fn formatting_respects_utf16_stale_ranges_and_embeds() {
        let bold = format_action("bold").expect("Bold tool");
        assert_eq!(bold.apply("🔥 hero", 3..7, "Text"), "🔥 **hero**");
        assert_eq!(bold.apply("🔥 hero", 1..4, "Text"), "🔥 hero");
        assert_eq!(bold.apply("🔥 hero", 3..9, "Text"), "🔥 hero");
        assert_eq!(bold.apply("![[image:id]]", 9..11, "Text"), "![[image:id]]");
        assert_eq!(bold.apply("", 0..0, "Word"), "**Word**");
        let list = format_action("list").expect("List tool");
        assert_eq!(
            list.apply("quest\n![[image:id]]", 1..19, "Text"),
            "- quest\n![[image:id]]"
        );
        assert_eq!(list.apply("one\ntwo", 0..4, "Text"), "- one\ntwo");
        assert_eq!(list.apply("- one\ntwo", 0..6, "Text"), "one\ntwo");
    }
}
