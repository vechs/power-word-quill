//! Local bindings for reviewed roster labels. Provider IDs never enter the feed.
use crate::{i18n::tr, store::Settings};
use quill_core::campaigns::Campaign;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
};
pub(crate) type Bindings = BTreeMap<String, Vec<String>>;

pub(crate) const MAX_BINDINGS: usize = 16;

impl Settings {
    /// Backfill legacy profiles once. An explicit edit uses the draft's original
    /// row identity instead, so removing a name and adding it again is safe.
    pub(crate) fn ensure_speaker_ids(&mut self, c: &Campaign) -> bool {
        if !self.speaker_bindings.contains_key(&c.id) && !self.speaker_ids.contains_key(&c.id) {
            return false;
        }
        let ids = self.speaker_ids.entry(c.id).or_default();
        let mut changed = false;
        ids.retain(|name, _| {
            let keep = c.channel_members.contains(name);
            changed |= !keep;
            keep
        });
        for name in &c.channel_members {
            if !ids.contains_key(name) {
                ids.insert(name.clone(), uuid::Uuid::new_v4());
                changed = true;
            }
        }
        changed
    }
}

// Craig imports and existing settings may contain older snowflakes. Keep
// validating those separately from the editor's narrower auto-detection.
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
        if !members.contains(speaker) {
            return Err(io::Error::other(tr(
                "Enter a unique name for each speaker.",
            )));
        }
        validate_aliases(aliases, &mut seen)?;
    }
    Ok(())
}

pub(crate) fn validate_aliases(aliases: &[String], seen: &mut BTreeSet<String>) -> io::Result<()> {
    if aliases.len() > MAX_BINDINGS {
        return Err(io::Error::other(tr(
            "Use up to 16 aliases or Discord IDs per speaker.",
        )));
    }
    if aliases.iter().any(|s| {
        let value = key(s);
        value.is_empty()
            || s.chars().count() > 100
            || s.chars().any(char::is_control)
            || value
                .strip_prefix("discord:")
                .is_some_and(|id| !discord_id(id))
            || !seen.insert(value)
    }) {
        return Err(io::Error::other(tr(
            "Use unique aliases and a numeric Discord user ID.",
        )));
    }
    Ok(())
}

/// Existing bindings are editable only from the campaign editor. An import may
/// add an unclaimed account to a member who has no Discord account yet.
pub(crate) fn unbound(
    campaign: &Campaign,
    settings: &Settings,
    speaker: &str,
    display: &str,
    id: &str,
) -> bool {
    let members = &campaign.channel_members;
    let account = format!("discord:{id}");
    if !discord_id(id)
        || display.trim().is_empty()
        || key(display).starts_with("discord:")
        || !members.iter().any(|n| n == speaker)
        || members.iter().any(|n| key(n) == account)
        || settings.ignored.iter().any(|s| {
            [speaker, display, &account]
                .iter()
                .any(|n| key(n) == key(s))
        })
    {
        return false;
    }
    let empty = Bindings::new();
    let bindings = settings
        .speaker_bindings
        .get(&campaign.id)
        .unwrap_or(&empty);
    !bindings.get(speaker).is_some_and(|names| {
        names.len() >= MAX_BINDINGS || names.iter().any(|name| key(name).starts_with("discord:"))
    }) && !bindings.values().flatten().any(|name| key(name) == account)
        && resolve(members, bindings, None, display).is_none_or(|owner| owner == speaker)
}

/// Do not carry the worker's audio overrides or a stale settings snapshot back
/// into preferences after an import.
pub(crate) struct Reviewed {
    root: PathBuf,
    campaign: Campaign,
    ignored: Vec<String>,
    before: Option<Bindings>,
    after: Bindings,
}

impl Reviewed {
    pub(crate) fn prepare(
        campaign: &Campaign,
        settings: &Settings,
        additions: Vec<(String, String)>,
    ) -> io::Result<Option<Self>> {
        if additions.is_empty() {
            return Ok(None);
        }
        let before = settings.speaker_bindings.get(&campaign.id).cloned();
        let mut after = before.clone().unwrap_or_default();
        for (speaker, id) in additions {
            let aliases = after.entry(speaker).or_default();
            if aliases.iter().any(|a| key(a).starts_with("discord:")) {
                return Err(io::Error::other(tr(
                    "Use unique aliases and a numeric Discord user ID.",
                )));
            }
            aliases.push(format!("discord:{id}"));
        }
        validate(&campaign.channel_members, &after)?;
        Ok(Some(Self {
            root: settings.root.clone(),
            campaign: campaign.clone(),
            ignored: settings.ignored.clone(),
            before,
            after,
        }))
    }

