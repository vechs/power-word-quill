//! Subscribe to a single author's existing Only Me publication, never to a
//! whole notebook. Saved local text is the outbox. No duplicate draft, secret,
//! image, relation, local path or reader grant is staged for upload.
use super::*;
use crate::server::DocumentLink;
use remote::Target;
pub(super) mod bulk;

pub(super) fn content(item: &Material) -> String {
    quill_sync::digest(format!("{}:{}{}", item.title.len(), item.title, item.text).as_bytes())
}

impl DocumentLink {
    fn from_remote(item: &Material) -> Self {
        Self {
            kind: item.kind,
            version: item.version,
            digest: content(item),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Direction {
    Matched,
    Push,
    Pull,
    Conflict,
}

fn direction(link: &DocumentLink, local: &Material, server: &Material) -> Direction {
    let left = content(local);
    let right = content(server);
    if link.kind != local.kind || server.version < link.version {
        return Direction::Conflict;
    }
    if left == right {
        Direction::Matched
    } else if link.version == server.version && link.digest == right {
        Direction::Push
    } else if server.version > link.version && link.digest == left {
        Direction::Pull
    } else {
        Direction::Conflict
    }
}

pub(super) fn plain(item: &Material) -> bool {
    item.valid()
        && item.text.len() <= 1_048_576
        && (item.author.is_none() || item.has_source == Some(false))
        && item.session.is_none()
        && item.line.is_none()
        && item.visibility == Audience::Private
        && item.recipients.is_empty()
        && item.images.is_empty()
        && !item.has_image
        && item.png.is_none()
        && item.secrets.is_empty()
}

fn pair(materials: &Materials, user: Uuid, id: Uuid) -> Option<(&Material, &Material)> {
    let snapshot = materials.server().filter(|s| s.user == user)?;
    let mut private = materials.book.items.iter().filter(|i| i.id == id);
    let mut published = snapshot.items.iter().filter(|i| i.id == id);
    let local = private.next()?;
    let server = published.next()?;
    (private.next().is_none()
        && published.next().is_none()
        && !id.is_nil()
        && local.author.is_none()
        && server.author == Some(user)
        && local.kind == server.kind
        && server.version > 0
        && server.pending_edits == 0
        && snapshot.may_edit(server)
        && plain(local)
        && plain(server))
    .then_some((local, server))
}

// Send only changed text and the server's existing public type/status. Omission
// of optional image, relationship and secret fields preserves hidden values in
// the version-checked material write. This can never create a new document.
fn patch(server: &Material, local: &Material) -> serde_json::Value {
    json!({"base":server.version,"kind":server.kind,"title":local.title,"text":local.text,
           "status":server.status,"visibility":"private","recipients":[]})
}

/// Recheck the saved private copy on the blocking writer. In particular, an
/// external edit, deleted file or restored campaign must not replay a stale
/// in-memory value. The path stays on device.
pub(super) struct Pending {
    path: PathBuf,
    id: Uuid,
    digest: String,
    body: serde_json::Value,
}

impl Pending {
    fn new(path: PathBuf, server: &Material, local: &Material) -> Self {
        Self {
            path,
            id: local.id,
            digest: content(local),
            body: patch(server, local),
        }
    }

    fn current(&self) -> StorageResult<bool> {
        if self.path.is_symlink() || self.path.parent().is_none_or(std::path::Path::is_symlink) {
            return Ok(false);
        }
        let book = Book::read(&self.path)?;
        let mut candidates = book.items.iter().filter(|i| i.id == self.id);
        Ok(candidates.next().is_some_and(|i| {
            i.author.is_none()
                && plain(i)
                && json!(i.kind) == self.body["kind"]
                && self.digest == content(i)
        }) && candidates.next().is_none()
            && !book.drafts.iter().flatten().any(|d| d.id == self.id))
    }

    pub(super) fn send(&self, api: &crate::server::Api, path: &str) -> StorageResult<()> {
        if !self.current()? {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        api.put(&format!("{path}/{}", self.id), &self.body)?;
        Ok(())
    }
}

impl Desktop {
    pub(super) fn document_sync_control(
        &self,
        local: &Material,
        index: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let profile = self.document_profile()?;
        let user = profile.workspace.user_id?;
        let id = local.id;
        let linked = profile.scope.documents.get(&id);
        let target = Target::open(self)?;
        if !self.materials.remote.as_ref()?.target.same(&target) {
            return None;
        }
        let live_pair = pair(&self.materials, user, id);
        let current = live_pair.map(|(_, server)| DocumentLink::from_remote(server));
        if linked.is_none()
            && !current
                .as_ref()
                .is_some_and(|link| link.digest == content(local))
        {
            return None;
        }
        let conflict = linked.is_some_and(|link| {
            live_pair
                .is_none_or(|(local, server)| direction(link, local, server) == Direction::Conflict)
        });
        let enabled = linked.is_some();
        let mut control = view::stack().gap_1();
        if conflict {
            control = control.child(
                label(tr("Document sync needs review. Both copies were kept."))
                    .whitespace_normal()
                    .text_color(color(DANGER)),
            );
        }
        if conflict && let Some((_, remote)) = live_pair {
            let owner = target.clone();
            let generation = self.materials.book.generation();
            let version = remote.version;
            control = control.child(
                button(("review-document-pull", index), tr("Review server edits"))
                    .when(self.materials.busy(), |b| b.aria_disabled(true))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.materials.busy()
                            || app.materials.edit.is_some()
                            || app.materials.share.is_some()
                            || generation != app.materials.book.generation()
                            || !Target::open(app).is_some_and(|t| t.same(&owner))
                            || !app
                                .document_profile()
                                .is_some_and(|p| p.scope.documents.contains_key(&id))
                        {
                            return;
                        }
                        if let Some((local, remote)) = pair(&app.materials, user, id)
                            && remote.version == version
                            && app.materials.book.drafts[usize::from(local.kind == Kind::Knowledge)]
                                .is_none()
                        {
                            // Stage only. The normal private editor retains all local
                            // metadata and requires an explicit Save to replace text.
                            let mut draft = local.clone();
                            draft.title.clone_from(&remote.title);
                            draft.text.clone_from(&remote.text);
                            app.edit_material(draft, cx);
                        }
                    })),
            );
        }
        let label = if enabled {
            tr("Stop syncing text")
        } else {
            tr("Sync title and text both ways · Only Me")
        };
        let before = linked.cloned();
        Some(
            control.child(
                button(("document-sync", index), label)
                    .when(self.materials.busy(), |b| b.aria_disabled(true))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.materials.busy()
                            || !Target::open(app).is_some_and(|t| t.same(&target))
                        {
                            return;
                        }
                        let Some(mut p) = app.document_profile().cloned() else {
                            return;
                        };
                        if p.scope.documents.get(&id) != before.as_ref()
                            || p.workspace.user_id != Some(user)
                        {
                            return;
                        }
                        if enabled {
                            p.scope.documents.remove(&id);
                        } else if let Some((l, s)) = pair(&app.materials, user, id)
                            && let Some(link) = current.as_ref()
                            && link == &DocumentLink::from_remote(s)
                            && link.digest == content(l)
                        {
                            p.scope.documents.insert(id, link.clone());
                        } else {
                            return;
                        }
                        app.save_document_profile(p, cx);
                    })),
            ),
        )
    }

    pub(in crate::ui) fn poll_document_sync(&mut self, cx: &mut Context<Self>) {
        if self
            .document_profile()
            .is_some_and(|p| !p.scope.documents.is_empty())
            && self.live.is_none()
            && !self.importing_zip
            && self.archive_load.is_none()
            && self.prepare_local_book(cx)
        {
            self.ensure_connection(cx);
        }
    }

    // Called after a fresh authorised snapshot, including after a lost response.
    // A conflict in one entry cannot hold up the others. Limit each pass to one
    // upload, never close an editor, and leave unpublished drafts intact.
    pub(super) fn reconcile_documents(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self
            .document_profile()
            .filter(|p| !p.scope.documents.is_empty())
        else {
            return;
        };
        let m = &self.materials;
        if m.failed
            || m.remote.as_ref().is_some_and(|r| r.batch.is_some())
            || m.campaign != self.active
            || m.edit.is_some()
            || m.share.is_some()
            || m.review.is_some()
            || m.confirm.is_some()
            || self.live.is_some()
            || self.importing_zip
            || !self.server.still_saved(&p.url)
        {
            return;
        }
        let Some(user) = p.workspace.user_id else {
            return;
        };
        let mut profile = p.clone();
        let mut edit = Vec::new();
        let mut send = None;
        let mut changed = false;
        for (&id, link) in &mut profile.scope.documents {
            let Some((local, server)) = pair(m, user, id) else {
                continue;
            };
            if m.book.drafts.iter().flatten().any(|d| d.id == id) {
                continue;
            }
            match direction(link, local, server) {
                Direction::Matched if server.version > link.version => {
                    *link = DocumentLink::from_remote(server);
                    changed = true;
                }
                Direction::Push if send.is_none() => {
                    send = m
                        .path
                        .clone()
                        .map(|path| Action::SyncText(Pending::new(path, server, local)));
                }
                Direction::Pull => {
                    edit.push((id, server.title.clone(), server.text.clone()));
                    *link = DocumentLink::from_remote(server);
                    changed = true;
                }
                _ => {}
            }
        }
        if !edit.is_empty() {
            let m = &mut self.materials;
            let Some(path) = m.path.as_deref() else {
                return;
            };
            let result = m.book.change(path, |book| {
                for (id, title, text) in edit {
                    if let Some(position) = book.items.iter().position(|i| i.id == id) {
                        let mut item = book.items[position].clone();
                        item.title = title;
                        item.text = text;
                        book.remember_claim(&item);
                        book.tool_access.remove(&id);
                        book.items[position] = item;
                        m.board.invalidate(id);
                        m.journal.maps.invalidate(id);
                    }
                }
            });
            if result.is_err() {
                self.error = Some(tr("Document sync needs review. Both copies were kept.").into());
                return;
            }
            cx.notify();
        }
        if changed {
            self.save_document_profile(profile, cx);
        }
        if let Some(action) = send {
            self.request_materials(action, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Uuid, Material, Material) {
        let user = Uuid::new_v4();
        let local = Material::new(Kind::Knowledge, "The tide".into(), "High water".into());
        let mut server = local.clone();
        server.author = Some(user);
        server.has_source = Some(false);
        server.version = 7;
        (user, local, server)
    }

    #[test]
    fn edits_require_an_unchanged_other_side_and_an_existing_server_copy() {
        let (_, mut local, mut server) = fixture();
        let link = DocumentLink::from_remote(&server);
        assert_eq!(direction(&link, &local, &server), Direction::Matched);
        local.text.push('.');
        local.tags.push("Do not transfer".into());
        local.links.push(Uuid::new_v4());
        assert_eq!(direction(&link, &local, &server), Direction::Push);
        let request = patch(&server, &local);
        assert_eq!(request["base"], 7);
        assert_eq!(request["visibility"], "private");
        assert_eq!(request["text"], local.text);
        assert!(
            request.get("tags").is_none()
                && request.get("related").is_none()
                && request.get("secrets").is_none()
        );
        server.version += 1;
        server.text.push('!');
        assert_eq!(direction(&link, &local, &server), Direction::Conflict);
        local.text.pop();
        assert_eq!(direction(&link, &local, &server), Direction::Pull);
        local.text.clone_from(&server.text);
        // Lost acknowledgement, including after a restart.
        assert_eq!(direction(&link, &local, &server), Direction::Matched);
        server.version = 2;
        assert_eq!(direction(&link, &local, &server), Direction::Conflict);
    }

    #[test]
    fn a_prepared_upload_does_not_send_a_replaced_or_deleted_local_copy() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("Notebook.json");
        let (_, mut local, server) = fixture();
        let mut book = Book::default();
        let pending = Pending::new(path.clone(), &server, &local);
        assert!(!pending.current()?);
        book.save(&path, local.clone(), 1)?;
        assert!(pending.current()?);
        local.title.push_str(" changed");
        book.save(&path, local, 1)?;
        assert!(!pending.current()?);
        Ok(())
    }

    #[test]
    fn only_the_same_author_can_link_plain_private_documents() {
        let (user, mut local, mut server) = fixture();
        assert!(plain(&local) && plain(&server));
        local.session = Some(Uuid::new_v4());
        local.line = Some(Uuid::new_v4());
        assert!(!plain(&local));
        server.has_source = None;
        assert!(!plain(&server));
        server.has_source = Some(true);
        assert!(!plain(&server));
        server.has_source = Some(false);
        server.visibility = Audience::Campaign;
        assert!(!plain(&server));
        server.visibility = Audience::Private;
        server.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Hidden".into(),
            revealed: false,
        });
        assert!(!plain(&server));
        server.secrets.clear();
        let mut data = Snapshot::for_test(user, "owner", vec![server]);
        assert!(data.may_edit(&data.items[0]));
        data.user = Uuid::new_v4();
        assert!(!data.may_edit(&data.items[0]));
    }
}
