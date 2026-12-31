//! Reuse the desktop message files for mobile actions. Only static labels
//! enter the lookup, never transcript data or names.
use std::{collections::HashMap, sync::OnceLock};

fn catalogue(language: &str) -> Option<&'static str> {
    match language {
        "de" => Some(include_str!("../../quill/locales/de.json")),
        "fr" => Some(include_str!("../../quill/locales/fr.json")),
        "es" => Some(include_str!("../../quill/locales/es.json")),
        "zh" => Some(include_str!("../../quill/locales/zh-CN.json")),
        "ja" => Some(include_str!("../../quill/locales/ja.json")),
        "ko" => Some(include_str!("../../quill/locales/ko.json")),
        _ => None,
    }
}

pub(super) fn tr(source: &'static str) -> &'static str {
    static MESSAGES: OnceLock<HashMap<String, String>> = OnceLock::new();
    MESSAGES
        .get_or_init(|| {
            #[cfg(target_os = "android")]
            let code = super::android::language();
            #[cfg(not(target_os = "android"))]
            let code = String::from("en");
            catalogue(&code)
                .and_then(|json| serde_json::from_str(json).ok())
                .unwrap_or_default()
        })
        .get(source)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(source)
}

#[test]
fn mobile_editing_has_translations_for_each_shipped_language() {
    for code in ["de", "fr", "es", "zh", "ko", "ja"] {
        let messages: HashMap<String, String> =
            serde_json::from_str(catalogue(code).expect("language")).expect("messages");
        for label in [
            "Mention",
            "Unread",
            "@You",
            "Comment",
            "Follow discussion",
            "Unfollow",
            "Mark read through",
            "Review & history",
            "Suggest changes",
            "Add secret block",
            "New or edited secrets start hidden.",
            "Hidden from players",
            "Visible to readers",
            "Source transcript",
            "Remove source",
            "Link source",
            "The session changed. Review the latest edits.",
            "This creates a separate server copy. Your original stays private.",
            "Private links, dates and local discussions stay on this device.",
            "Review together",
            "Leave review count",
            "Others see a count only.",
            "Other reviewers",
            "Review count unavailable. You can continue editing.",
            "Compare together",
            "Publish together",
            "Select two suggestions to compare together.",
            "Could not combine these suggestions. Check for overlapping edits or review each separately.",
            "Use this change",
            "Publish to the current audience and clear outstanding suggestions?",
            "Review failed. Check access and compare the latest version.",
            "Suggestion",
            "Send to author",
            "Change the title or text before submitting.",
            "Withdraw",
            "Unlinked mentions",
            "Add link to draft",
            "Find links",
            "Two links away",
            "No further visible links.",
            "Links to",
            "Linked from",
            "Both ways",
            "Use as template",
            "Insert outline",
            "Edit body",
            "Save entry",
            "Enter title",
            "Discard",
            "Collection",
            "Heading",
            "Markdown",
            "Bold",
            "Italic",
            "List",
            "Callout",
            "Task",
            "Completed",
            "Pending",
            "Undo",
            "Redo",
            "Text is too long.",
            "Select text outside the image marker.",
            "Review session",
            "Filters",
            "Show results",
            "Clear filters",
            "With actor",
            "With highlights",
            "Without highlights",
            "Sticky note colour",
            "Sticky note colours",
            "Use server colour",
            "Use desktop colour",
            "Transcript text zoom",
            "Zoom in",
            "Zoom out",
            "Reading preview",
            "Theme",
            "Light",
            "Dark",
            "High contrast",
            "Settings unavailable. Refresh before trying again.",
            "On",
            "Off",
            "Follow live",
            "Colour vision",
            "Tap the profile to cycle colour vision options.",
            "Jump to transcript entry",
            "Compare",
            "Choose the draft fields to keep. All other fields use the server copy.",
            "Your draft matches the server copy.",
            "Apply selected",
            "Back",
            "Private draft",
            "Menu",
            "Local Sync",
            "On this phone",
            "Paired desktop",
            "Connected",
            "Offline",
            "Connecting…",
            "Search",
            "Clear search",
            "Scan QR code",
            "Enter pairing code",
            "Connect to PWQ Server",
            "Open Knowledge on this phone",
            "Knowledge",
            "Board",
            "Graph",
            "Timeline",
            "Transfer",
            "Private on this device",
            "Server copy",
            "Edit entry",
            "Actor",
            "Speaker",
            "Text",
            "Classification",
            "Save to server",
            "Discard draft",
            "The session changed. Review the latest edits.",
        ] {
            assert!(
                messages.get(label).is_some_and(|v| !v.is_empty()),
                "{code}: {label}"
            );
        }
    }
}
