//! Create-only, explicitly selected private publications. No copy operation
//! can fall through to an update, including after an ambiguous response.
use super::*;
use crate::server::{Api, Profile};
use quill_sync::replication::Manifest;

mod merge;
mod rich;
mod view;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Text,
    Upload,
    Download,
}

fn eligible(item: &Material) -> bool {
    !item.id.is_nil()
        && item.author.is_none()
        && item.version == 0
        && plain(item)
        && match item.kind {
            Kind::Note => item.status == Status::Unverified,
            Kind::Knowledge => CATEGORIES.contains(&item.category.as_str()),
            Kind::Handout => false,
        }
        && item.has_source != Some(true)
        && item.source_version.is_none()
        && item.time.is_none()
        && item.digest.is_none()
        && item.sources.is_empty()
        && item.transfer_origin.is_none()
        && item.local_files.is_empty()
        && item.links.is_empty()
        && item.related.is_empty()
        && item.relations.is_empty()
        && item.pins.is_empty()
        && item.tags.is_empty()
        && item.profile.empty()
        && item.progress.is_none()
        && item.event_date.is_none()
        && item.event_end.is_none()
        && !item.text.contains("[[")
        && !item.text.contains("pwq://")
}

fn create(item: &Material) -> serde_json::Value {
    let mut body = json!({"kind":item.kind,"title":item.title,"text":item.text,
        "visibility":"private","recipients":[],"base":0,"create_only":true});
    if item.kind == Kind::Knowledge {
        body["category"] = json!(item.category);
        body["status"] = json!(item.status);
    }
    body
}

#[derive(Clone)]
struct Entry {
    id: Uuid,
    position: usize,
    revision: String,
    base: u64,
}
impl Entry {
    fn current<'a>(&self, book: &'a Book) -> Option<&'a Material> {
        let item = book.items.get(self.position)?;
        (item.id == self.id
            && eligible(item)
            && item.tool_revision() == self.revision
            && !book.drafts.iter().flatten().any(|d| d.id == self.id)
            && book
                .items
                .iter()
                .filter(|other| other.id == self.id)
                .count()
                == 1)
            .then_some(item)
    }
}

fn candidates(book: &Book, data: &Snapshot, profile: &Profile) -> Vec<Entry> {
    if profile.workspace.user_id != Some(data.user) || data.user.is_nil() || profile.scope.paused {
        return vec![];
    }
    let mut blocked: BTreeSet<_> = data
        .items
        .iter()
        .map(|m| m.id)
        .chain(book.drafts.iter().flatten().map(|m| m.id))
        .chain(profile.scope.documents.keys().copied())
        .collect();
    let mut seen = BTreeSet::new();
    for item in &book.items {
        if !seen.insert(item.id) {
            blocked.insert(item.id);
        }
    }
    book.items
        .iter()
        .enumerate()
        .filter(|(_, m)| !blocked.contains(&m.id) && eligible(m) && data.may_edit(m))
        .map(|(position, item)| Entry {
            id: item.id,
            position,
            revision: item.tool_revision(),
            base: 0,
        })
        .collect()
}

struct Pin {
    profile: Profile,
    target: Target,
    path: PathBuf,
    generation: u64,
}
impl Pin {
    fn valid(&self, app: &Desktop) -> bool {
        let m = &app.materials;
        let before = &self.profile;
        !m.failed
            && m.campaign == Some(before.campaign)
            && m.path.as_ref() == Some(&self.path)
            && app
                .library()
                .is_some_and(|lib| lib.folder.join("Notebook.json") == self.path)
            && m.book.generation() == self.generation
            && Target::open(app).is_some_and(|target| target.same(&self.target))
            && app.document_profile().is_some_and(|p| {
                p.campaign == before.campaign
                    && p.root == before.root
                    && p.workspace.id == before.workspace.id
                    && p.workspace.user_id == before.workspace.user_id
                    && p.url == before.url
                    && p.scope == before.scope
                    && p.recordings == before.recordings
            })
            && m.server()
                .is_some_and(|s| Some(s.user) == before.workspace.user_id)
    }
}

pub(in crate::ui::library) struct Review {
    token: Uuid,
    pin: Pin,
    rows: Vec<Entry>,
    mode: Mode,
    keep: BTreeSet<merge::Section>,
    chosen: BTreeSet<Uuid>,
    expanded: Option<Uuid>,
    page: usize,
}

