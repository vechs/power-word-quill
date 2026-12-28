//! Wire format for account-scoped preferences. This module also builds
//! inside the standalone server, without its depending on any UI or workspace.
use serde::{Deserialize, Serialize};

/// Paper, text, die and quill for dark and light custom palettes.
pub const DEFAULT_COLOURS: [[u32; 4]; 2] = [
    [0x17202b, 0xf2f3ff, 0x7de0cf, 0xeba5e8],
    [0xf7fafc, 0x202536, 0x006e68, 0x853881],
];

/// Editable shortcuts in playback, rewind, advance and session-tools order.
pub const SHORTCUTS: [&str; 4] = [
    "Play or pause",
    "Skip back",
    "Skip forward",
    "Session tools",
];

/// Presentation choices. No local paths, credentials, permissions or scripts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    /// UI locale or empty for browser detection.
    pub language: String,
    /// Bundled theme name or Custom.
    pub theme: String,
    /// Use the light theme variant.
    pub light: bool,
    /// Override the current theme with high contrast.
    pub contrast: bool,
    /// Dark and light custom colour sets.
    pub custom: [[u32; 4]; 2],
    /// Colour vision palette key.
    pub vision: String,
    /// Use Shift+Enter to submit.
    pub shift_submits: bool,
    /// Increase the classification target size.
    pub large_tags: bool,
    /// Show available transcription confidence.
    pub confidence: bool,
    /// Disable optional animation.
    pub reduce_motion: bool,
    /// Playback skip back in seconds.
    pub backward: u16,
    /// Playback skip forward in seconds.
    pub forward: u16,
    /// Primary and alternate bindings in SHORTCUTS order.
    pub hotkeys: [[String; 2]; SHORTCUTS.len()],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: String::new(),
            theme: "Original Gold".into(),
            light: false,
            contrast: false,
            custom: DEFAULT_COLOURS,
            vision: String::new(),
            shift_submits: false,
            large_tags: false,
            confidence: false,
            reduce_motion: false,
            backward: 10,
            forward: 30,
            hotkeys: ["Space", "ArrowLeft", "ArrowRight", ""]
                .map(|key| [key.into(), String::new()]),
        }
    }
}

impl Preferences {
    /// Validate before storage and again when loading disposable browser data.
    pub fn valid(&self) -> bool {
        let mut used = std::collections::HashSet::new();
        matches!(
            self.language.as_str(),
            "" | "en" | "de" | "es" | "fr" | "ja" | "ko" | "zh-CN"
        ) && matches!(
            self.vision.as_str(),
            "" | "deuteranopia" | "tritanopia" | "protanopia" | "monochrome"
        ) && (1..=64).contains(&self.theme.len())
            && !self.theme.chars().any(char::is_control)
            && self.custom.iter().flatten().all(|&c| c <= 0xffffff)
            && (1..=300).contains(&self.backward)
            && (1..=300).contains(&self.forward)
            && self.hotkeys.iter().flatten().all(|k| {
                k.is_empty()
                    || ((matches!(k.as_str(), "Space" | "ArrowLeft" | "ArrowRight")
                        || (k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric()))
                        && used.insert(k.to_ascii_lowercase()))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_settings_reject_duplicates_and_invalid_payloads() {
        let mut p = Preferences::default();
        assert!(p.valid());
        p.hotkeys[1][1] = "Space".into();
        assert!(!p.valid());
        p.hotkeys[1][1] = "R".into();
        assert!(p.valid());
        p.custom[0][0] = 0x1000000;
        assert!(!p.valid());
        assert!(serde_json::from_str::<Preferences>(r#"{"admin":true}"#).is_err());
    }
}