    pub(crate) fn updated(
        self,
        current: Option<&Campaign>,
        settings: &Settings,
    ) -> Option<Settings> {
        if current != Some(&self.campaign)
            || self.root != settings.root
            || self.ignored != settings.ignored
            || self.before.as_ref() != settings.speaker_bindings.get(&self.campaign.id)
        {
            return None;
        }
        let mut next = settings.clone();
        next.speaker_bindings.insert(self.campaign.id, self.after);
        next.ensure_speaker_ids(&self.campaign);
        Some(next)
    }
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
            (!needle.starts_with("discord:") && key(member) == needle)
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
    fn multiple_ids_and_numeric_aliases_keep_separate_namespaces() -> io::Result<()> {
        let members = vec!["Robin".into(), "Fern".into()];
        let mut bindings: Bindings = [
            (
                "Robin".into(),
                vec![
                    "discord:12345678901234567".into(),
                    "discord:1234567890123456789".into(),
                ],
            ),
            (
                "Fern".into(),
                vec!["12345678901234567".into(), "Fern, the Wise".into()],
            ),
        ]
        .into();
        validate(&members, &bindings)?;
        for id in ["12345678901234567", "1234567890123456789"] {
            assert_eq!(
                resolve(&members, &bindings, Some(id), "Fern"),
                Some("Robin")
            );
        }
        assert_eq!(
            resolve(&members, &bindings, None, "12345678901234567"),
            Some("Fern")
        );
        assert_eq!(
            resolve(&members, &bindings, None, "Fern, the Wise"),
            Some("Fern")
        );
        bindings.insert(
            "Robin".into(),
            (0..MAX_BINDINGS).map(|i| format!("Alias {i}")).collect(),
        );
        validate(&members, &bindings)?;
        bindings
            .get_mut("Robin")
            .expect("existing member")
            .push("one too many".into());
        assert!(validate(&members, &bindings).is_err());
        Ok(())
    }

    #[test]
    fn account_choices_are_local_additive_and_require_the_current_campaign() -> io::Result<()> {
        let campaign = Campaign {
            id: uuid::Uuid::new_v4(),
            name: "Bay".into(),
            server_name: "Table".into(),
            channel_members: vec!["Robin".into(), "Fern".into()],
            gm: None,
            default_actors: Default::default(),
            character_levels: Default::default(),
        };
        let id = "123456789012345678";
        let mut settings = Settings::default();
        settings
            .speaker_bindings
            .insert(campaign.id, [("Robin".into(), vec!["Pine".into()])].into());
        assert!(unbound(&campaign, &settings, "Robin", "Pine", id));
        assert!(!unbound(&campaign, &settings, "Fern", "Pine", id));
        assert!(!unbound(&campaign, &settings, "Visitor", "Pine", id));
        assert!(!unbound(
            &campaign,
            &settings,
            "Robin",
            "Pine",
            "0123456789123456"
        ));
        assert!(Reviewed::prepare(&campaign, &settings, Vec::new())?.is_none());
        assert!(
            Reviewed::prepare(
                &campaign,
                &settings,
                vec![("Robin".into(), id.into()), ("Fern".into(), id.into())]
            )
            .is_err()
        );
        let pending = || {
            Reviewed::prepare(&campaign, &settings, vec![("Robin".into(), id.into())])
                .expect("valid assignment")
                .expect("checked box")
        };
        let mut next = settings.clone();
        next.light_mode = !settings.light_mode;
        let saved = pending()
            .updated(Some(&campaign), &next)
            .expect("same roster");
        assert_eq!(saved.light_mode, next.light_mode);
        assert_eq!(
            saved.speaker_bindings[&campaign.id]["Robin"],
            ["Pine", "discord:123456789012345678"]
        );
        assert_eq!(settings.speaker_bindings[&campaign.id]["Robin"], ["Pine"]);
        assert!(!unbound(&campaign, &saved, "Fern", "Other", id));
        assert!(!unbound(
            &campaign,
            &saved,
            "Robin",
            "Other",
            "123456789012345679"
        ));
        assert!(pending().updated(Some(&campaign), &saved).is_none());
        assert!(pending().updated(None, &settings).is_none());
        let mut renamed = campaign.clone();
        renamed.channel_members.clear();
        assert!(pending().updated(Some(&renamed), &settings).is_none());
        next.ignored.push("PINE".into());
        assert!(!unbound(&campaign, &next, "Robin", "Pine", id));
        assert!(pending().updated(Some(&campaign), &next).is_none());
        Ok(())
    }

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
