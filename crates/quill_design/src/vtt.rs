//! Presentation of an already authorised campaign directory. The host chooses
//! a provider per campaign and owns all credentials, permissions and page reads.
mod books;
mod capabilities;
pub use capabilities::{Capability, can_design, supports};
mod contents;
pub use contents::Contents;
mod directory;
mod exports;
pub use exports::{JOURNAL_CONFLICT, journal_destination};
mod library;
pub use library::{CampaignLibrary, creation_category};
mod sections;
pub use sections::LibrarySection;
mod volume;
pub use books::{Books, Page, Provider};
pub use directory::{Inventory, inventory, matches_labels, related};
pub use volume::{inline_page, valid_page_starts};

/// Accept only a live continuation from the response to this exact request.
/// Never derive cursors from document IDs or retain them across a refresh.
#[must_use]
pub fn directory_page(expected: &str, echo: &str, next: &str, truncated: bool) -> bool {
    fn valid(token: &str) -> bool {
        token.len() == 64
            && token
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }
    echo == expected
        && (echo.is_empty() || valid(echo))
        && (next.is_empty() || truncated && valid(next) && echo != next)
}

#[cfg(test)]
#[test]
fn directory_pages_require_fresh_continuations() {
    let c = "b".repeat(64);
    assert!(directory_page("", "", &c, true));
    assert!(directory_page(&c, &c, "", false));
    assert!(!directory_page(&c, "", "", false));
    assert!(!directory_page(&c, &c, &c, true));
    assert!(!directory_page("", "", "short", true));
    assert!(!directory_page("", "", &c, false));
}

/// Read a small, explicitly pasted selection. Do not interpret raw scene data,
/// URLs, IDs or arbitrary metadata as a document. The preview is never synced.
#[must_use]
pub fn owlbear_selection(input: &str) -> Option<Vec<String>> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Selection {
        provider: String,
        version: u8,
        labels: Vec<String>,
    }
    if input.len() > 65536 {
        return None;
    }
    let data: Selection = serde_json::from_str(input).ok()?;
    (data.provider == "owlbear"
        && data.version == 1
        && (1..=100).contains(&data.labels.len())
        && data.labels.iter().all(|label| {
            !label.trim().is_empty()
                && label.chars().count() <= 100
                && !label.contains(char::is_control)
        }))
    .then_some(data.labels)
}

#[test]
fn foreign_tokens_have_no_document_authority() {
    assert_eq!(
        Provider::Owlbear.book("JournalEntry.A.JournalEntryPage.B"),
        None
    );

    let mut sample = serde_json::json!({"provider":"owlbear","version":1,"labels":["Mira","Mira"]});
    assert_eq!(
        owlbear_selection(&sample.to_string())
            .expect("labels")
            .len(),
        2
    );
    sample["secret"] = serde_json::json!("hidden");
    assert!(owlbear_selection(&sample.to_string()).is_none());
    assert!(owlbear_selection(&" ".repeat(65537)).is_none());
}
