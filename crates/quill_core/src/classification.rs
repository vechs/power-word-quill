//! Stable dialogue classifications shared by archives, the feed and the editor.
use serde_json::Value;

/// Wire codes in the fixed top-to-bottom order of the transcript controls.
pub const TAGS: [&str; 6] = ["ic", "ooc", "narration", "rules", "table", "unclassified"];

/// Fallback for untagged recordings made before classification was available.
pub fn unclassified() -> String {
    "unclassified".into()
}

/// Treat a missing classification as unclassified, including during group undo.
pub fn tag(record: &Value) -> &str {
    record["tag"]
        .as_str()
        .filter(|tag| TAGS.contains(tag))
        .unwrap_or("unclassified")
}

/// Verify an optional tag without accepting arbitrary UI labels or null patches.
pub fn valid(record: &Value) -> bool {
    record
        .get("tag")
        .is_none_or(|value| value.as_str().is_some_and(|s| TAGS.contains(&s)))
}

/// A local, user-requested draft. Never writes a classification on its own.
pub fn suggest(text: &str, actor: Option<&str>, gm: bool) -> &'static str {
    let words = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let phrase = format!(" {words} ");
    let mentions = |options: &[&str]| options.iter().any(|s| phrase.contains(s));
    if mentions(&[
        " out of character ",
        " ooc ",
        " my character ",
        " as a player ",
    ]) {
        "ooc"
    } else if mentions(&[" in character ", " ic "]) {
        "ic"
    } else if mentions(&[
        " rules ",
        " rulebook ",
        " saving throw ",
        " roll for ",
        " advantage ",
        " spell slot ",
        " armor class ",
        " armour class ",
        " hit points ",
        " skill check ",
    ]) {
        "rules"
    } else if mentions(&[
        " take a break ",
        " order pizza ",
        " microphone ",
        " muted ",
        " hear me ",
        " bathroom ",
        " snacks ",
        " next session ",
    ]) {
        "table"
    } else if actor.is_some_and(|a| !a.trim().is_empty() && !a.eq_ignore_ascii_case("GM")) {
        "ic"
    } else if gm || actor.is_some_and(|a| a.eq_ignore_ascii_case("GM")) {
        "narration"
    } else {
        "unclassified"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requests_use_explicit_cues_before_roles() {
        assert_eq!(
            suggest("Out-of-character: which door?", Some("Maple"), true),
            "ooc"
        );
        assert_eq!(suggest("Make a saving throw.", None, true), "rules");
        assert_eq!(suggest("I was muted", Some("Maple"), false), "table");
        assert_eq!(suggest("The door opens", None, true), "narration");
        assert_eq!(suggest("Come in", Some("Maple"), true), "ic");
        assert_eq!(suggest("Possibly", None, false), "unclassified");
    }
}
