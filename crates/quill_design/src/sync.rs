//! Presentation of evidence about a resource, independent of a storage engine.
//! A quiet transport, a saved local draft and a server acknowledgement differ.
use crate::Glyph;

/// Use only for the account, campaign and generation that supplied the evidence.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Not selected for synchronisation.
    Excluded,
    /// No current, authorised acknowledgement.
    Unavailable,
    /// Unacknowledged local edits.
    Pending,
    /// Explicit comparison needed.
    Review,
    /// The server acknowledged the current revision.
    Confirmed,
    /// Kept only on this device.
    Local,
    /// A scoped read is in progress.
    Reading,
    /// A scoped write is in progress.
    Sending,
}

impl State {
    /// Disclose an acknowledged version only while a resource remains in scope.
    /// An older acknowledgement never takes precedence over a conflict or edit.
    #[must_use]
    pub fn checkpoint(
        enabled: bool,
        authorised: bool,
        review: bool,
        pending: bool,
        version: u64,
    ) -> (Self, Option<u64>) {
        if !enabled {
            return (Self::Excluded, None);
        }
        if !authorised {
            return (Self::Unavailable, None);
        }
        let state = if review {
            Self::Review
        } else if pending {
            Self::Pending
        } else if version > 0 {
            Self::Confirmed
        } else {
            Self::Unavailable
        };
        (state, (version > 0).then_some(version))
    }

    /// Fixed UI labels. Never send account names or content through translation.
    #[must_use]
    pub const fn presentation(self) -> (Glyph, &'static str) {
        match self {
            Self::Excluded => (Glyph::Close, "Excluded"),
            Self::Unavailable => (Glyph::CloudOffline, "Unavailable"),
            Self::Pending => (Glyph::Clock, "Pending"),
            Self::Review => (Glyph::Checklist, "Review"),
            Self::Confirmed => (Glyph::Check, "Confirmed"),
            Self::Local => (Glyph::Home, "Local only"),
            Self::Reading => (Glyph::CloudDownload, "Downloading"),
            Self::Sending => (Glyph::CloudUpload, "Uploading"),
        }
    }
}

/// An offline field compared against the current editor. The original may be
/// absent for older drafts. Never assume that an unknown base is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldChange {
    /// Both sides already agree or the draft never changed this field.
    KeepEditor,
    /// The draft alone changed this field.
    Draft,
    /// The draft and editor diverged or the original is unavailable.
    Conflict,
}

impl FieldChange {
    /// Classify independently to avoid restoring a stale title with a body edit.
    #[must_use]
    pub fn compare(original: Option<&str>, draft: &str, editor: &str) -> Self {
        if draft == editor || original == Some(draft) {
            Self::KeepEditor
        } else if original == Some(editor) {
            Self::Draft
        } else {
            Self::Conflict
        }
    }
}

/// Staged recovery choices. Microphone rooms always require a separate opt-in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecoveryChoice {
    /// Include the permitted published documents.
    pub documents: bool,
    /// Include available document pictures.
    pub images: bool,
    /// Include recordings attached to the original sessions.
    pub audio: bool,
}

/// Each preset adds only confirmed content. Older manifests may omit image counts.
#[must_use]
pub fn recovery_choices(
    sessions: usize,
    documents: usize,
    images: Option<usize>,
    recordings: usize,
) -> Vec<(&'static str, RecoveryChoice)> {
    let mut choices = Vec::new();
    let mut choice = RecoveryChoice::default();
    if sessions > 0 {
        choices.push(("Sessions", choice));
    }
    if documents > 0 {
        choice.documents = true;
        choices.push(("Documents", choice));
        if images.is_some_and(|n| n > 0) {
            choice.images = true;
            choices.push(("Images", choice));
        }
    }
    if sessions > 0 && recordings > 0 {
        choice.audio = true;
        choices.push(("Audio", choice));
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_only_adds_available_content() {
        assert!(recovery_choices(0, 0, Some(2), 1).is_empty());
        let docs = recovery_choices(0, 1, None, 2);
        assert_eq!(
            docs,
            [(
                "Documents",
                RecoveryChoice {
                    documents: true,
                    ..RecoveryChoice::default()
                }
            )]
        );
        let media = recovery_choices(2, 0, Some(2), 1);
        assert_eq!(media.len(), 2);
        assert!(media[1].1.audio && !media[1].1.images);
        for images in [None, Some(0), Some(2)] {
            let all = recovery_choices(2, 1, images, 1);
            assert_eq!(all[0].1, RecoveryChoice::default());
            assert_eq!(all[1], docs[0]);
            let (_, last) = all[all.len() - 1];
            assert!(last.documents && last.audio);
            assert_eq!(last.images, images == Some(2));
        }
    }

    #[test]
    fn edited_fields_never_revert_unrelated_changes() {
        use FieldChange::{Conflict, Draft, KeepEditor};
        for (base, draft, editor, expected) in [
            (Some("A"), "A", "B", KeepEditor),
            (Some("A"), "B", "B", KeepEditor),
            (Some("A"), "B", "A", Draft),
            (Some("A"), "B", "C", Conflict),
            (None, "B", "C", Conflict),
            (None, "B", "B", KeepEditor),
        ] {
            assert_eq!(FieldChange::compare(base, draft, editor), expected);
        }
    }

    #[test]
    fn scope_precedes_work_and_work_precedes_acknowledgements() {
        for (enabled, allowed, review, pending, version, state, visible) in [
            (false, true, true, true, 4, State::Excluded, None),
            (true, false, true, true, 4, State::Unavailable, None),
            (true, true, true, true, 4, State::Review, Some(4)),
            (true, true, false, true, 4, State::Pending, Some(4)),
            (true, true, false, false, 4, State::Confirmed, Some(4)),
            (true, true, false, false, 0, State::Unavailable, None),
        ] {
            assert_eq!(
                State::checkpoint(enabled, allowed, review, pending, version),
                (state, visible)
            );
        }
    }
}
