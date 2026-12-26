//! Local bindings for reviewed roster labels. Provider IDs never enter the feed.
use crate::i18n::tr;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};
pub(crate) type Bindings = BTreeMap<String, Vec<String>>;

pub(crate) fn discord_id(id: &str) -> bool {
    (15..=20).contains(&id.len())
        && !id.starts_with('0')
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u64>().is_ok()
}

pub(crate) fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

pub(crate) fn guest(
    name: &str,
    members: &[String],
    bindings: Option<&Bindings>,
    ignored: &[String],
) -> bool {
    let empty = Bindings::new();
    let label = key(name);
    !label.is_empty()
        && !label.starts_with("discord:")
        && name.trim() == name
        && name.chars().count() <= 80
        && !name.chars().any(char::is_control)
        && !["you", "microphone", "discord speaker"].contains(&label.as_str())
        && !ignored.iter().any(|n| key(n) == label)
        && resolve(members, bindings.unwrap_or(&empty), None, name).is_none()
}

pub(crate) fn validate(members: &[String], bindings: &Bindings) -> io::Result<()> {
    let mut seen: BTreeSet<_> = members.iter().map(|s| key(s)).collect();
    for (speaker, aliases) in bindings {
        if !members.contains(speaker)
            || aliases.len() > 24
            || aliases.iter().any(|s| {
                s.is_empty()
                    || s.chars().count() > 100
                    || s.chars().any(char::is_control)
                    || key(s)
                        .strip_prefix("discord:")
                        .is_some_and(|id| !discord_id(id))
                    || !seen.insert(key(s))
            })
        {
            return Err(io::Error::other(tr(
                "Use unique aliases and a numeric Discord user ID.",
            )));
        }
    }
    Ok(())
}

/// For an explicitly selected roster only. Do not guess across aliases.
pub(crate) fn resolve<'a>(
    members: &'a [String],
    bindings: &Bindings,
    discord: Option<&str>,
    display: &str,
) -> Option<&'a str> {
    let lookup = |needle: &str| {
        let mut found = members.iter().filter(|member| {
            key(member) == needle
                || bindings
                    .get(*member)
                    .is_some_and(|v| v.iter().any(|s| key(s) == needle))
        });
        let name = found.next()?;
        found.next().is_none().then_some(name.as_str())
    };
    if let Some(id) = discord {
        if !discord_id(id) {
            return None;
        }
        if let Some(name) = lookup(&format!("discord:{id}")) {
            return Some(name);
        }
    }
    let alias = key(display);
    if alias.starts_with("discord:") {
        return None;
    }
    let name = lookup(&alias)?;
    // A familiar display name with a different known account requires review.
    if discord.is_some()
        && bindings
            .get(name)
            .is_some_and(|v| v.iter().any(|s| key(s).starts_with("discord:")))
    {
        return None;
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn id_precedes_alias_and_unknown_accounts_cannot_impersonate_known_users() -> io::Result<()> {
        let members = vec!["Robin".into(), "Fern".into()];
        let mut bindings: Bindings = [(
            "Robin".into(),
            vec!["Pine".into(), "discord:123456789012345678".into()],
        )]
        .into();
        validate(&members, &bindings)?;
        assert_eq!(
            resolve(&members, &bindings, Some("123456789012345678"), "Fern"),
            Some("Robin")
        );
        assert_eq!(resolve(&members, &bindings, None, " PINE "), Some("Robin"));
        assert_eq!(
            resolve(&members, &bindings, Some("123456789012345679"), "Pine"),
            None
        );
        assert_eq!(
            resolve(&members, &bindings, None, "discord:123456789012345678"),
            None
        );
        bindings.insert("Fern".into(), vec!["pine".into()]);
        assert!(validate(&members, &bindings).is_err());
        assert_eq!(resolve(&members, &bindings, None, "pine"), None);
        assert_eq!(resolve(&members, &Default::default(), None, "pine"), None);
        Ok(())
    }
}
