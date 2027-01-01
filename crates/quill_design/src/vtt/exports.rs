//! Review instructions shared by the native Foundry publishing surfaces.

/// Updates target the reviewed page in place, including journals from older modules.
#[must_use]
pub const fn journal_destination(update: bool) -> &'static str {
    if update {
        "Updates keep the existing page in its current journal and folder."
    } else {
        "Journals → PWQ Exports → Power Word Quill. Older modules may create the page outside this folder."
    }
}

/// A conflict can also mean the destination folder was ambiguous or changed.
pub const JOURNAL_CONFLICT: &str =
    "Check the page and any duplicate PWQ Exports folders in Foundry before publishing again.";

#[cfg(test)]
#[test]
fn only_new_pages_target_the_exports_folder() {
    assert!(journal_destination(false).contains("Journals → PWQ Exports → Power Word Quill"));
    assert!(!journal_destination(true).contains("PWQ Exports"));
}
