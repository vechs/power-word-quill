//! Account policy shared across browser and native hosts.
use serde_json::Value;

pub(super) const WORKSPACE_ONLY: &str = "00000000-0000-0000-0000-000000000000";

pub(super) fn initials(name: &str) -> String {
    let mut words = name
        .split('@')
        .next()
        .unwrap_or_default()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let Some(first) = words.next() else {
        return "?".into();
    };
    let letters: String = match words.next_back() {
        Some(last) => first.chars().take(1).chain(last.chars().take(1)).collect(),
        None => first.chars().take(2).collect(),
    };
    letters.to_uppercase()
}

/// Invite links are a single fixed destination. Never follow a user-supplied URL.
pub(super) fn invitation<'a>(input: &'a str, origin: &str) -> Option<&'a str> {
    let text = input.trim();
    let code = text
        .strip_prefix(&format!("{origin}/#invite="))
        .unwrap_or(text);
    (code.len() == 64
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
    .then_some(code)
}

pub(super) fn provider(id: &str) -> Option<&'static str> {
    match id {
        "google" => Some("Google"),
        "discord" => Some("Discord"),
        "facebook" => Some("Facebook"),
        "oidc" => Some("Single sign-on"),
        _ => None,
    }
}

pub(super) fn device_matches(device: &Value, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    let reference = device["id"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(8)
        .collect::<String>();
    reference.starts_with(query.trim_start_matches('#'))
        || (!query.starts_with('#')
            && device["label"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .contains(&query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn links_never_change_authority_or_redirect() {
        let code = "a".repeat(64);
        let origin = "https://synthetic.example";
        for raw in [&code, &format!("{origin}/#invite={code}")] {
            assert_eq!(invitation(raw, origin), Some(code.as_str()));
        }
        for raw in [
            format!("https://elsewhere.example/#invite={code}"),
            format!("{origin}/#invite={code}&next=evil"),
            code.to_uppercase(),
            code[1..].into(),
        ] {
            assert_eq!(invitation(&raw, origin), None);
        }
    }

    #[test]
    fn initials_and_devices_use_human_labels() {
        assert_eq!(initials("Robin North Lark"), "RL");
        assert_eq!(initials("élise@the.coast"), "ÉL");
        assert_eq!(initials(""), "?");
        let device = json!({"id":"abc012349876","label":"Harbour tablet"});
        for query in ["#ABC", "abc01234", "TaB"] {
            assert!(device_matches(&device, query));
        }
        for query in ["#tablet", "abc012349"] {
            assert!(!device_matches(&device, query));
        }
    }
}
