//! Device-local server destinations. Never store credentials or account identities here.
use super::{Kind, Location, locations, origin};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Saved address and optional friendly title. Migrated logins can have no timestamp.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedServer {
    /// Canonical server base including any path prefix.
    pub url: String,
    /// Label chosen on this device.
    pub name: String,
    /// An authenticated connection has succeeded at least once.
    pub connected: bool,
    /// Time of the last successful login in Unix milliseconds, when known.
    pub last_connected_ms: Option<u64>,
}

impl std::fmt::Debug for SavedServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SavedServer")
            .field("connected", &self.connected)
            .finish_non_exhaustive()
    }
}

/// Most recently connected first, with saved but unused addresses last.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Servers(Vec<SavedServer>);

fn preset(url: &str) -> Option<&'static Location> {
    locations()
        .iter()
        .find(|l| l.kind == Kind::Server && origin(&l.url).as_deref() == Some(url))
}

fn title(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(80)
        .collect()
}

impl Servers {
    /// Validate persisted URLs before displaying them or checking a release.
    pub fn validated(mut self) -> Self {
        let mut seen = std::collections::HashSet::new();
        self.0.retain_mut(|s| {
            let Some(url) = origin(&s.url) else {
                return false;
            };
            s.url = url;
            s.name = title(&s.name);
            seen.insert(s.url.clone())
        });
        self
    }

    /// Add a self-hosted destination without claiming authentication.
    pub fn save(&mut self, input: &str, name: &str) -> Option<String> {
        let url = origin(input)?;
        if preset(&url).is_some() {
            return None;
        }
        let name = title(name);
        if let Some(entry) = self.0.iter_mut().find(|s| s.url == url) {
            entry.name = name;
        } else {
            self.0.push(SavedServer {
                url: url.clone(),
                name,
                connected: false,
                last_connected_ms: None,
            });
        }
        Some(url)
    }

    /// Import an account saved before connection tracking. Never invent a date.
    pub fn restore(&mut self, input: &str) -> bool {
        let Some(url) = origin(input) else {
            return false;
        };
        if self.0.iter().any(|s| s.url == url && s.connected) {
            return false;
        }
        self.mark(url, None, None);
        true
    }

    /// Record only a successful login. Selecting an existing server preserves its name.
    pub fn connected(&mut self, input: &str, name: Option<&str>) {
        if let Some(url) = origin(input) {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|t| u64::try_from(t.as_millis()).ok());
            self.mark(url, name, now);
        }
    }

    fn mark(&mut self, url: String, name: Option<&str>, last_connected_ms: Option<u64>) {
        let old = self
            .0
            .iter()
            .position(|s| s.url == url)
            .map(|i| self.0.remove(i).name);
        let name = if preset(&url).is_some() {
            String::new()
        } else {
            name.map(title)
                .filter(|s| !s.is_empty())
                .or(old)
                .unwrap_or_default()
        };
        self.0.insert(
            0,
            SavedServer {
                url,
                name,
                connected: true,
                last_connected_ms,
            },
        );
    }

    /// Configured destinations cannot be removed from the picker.
    pub fn remove(&mut self, url: &str) -> bool {
        let before = self.0.len();
        if preset(url).is_none() {
            self.0.retain(|s| s.url != url);
        }
        self.0.len() != before
    }

    /// Saved entries below the built-in destinations and Self-hosted.
    pub fn custom(&self) -> impl Iterator<Item = &SavedServer> {
        self.0.iter().filter(|s| preset(&s.url).is_none())
    }

    /// Default to the last successful server, falling back to the first built-in.
    pub fn preferred(&self) -> Option<Location> {
        self.0
            .iter()
            .find(|s| s.connected)
            .map(SavedServer::location)
            .or_else(|| locations().first().cloned())
    }

    /// Forget connection history while retaining explicitly saved destinations.
    pub fn clear_history(&mut self, active: Option<&str>) {
        for entry in &mut self.0 {
            if Some(entry.url.as_str()) != active {
                entry.connected = false;
                entry.last_connected_ms = None;
            }
        }
    }

    /// Name the destination without obscuring the URL that receives credentials.
    pub fn label(&self, url: &str) -> String {
        self.0
            .iter()
            .find(|s| s.url == url)
            .map_or_else(|| url.to_owned(), |s| s.location().label())
    }

    /// Probe only dated connections. The updater checks the active address separately.
    pub fn previous(&self, active: Option<&str>) -> impl Iterator<Item = &String> {
        self.0
            .iter()
            .filter(move |s| s.last_connected_ms.is_some() && Some(s.url.as_str()) != active)
            .map(|s| &s.url)
    }
}

impl Location {
    /// Keep the address visible even if two destinations have the same title.
    pub fn label(&self) -> String {
        if self.name == self.url {
            self.url.clone()
        } else {
            format!("{} · {}", self.name, self.url)
        }
    }
}

impl SavedServer {
    /// Display the URL when the user supplied no title.
    pub fn location(&self) -> Location {
        preset(&self.url).cloned().unwrap_or_else(|| Location {
            url: self.url.clone(),
            name: if self.name.is_empty() {
                self.url.clone()
            } else {
                self.name.clone()
            },
            kind: Kind::Server,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_is_not_connected_and_only_success_changes_the_default() {
        let mut servers = Servers::default();
        let cloud = locations()
            .iter()
            .find(|l| l.kind == Kind::Server)
            .expect("preset");
        servers.connected(&cloud.url, Some("ignore"));
        assert!(!servers.remove(&cloud.url));
        assert_eq!(servers.custom().count(), 0);
        let a = "https://table.example/a";
        let b = "https://table.example/b";
        servers.save("https://TABLE.example/a/", " Home ");
        servers.save(b, "");
        assert_eq!(servers.preferred().as_ref(), Some(cloud));
        assert_eq!(servers.previous(None).count(), 1);
        servers.connected(a, Some("  "));
        assert_eq!(servers.label(a), format!("Home · {a}"));
        assert_eq!(servers.label(b), b);
        assert_eq!(servers.preferred().expect("saved").name, "Home");
        servers.connected(b, None);
        let saved = serde_json::to_vec(&servers).expect("encode");
        let mut previous = serde_json::from_slice::<Servers>(&saved)
            .expect("restore")
            .validated();
        assert_eq!(previous.preferred().expect("default").name, b);
        assert!(
            previous
                .custom()
                .all(|s| s.connected && s.last_connected_ms.is_some())
        );
        assert_eq!(previous.previous(Some(b)).count(), 2);
        assert!(previous.remove(b));
        assert_eq!(previous.preferred().expect("fallback").url, a);
        assert_eq!(previous.previous(None).count(), 2);
        previous.clear_history(Some(&cloud.url));
        assert_eq!(previous.custom().count(), 1);
        assert_eq!(previous.previous(None).count(), 1);
        assert!(previous.remove(a));
        assert_eq!(previous.preferred().as_ref(), Some(cloud));
    }
    #[test]
    fn older_accounts_have_no_invented_date_and_unsafe_destinations_are_excluded() {
        let mut list = Servers::default();
        assert!(list.restore("https://table.example/game"));
        assert!(!list.restore("https://table.example/game/"));
        assert_eq!(list.custom().next().expect("old").last_connected_ms, None);
        for url in [
            "https://user:pass@private.example",
            "https://host.example/?token=bad",
            "file:///tmp",
            "https://pwq.app/demo",
        ] {
            assert!(list.save(url, "a").is_none());
        }
        assert_eq!(list.previous(None).count(), 0);
        list.connected("https://table.example/game", None);
        assert_eq!(list.previous(None).count(), 1);
    }
}
