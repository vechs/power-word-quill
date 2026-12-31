//! Wire format for account-scoped preferences. This module also builds
//! inside the standalone server, without its depending on any UI or workspace.
use serde::{Deserialize, Serialize};

/// Paper, text, die and quill for dark and light custom palettes.
pub const DEFAULT_COLOURS: [[u32; 4]; 2] = [
    [0x17202b, 0xf2f3ff, 0x7de0cf, 0xeba5e8],
    [0xf7fafc, 0x202536, 0x006e68, 0x853881],
];

/// Append only. Each profile stores pairs of keys in this action order.
pub const SHORTCUTS: [&str; 19] = [
    "Play or pause",
    "Skip back",
    "Skip forward",
    "Session tools",
    "Find",
    "Review",
    "Sessions",
    "Notebook",
    "Knowledge",
    "Foundry",
    "Board",
    "Graph",
    "Timeline",
    "Preferences",
    "Speaker",
    "Actor",
    "Classify turn (then 1–6)",
    "Previous turn",
    "Next turn",
];

const DEFAULT_KEYS: [&str; SHORTCUTS.len()] = [
    "Space",
    "ArrowLeft",
    "ArrowRight",
    "H",
    "F",
    "Q",
    "1",
    "2",
    "3",
    "4",
    "B",
    "G",
    "T",
    "P",
    "S",
    "A",
    "C",
    "ArrowUp",
    "ArrowDown",
];

type Bindings = [[String; 2]; SHORTCUTS.len()];

fn read_hotkeys<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Bindings, D::Error> {
    let previous = Vec::<[String; 2]>::deserialize(d)?;
    if !matches!(previous.len(), 4 | 14) {
        return previous
            .try_into()
            .map_err(|_| serde::de::Error::custom("Unexpected shortcut count"));
    }
    // Never steal a user's binding for a newly introduced command.
    let mut keys = DEFAULT_KEYS.map(|key| [key.into(), String::new()]);
    for [primary, _] in &mut keys[previous.len()..] {
        if previous
            .iter()
            .flatten()
            .any(|k| k.eq_ignore_ascii_case(primary))
        {
            primary.clear();
        }
    }
    keys[..previous.len()].clone_from_slice(&previous);
    Ok(keys)
}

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
    #[serde(deserialize_with = "read_hotkeys")]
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
            hotkeys: DEFAULT_KEYS.map(|key| [key.into(), String::new()]),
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
                    || ((matches!(
                        k.as_str(),
                        "Space" | "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown"
                    ) || (k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric()))
                        && used.insert(k.to_ascii_lowercase()))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_profiles_keep_both_bindings_and_only_get_free_defaults() {
        let old = serde_json::json!([["Space", "f"], ["G", ""], ["", ""], ["", "1"]]);
        let p: Preferences =
            serde_json::from_value(serde_json::json!({"hotkeys": old})).expect("legacy");
        assert!(p.valid());
        assert_eq!(serde_json::json!(&p.hotkeys[..4]), old);
        for i in [4, 6, 11] {
            assert!(p.hotkeys[i][0].is_empty());
        }
        assert_eq!(p.hotkeys[13][0], "P");
        assert_eq!(
            serde_json::from_value::<Preferences>(serde_json::json!(p)).expect("current"),
            p
        );
        assert!(
            serde_json::from_value::<Preferences>(serde_json::json!({"hotkeys":vec![["",""];5]}))
                .is_err()
        );
    }

    #[test]
    fn existing_profiles_preserve_tools_and_custom_bindings() {
        let mut old = Preferences::default().hotkeys[..14].to_vec();
        old[3] = ["S".into(), "a".into()];
        old[4] = Default::default();
        let p: Preferences =
            serde_json::from_value(serde_json::json!({"hotkeys":old})).expect("legacy profile");
        assert!(p.valid());
        assert_eq!(p.hotkeys[..14], old);
        assert!(p.hotkeys[14][0].is_empty() && p.hotkeys[15][0].is_empty());
        assert_eq!(p.hotkeys[16][0], "C");
        assert_eq!(p.hotkeys[17][0], "ArrowUp");
    }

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
