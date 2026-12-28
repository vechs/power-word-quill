//! Presentation rules for the native and browser Knowledge boards.
//! Hosts decide which records the user can read, edit or cite.
use serde::{Deserialize, Serialize};

/// Minimum column width at 100% zoom.
pub const MIN_WIDTH: f32 = 295.;

/// Board grouping. The variant names are also stored in desktop saved views.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default, Serialize, Deserialize)]
pub enum Group {
    /// Group by reliability, without elevating statements or contradictions.
    #[default]
    Status,
    /// The nine Knowledge collections and Notebook.
    Collection,
    /// Evidence review.
    Editorial,
    /// Outstanding and completed quests.
    Quests,
    /// Non-quest tasks.
    Investigations,
}

impl Group {
    /// The order of the shared menu.
    pub const ALL: [Self; 5] = [
        Self::Status,
        Self::Collection,
        Self::Editorial,
        Self::Quests,
        Self::Investigations,
    ];

    /// English message key for the grouping menu.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Status => "Group by status",
            Self::Collection => "Group by collection",
            Self::Editorial => "Editorial",
            Self::Quests => "Quests",
            Self::Investigations => "Investigations",
        }
    }

    /// Whether this grouping tracks work.
    pub const fn tracks(self) -> bool {
        matches!(self, Self::Quests | Self::Investigations)
    }

    /// Number of columns before applying focus and empty-column settings.
    pub const fn lanes(self) -> usize {
        match self {
            Self::Status => 3,
            Self::Collection => 10,
            _ => 4,
        }
    }

    /// Only expose columns belonging to the current group.
    pub fn visible(
        self,
        focus: Option<usize>,
        hide_empty: bool,
        index: usize,
        empty: bool,
    ) -> bool {
        index < self.lanes()
            && focus
                .filter(|&i| i < self.lanes())
                .map_or(!empty || !hide_empty, |i| i == index)
    }

    /// The ten collections fit inside the desktop cover cache.
    pub const fn per_page(self) -> usize {
        if matches!(self, Self::Collection) {
            8
        } else {
            16
        }
    }

    /// Original Gold collection index used to colour a column header.
    pub fn tint_index(self, i: usize) -> usize {
        match self {
            Self::Status => [5, 0, 3].get(i),
            Self::Collection => return i,
            Self::Editorial => [2, 7, 0, 5].get(i),
            _ => [0, 7, 2, 5].get(i),
        }
        .copied()
        .unwrap_or(3)
    }

    /// Only directly assignable columns can start a new draft.
    pub fn can_create(self, index: usize) -> bool {
        index < self.lanes() && self != Self::Editorial && (!self.tracks() || index != 2)
    }
}

/// English keys for columns derived from progress.
pub const TASKS: [&str; 4] = ["To do", "In progress", "Blocked", "Completed"];
/// English keys for columns derived from the claim and its citations.
pub const EDITORIAL: [&str; 4] = [
    "Contradictions",
    "Needs evidence",
    "Needs review",
    "Confirmed",
];

/// Classify a visible claim without inferring truth from citation count.
pub fn editorial_lane(contradicted: bool, confirmed: bool, cited: bool) -> usize {
    if contradicted {
        0
    } else if confirmed {
        3
    } else if cited {
        2
    } else {
        1
    }
}

/// A completed task stays complete if a dependency is later reopened.
pub fn task_lane(done: bool, blocked: bool, active: bool) -> usize {
    if done {
        3
    } else if blocked {
        2
    } else {
        usize::from(active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focused_empty_columns_and_drafts_are_independent() {
        assert!(Group::Collection.visible(Some(9), true, 9, true));
        assert!(!Group::Status.visible(Some(9), true, 2, true));
        assert!(!Group::Quests.can_create(2));
        assert!(!Group::Editorial.can_create(0));
        assert_eq!(task_lane(true, true, false), 3);
        assert_eq!(editorial_lane(true, false, true), 0);
        assert_eq!(editorial_lane(false, false, true), 2);
    }
}
