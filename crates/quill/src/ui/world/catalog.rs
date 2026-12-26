//! The world index is a hint. Reads, links, copies and publication always go
//! back through the paired Foundry browser, where permission checks live.

use super::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    #[default]
    Journal,
    Actor,
    Item,
    Scene,
    #[serde(skip)]
    Events,
}

impl Kind {
    pub(super) const TABS: [Self; 5] = [
        Self::Journal,
        Self::Actor,
        Self::Item,
        Self::Scene,
        Self::Events,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Journal => tr("Journals"),
            Self::Actor => tr("Actors"),
            Self::Item => tr("Items"),
            Self::Scene => tr("Scenes"),
            Self::Events => tr("Events"),
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Journal => "note.svg",
            Self::Actor => "group-add.svg",
            Self::Item => "bookmark.svg",
            Self::Scene => "pin.svg",
            Self::Events => "history.svg",
        }
    }

    pub(super) fn destination(self) -> Option<&'static str> {
        match self {
            Self::Journal => Some("Notebook"),
            Self::Actor => Some("Cast"),
            Self::Item => Some("Knowledge"),
            Self::Scene | Self::Events => None,
        }
    }
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Access {
    Observer,
    Owner,
}

#[derive(Deserialize)]
pub(super) struct Player {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
pub(super) struct Pin {
    pub uuid: String,
    pub x: f32,
    pub y: f32,
}

/// Only enhanced page descriptions are projected. There is no general-purpose
/// field for module data, user notes, or custom HTML in the protocol.
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum JournalType {
    JournalEntry,
    Person,
    Place,
    Poi,
    Organization,
    Quest,
    Event,
}
impl JournalType {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::JournalEntry => tr("Enhanced journal"),
            Self::Person => tr("Person"),
            Self::Place => tr("Place"),
            Self::Poi => tr("Point of interest"),
            Self::Organization => tr("Organisation"),
            Self::Quest => tr("Quest"),
            Self::Event => tr("Event"),
        }
    }
}
#[derive(Deserialize, PartialEq)]
pub(super) struct Document {
    pub uuid: String,
    pub kind: Kind,
    pub subtype: Option<JournalType>,
    pub name: String,
    pub parent: String,
    pub access: Access,
    pub revision: String,
    pub links: Vec<String>,
    pub managed: bool,
    #[serde(default)]
    pub audience: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct Page {
    #[serde(flatten)]
    pub doc: Document,
    pub text: String,
    pub secret: String,
    #[serde(default)]
    pub blocks: Vec<super::rich::Block>,
    #[serde(default)]
    pub details: Vec<super::rich::Detail>,
    #[serde(skip)]
    pub reader: super::rich::Reader,
    #[serde(default)]
    pub pins: Vec<Pin>,
}

#[derive(Deserialize)]
pub(super) struct Catalog {
    pub world: String,
    pub user: String,
    pub name: String,
    pub gm: bool,
    pub players: Vec<Player>,
    pub docs: Vec<Document>,
    pub truncated: bool,
    // Sorted positions avoid scanning the directory for every pin or inline link.
    #[serde(skip)]
    by_uuid: Vec<usize>,
}

fn opaque(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.contains(char::is_control)
}

impl Catalog {
    pub(super) fn validate(&mut self) -> bool {
        let mut users = BTreeSet::new();
        self.by_uuid.clear();
        if !opaque(&self.world)
            || !opaque(&self.user)
            || self.players.len() > 256
            || self.docs.len() > 10_000
            || (!self.gm && !self.players.is_empty())
            || !self
                .players
                .iter()
                .all(|p| opaque(&p.id) && p.id != "*" && users.insert(&p.id))
            || !self.docs.iter().all(|d| {
                opaque(&d.uuid)
                    && (d.subtype.is_none()
                        || (d.kind == Kind::Journal && !d.managed && d.audience.is_empty()))
                    && (!d.managed || (d.kind == Kind::Journal && opaque(&d.revision)))
                    && (d.audience.is_empty() || self.gm && d.managed)
            })
        {
            return false;
        }
        self.docs
            .sort_by_cached_key(|d| (d.kind, d.parent.to_lowercase(), d.name.to_lowercase()));
        self.by_uuid.extend(0..self.docs.len());
        self.by_uuid.sort_unstable_by_key(|&i| &self.docs[i].uuid);
        if self
            .by_uuid
            .windows(2)
            .any(|pair| self.docs[pair[0]].uuid == self.docs[pair[1]].uuid)
        {
            self.by_uuid.clear();
            return false;
        }
        true
    }

    pub(super) fn get(&self, id: &str) -> Option<&Document> {
        let position = self
            .by_uuid
            .binary_search_by_key(&id, |&i| self.docs[i].uuid.as_str())
            .ok()?;
        self.docs.get(self.by_uuid[position])
    }

