//! Calendar and timeline semantics shared across desktop and browser.
mod fantasy;
pub use fantasy::{FantasyCalendar, StoryDate};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[path = "../../quill_sync/src/knowledge/date.rs"]
mod date;
pub use date::{valid_date, valid_server_range};

/// Select the meaning of an event's timestamp independently of the sort direction.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Clock {
    /// Prefer an event date, falling back to a cited recording or creation.
    #[default]
    Mixed,
    /// Only story events with a valid date.
    Story,
    /// Only cited recording moments.
    Recording,
}
impl Clock {
    /// Desktop control order and message keys.
    pub const CHOICES: [(Self, &'static str); 3] = [
        (Self::Mixed, "All"),
        (Self::Story, "In-world dates"),
        (Self::Recording, "Recording dates"),
    ];
}

/// Stable message keys for sort controls.
pub const ORDER: [&str; 2] = ["Oldest first", "Newest first"];

/// Bound layout and memory by presenting only one page of moments.
pub const PAGE_SIZE: usize = 60;

/// Display undated material last in either direction, using a stable key for ties.
pub fn compare<D: Ord + Copy, T: Ord + Copy, K: Ord + Copy>(
    a: (Option<D>, Option<T>, K),
    b: (Option<D>, Option<T>, K),
    newest: bool,
) -> Ordering {
    let dates = a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1));
    a.0.is_none()
        .cmp(&b.0.is_none())
        .then(if newest { dates.reverse() } else { dates })
        .then_with(|| a.2.cmp(&b.2))
}

/// Test an inclusive range without expanding long-running events into individual days.
pub fn overlaps<D: Ord + Copy>(start: D, end: D, from: D, through: D) -> bool {
    start <= through && end >= from
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ties_keep_their_order_and_undated_stays_last() {
        let mut dates = [
            (None, None, "C"),
            (Some(1), Some(2), "a"),
            (Some(1), Some(2), "b"),
            (Some(5), None, "d"),
        ];
        dates.sort_by(|a, b| compare(*a, *b, true));
        assert_eq!(dates.map(|v| v.2), ["d", "a", "b", "C"]);
        assert!(overlaps(1, 4, 4, 6));
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2025-02-29"));
    }
}
