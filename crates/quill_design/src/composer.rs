//! Document authoring controls shared by desktop and the browser.
//! Hosts supply localised labels, drafts and persistence.
use crate::Glyph;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Width of the Notebook index on displays with space for a reading pane.
pub const INDEX_WIDTH: f32 = 286.;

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
    /// Notebook list filters in reading order. All includes linked Knowledge.
    /// Role restrictions on creating handouts never hide readable handouts.
    pub const NOTEBOOK_FILTERS: [(Option<Self>, &'static str); 3] = [
        (None, "All"),
        (Some(Self::Note), "Notes"),
        (Some(Self::Handout), "Handouts"),
    ];

    /// Inert, translatable headings only. Hosts guard new, empty drafts.
    pub fn outline(self, category: &str) -> &'static [&'static str] {
        match self {
            Self::Note => &["Summary", "Decisions", "Open questions"],
            Self::Handout => &["Description", "Characters", "Locations"],
            Self::Knowledge => crate::journal::rules::outline(category),
        }
    }

    /// Render the prompts without transferring metadata or another author's text.
    pub fn outline_text(self, category: &str, label: impl Fn(&'static str) -> String) -> String {
        self.outline(category)
            .iter()
            .map(|key| format!("## {}\n\n", label(key)))
            .collect()
    }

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

/// Volatile confirmation record. IDs distinguish equal names and stay out of labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderAccess<Id> {
    id: Id,
    name: String,
    before: bool,
    after: bool,
}

impl<Id> ReaderAccess<Id> {
    /// Only readers with access before or after publication belong in the preview.
    pub fn between(id: Id, name: &str, before: bool, after: bool) -> Option<Self> {
        (before || after).then(|| Self {
            id,
            name: name.to_owned(),
            before,
            after,
        })
    }

    /// Keep roster order and show every individually selected account, including
    /// those who lose access. Summarise large dynamic audiences by default.
    pub fn summary(
        readers: &[Self],
        selected_before: bool,
        selected_after: bool,
    ) -> Vec<(&'static str, String)> {
        let mut lines = Vec::new();
        for (before, after, label) in [
            (false, true, "Gain access"),
            (true, false, "Lose access"),
            (true, true, "Keep access"),
        ] {
            let mut names = readers
                .iter()
                .filter(|r| r.before == before && r.after == after)
                .map(|r| r.name.as_str());
            let individual = before && selected_before || after && selected_after;
            let mut summary = names
                .by_ref()
                .take(if individual { usize::MAX } else { 3 })
                .collect::<Vec<_>>()
                .join(", ");
            let hidden = names.count();
            if hidden > 0 {
                summary.push_str(&format!(" +{hidden}"));
            }
            if !summary.is_empty() {
                lines.push((label, summary));
            }
        }
        lines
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
    tool("task", "Task", Glyph::Checklist, "- [ ] "),
    tool("table", "Insert table", Glyph::TypeTable, ""),
];

/// Resolve only a known formatting action.
pub fn format_action(action: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|tool| tool.action == action)
}

/// Recognise a task without exposing checkbox markup to inline link parsers.
pub fn task_preview(line: &str) -> Option<(&'static str, &str)> {
    task_line(line).map(|(done, text)| (if done { "☑" } else { "☐" }, text))
}

fn task_line(line: &str) -> Option<(bool, &str)> {
    let (state, body) = line.strip_prefix("- [")?.split_once("] ")?;
    match state {
        " " => Some((false, body)),
        "x" | "X" => Some((true, body)),
        _ => None,
    }
}

