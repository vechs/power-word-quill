//! Compute a bounded, display-only diff once per reviewed revision.
//! Both full texts remain visible. Nothing here supplies the publication body.
use super::*;
use gpui::{HighlightStyle, StyledText};
use std::ops::Range;

type Ranges = Vec<Range<usize>>;

pub(super) struct Comparison {
    pub before: String,
    removed: Ranges,
    added: Ranges,
}

impl Comparison {
    pub fn new(before: String, after: &str) -> Self {
        let (removed, added) = quill_sync::knowledge::changes(&before, after);
        Self {
            before,
            removed,
            added,
        }
    }

    pub fn changed(&self) -> bool {
        !self.removed.is_empty() || !self.added.is_empty()
    }

    pub fn text(&self, proposal: Option<&str>) -> StyledText {
        let (text, ranges) = match proposal {
            Some(text) => (text, &self.added),
            None => (self.before.as_str(), &self.removed),
        };
        let style = HighlightStyle {
            background_color: Some(color(SELECTED).into()),
            strikethrough: proposal.is_none().then_some(gpui::StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            underline: proposal.is_some().then_some(gpui::UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        StyledText::new(text.to_owned()).with_highlights(ranges.iter().cloned().map(|r| (r, style)))
    }
}