pub(in crate::ui::library) struct Job {
    pin: Pin,
    selected: Vec<Entry>,
    mode: Mode,
    keep: BTreeSet<merge::Section>,
    downloaded: Option<Material>,
    accepted: BTreeSet<Uuid>,
}

fn unavailable() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

fn permits_create(value: serde_json::Value, profile: &Profile) -> bool {
    value.get("create_only").and_then(|v| v.as_bool()) == Some(true)
        && serde_json::from_value::<Manifest>(value).is_ok_and(|m| {
            !m.unchanged
                && profile.workspace.user_id.is_some_and(|id| {
                    m.matches(
                        &id.to_string(),
                        &profile.workspace.id.to_string(),
                        &profile.campaign.to_string(),
                    )
                })
        })
}

impl Job {
    pub(in crate::ui::library) fn send(&mut self, api: &Api, target: &Target) -> StorageResult<()> {
        let p = &self.pin.profile;
        let path = &self.pin.path;
        if !target.same(&self.pin.target)
            || p.scope.paused
            || !self.accepted.is_empty()
            || !permits_create(
                api.get(&format!(
                    "workspaces/{}/campaigns/{}/sync",
                    p.workspace.id, p.campaign
                ))?,
                p,
            )
        {
            return Err(unavailable().into());
        }
        let snapshot = Snapshot::read(api, target).ok_or_else(unavailable)?;
        if Some(snapshot.user) != p.workspace.user_id {
            return Err(unavailable().into());
        }
        if self.mode != Mode::Text {
            return self.transfer(api, target, &snapshot);
        }
        for entry in &self.selected {
            if path.is_symlink()
                || path.parent().is_none_or(std::path::Path::is_symlink)
                || p.scope.documents.contains_key(&entry.id)
                || snapshot.items.iter().any(|item| item.id == entry.id)
            {
                return Err(unavailable().into());
            }
            let book = Book::read(path)?;
            let item = entry
                .current(&book)
                .filter(|item| book.generation() == self.pin.generation && snapshot.may_edit(item))
                .ok_or_else(unavailable)?;
            if api.put(&format!("{}/{}", target.path(), entry.id), &create(item))? != 1 {
                return Err(unavailable().into());
            }
            self.accepted.insert(entry.id);
        }
        Ok(())
    }
}