impl Format {
    /// Toggle formatting over a UTF-16 selection. Block actions apply to whole
    /// lines. Never split a Unicode scalar or rewrite an illustration marker.
    pub fn apply(self, text: &str, range: Range<usize>, placeholder: &str) -> String {
        let (Some(start), Some(end)) = (offset(text, range.start), offset(text, range.end)) else {
            return text.to_owned();
        };
        let (mut a, mut b) = (start.min(end), start.max(end));
        if self.action == "table" {
            return insert_table(text, a..b, placeholder).unwrap_or_else(|| text.to_owned());
        }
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
            } else if self.action == "task" && (!line.is_empty() || a == b) {
                // Each selected line advances independently. Existing bullets
                // become tasks without doubling the list marker.
                if let Some((done, body)) = task_line(line) {
                    if !done {
                        out.push_str("- [x] ");
                    }
                    out.push_str(body);
                } else {
                    out.push_str(self.mark);
                    out.push_str(if line.is_empty() {
                        placeholder
                    } else {
                        line.strip_prefix("- ").unwrap_or(line)
                    });
                }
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

// A caret inserts after its current line. A complete selection can be pasted
// directly from a spreadsheet. Never split prose, images, links or map markers.
fn insert_table(text: &str, range: Range<usize>, placeholder: &str) -> Option<String> {
    let (mut a, mut b) = (range.start, range.end);
    let mut table = String::new();
    if a == b {
        a += text[a..].find('\n').unwrap_or(text.len() - a);
        b = a;
        if text[..a]
            .lines()
            .next_back()
            .is_some_and(|line| line.trim_start().starts_with('|'))
            && text[b..]
                .strip_prefix('\n')
                .is_some_and(|next| next.trim_start_matches([' ', '\t']).starts_with('|'))
        {
            return None;
        }
        table.push_str(&format!(
            "| {placeholder} 1 | {placeholder} 2 |\n| --- | --- |\n|  |  |"
        ));
    } else {
        if a != 0 && !text[..a].ends_with('\n') {
            return None;
        }
        if text[..b].ends_with('\n') {
            b -= 1;
        } else if b != text.len() && !text[b..].starts_with('\n') {
            return None;
        }
        let selection = &text[a..b];
        if selection.contains('|') || selection.contains("[[") {
            return None;
        }
        let columns = selection.lines().next()?.split('\t').count();
        if !(2..=8).contains(&columns) {
            return None;
        }
        let mut count = 0;
        for line in selection.lines() {
            if line.starts_with("@map(") || line.split('\t').count() != columns || count >= 65 {
                return None;
            }
            if count != 0 {
                table.push('\n');
            }
            table.push('|');
            for cell in line.split('\t') {
                if count == 0 && cell.trim().is_empty() {
                    return None;
                }
                table.push(' ');
                table.push_str(cell.trim());
                table.push_str(" |");
            }
            if count == 0 {
                table.push_str("\n|");
                table.push_str(&" --- |".repeat(columns));
            }
            count += 1;
        }
        if count == 1 {
            table.push_str("\n|");
            table.push_str(&"  |".repeat(columns));
        }
    }
    let mut output = text[..a].to_owned();
    if !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
    }
    if output.trim_end().ends_with('|') {
        output.push('\n');
    }
    output.push_str(&table);
    if text[b..].trim_start().starts_with('|') {
        output.push('\n');
    }
    output.push_str(&text[b..]);
    Some(output)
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
    fn reader_summary_keeps_individual_changes_and_hides_identifiers() {
        let mut readers = Vec::new();
        for name in ["Robin", "Lin", "Drew", "Kit", "Ash"] {
            readers.extend(ReaderAccess::between("private-id", name, true, false));
        }
        readers.extend(ReaderAccess::between("new", "Gale", false, true));
        readers.extend(ReaderAccess::between("same", "Pip", true, true));
        readers.extend(ReaderAccess::between("hidden", "Nova", false, false));
        assert_eq!(readers.len(), 7);
        let summary = ReaderAccess::summary(&readers, false, false);
        assert_eq!(
            summary,
            [
                ("Gain access", "Gale".to_owned()),
                ("Lose access", "Robin, Lin, Drew +2".to_owned()),
                ("Keep access", "Pip".to_owned())
            ]
        );
        assert_eq!(
            ReaderAccess::summary(&readers, true, false)[1].1,
            "Robin, Lin, Drew, Kit, Ash"
        );
    }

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
    fn tasks_preserve_mixed_lines_images_and_non_bmp_text() {
        let task = format_action("task").expect("Task tool");
        let source = "🌊 East\n- Pier\n- [ ] Bell\n- [X] Home\n![[image:id]]\n";
        let selected = source.encode_utf16().count();
        let body = format!("{source}Next");
        assert_eq!(
            task.apply(&body, 0..selected, "Text"),
            "- [ ] 🌊 East\n- [ ] Pier\n- [x] Bell\nHome\n![[image:id]]\nNext"
        );
        assert_eq!(task.apply(&body, 1..1, "Text"), body);
        assert_eq!(task.apply("", 0..0, "Prompt"), "- [ ] Prompt");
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

/// Read a simple, rectangular pipe table. Call after consuming the first line.
/// Leave the iterator untouched on malformed or unsupported input. Inline
/// media and link syntax stay on the host's ordinary text path.
pub fn pipe_table<'a>(
    first: &'a str,
    lines: &mut std::str::Lines<'a>,
) -> Option<Vec<Vec<&'a str>>> {
    fn cells(line: &str) -> Option<Vec<&str>> {
        let body = line.trim().strip_prefix('|')?.strip_suffix('|')?;
        if body.contains("[[") || body.contains("\\|") {
            return None;
        }
        let row: Vec<_> = body.split('|').take(9).map(str::trim).collect();
        (2..=8).contains(&row.len()).then_some(row)
    }
    let header = cells(first)?;
    let mut trial = lines.clone();
    let rule = cells(trial.next()?)?;
    if header.len() != rule.len()
        || header.iter().any(|s| s.is_empty())
        || !rule
            .iter()
            .all(|s| s.len() >= 3 && s.bytes().all(|c| c == b'-'))
    {
        return None;
    }
    let mut rows = vec![header];
    while let Some(line) = trial.clone().next() {
        if !line.trim_start().starts_with('|') {
            break;
        }
        let row = cells(line)?;
        if row.len() != rows[0].len() || rows.len() > 64 {
            return None;
        }
        rows.push(row);
        trial.next()?;
    }
    if rows.len() == 1 {
        return None;
    }
    *lines = trial;
    Some(rows)
}

#[test]
fn table_consumes_only_complete_rows() {
    let header = "| Item | Cost |";
    let mut tail = "| --- | --- |\r\n| 舟 | 3 |\r\n![[image:1]]".lines();
    assert_eq!(
        pipe_table(header, &mut tail).expect("table")[1],
        ["舟", "3"]
    );
    assert_eq!(tail.next(), Some("![[image:1]]"));
    for line in [
        "| bad |",
        "| item | 4 | extra |",
        "| ![[image:1]] | 9 |",
        "| [[link]] | 2 |",
    ] {
        let source = format!("|---|---|\n|1|2|\n{line}");
        let mut tail = source.lines();
        assert!(pipe_table(header, &mut tail).is_none());
        assert_eq!(tail.next(), Some("|---|---|"));
    }
}

#[test]
fn inserting_tables_is_safe_for_selected_rows_and_surrounding_prose() {
    let table = format_action("table").expect("table");
    let existing = "| A | B |\n|---|---|\n| 1 | 2 |";
    assert_eq!(table.apply(existing, 4..4, "Text"), existing);
    let row = "Rune\tCost\n🌊\t4";
    assert_eq!(
        table.apply(row, 0..row.encode_utf16().count(), "Text"),
        "| Rune | Cost |\n| --- | --- |\n| 🌊 | 4 |"
    );
    let text = "🌊\n![[image:cover]]";
    assert_eq!(table.apply(text, 1..1, "Text"), text);
    assert_eq!(
        table.apply(text, 2..2, "Text"),
        "🌊\n| Text 1 | Text 2 |\n| --- | --- |\n|  |  |\n![[image:cover]]"
    );
    for invalid in [
        "Name\tValue\nOne",
        "Name\tLink\n1\t[[Page]]",
        "@map(10,20) Tower\tOther",
        "Only one column",
        "Name\t\n1\t2",
    ] {
        assert_eq!(table.apply(invalid, 0..invalid.len(), "Text"), invalid);
    }
}