    pub(super) fn matches(&self, id: &str, page: &Page) -> bool {
        let Some(listed) = self.get(id) else {
            return false;
        };
        let doc = &page.doc;
        // Gameplay can bump modifiedTime without changing the directory. Trust
        // a fresh read-only revision only when the entire projection matches.
        let same = listed == doc
            || (doc.kind != Kind::Journal
                && !doc.managed
                && !listed.managed
                && doc.revision.len() == 64
                && doc.revision.bytes().all(|b| b.is_ascii_hexdigit())
                && doc.uuid == listed.uuid
                && doc.kind == listed.kind
                && doc.subtype == listed.subtype
                && doc.name == listed.name
                && doc.parent == listed.parent
                && doc.access == listed.access
                && doc.links == listed.links
                && doc.audience == listed.audience);
        same && ((self.gm && doc.kind == Kind::Journal && doc.subtype.is_none())
            || page.secret.is_empty())
            && page.pins.iter().all(|pin| {
                page.doc.kind == Kind::Scene
                    && (0.0..=1.0).contains(&pin.x)
                    && (0.0..=1.0).contains(&pin.y)
                    && page.doc.links.contains(&pin.uuid)
            })
    }

    pub(super) fn valid_audience(&self, audience: &BTreeSet<String>) -> bool {
        self.gm
            && (audience.len() == 1 && audience.contains("*")
                || audience
                    .iter()
                    .all(|id| self.players.iter().any(|p| p.id == *id)))
    }
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub(super) struct Published {
    pub uuid: String,
    pub revision: String,
}

// No names, bodies, images or ownership are persisted. Rotating credentials,
// changing users or changing worlds resolves to an independent file.
#[derive(Deserialize, Serialize, Clone, Default)]
pub(super) struct Links {
    pub saved: BTreeSet<String>,
    pub published: BTreeMap<String, Published>,
}

pub(super) struct LinkFile {
    path: PathBuf,
    key: String,
    pub links: Links,
}

impl LinkFile {
    pub(super) fn load(folder: &Path, scope: &str, catalog: &Catalog) -> StorageResult<Self> {
        let path = folder.join(".foundry-links.json");
        if folder.is_symlink() || path.is_symlink() {
            return Err(io::Error::other("Unsafe Foundry link path").into());
        }
        let key = json!([scope, catalog.world, catalog.user]).to_string();
        let maps: BTreeMap<String, Links> = store::read(&path)?.unwrap_or_default();
        Ok(Self {
            path,
            links: maps.get(&key).cloned().unwrap_or_default(),
            key,
        })
    }

