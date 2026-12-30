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
    Packs,
    #[serde(skip)]
    Events,
}

impl Kind {
    pub(super) const TABS: [Self; 6] = [
        Self::Journal,
        Self::Actor,
        Self::Item,
        Self::Scene,
        Self::Packs,
        Self::Events,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Journal => tr("Journals"),
            Self::Actor => tr("Actors"),
            Self::Item => tr("Items"),
            Self::Scene => tr("Scenes"),
            Self::Packs => tr("Compendiums"),
            Self::Events => tr("Events"),
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Journal => "note.svg",
            Self::Actor => "group-add.svg",
            Self::Item => "sword.svg",
            Self::Scene => "pin.svg",
            Self::Packs => "folder.svg",
            Self::Events => "history.svg",
        }
    }

    pub(super) fn destination(self) -> Option<&'static str> {
        match self {
            Self::Journal => Some("Notebook"),
            Self::Actor => Some("Cast"),
            Self::Item => Some("Knowledge"),
            Self::Scene | Self::Packs | Self::Events => None,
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
#[serde(deny_unknown_fields)]
pub(super) struct SceneLevel {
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
    #[serde(default)]
    pub category: String,
    pub name: String,
    pub parent: String,
    pub access: Access,
    pub revision: String,
    pub links: Vec<String>,
    pub managed: bool,
    #[serde(default)]
    pub audience: Vec<String>,
}

impl Document {
    pub(super) fn item_owner(&self) -> Option<&str> {
        if self.tab() != Kind::Item {
            return None;
        }
        let (owner, _) = self.uuid.split_once(".Item.")?;
        owner.starts_with("Actor.").then_some(owner)
    }

    pub(super) fn group_key(&self) -> &str {
        if self.tab() == Kind::Journal
            && let Some(id) = quill_design::vtt::Provider::Foundry.book(&self.uuid)
        {
            return id;
        }
        self.item_owner().unwrap_or(&self.parent)
    }

    pub(super) fn tab(&self) -> Kind {
        if self.uuid.starts_with("Compendium.") {
            Kind::Packs
        } else {
            self.kind
        }
    }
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
    #[serde(skip)]
    pub backlink_offset: usize,
    #[serde(skip)]
    pub private_copies: Option<library::Copies>,
    #[serde(default)]
    pub pages: Vec<usize>,
    pub page: Option<usize>,
    #[serde(rename = "pageCount")]
    pub page_count: Option<usize>,
    #[serde(rename = "pageName")]
    pub page_name: Option<String>,
    pub map: Option<String>,
    #[serde(default)]
    pub levels: Vec<SceneLevel>,
    pub level: Option<String>,
    #[serde(skip)]
    pub image: Option<(std::sync::Arc<gpui::Image>, f32)>,
}

#[derive(Deserialize)]
pub(super) struct Delta {
    pub base: u64,
    pub seq: u64,
    pub upsert: Vec<Document>,
    pub remove: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct Pack {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

#[derive(Deserialize)]
pub(super) struct PackIndex {
    #[serde(skip)]
    by_uuid: Vec<usize>,
    pub pack: String,
    pub docs: Vec<Document>,
    pub truncated: bool,
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub cursor: String,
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
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub cursor: String,
    #[serde(default)]
    pub seq: Option<u64>,
    #[serde(default)]
    pub packs: Vec<Pack>,
    #[serde(skip)]
    pub index: Option<PackIndex>,
    #[serde(default)]
    pub snapshots: bool,
    #[serde(default, rename = "autoSync")]
    pub auto_sync: bool,
    #[serde(default)]
    pub offline: bool,
    pub expires: Option<i64>,
    #[serde(skip)]
    books: quill_design::vtt::Books,
    // Exact live document positions only. Never join by display name or
    // retain a second copy of permission-sensitive labels and identifiers.
    #[serde(skip)]
    backlinks: BTreeMap<usize, Vec<usize>>,
    // Sorted positions avoid scanning the directory for every pin or inline link.
    #[serde(skip)]
    by_uuid: Vec<usize>,
}

fn opaque(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.contains(char::is_control)
}

impl Page {
    pub(super) fn valid_slice(&self, expected: Option<usize>) -> bool {
        match (self.page, self.page_count, self.page_name.as_deref()) {
            (None, None, None) => expected.is_none(),
            (Some(n), Some(count), Some(name)) => {
                self.doc.kind == Kind::Journal
                    && self.doc.uuid.starts_with("Compendium.")
                    && self.pages.is_empty()
                    && n == expected.unwrap_or(1)
                    && (1..=10_000).contains(&count)
                    && (1..=count).contains(&n)
                    && !name.trim().is_empty()
                    && name.chars().count() <= 160
                    && !name.chars().any(char::is_control)
            }
            _ => false,
        }
    }
}

impl Catalog {
    pub(super) fn has_packs(&self) -> bool {
        !self.packs.is_empty()
            || self.offline && self.docs.iter().any(|d| d.uuid.starts_with("Compendium."))
    }

    fn valid_world_row(&self, d: &Document) -> bool {
        if !d.category.is_empty()
            && (d.tab() != Kind::Journal
                || self.offline
                || d.category.chars().count() > 160
                || d.category.contains(char::is_control))
        {
            return false;
        }
        if let Some(path) = d.uuid.strip_prefix("Compendium.") {
            // A saved pack entry is a single inert document, never an
            // authorisation to open the live index or follow its links.
            let mut parts = path.split('.');
            return self.offline
                && opaque(&d.uuid)
                && parts.next().is_some_and(opaque)
                && parts.next().is_some_and(opaque)
                && matches!(
                    (parts.next(), d.kind),
                    (Some("JournalEntry"), Kind::Journal)
                        | (Some("Actor"), Kind::Actor)
                        | (Some("Item"), Kind::Item)
                )
                && parts.next().is_some_and(opaque)
                && parts.next().is_none()
                && d.subtype.is_none();
        }
        opaque(&d.uuid)
            && (d.subtype.is_none()
                || (d.kind == Kind::Journal && !d.managed && d.audience.is_empty()))
            && (!d.managed || (d.kind == Kind::Journal && opaque(&d.revision)))
            && (d.audience.is_empty() || self.gm && d.managed)
    }

    pub(super) fn validate(&mut self) -> bool {
        let mut users = BTreeSet::new();
        let mut ids = BTreeSet::new();
        if self.packs.len() > 512
            || self.auto_sync && (!self.snapshots || self.seq.is_none() || self.offline)
            || self.seq == Some(0)
            || (!self.packs.is_empty() && self.seq.is_none())
            || self
                .packs
                .iter()
                .any(|p| !opaque(&p.id) || !ids.insert(&p.id) || p.kind == Kind::Scene)
            || (self.offline
                && (!self.snapshots
                    || self.gm
                    || self.seq.is_some()
                    || self.expires.is_none()
                    || self.docs.iter().any(|doc| {
                        doc.managed
                            || doc.kind == Kind::Scene
                            || !doc.links.is_empty()
                            || !doc.audience.is_empty()
                            || doc.access != Access::Observer
                    })))
        {
            return false;
        }
        self.by_uuid.clear();
        self.backlinks.clear();
        if !opaque(&self.world)
            || !opaque(&self.user)
            || self.players.len() > 256
            || self.docs.len() > 10_000
            || (!self.gm && !self.players.is_empty())
            || !self
                .players
                .iter()
                .all(|p| opaque(&p.id) && p.id != "*" && users.insert(&p.id))
            || !self.docs.iter().all(|d| self.valid_world_row(d))
        {
            return false;
        }
        self.docs.sort_by_cached_key(|d| {
            // Stable sort preserves Foundry page order inside a book.
            // Distinct books and inventories can have identical names.
            let (group, name) = if d.tab() == Kind::Journal {
                (Some(d.group_key().to_owned()), String::new())
            } else {
                (d.item_owner().map(str::to_owned), d.name.to_lowercase())
            };
            (d.tab(), d.parent.to_lowercase(), group, name)
        });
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
        self.books = quill_design::vtt::Books::index(
            quill_design::vtt::Provider::Foundry,
            self.docs
                .iter()
                .enumerate()
                .filter(|(_, d)| d.tab() == Kind::Journal)
                .map(|(i, d)| (i, d.uuid.as_str())),
        );
        self.index_backlinks();
        true
    }

    pub(super) fn book_page(&self, id: &str) -> Option<quill_design::vtt::Page> {
        self.books.page(self.world_position(id)?)
    }

    fn world_position(&self, id: &str) -> Option<usize> {
        let position = self
            .by_uuid
            .binary_search_by_key(&id, |&i| self.docs[i].uuid.as_str())
            .ok()?;
        Some(self.by_uuid[position])
    }

    fn index_backlinks(&mut self) {
        self.backlinks.clear();
        if self.offline {
            return;
        }
        for (source, row) in self.docs.iter().enumerate() {
            for id in &row.links {
                let Some(destination) = self.world_position(id) else {
                    continue;
                };
                let target = &self.docs[destination];
                let valid = match (row.kind, target.kind) {
                    (Kind::Scene, Kind::Journal) => true,
                    (Kind::Actor, Kind::Item) => id
                        .split_once(".Item.")
                        .is_some_and(|(owner, _)| owner == row.uuid),
                    _ => false,
                };
                if valid {
                    let incoming = self.backlinks.entry(destination).or_default();
                    if incoming.last() != Some(&source) {
                        incoming.push(source);
                    }
                }
            }
        }
    }

    pub(super) fn backlinks(
        &self,
        id: &str,
    ) -> impl ExactSizeIterator<Item = &Document> + DoubleEndedIterator {
        self.world_position(id)
            .and_then(|position| self.backlinks.get(&position))
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|&i| &self.docs[i])
    }

    // Search only the current directory and the one already validated,
    // explicitly loaded pack index. Offline snapshots have their own rows.
    pub(super) fn search_rows(&self) -> impl Iterator<Item = &Document> {
        self.docs.iter().chain(
            self.index
                .iter()
                .filter(|_| !self.offline)
                .flat_map(|pack| pack.docs.iter()),
        )
    }

    pub(super) fn get(&self, id: &str) -> Option<&Document> {
        if !self.offline && id.starts_with("Compendium.") {
            let index = self.index.as_ref()?;
            let position = index
                .by_uuid
                .binary_search_by_key(&id, |&i| index.docs[i].uuid.as_str())
                .ok()?;
            return index.docs.get(index.by_uuid[position]);
        }
        self.docs.get(self.world_position(id)?)
    }

    pub(super) fn install(&mut self, mut index: PackIndex) -> bool {
        let Some(pack) = self.packs.iter().find(|p| p.id == index.pack) else {
            return false;
        };
        let prefix = format!("Compendium.{}.", pack.id);
        let mut ids = BTreeSet::new();
        if index.docs.len() > 10_000
            || index.docs.iter().any(|doc| {
                !doc.uuid.starts_with(&prefix)
                    || !ids.insert(&doc.uuid)
                    || doc.kind != pack.kind
                    || !doc.category.is_empty()
                    || doc.managed
                    || !doc.links.is_empty()
                    || !doc.audience.is_empty()
                    || doc.subtype.is_some()
                    || doc.parent != pack.name
            })
        {
            return false;
        }
        index.docs.sort_by_cached_key(|d| d.name.to_lowercase());
        index.by_uuid = (0..index.docs.len()).collect();
        index.by_uuid.sort_unstable_by_key(|&i| &index.docs[i].uuid);
        self.index = Some(index);
        true
    }

    /// Apply a consecutive, disjoint batch. A rejected batch requires a full
    /// catalogue refresh before any further browsing.
    pub(super) fn apply(&mut self, delta: Delta) -> Option<BTreeSet<String>> {
        if self.seq != Some(delta.base)
            || delta.base.checked_add(1) != Some(delta.seq)
            || self.truncated
            || delta.remove.len() + delta.upsert.len() > 10_000
        {
            return None;
        }
        let mut changed = BTreeSet::new();
        let mut in_place = delta.remove.is_empty();
        let mut positions = Vec::new();
        for id in &delta.remove {
            if id.starts_with("Compendium.")
                || self.get(id).is_none()
                || !changed.insert(id.clone())
            {
                return None;
            }
        }
        for doc in &delta.upsert {
            if !self.valid_world_row(doc) || !changed.insert(doc.uuid.clone()) {
                return None;
            }
            if in_place {
                if let Ok(i) = self
                    .by_uuid
                    .binary_search_by(|&j| self.docs[j].uuid.cmp(&doc.uuid))
                    && let old = &self.docs[self.by_uuid[i]]
                    && old.name == doc.name
                    && old.kind == doc.kind
                    && old.parent == doc.parent
                {
                    positions.push(self.by_uuid[i]);
                } else {
                    in_place = false;
                }
            }
        }
        // Body edits and inventory changes usually preserve directory order.
        // Do not re-sort or recreate unrelated names for these updates.
        if in_place {
            let mut relink = false;
            for (i, row) in positions.into_iter().zip(delta.upsert) {
                relink |= self.docs[i].links != row.links;
                self.docs[i] = row;
            }
            if relink {
                self.index_backlinks();
            }
        } else {
            // A rename or unrelated deletion must not move the edited page
            // to the end of its book. Resolve positions before removing rows.
            let mut additions = Vec::new();
            for row in delta.upsert {
                if let Some(i) = self.world_position(&row.uuid) {
                    self.docs[i] = row;
                } else {
                    additions.push(row);
                }
            }
            let removed = delta.remove.into_iter().collect::<BTreeSet<_>>();
            self.docs.retain(|doc| !removed.contains(&doc.uuid));
            self.docs.extend(additions);
            if !self.validate() {
                return None;
            }
        }
        self.seq = Some(delta.seq);
        Some(changed)
    }

    pub(super) fn matches(&self, id: &str, page: &Page) -> bool {
        let Some(listed) = self.get(id) else {
            return false;
        };
        let doc = &page.doc;
        // Gameplay can bump modifiedTime without changing the directory. Trust
        // a fresh read-only revision only when the entire projection matches.
        let same = listed == doc
            || (!id.starts_with("Compendium.")
                && !self.offline
                && doc.kind != Kind::Journal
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
        same && ((!id.starts_with("Compendium.")
            && self.gm
            && doc.kind == Kind::Journal
            && doc.subtype.is_none())
            || page.secret.is_empty())
            && page.pins.iter().all(|pin| {
                page.doc.kind == Kind::Scene
                    && (0.0..=1.0).contains(&pin.x)
                    && (0.0..=1.0).contains(&pin.y)
                    && !self.offline
                    && self
                        .get(&pin.uuid)
                        .is_some_and(|target| target.tab() == Kind::Journal)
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

#[derive(Deserialize, Serialize, Clone, Default, PartialEq, Eq)]
pub(super) struct Published {
    pub uuid: String,
    pub revision: String,
}

impl Published {
    fn valid(&self) -> bool {
        let valid_id = |id: &str| {
            (1..=64).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        };
        let mut parts = self.uuid.split('.');
        parts.next() == Some("JournalEntry")
            && parts.next().is_some_and(valid_id)
            && parts.next() == Some("JournalEntryPage")
            && parts.next().is_some_and(valid_id)
            && parts.next().is_none()
            && self.revision.len() == 64
            && self
                .revision
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    }
}

// A response can only confirm the reviewed source and destination. In
// particular, never adopt another page from a malformed relay response.
pub(super) struct Publication {
    pub source: Uuid,
    pub previous: Published,
}

impl Publication {
    pub(super) fn accepts(&self, catalog: &Catalog, result: &Published) -> bool {
        catalog.gm
            && !catalog.offline
            && result.valid()
            && if self.previous.uuid.is_empty() {
                self.previous.revision.is_empty() && catalog.get(&result.uuid).is_none()
            } else {
                self.previous.valid()
                    && self.previous.uuid == result.uuid
                    && catalog.get(&result.uuid).is_some_and(|doc| {
                        doc.managed
                            && doc.tab() == Kind::Journal
                            && doc.revision == self.previous.revision
                    })
            }
    }

    pub(super) fn record(self, links: &mut Links, result: Published) -> bool {
        let key = self.source.to_string();
        if links
            .published
            .get(&key)
            .is_some_and(|prior| prior != &self.previous)
            || (!self.previous.uuid.is_empty() && !links.published.contains_key(&key))
            || links
                .published
                .iter()
                .any(|(other, page)| other != &key && page.uuid == result.uuid)
        {
            return false;
        }
        links.published.insert(key, result);
        true
    }
}

// No names, bodies, images or ownership are persisted. Rotating credentials,
// changing users or changing worlds resolves to an independent file.
#[derive(Deserialize, Serialize, Clone, Default)]
pub(super) struct Links {
    pub saved: BTreeSet<String>,
    pub published: BTreeMap<String, Published>,
    // Private Notebook UUID -> original world document. Importing a copy
    // never establishes ownership or gives publication a target to replace.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub copied: BTreeMap<Uuid, String>,
    // Hash the opaque revision so the sidecar never stores a projection.
    // Existing copies have no baseline until the GM makes a fresh copy.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    revisions: BTreeMap<Uuid, String>,
    // Only explicit world actor UUID -> local name digest associations.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    cast: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncPreference>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct SyncPreference {
    pub gm: bool,
    pub packs: BTreeSet<String>,
}

impl Links {
    pub(super) fn unlink(&mut self, uuid: &str) {
        self.saved.remove(uuid);
        self.cast.remove(uuid);
    }

    pub(super) fn source<'a>(&self, material: Uuid, catalog: &'a Catalog) -> Option<&'a Document> {
        if !catalog.gm || catalog.offline {
            return None;
        }
        catalog
            .get(self.copied.get(&material)?)
            .filter(|doc| matches!(doc.tab(), Kind::Journal | Kind::Scene | Kind::Item))
    }

    pub(super) fn remember_copy(&mut self, material: Uuid, doc: &Document) {
        self.copied.insert(material, doc.uuid.clone());
        self.revisions.remove(&material);
        if opaque(&doc.revision) {
            self.revisions
                .insert(material, quill_sync::digest(doc.revision.as_bytes()));
        }
    }

    pub(super) fn source_changed(&self, material: Uuid, catalog: &Catalog) -> bool {
        self.source(material, catalog).is_some_and(|doc| {
            opaque(&doc.revision)
                && self.revisions.get(&material).is_some_and(|baseline| {
                    *baseline != quill_sync::digest(doc.revision.as_bytes())
                })
        })
    }

    /// A PWQ map holds one position per linked note. Skip ambiguous
    /// projections and never match a map note by its title or coordinates.
    pub(super) fn scene_pins(&self, page: &Page, catalog: &Catalog) -> Vec<(Uuid, f32, f32)> {
        if !catalog.gm
            || catalog.offline
            || page.doc.tab() != Kind::Scene
            || !catalog.matches(&page.doc.uuid, page)
            || page.pins.is_empty()
        {
            return vec![];
        }
        let mut copies = BTreeMap::new();
        for (material, source) in &self.copied {
            copies
                .entry(source)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(*material));
        }
        let mut seen = BTreeSet::new();
        let mut repeated = BTreeSet::new();
        for pin in &page.pins {
            if !seen.insert(&pin.uuid) {
                repeated.insert(&pin.uuid);
            }
        }
        page.pins
            .iter()
            .filter_map(|pin| {
                if repeated.contains(&pin.uuid) {
                    return None;
                }
                copies
                    .get(&pin.uuid)
                    .copied()
                    .flatten()
                    .filter(|id| {
                        self.source(*id, catalog)
                            .is_some_and(|doc| doc.tab() == Kind::Journal)
                            && !self.source_changed(*id, catalog)
                    })
                    .map(|id| (id, pin.x, pin.y))
            })
            .collect()
    }

    pub(super) fn sync_packs(&self, catalog: &Catalog) -> Option<BTreeSet<String>> {
        let prefs = self.sync.as_ref()?;
        (catalog.auto_sync && prefs.gm == catalog.gm).then(|| {
            catalog
                .packs
                .iter()
                .filter(|p| prefs.packs.contains(&p.id))
                .map(|p| p.id.clone())
                .collect()
        })
    }
}

pub(super) struct LinkFile {
    path: PathBuf,
    key: String,
    pub links: Links,
    // Resolved locally on catalogue / cast changes, never stored or sent.
    actors: BTreeMap<String, String>,
}

pub(super) type JournalTarget = quill_sync::replication::Observation<String>;
pub(super) type ItemTarget = quill_sync::replication::Observation<library::FoundryItem>;

pub(super) struct ActorTarget {
    key: String,
    pub id: String,
    revision: String,
}

impl ActorTarget {
    pub(super) fn matches(&self, file: &LinkFile, doc: &Document) -> bool {
        self.key == file.key
            && self.id == doc.uuid
            && self.revision == doc.revision
            && doc.tab() == Kind::Actor
    }
}

impl LinkFile {
    pub(super) fn journal_target(&self, page: &Page, catalog: &Catalog) -> Option<JournalTarget> {
        let doc = &page.doc;
        (catalog.gm
            && !catalog.offline
            && doc.kind == Kind::Journal
            && opaque(&doc.revision)
            && !page.text.trim().is_empty()
            && catalog.matches(&doc.uuid, page))
        .then(|| {
            JournalTarget::new(
                "foundry.journal",
                &self.key,
                &doc.uuid,
                &doc.revision,
                quill_sync::digest(page.text.as_bytes()),
            )
        })
    }

    pub(super) fn item_target(&self, page: &Page, catalog: &Catalog) -> Option<ItemTarget> {
        let doc = &page.doc;
        if catalog.offline
            || !catalog.gm
            || doc.tab() != Kind::Item
            || !catalog.matches(&doc.uuid, page)
            || doc.name.trim().is_empty()
            || doc.name.contains(char::is_control)
            || doc.revision.len() != 64
            || !doc.revision.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let carrier = match doc.item_owner() {
            Some(id) => {
                let owner = catalog.get(id)?;
                if owner.tab() != Kind::Actor
                    || doc.parent != owner.name
                    || owner.name.trim().is_empty()
                    || owner.name.contains(char::is_control)
                    || !doc.links.contains(&owner.uuid)
                    || !owner.links.contains(&doc.uuid)
                {
                    return None;
                }
                Some(owner.name.clone())
            }
            None if doc.uuid.starts_with("Item.") && doc.parent.is_empty() => None,
            _ => return None,
        };
        let (item_type, quantity) = rich::item_fields(&page.details)?;
        Some(ItemTarget::new(
            "foundry.item",
            &self.key,
            &doc.uuid,
            &doc.revision,
            library::FoundryItem {
                name: doc.name.clone(),
                carrier,
                item_type,
                quantity,
            },
        ))
    }

    pub(super) fn refresh_cast(&mut self, names: &[String]) {
        self.actors = names
            .iter()
            .map(|name| (quill_sync::digest(name.as_bytes()), name.clone()))
            .collect();
    }

    pub(super) fn actor_target(&self, doc: &Document) -> Option<ActorTarget> {
        (doc.tab() == Kind::Actor).then(|| ActorTarget {
            key: self.key.clone(),
            id: doc.uuid.clone(),
            revision: doc.revision.clone(),
        })
    }

    pub(super) fn cast_name(&self, doc: &Document) -> Option<&str> {
        if doc.tab() != Kind::Actor || !self.links.saved.contains(&doc.uuid) {
            return None;
        }
        self.actors
            .get(self.links.cast.get(&doc.uuid)?)
            .map(String::as_str)
    }

    pub(super) fn bind_actor(&mut self, target: &ActorTarget, doc: &Document, name: &str) -> bool {
        let key = quill_sync::digest(name.as_bytes());
        if !target.matches(self, doc) || !self.actors.contains_key(&key) {
            return false;
        }
        self.change(|links| {
            links.saved.insert(doc.uuid.clone());
            links.cast.insert(doc.uuid.clone(), key);
        })
        .is_ok()
    }

    // A catalogue edit can happen while disconnected. Maintain matching
    // aliases across this campaign's registrations without merging scopes.
    pub(super) fn update_cast(
        folder: &Path,
        live: Option<&mut Self>,
        from: &str,
        to: Option<&str>,
    ) -> StorageResult<()> {
        let path = Self::path(folder)?;
        if !path.try_exists()? {
            return Ok(());
        }
        let _lock = Self::lock(&path)?;
        let Some(mut maps): Option<BTreeMap<String, Links>> = store::read(&path)? else {
            return Ok(());
        };
        let from = quill_sync::digest(from.as_bytes());
        let to = to.map(|name| quill_sync::digest(name.as_bytes()));
        let mut changed = false;
        for links in maps.values_mut() {
            links.cast.retain(|_, key| {
                if *key != from {
                    return true;
                }
                changed = true;
                if let Some(new) = &to {
                    key.clone_from(new);
                    true
                } else {
                    false
                }
            });
        }
        if changed {
            store::write(&path, &maps)?;
            if let Some(file) = live.filter(|file| file.path == path) {
                file.links = maps.remove(&file.key).unwrap_or_default();
            }
        }
        Ok(())
    }

    fn path(folder: &Path) -> StorageResult<PathBuf> {
        let path = folder.join(".foundry-links.json");
        if folder.is_symlink() || path.is_symlink() {
            return Err(io::Error::other("Unsafe Foundry link path").into());
        }
        Ok(path)
    }

    pub(super) fn load(folder: &Path, scope: &str, catalog: &Catalog) -> StorageResult<Self> {
        let path = Self::path(folder)?;
        let key = json!([scope, catalog.world, catalog.user]).to_string();
        let maps: BTreeMap<String, Links> = store::read(&path)?.unwrap_or_default();
        Ok(Self {
            path,
            links: maps.get(&key).cloned().unwrap_or_default(),
            actors: BTreeMap::new(),
            key,
        })
    }

    // Serialise the read/compare/write sequence across PWQ windows. The
    // JSON file itself is atomically replaced, so lock its stable sibling.
    fn lock(path: &Path) -> StorageResult<std::fs::File> {
        let sibling = path.with_extension("lock");
        if sibling.is_symlink() {
            return Err(io::Error::other("Unsafe Foundry link lock").into());
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(sibling)?;
        file.try_lock()?;
        Ok(file)
    }

    pub(super) fn change(&mut self, update: impl FnOnce(&mut Links)) -> StorageResult<()> {
        self.change_checked(|links| {
            update(links);
            true
        })
    }

    pub(super) fn change_checked(
        &mut self,
        update: impl FnOnce(&mut Links) -> bool,
    ) -> StorageResult<()> {
        if self.path.is_symlink()
            || self
                .path
                .parent()
                .is_none_or(|p| p.is_symlink() || !p.is_dir())
        {
            return Err(io::Error::other("Unsafe Foundry link path").into());
        }
        let _lock = Self::lock(&self.path)?;
        let mut maps: BTreeMap<String, Links> = store::read(&self.path)?.unwrap_or_default();
        let links = maps.entry(self.key.clone()).or_default();
        if !update(links) {
            return Err(io::Error::other("Foundry source mapping changed").into());
        }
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
    fn inventory_observation_requires_a_current_typed_item_and_exact_carrier() -> StorageResult<()>
    {
        let temp = tempfile::tempdir()?;
        let mut c = listed();
        let owned = "Actor.guide.Item.map";
        let mut item = json!({
            "uuid":owned, "kind":"item", "parent":"Guide", "name":"Map",
            "links":["Actor.guide"], "access":"owner", "managed":false, "revision":"a".repeat(64),
            "text":"Description", "secret":"", "details":[{"label":"Type","value":"gear"},{"label":"Quantity","value":"3"}]
        });
        let mut page: Page = serde_json::from_value(item.clone())?;
        c.docs.push(serde_json::from_value(item.clone())?);
        c.docs.push(serde_json::from_value(json!({
            "uuid":"Actor.guide", "kind":"actor", "parent":"", "name":"Guide", "links":[owned],
            "access":"owner", "managed":false, "revision":"b".repeat(64)
        }))?);
        item["uuid"] = json!("Item.map");
        item["parent"] = json!("");
        item["links"] = json!([]);
        c.docs.push(serde_json::from_value(item.clone())?);
        assert!(c.validate());
        let file = LinkFile::load(temp.path(), "one", &c)?;
        assert!(file.item_target(&page, &c).is_none());
        c.gm = true;
        let target = file.item_target(&page, &c).expect("typed inventory");
        assert_eq!(target.observation.carrier.as_deref(), Some("Guide"));
        assert_eq!(target.observation.quantity, Some(3));
        let world: Page = serde_json::from_value(item)?;
        let separate = file.item_target(&world, &c).expect("typed world item");
        assert!(separate.observation.carrier.is_none());
        assert!(separate != target);
        let other = LinkFile::load(temp.path(), "two", &c)?;
        assert!(other.item_target(&page, &c).as_ref() != Some(&target));
        c.offline = true;
        assert!(file.item_target(&page, &c).is_none());
        c.offline = false;
        page.doc.revision = "c".repeat(64);
        assert!(file.item_target(&page, &c).as_ref() != Some(&target));
        page.doc.revision = "a".repeat(64);
        let old = std::mem::take(&mut page.details);
        assert!(file.item_target(&page, &c).is_none());
        page.details = serde_json::from_value(
            json!([{"label":"Type","value":"gear"},{"label":"Quantity","value":"4"}]),
        )?;
        assert!(file.item_target(&page, &c).as_ref() != Some(&target));
        page.details = old;
        c.docs.retain(|doc| doc.uuid != "Actor.guide");
        assert!(c.validate());
        assert!(file.item_target(&page, &c).is_none());
        Ok(())
    }

    #[test]
    fn foundry_backlinks_follow_live_grants_and_distinguish_identical_item_names()
    -> StorageResult<()> {
        let mut c = listed();
        c.seq = Some(1);
        let page = c.docs[0].uuid.clone();
        let mut scene = json!({"uuid":"Scene.harbour","kind":"scene","name":"Harbour","parent":"",
            "links":[page],"access":"observer","managed":false,"revision":"a".repeat(64)});
        c.docs.push(serde_json::from_value(scene.clone())?);
        for (uuid, kind, name, links) in [
            (
                "Actor.guide",
                "actor",
                "Guide",
                vec!["Actor.guide.Item.map", "Item.map"],
            ),
            ("Actor.guide.Item.map", "item", "Map", vec![]),
            ("Item.map", "item", "Map", vec![]),
        ] {
            c.docs.push(serde_json::from_value(json!({"uuid":uuid,"kind":kind,"name":name,
                "parent":"","links":links,"access":"observer","managed":false,"revision":"a".repeat(64)}))?);
        }
        assert!(c.validate());
        assert_eq!(c.backlinks("Item.map").len(), 0);
        assert_eq!(
            c.backlinks("Actor.guide.Item.map")
                .next()
                .map(|d| d.name.as_str()),
            Some("Guide")
        );
        assert_eq!(c.backlinks(&page).len(), 1);
        scene["links"] = json!([]);
        assert!(
            c.apply(serde_json::from_value(
                json!({"base":1,"seq":2,"remove":[],"upsert":[scene]})
            )?)
            .is_some()
        );
        assert_eq!(c.backlinks(&page).len(), 0);
        assert!(
            c.apply(serde_json::from_value(
                json!({"base":2,"seq":3,"remove":["Actor.guide"],"upsert":[]})
            )?)
            .is_some()
        );
        assert_eq!(c.backlinks("Actor.guide.Item.map").len(), 0);
        Ok(())
    }

    #[test]
    fn changes_preserve_unrelated_pages_and_reject_reordered_or_ambiguous_batches()
    -> StorageResult<()> {
        let mut c = listed();
        c.seq = Some(1);
        assert!(c.validate());
        let id = c.docs[0].uuid.clone();
        let mut data = doc();
        data["text"] = json!("Visit the beacon.");
        data["secret"] = json!("");
        let mut world = World {
            catalog: Some(c),
            page: Some(serde_json::from_value(data)?),
            ..World::default()
        };
        let mut other = doc();
        other["uuid"] = json!("JournalEntry.log.JournalEntryPage.second");
        let update = |base: u64, upsert: serde_json::Value, remove: serde_json::Value| {
            serde_json::from_value::<Delta>(json!({
                "base":base,"seq":base+1,"upsert":upsert,"remove":remove
            }))
        };
        world.update_directory(update(1, json!([other]), json!([]))?);
        assert!(world.page.is_some());
        let c = world.catalog.as_mut().expect("directory");
        assert!(c.apply(update(1, json!([]), json!([]))?).is_none());
        assert!(c.apply(update(2, json!([doc()]), json!([id]))?).is_none());
        let mut edited = other.clone();
        edited["revision"] = json!("e".repeat(64));
        let names = c.docs.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
        world.update_directory(update(2, json!([edited]), json!([]))?);
        let c = world.catalog.as_ref().expect("directory");
        assert_eq!(
            c.get(edited["uuid"].as_str().expect("uuid"))
                .expect("edited row")
                .revision,
            edited["revision"]
        );
        assert_eq!(
            names,
            c.docs.iter().map(|d| d.name.clone()).collect::<Vec<_>>()
        );
        assert!(world.page.is_some());
        world.update_directory(update(3, json!([]), json!([id]))?);
        assert!(world.page.is_none());
        assert!(
            world
                .catalog
                .as_ref()
                .expect("directory")
                .get(&id)
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn automatic_sync_is_opt_in_and_bound_to_registration_account_world_and_role()
    -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let mut catalog = listed();
        let load = |c: &Catalog, registration| LinkFile::load(temp.path(), registration, c);
        let mut file = load(&catalog, "one")?;
        // Existing link files must neither fail nor silently enrol their owner.
        let legacy: Links = serde_json::from_value(json!({"saved": [], "published": {}}))?;
        assert!(legacy.sync.is_none());
        catalog.auto_sync = true;
        assert!(!catalog.validate());
        catalog.snapshots = true;
        catalog.seq = Some(1);
        catalog.packs =
            serde_json::from_value(json!([{"id":"world.tools","name":"Tools","kind":"item"}]))?;
        assert!(catalog.validate());
        assert!(file.links.sync_packs(&catalog).is_none());
        file.change(|links| {
            links.sync = Some(SyncPreference {
                gm: false,
                packs: BTreeSet::from(["world.tools".into(), "world.hidden".into()]),
            })
        })?;
        let current = |c: &Catalog| -> StorageResult<_> { Ok(load(c, "one")?.links.sync_packs(c)) };
        assert_eq!(
            current(&catalog)?,
            Some(BTreeSet::from(["world.tools".into()]))
        );
        assert!(load(&catalog, "two")?.links.sync_packs(&catalog).is_none());
        catalog.packs.clear();
        assert_eq!(current(&catalog)?, Some(BTreeSet::new()));
        catalog.gm = true;
        assert!(current(&catalog)?.is_none());
        catalog.gm = false;
        catalog.user = "different".into();
        assert!(current(&catalog)?.is_none());
        catalog.user = "player".into();
        catalog.world = "different".into();
        assert!(current(&catalog)?.is_none());
        Ok(())
    }

    #[test]
    fn offline_pack_entries_are_read_only_and_have_no_navigation_targets() -> StorageResult<()> {
        let mut catalog = listed();
        let mut row = doc();
        let id = "Compendium.world.logs.JournalEntry.first";
        row["uuid"] = json!(id);
        catalog.docs.push(serde_json::from_value(row.clone())?);
        assert!(!catalog.validate());
        catalog.offline = true;
        catalog.snapshots = true;
        catalog.expires = Some(100);
        assert!(catalog.validate() && catalog.has_packs());
        assert!(catalog.get(id).is_some_and(|d| d.tab() == Kind::Packs));
        row["text"] = json!("Handout");
        row["secret"] = json!("");
        let mut page: Page = serde_json::from_value(row.clone())?;
        assert!(catalog.matches(id, &page) && rich::validate(&mut page, &catalog));
        page.secret = "Secret".to_owned();
        assert!(!catalog.matches(id, &page));
        row["blocks"] =
            json!([{"kind":"paragraph","runs":[{"text":"Link","href":"https://example.org"}]}]);
        assert!(!rich::validate(&mut serde_json::from_value(row)?, &catalog));
        catalog
            .docs
            .iter_mut()
            .find(|d| d.uuid == id)
            .expect("pack")
            .access = Access::Owner;
        assert!(!catalog.validate());
        Ok(())
    }

    #[test]
    fn offline_directories_and_packs_have_no_write_authority() -> StorageResult<()> {
        let mut c = listed();
        c.offline = true;
        c.snapshots = true;
        c.expires = Some(100);
        assert!(c.validate());
        c.gm = true;
        assert!(!c.validate());
        let mut c = listed();
        c.seq = Some(1);
        c.packs =
            serde_json::from_value(json!([{"id":"world.logs","name":"Guide","kind":"journal"}]))?;
        assert!(c.validate());
        let mut row = doc();
        row["uuid"] = json!("Compendium.world.logs.JournalEntry.start");
        row["parent"] = json!("Guide");
        let index = |pack: &str| {
            serde_json::from_value::<PackIndex>(json!({"pack":pack,"docs":[row],"truncated":false}))
        };
        assert!(!c.install(index("world.other")?));
        assert!(c.install(index("world.logs")?));
        assert!(c.get("Compendium.world.logs.JournalEntry.start").is_some());
        assert_eq!(c.docs.len(), 1);
        assert_eq!(c.search_rows().count(), 2);
        let key = SearchKey::new(&c, c.search_rows().last().expect("pack"));
        assert!(key.visible_in(&c));
        c.gm = true;
        assert!(!key.visible_in(&c));
        c.gm = false;
        c.offline = true;
        assert_eq!(c.search_rows().count(), 1);
        assert!(!key.visible_in(&c));
        c.offline = false;
        c.index = None;
        assert!(!key.visible_in(&c));
        Ok(())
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
    fn concurrent_link_updates_cannot_replace_a_newer_publication() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let load = || LinkFile::load(dir.path(), "scope", &listed());
        let mut stale = load()?;
        let mut live = load()?;
        let source = Uuid::new_v4();
        let request = || Publication {
            source,
            previous: Published::default(),
        };
        let first = Published {
            uuid: "JournalEntry.log.JournalEntryPage.first".into(),
            revision: "a".repeat(64),
        };
        let second = Published {
            uuid: "JournalEntry.log.JournalEntryPage.second".into(),
            revision: "b".repeat(64),
        };
        let lock = LinkFile::lock(&live.path)?;
        assert!(
            live.change(|_| panic!("a different writer holds the lock"))
                .is_err()
        );
        drop(lock);
        live.change_checked(|links| request().record(links, first.clone()))?;
        let original = std::fs::read(&live.path)?;
        assert!(
            stale
                .change_checked(|links| request().record(links, second))
                .is_err()
        );
        assert_eq!(std::fs::read(&live.path)?, original);
        assert!(load()?.links.published.get(&source.to_string()) == Some(&first));
        Ok(())
    }

    #[test]
    fn publication_receipts_cannot_replace_other_pages_or_newer_local_links() {
        let mut c = listed();
        c.gm = true;
        c.docs[0].managed = true;
        assert!(c.validate());
        let source = Uuid::new_v4();
        let existing = Published {
            uuid: c.docs[0].uuid.clone(),
            revision: c.docs[0].revision.clone(),
        };
        let page = Published {
            uuid: "JournalEntry.log.JournalEntryPage.new".into(),
            revision: "b".repeat(64),
        };
        let create = || Publication {
            source,
            previous: Published::default(),
        };
        assert!(!create().accepts(&c, &existing));
        assert!(create().accepts(&c, &page));
        for uuid in [
            "Item.key",
            "JournalEntry.book",
            "JournalEntry.log.JournalEntryPage.unsafe.extra",
            "JournalEntry.log.JournalEntryPage.",
        ] {
            assert!(!create().accepts(
                &c,
                &Published {
                    uuid: uuid.into(),
                    ..page.clone()
                }
            ));
        }
        assert!(!create().accepts(
            &c,
            &Published {
                revision: "unverified".into(),
                ..page.clone()
            }
        ));
        let update = || Publication {
            source,
            previous: existing.clone(),
        };
        assert!(!update().accepts(&c, &page));
        let newer = Published {
            revision: "e".repeat(64),
            ..existing.clone()
        };
        assert!(update().accepts(&c, &newer));
        c.gm = false;
        assert!(!update().accepts(&c, &newer));
        let mut links = Links::default();
        assert!(!update().record(&mut links, newer.clone()));
        links.published.insert(source.to_string(), existing.clone());
        assert!(update().record(&mut links, newer.clone()));
        assert!(!update().record(&mut links, existing.clone()));
        assert!(!create().record(&mut links, page));
        assert!(
            !Publication {
                source: Uuid::new_v4(),
                previous: Published::default()
            }
            .record(&mut links, existing)
        );
        assert!(links.published.get(&source.to_string()) == Some(&newer));
    }

    #[test]
    fn publication_requires_current_managed_page_preview_and_live_audience() {
        let mut c = listed();
        c.gm = true;
        c.docs[0].managed = true;
        assert!(c.validate());
        let mut draft = Draft {
            source: library::FoundrySource::for_test(),
            checking: None,
            previous: Published::default(),
            audience: BTreeSet::new(),
            current: None,
        };
        assert!(draft.ready(&c)); // new page
        draft.previous = Published {
            uuid: c.docs[0].uuid.clone(),
            revision: c.docs[0].revision.clone(),
        };
        assert!(!draft.ready(&c));
        draft.current = Some(Comparison::new("Original".into(), &draft.source.body));
        assert!(draft.ready(&c));
        draft.audience.insert("revoked".into());
        assert!(!draft.ready(&c));
        draft.audience.clear();
        c.offline = true;
        assert!(!draft.ready(&c));
        c.offline = false;
        c.gm = false;
        assert!(!draft.ready(&c));
        c.gm = true;
        c.docs[0].managed = false;
        assert!(!draft.ready(&c));
        c.docs[0].managed = true;
        c.docs[0].revision = "a".repeat(64);
        assert!(!draft.ready(&c));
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

    fn actor_doc(id: &str) -> StorageResult<Document> {
        Ok(serde_json::from_value(json!({
            "uuid":id, "kind":"actor", "name":"Harbour guard", "parent":"",
            "links":[], "access":"observer", "managed":false, "revision":"a".repeat(64)
        }))?)
    }

    #[test]
    fn cast_binding_is_explicit_and_rechecks_target_scope_revision_and_local_actor()
    -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let c = listed();
        let mut file = LinkFile::load(temp.path(), "first", &c)?;
        let actor = actor_doc("Actor.first")?;
        let other = actor_doc("Actor.second")?;
        let mut changed = actor_doc("Actor.first")?;
        changed.revision = "b".repeat(64);
        let target = file.actor_target(&actor).expect("world actor");
        assert!(
            file.actor_target(&actor_doc("Compendium.demo.Actor.one")?)
                .is_none()
        );
        assert!(file.actor_target(&c.docs[0]).is_none());
        file.refresh_cast(&["Harbour guard".into(), "Captain".into()]);
        assert!(file.cast_name(&actor).is_none());
        assert!(!file.bind_actor(&target, &other, "Captain"));
        assert!(!file.bind_actor(&target, &changed, "Captain"));
        assert!(!file.bind_actor(&target, &actor, "Missing"));
        let mut second = LinkFile::load(temp.path(), "second", &c)?;
        second.refresh_cast(&["Captain".into()]);
        assert!(!second.bind_actor(&target, &actor, "Captain"));
        assert!(!file.path.exists());
        assert!(file.bind_actor(&target, &actor, "Captain"));
        assert_eq!(file.cast_name(&actor), Some("Captain"));
        assert!(file.cast_name(&other).is_none());
        assert!(second.cast_name(&actor).is_none());
        let bytes = std::fs::read_to_string(&file.path)?;
        assert!(!bytes.contains("Captain") && !bytes.contains("Harbour guard"));
        file.change(|links| links.unlink(&actor.uuid))?;
        assert!(file.links.cast.is_empty() && file.links.saved.is_empty());
        Ok(())
    }

    #[test]
    fn cast_links_follow_renames_and_do_not_rebind_after_removal() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let c = listed();
        let actor = actor_doc("Actor.first")?;
        let other = actor_doc("Actor.second")?;
        for scope in ["first", "second"] {
            let mut file = LinkFile::load(temp.path(), scope, &c)?;
            file.refresh_cast(&["Guide".into(), "Guard".into()]);
            for (doc, name) in [(&actor, "Guide"), (&other, "Guard")] {
                let target = file.actor_target(doc).expect("world actor");
                assert!(file.bind_actor(&target, doc, name));
            }
        }
        let mut live = LinkFile::load(temp.path(), "first", &c)?;
        LinkFile::update_cast(temp.path(), Some(&mut live), "Guide", Some("Captain"))?;
        live.refresh_cast(&["Captain".into(), "Guard".into()]);
        assert_eq!(live.cast_name(&actor), Some("Captain"));
        LinkFile::update_cast(temp.path(), None, "Captain", None)?;
        for scope in ["first", "second"] {
            let mut file = LinkFile::load(temp.path(), scope, &c)?;
            file.refresh_cast(&["Captain".into(), "Guard".into()]);
            assert!(file.cast_name(&actor).is_none());
            assert!(file.links.saved.contains(&actor.uuid));
            assert_eq!(file.cast_name(&other), Some("Guard"));
        }
        Ok(())
    }

    #[test]
    fn copied_revision_is_private_scoped_and_never_authorises_a_new_import() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut catalog = listed();
        catalog.gm = true;
        assert!(catalog.validate());
        let mut data = doc();
        data["text"] = json!("Public text");
        data["secret"] = json!("Secret text");
        let mut page: Page = serde_json::from_value(data)?;
        let mut file = LinkFile::load(dir.path(), "one", &catalog)?;
        let target = file.journal_target(&page, &catalog).expect("live target");
        let material = Uuid::new_v4();
        file.change(|links| links.remember_copy(material, &page.doc))?;
        let stored = serde_json::to_string(&file.links)?;
        for value in [&page.text, &page.secret, &page.doc.name, &page.doc.revision] {
            assert!(!stored.contains(value));
        }
        let other = LinkFile::load(dir.path(), "two", &catalog)?;
        assert!(other.journal_target(&page, &catalog).as_ref() != Some(&target));
        assert!(!file.links.source_changed(material, &catalog));
        page.text = "Unexpected".into();
        assert!(file.journal_target(&page, &catalog).as_ref() != Some(&target));
        page.text = "Public text".into();
        page.doc.revision = "a".repeat(64);
        catalog.docs[0].revision.clone_from(&page.doc.revision);
        assert!(file.journal_target(&page, &catalog).as_ref() != Some(&target));
        assert!(file.links.source_changed(material, &catalog));
        assert!(!other.links.source_changed(material, &catalog));
        let next = Uuid::new_v4();
        file.change(|links| links.remember_copy(next, &page.doc))?;
        assert!(!file.links.source_changed(next, &catalog));
        assert!(file.links.source_changed(material, &catalog));
        catalog.gm = false;
        assert!(!file.links.source_changed(material, &catalog));
        assert!(file.journal_target(&page, &catalog).is_none());
        catalog.gm = true;
        catalog.offline = true;
        assert!(!file.links.source_changed(material, &catalog));
        assert!(file.journal_target(&page, &catalog).is_none());
        Ok(())
    }

    #[test]
    fn notebook_copies_never_claim_publication_or_override_live_grants() -> StorageResult<()> {
        let mut c = listed();
        assert!(c.validate());
        let mut links: Links = serde_json::from_value(json!({"published":{}, "saved":[]}))?;
        let material = Uuid::new_v4();
        let id = c.docs[0].uuid.clone();
        links.copied.insert(material, id.clone());
        assert!(links.published.is_empty());
        assert!(links.source(material, &c).is_none());
        c.gm = true;
        assert_eq!(links.source(material, &c).map(|doc| &doc.uuid), Some(&id));
        assert!(links.source(Uuid::new_v4(), &c).is_none());
        c.offline = true;
        assert!(links.source(material, &c).is_none());
        c.offline = false;
        c.docs[0].kind = Kind::Scene;
        assert!(links.source(material, &c).is_some());
        c.docs[0].kind = Kind::Actor;
        assert!(links.source(material, &c).is_none());
        c.docs.clear();
        assert!(c.validate());
        assert!(links.source(material, &c).is_none());
        Ok(())
    }

    #[test]
    fn foundry_link_storage_is_private_to_registration_world_and_user() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let mut catalog = listed();
        let mut file = LinkFile::load(temp.path(), "registration", &catalog)?;
        let material = Uuid::new_v4();
        file.change(|links| {
            links.copied.insert(material, catalog.docs[0].uuid.clone());
            links.saved.insert(catalog.docs[0].uuid.clone());
        })?;
        let bytes = std::fs::read_to_string(&file.path)?;
        assert!(!bytes.contains("First page"));
        assert!(!bytes.contains("Alex"));
        assert_eq!(
            LinkFile::load(temp.path(), "registration", &catalog)?
                .links
                .copied
                .get(&material),
            Some(&catalog.docs[0].uuid)
        );
        assert!(
            LinkFile::load(temp.path(), "other", &catalog)?
                .links
                .copied
                .is_empty()
        );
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
    fn foundry_map_history_requires_live_gm_and_a_matching_scene() -> StorageResult<()> {
        let mut c = listed();
        let id = c.docs[0].uuid.clone();
        let mut data = json!({"uuid":"Scene.beacon","kind":"scene","name":"Beacon","parent":"",
            "links":[id, "Scene.beacon"],"access":"observer","managed":false,"revision":"a".repeat(64)});
        c.docs.push(serde_json::from_value(data.clone())?);
        assert!(c.validate());
        let history = |id: &str| History {
            id: id.into(),
            level: Some("cellar".into()),
        };
        assert!(history("Scene.beacon").destination(&c).is_none());
        c.gm = true;
        assert!(
            matches!(history("Scene.beacon").destination(&c), Some((_, Intent::ReturnLevel(l))) if l == "cellar")
        );
        assert!(history(&id).destination(&c).is_none());
        assert!(history("Scene.other").destination(&c).is_none());
        data["text"] = json!("Visible page");
        data["secret"] = json!("");
        data["pins"] = json!([{"uuid":id, "x":0.5, "y":0.0}]);
        let mut page: Page = serde_json::from_value(data)?;
        assert!(c.matches("Scene.beacon", &page));
        let mut links = Links::default();
        let material = Uuid::new_v4();
        links.copied.insert(material, id.clone());
        assert_eq!(links.scene_pins(&page, &c), [(material, 0.5, 0.)]);
        links
            .revisions
            .insert(material, quill_sync::digest(b"old journal"));
        assert!(links.scene_pins(&page, &c).is_empty());
        links.revisions.clear();
        c.offline = true;
        assert!(links.scene_pins(&page, &c).is_empty());
        c.offline = false;
        c.gm = false;
        assert!(links.scene_pins(&page, &c).is_empty());
        c.gm = true;
        page.pins.push(Pin {
            uuid: id.clone(),
            x: 0.2,
            y: 0.5,
        });
        assert!(links.scene_pins(&page, &c).is_empty());
        page.pins.pop();
        links.copied.insert(Uuid::new_v4(), id);
        assert!(links.scene_pins(&page, &c).is_empty());
        page.pins[0].uuid = "Scene.beacon".into();
        assert!(!c.matches("Scene.beacon", &page));
        c.offline = true;
        assert!(history("Scene.beacon").destination(&c).is_none());
        Ok(())
    }

    #[test]
    fn foundry_invalidation_drops_visible_data_and_inflight_authority() {
        let mut world = World {
            catalog: Some(listed()),
            pending: Some(Pending::Read("old".into(), Intent::Open)),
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

#[cfg(test)]
mod slices {
    use super::*;
    #[test]
    fn pack_slices_match_the_requested_page_only() -> StorageResult<()> {
        let mut page: Page = serde_json::from_value(
            json!({"uuid":"Compendium.book.notes.JournalEntry.b","kind":"journal","parent":"Atlas","name":"Volume","access":"observer","managed":false,"links":[],"revision":"a".repeat(64),"text":"Port","secret":"","page":2,"pageCount":74,"pageName":"Harbour"}),
        )?;
        assert!(page.valid_slice(Some(2)));
        assert!(!page.valid_slice(None) && !page.valid_slice(Some(1)));
        page.page_count = Some(1);
        assert!(!page.valid_slice(Some(2)));
        page.page_count = Some(74);
        page.doc.uuid = "JournalEntry.b.JournalEntryPage.p".into();
        assert!(!page.valid_slice(Some(2)));
        Ok(())
    }
}
