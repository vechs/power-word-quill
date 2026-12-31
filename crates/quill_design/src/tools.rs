//! Common compact controls. Hosts own permission checks, translated labels,
//! shortcuts and execution. The glyph shows state, the name describes the action.
use crate::Glyph;

/// Actions with a single visual meaning across hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Centre the current graph without changing selected evidence.
    Recenter,
    /// Explore paths between visible entries.
    FindPath,
    /// Reposition nodes in an editable layout.
    Arrange,
    /// Search this library.
    Search,
    /// Edit the selected item.
    Edit,
    /// Begin a new plan from the current session template.
    UseTemplate,
    /// Export a private calendar event for the selected plan.
    AddToCalendar,
    /// Begin an empty session plan.
    NextSession,
    /// Toggle detailed player controls without affecting playback.
    PlayerDetails {
        /// Whether the detailed controls are currently visible.
        expanded: bool,
    },
    /// Copy the selected value.
    Copy,
    /// Copy a link to the current selection.
    CopyLink,
    /// Remove the current item.
    Remove,
    /// Return to the preceding surface.
    Back,
    /// Create an entry in the selected collection.
    NewEntry,
    /// Open the selected entry.
    ReadEntry,
    /// Open the saved view picker.
    SavedViews,
    /// Toggle the density of board cards.
    CardDensity {
        /// Current density, before activating the control.
        compact: bool,
    },
    /// Toggle visibility of empty columns.
    EmptyColumns {
        /// Whether empty columns are currently hidden.
        hidden: bool,
    },
    /// Toggle a single column view.
    ColumnFocus {
        /// Whether this is already the sole visible column.
        focused: bool,
    },
    /// Request a new read of the active view.
    Refresh,
    /// Dismiss the current surface.
    Close,
    /// Request a visibility change, given the current visibility.
    Visibility(bool),
}

impl Tool {
    /// Fixed translation key and matching asset. Also used for accessible names
    /// and tooltips. Hosts may qualify a name, e.g. "Refresh jobs".
    pub const fn presentation(self) -> (&'static str, Glyph) {
        match self {
            Self::Recenter => ("Recenter", Glyph::Pin),
            Self::FindPath => ("Find path", Glyph::Link),
            Self::Arrange => ("Arrange", Glyph::Edit),
            Self::Search => ("Search", Glyph::Search),
            Self::Edit => ("Edit", Glyph::Edit),
            Self::UseTemplate => ("Use as template", Glyph::Template),
            Self::AddToCalendar => ("Add to calendar", Glyph::CalendarPlus),
            Self::NextSession => ("Next session", Glyph::Add),
            Self::PlayerDetails { expanded: true } => ("Collapse player", Glyph::CollapseVertical),
            Self::PlayerDetails { expanded: false } => ("Expand player", Glyph::ExpandVertical),
            Self::Copy => ("Copy", Glyph::Copy),
            Self::CopyLink => ("Copy link", Glyph::Link),
            Self::Remove => ("Remove", Glyph::Remove),
            Self::Back => ("Back", Glyph::Back),
            Self::NewEntry => ("New entry", Glyph::Add),
            Self::ReadEntry => ("Read entry", Glyph::Book),
            Self::SavedViews => ("Saved views", Glyph::Bookmark),
            Self::CardDensity { compact: true } => ("Detailed cards", Glyph::ExpandVertical),
            Self::CardDensity { compact: false } => ("Compact cards", Glyph::CollapseVertical),
            Self::EmptyColumns { hidden: true } => ("Show empty columns", Glyph::Panel),
            Self::EmptyColumns { hidden: false } => ("Hide empty columns", Glyph::Panel),
            Self::ColumnFocus { focused: true } => ("Restore columns", Glyph::WindowRestore),
            Self::ColumnFocus { focused: false } => ("Focus column", Glyph::WindowMax),
            Self::Refresh => ("Refresh", Glyph::Refresh),
            Self::Close => ("Close", Glyph::Close),
            Self::Visibility(true) => ("Hide", Glyph::Eye),
            Self::Visibility(false) => ("Reveal", Glyph::EyeClosed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_controls_have_distinct_names_and_pictograms() {
        let actions = [Tool::Recenter, Tool::FindPath, Tool::Arrange, Tool::Search];
        for (i, tool) in actions.iter().enumerate() {
            let (label, glyph) = tool.presentation();
            assert!(!label.is_empty());
            for other in &actions[..i] {
                assert_ne!(label, other.presentation().0);
                assert_ne!(glyph, other.presentation().1);
            }
        }
    }

    #[test]
    fn eye_shows_current_state_while_label_names_next_action() {
        assert_eq!(Tool::Visibility(true).presentation(), ("Hide", Glyph::Eye));
        assert_eq!(
            Tool::Visibility(false).presentation(),
            ("Reveal", Glyph::EyeClosed)
        );
    }

    #[test]
    fn plan_actions_and_player_toggle_have_named_assets() {
        let assets = crate::icons();
        for (tool, label, path) in [
            (Tool::UseTemplate, "Use as template", "template.svg"),
            (Tool::AddToCalendar, "Add to calendar", "calendar-plus.svg"),
            (Tool::Edit, "Edit", "edit.svg"),
            (Tool::NextSession, "Next session", "add.svg"),
            (
                Tool::PlayerDetails { expanded: false },
                "Expand player",
                "expand-vertical.svg",
            ),
            (
                Tool::PlayerDetails { expanded: true },
                "Collapse player",
                "collapse-vertical.svg",
            ),
        ] {
            let (name, icon) = tool.presentation();
            assert_eq!((name, icon.path()), (label, path));
            assert!(assets.contains_key(path));
        }
    }

    #[test]
    fn board_controls_name_the_action_for_the_current_state() {
        for (tool, label, glyph) in [
            (
                Tool::CardDensity { compact: true },
                "Detailed cards",
                "expand-vertical.svg",
            ),
            (
                Tool::CardDensity { compact: false },
                "Compact cards",
                "collapse-vertical.svg",
            ),
            (
                Tool::ColumnFocus { focused: true },
                "Restore columns",
                "window-restore.svg",
            ),
            (
                Tool::ColumnFocus { focused: false },
                "Focus column",
                "window-max.svg",
            ),
            (
                Tool::EmptyColumns { hidden: true },
                "Show empty columns",
                "panel.svg",
            ),
            (
                Tool::EmptyColumns { hidden: false },
                "Hide empty columns",
                "panel.svg",
            ),
        ] {
            let (name, icon) = tool.presentation();
            assert_eq!((name, icon.path()), (label, glyph));
        }
    }
}
