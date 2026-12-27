//! Shared by the standalone server, desktop and Android clients. Keep this
//! module portable so the server image can build from its own folder.

use unicode_properties::UnicodeEmoji;
use unicode_segmentation::UnicodeSegmentation;

/// Text kept outside the public body. Only an explicit visibility action can reveal it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct SecretBlock {
    /// Stable within the document through reordering.
    pub id: uuid::Uuid,
    /// Plain text, never interpreted as HTML or a link.
    pub text: String,
    /// Visibility to people who can read the enclosing document.
    #[serde(default)]
    pub revealed: bool,
}

/// Accept a single emoji grapheme, including composed flags, families and keycaps.
pub fn system_emoji(s: &str) -> bool {
    if s.len() > 128 || s.graphemes(true).count() != 1 {
        return false;
    }
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if matches!(first, '#' | '*' | '0'..='9') {
        return matches!(chars.as_str(), "\u{fe0f}\u{20e3}" | "\u{20e3}");
    }
    first.is_emoji_char()
        && !s.ends_with('\u{200d}')
        && chars.all(|c| c.is_emoji_char_or_emoji_component())
}

/// Default reaction palette in picker order.
pub const REACTIONS: [&str; 8] = ["👍", "❤️", "😂", "😮", "😢", "🎉", "👀", "🔥"];

/// UTF-8 byte limit, also enforced in the material_comments table.
pub const COMMENT_BYTES: usize = 4096;

/// Maximum comments per discussion page.
pub const COMMENT_PAGE: usize = 50;

/// Validate the exact wire text before insertion or display.
pub fn valid_comment(text: &str) -> bool {
    text.len() <= COMMENT_BYTES && !text.trim().is_empty() && !text.contains('\0')
}

#[test]
fn single_emoji_sequences() {
    for e in ["❤️", "👩🏽‍🚀", "🇯🇵", "1️⃣", "🫠", "🏳️‍🌈"] {
        assert!(system_emoji(e), "{e}");
    }
    for e in ["", "ok", "2", "🙌🙌", "🔥\u{200d}", "a\u{fe0f}", ":cat:"] {
        assert!(!system_emoji(e), "{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_comment_limits_are_in_bytes() {
        assert!(valid_comment(&"🌙".repeat(COMMENT_BYTES / 4)));
        assert!(!valid_comment(&format!(
            "{}a",
            "🌙".repeat(COMMENT_BYTES / 4)
        )));
        assert!(!valid_comment(" \n\t "));
        assert!(!valid_comment("a\0b"));
        for (index, emoji) in REACTIONS.iter().enumerate() {
            assert!(emoji.len() <= 16 && !REACTIONS[..index].contains(emoji));
        }
    }
}