    pub(super) fn change(&mut self, update: impl FnOnce(&mut Links)) -> StorageResult<()> {
        if self.path.is_symlink()
            || self
                .path
                .parent()
                .is_none_or(|p| p.is_symlink() || !p.is_dir())
        {
            return Err(io::Error::other("Unsafe Foundry link path").into());
        }
        let mut maps: BTreeMap<String, Links> = store::read(&self.path)?.unwrap_or_default();
        let links = maps.entry(self.key.clone()).or_default();
        update(links);
        store::write(&self.path, &maps)?;
        self.links = maps.remove(&self.key).unwrap_or_default();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> serde_json::Value {
        json!({"uuid":"JournalEntry.log.JournalEntryPage.intro","name":"First page","parent":"Log",
               "access":"observer","managed":false,"kind":"journal","links":[],"revision":"f".repeat(64)})
    }

    fn listed() -> Catalog {
        let Response::List(catalog) = serde_json::from_value(json!({
            "op":"list","world":"world","user":"player","name":"Alex","gm":false,
            "players":[],"docs":[doc()],"truncated":false
        }))
        .expect("library response") else {
            panic!("missing catalog")
        };
        catalog
    }

    #[test]
    fn enhanced_journals_are_read_only_and_never_carry_secrets() -> StorageResult<()> {
        let mut catalog = listed();
        catalog.gm = true;
        assert!(catalog.validate());
        for kind in [
            "journalentry",
            "person",
            "place",
            "poi",
            "organization",
            "quest",
            "event",
        ] {
            let mut data = doc();
            data["subtype"] = json!(kind);
            data["text"] = json!("The local lighthouse");
            data["secret"] = json!("");
            let mut page: Page = serde_json::from_value(data)?;
            catalog.docs[0].subtype = page.doc.subtype;
            assert!(catalog.validate());
            assert!(catalog.matches(&page.doc.uuid, &page));
            page.secret = "Private".to_owned();
            assert!(!catalog.matches(&page.doc.uuid, &page));
        }
        catalog.docs[0].managed = true;
        assert!(!catalog.validate());
        let mut missing = doc();
        missing["subtype"] = json!("unknown-page");
        assert!(serde_json::from_value::<Document>(missing).is_err());
        Ok(())
    }

    #[test]
    fn lookup_tracks_sorted_documents_and_rejects_ambiguous_ids() -> StorageResult<()> {
        let mut catalog = listed();
        for (name, uuid) in [("Zephyr", "Item.a"), ("Bell", "Item.z")] {
            let mut data = doc();
            data["uuid"] = json!(uuid);
            data["kind"] = json!("item");
            data["name"] = json!(name);
            catalog.docs.push(serde_json::from_value(data)?);
        }
        assert!(catalog.validate());
        assert_eq!(
            catalog.get("Item.a").map(|d| d.name.as_str()),
            Some("Zephyr")
        );
        assert_eq!(catalog.get("Item.z").map(|d| d.name.as_str()), Some("Bell"));
        catalog.docs.push(serde_json::from_value(doc())?);
        assert!(!catalog.validate());
        assert!(catalog.get("Item.a").is_none());
        Ok(())
    }

    #[test]
    fn read_only_gameplay_updates_still_require_the_same_access_and_links() -> StorageResult<()> {
        for (kind, uuid) in [
            ("actor", "Actor.guard"),
            ("scene", "Scene.dock"),
            ("item", "Item.key"),
        ] {
            let mut data = doc();
            data["kind"] = json!(kind);
            data["uuid"] = json!(uuid);
            let mut catalog = listed();
            catalog.docs[0] = serde_json::from_value(data.clone())?;
            assert!(catalog.validate());
            data["text"] = json!("");
            data["secret"] = json!("");
            data["revision"] = json!("a".repeat(64));
            let page: Page = serde_json::from_value(data.clone())?;
            assert!(catalog.matches(uuid, &page));
            for (key, value) in [
                ("revision", json!("")),
                ("access", json!("owner")),
                ("name", json!("Different")),
                ("links", json!(["Item.extra"])),
                ("parent", json!("Other")),
                ("secret", json!("Hidden")),
            ] {
                let mut changed = data.clone();
                changed[key] = value;
                assert!(!catalog.matches(uuid, &serde_json::from_value(changed)?));
            }
        }
        Ok(())
    }

    #[test]
    fn foundry_library_checks_revision_secrets_and_publication_audiences() -> StorageResult<()> {
        let mut catalog = listed();
        assert!(catalog.validate());
        let mut message = doc();
        message["text"] = json!("Public content");
        message["secret"] = json!("");
        let mut page: Page = serde_json::from_value(message)?;
        let id = &catalog.docs[0].uuid;
        assert!(catalog.matches(id, &page));
        assert!(!catalog.matches("Item.other", &page));
        page.doc.revision.clear();
        assert!(!catalog.matches(id, &page));
        page.doc.revision.clone_from(&catalog.docs[0].revision);
        page.secret = "Hidden content".into();
        assert!(!catalog.matches(id, &page));
        assert!(!catalog.valid_audience(&BTreeSet::new()));
        catalog.players.push(Player {
            id: "a".into(),
            name: "Alex".into(),
        });
        assert!(!catalog.validate());
        catalog.gm = true;
        assert!(catalog.validate());
        assert!(catalog.valid_audience(&BTreeSet::new()));
        assert!(catalog.valid_audience(&BTreeSet::from(["*".into()])));
        assert!(catalog.valid_audience(&BTreeSet::from(["a".into()])));
        assert!(!catalog.valid_audience(&BTreeSet::from(["a".into(), "*".into()])));
        assert!(!catalog.valid_audience(&BTreeSet::from(["unknown".into()])));
        Ok(())
    }

    #[test]
    fn foundry_link_storage_is_private_to_registration_world_and_user() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let mut catalog = listed();
        let mut file = LinkFile::load(temp.path(), "registration", &catalog)?;
        file.change(|links| {
            links.saved.insert(catalog.docs[0].uuid.clone());
        })?;
        let bytes = std::fs::read_to_string(&file.path)?;
        assert!(!bytes.contains("First page"));
        assert!(!bytes.contains("Alex"));
        assert!(
            LinkFile::load(temp.path(), "registration", &catalog)?
                .links
                .saved
                .contains(&catalog.docs[0].uuid)
        );
        assert!(
            LinkFile::load(temp.path(), "other", &catalog)?
                .links
                .saved
                .is_empty()
        );
        catalog.user = "someone".into();
        assert!(
            LinkFile::load(temp.path(), "registration", &catalog)?
                .links
                .saved
                .is_empty()
        );
        catalog.user = "player".into();
        catalog.world = "elsewhere".into();
        assert!(
            LinkFile::load(temp.path(), "registration", &catalog)?
                .links
                .saved
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn foundry_invalidation_drops_visible_data_and_inflight_authority() {
        let mut world = World {
            catalog: Some(listed()),
            pending: Some(Pending::Read("old".into(), Intent::Copy)),
            ..Default::default()
        };
        world.reveal = true;
        world.refresh();
        assert!(world.catalog.is_none());
        assert!(world.refresh);
        assert!(!world.reveal);
        world.disconnect(None);
        assert!(world.pending.is_none());
        assert!(!world.refresh);
    }
}