impl Desktop {
    pub(in crate::ui::library) fn finish_private_uploads(
        &mut self,
        job: Job,
        cx: &mut Context<Self>,
    ) {
        if job.mode != Mode::Text {
            if self.finish_transfer(job) {
                self.inform(tr("Synced"), cx);
            } else {
                self.error = Some(tr("Review unavailable. Refresh before trying again.").into());
            }
            return;
        }
        let mut profile = job.pin.profile.clone();
        let mut linked = 0;
        if job.pin.valid(self)
            && self.server.still_saved(&profile.url)
            && let Some(user) = profile.workspace.user_id
        {
            for entry in &job.selected {
                if job.accepted.contains(&entry.id)
                    && let Some((local, server)) = pair(&self.materials, user, entry.id)
                    && entry.current(&self.materials.book).is_some()
                    && server.version == 1
                    && server.tool_revision() == entry.revision
                    && content(local) == content(server)
                {
                    profile
                        .scope
                        .documents
                        .insert(entry.id, DocumentLink::from_remote(server));
                    linked += 1;
                }
            }
            if linked > 0 {
                self.save_document_profile(profile.clone(), cx);
                if !self
                    .document_profile()
                    .is_some_and(|p| p.scope == profile.scope)
                {
                    linked = 0;
                }
            }
        }
        if linked != job.selected.len() {
            self.error = Some(
                tr("Some copies could not be linked. Check the server before trying again.").into(),
            );
        } else {
            self.inform(format!("{} · {linked}", tr("Synced")), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> StorageResult<Profile> {
        Ok(serde_json::from_value(json!({
            "url":"https://test.invalid","root":"demo","campaign":Uuid::new_v4(),"recordings":false,
            "workspace":{"id":Uuid::new_v4(), "user_id":Uuid::new_v4(),"name":"Demo","role":"owner"}
        }))?)
    }

    fn note() -> Material {
        Material::new(Kind::Note, "Note".into(), "The weather is clear.".into())
    }

    #[test]
    fn initial_copy_requires_scoped_create_only_manifest() -> StorageResult<()> {
        let p = profile()?;
        let mut manifest = json!({"version":1,"cursor":"A","account":p.workspace.user_id,
            "workspace":p.workspace.id,"campaign":p.campaign,"unchanged":false,"resources":{},"removed":[]});
        assert!(!permits_create(manifest.clone(), &p));
        manifest["create_only"] = json!(true);
        assert!(permits_create(manifest.clone(), &p));
        for key in ["account", "workspace", "campaign"] {
            let mut other = manifest.clone();
            other[key] = json!(Uuid::new_v4());
            assert!(!permits_create(other, &p));
        }
        manifest["create_only"] = json!(false);
        assert!(!permits_create(manifest, &p));
        Ok(())
    }

    #[test]
    fn initial_copy_never_loses_local_links_or_sends_secondary_content() -> StorageResult<()> {
        let local = note();
        assert!(eligible(&local));
        let request = create(&local);
        assert_eq!(
            request,
            json!({"kind":"note","title":local.title,"text":local.text,
            "base":0,"create_only":true,"visibility":"private","recipients":[]})
        );
        let mut knowledge =
            Material::new(Kind::Knowledge, "Beacon".into(), "The light is out.".into());
        knowledge.category = "Location".into();
        assert!(eligible(&knowledge));
        assert_eq!(create(&knowledge)["category"], "Location");
        assert_eq!(create(&knowledge)["status"], "unverified");
        let id = Uuid::new_v4();
        for (key, value) in [
            ("author", json!(id)),
            ("version", json!(1)),
            ("kind", json!("handout")),
            ("links", json!([id])),
            ("related", json!([id])),
            ("tags", json!(["private"])),
            ("time", json!("12:30")),
            ("visibility", json!("campaign")),
            ("has_image", json!(true)),
            ("text", json!("See ![[image:id]]")),
            ("text", json!("See [[another page]]")),
            ("text", json!("pwq://local")),
            ("source_version", json!(1)),
            ("transfer_origin", json!({"Local":id})),
            ("sources", json!([{"target":"Foundry","label":"Source"}])),
            (
                "secrets",
                json!([{"id":id,"text":"Hidden","revealed":false}]),
            ),
            (
                "local_files",
                json!([{"id":id,"path":"/private/tmp/example.md","description":"Link","digest":"e".repeat(64)}]),
            ),
        ] {
            let mut item = serde_json::to_value(&local)?;
            item[key] = value;
            assert!(!eligible(&serde_json::from_value(item)?), "{key}");
        }
        Ok(())
    }

    #[test]
    fn candidates_exclude_published_linked_unsaved_ambiguous_or_inaccessible_entries()
    -> StorageResult<()> {
        let mut p = profile()?;
        let user = p.workspace.user_id.expect("owner");
        let local = note();
        let draft = note();
        let duplicate = note();
        let existing = note();
        let linked = note();
        let mut published = existing.clone();
        published.author = Some(user);
        let data = Snapshot::for_test(user, "owner", vec![published]);
        let mut book = Book::default();
        book.items = vec![
            local.clone(),
            draft.clone(),
            duplicate.clone(),
            duplicate,
            existing,
            linked.clone(),
        ];
        book.drafts[0] = Some(draft);
        p.scope
            .documents
            .insert(linked.id, DocumentLink::from_remote(&linked));
        let rows = candidates(&book, &data, &p);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, local.id);
        assert!(rows[0].current(&book).is_some());
        book.items[0].text.push('!');
        assert!(rows[0].current(&book).is_none());
        book.items[0] = local;
        book.items[0].related.push(Uuid::new_v4());
        assert!(rows[0].current(&book).is_none());
        book.items[0].related.clear();
        p.scope.paused = true;
        assert!(candidates(&book, &data, &p).is_empty());
        p.scope.paused = false;
        let other = Snapshot::for_test(Uuid::new_v4(), "owner", vec![]);
        assert!(candidates(&book, &other, &p).is_empty());
        let viewer = Snapshot::for_test(user, "viewer", vec![]);
        assert!(candidates(&book, &viewer, &p).is_empty());
        Ok(())
    }
}
