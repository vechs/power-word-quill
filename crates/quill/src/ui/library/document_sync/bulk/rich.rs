//! Explicit, one-document transfers. Automatic text subscriptions never
//! acquire image, tag, relationship or overwrite permissions.
use super::*;
use crate::ui::library::recovery::sanitise;

fn shareable_dates(item: &Material) -> bool {
    quill_sync::knowledge::valid_server_range(item.event_date.as_deref(), item.event_end.as_deref())
}

fn portable(item: &Material) -> bool {
    item.valid()
        && shareable_dates(item)
        && !item.id.is_nil()
        && item.visibility == Audience::Private
        && item.recipients.is_empty()
        && item.session.is_none()
        && item.line.is_none()
        && item.has_source != Some(true)
        && item.source_version.is_none()
        && item.time.is_none()
        && item.digest.is_none()
        && item.sources.is_empty()
        && item.transfer_origin.is_none()
        && item.secrets.is_empty()
        && item.local_files.is_empty()
        && item.profile.empty()
        && item.pins.is_empty()
        && item.relations.iter().all(|(id, label)| {
            *label != Relation::Link
                && if item.author.is_none() {
                    item.links.contains(id)
                } else {
                    item.related.contains(id)
                }
        })
        && item.text.len() <= 1_048_576
        && !item.text.contains("pwq://")
        && item.text.split("[[").skip(1).all(|s| {
            s.strip_prefix("image:")
                .and_then(|s| s.split_once("]]"))
                .and_then(|(id, _)| id.parse::<Uuid>().ok())
                .is_some_and(|id| item.images.iter().any(|image| image.id == id))
        })
        && item.links.len() <= 64
        && item.related.len() <= 64
        && if item.kind == Kind::Knowledge {
            CATEGORIES.contains(&item.category.as_str())
                && (item.progress.is_none() || item.category == "Quest")
        } else {
            item.status == Status::Unverified
                && item.event_date.is_none()
                && item.event_end.is_none()
                && item.progress.is_none()
        }
}

fn local(item: &Material) -> bool {
    item.version == 0
        && item.author.is_none()
        && item.related.is_empty()
        && item.has_image == item.png.as_deref().is_some_and(|s| !s.is_empty())
        && item.images.iter().all(|i| i.png.is_some())
        && portable(item)
}

fn remote(item: &Material, data: &Snapshot, mode: Mode) -> bool {
    item.version > 0
        && item.author == Some(data.user)
        && item.private_sync
        && (mode != Mode::Download || item.private_pull)
        && item.has_source == Some(false)
        && item.pending_edits == 0
        && data.may_edit(item)
        && portable(item)
}

fn unique<'a>(items: impl Iterator<Item = &'a Material>) -> BTreeMap<Uuid, (usize, &'a Material)> {
    let mut map = BTreeMap::new();
    for (i, item) in items.enumerate() {
        if map.insert(item.id, (i, item)).is_some() {
            map.insert(item.id, (usize::MAX, item));
        }
    }
    map
}

pub(super) fn rows(book: &Book, data: &Snapshot, p: &Profile, mode: Mode) -> Vec<Entry> {
    if mode == Mode::Text {
        return candidates(book, data, p);
    }
    if p.scope.paused || p.workspace.user_id != Some(data.user) || data.user.is_nil() {
        return vec![];
    }
    let private = unique(book.items.iter());
    let published = unique(data.items.iter());
    let source = if mode == Mode::Upload {
        &book.items
    } else {
        &data.items
    };
    let mut rows = vec![];
    for item in source {
        let id = item.id;
        let here = private.get(&id).copied();
        let there = published.get(&id).copied();
        if p.scope.documents.contains_key(&id)
            || book.drafts.iter().flatten().any(|d| d.id == id)
            || here.is_some_and(|(i, m)| i == usize::MAX || !local(m) || !data.may_edit(m))
            || there.is_some_and(|(i, m)| i == usize::MAX || !remote(m, data, mode))
            || here
                .zip(there)
                .is_some_and(|((_, a), (_, b))| a.kind != b.kind)
        {
            continue;
        }
        // A replacement must show every old destination link in the comparison.
        if mode == Mode::Download
            && here.is_some_and(|(_, old)| {
                old.links.iter().any(|id| {
                    private
                        .get(id)
                        .is_none_or(|(index, _)| *index == usize::MAX)
                })
            })
        {
            continue;
        }
        // Never create dangling references or match by a potentially ambiguous title.
        let links = if mode == Mode::Upload {
            &item.links
        } else {
            &item.related
        };
        if !links.iter().all(|peer| {
            peer != &id
                && private
                    .get(peer)
                    .zip(published.get(peer))
                    .is_some_and(|(&(a, m), &(b, n))| {
                        a != usize::MAX
                            && b != usize::MAX
                            && m.kind == n.kind
                            && (item.relation(*peer) != Relation::DependsOn
                                || m.kind == Kind::Knowledge)
                            && m.author.is_none()
                            && m.visibility == Audience::Private
                            && remote(n, data, mode)
                    })
        }) {
            continue;
        }
        rows.push(Entry {
            id,
            position: here.map_or(book.items.len(), |(i, _)| i),
            revision: String::new(),
            base: there.map_or(0, |(_, m)| m.version),
        });
    }
    rows
}

impl Entry {
    pub(super) fn pinned(&self, book: &Book, data: &Snapshot, p: &Profile, mode: Mode) -> bool {
        rows(book, data, p, mode)
            .iter()
            .any(|e| e.id == self.id && e.position == self.position && e.base == self.base)
    }

    // Fingerprint just the selected item, including the reviewed image bytes.
    pub(super) fn fingerprint(&self, book: &Book) -> StorageResult<String> {
        Ok(quill_sync::digest(&serde_json::to_vec(
            &book.items.get(self.position),
        )?))
    }
}

fn upload(item: &Material, server: Option<&Material>) -> StorageResult<serde_json::Value> {
    if !shareable_dates(item) {
        return Err(unavailable().into());
    }
    let mut budget = 5 * 699_052;
    let cover = item
        .png
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|png| sanitise(png, &mut budget))
        .transpose()?
        .unwrap_or_default();
    let mut images = item.images.clone();
    for image in &mut images {
        image.png =
            Some(sanitise(image.png.as_deref().ok_or_else(unavailable)?, &mut budget)?.into());
    }
    let mut body = json!({"kind":item.kind,"title":item.title,"text":item.text,
        "visibility":"private","recipients":[],"base":server.map_or(0,|m|m.version),
        "create_only":server.is_none(),"tags":item.tags,"related":item.links,"private_relations":item.relations,
        "expected_related":server.map_or(&[][..],|m|m.related.as_slice()),
        "png":cover,"images":images});
    if item.kind == Kind::Knowledge {
        body["category"] = json!(item.category);
        body["status"] = json!(item.status);
        body["event_date"] = json!(item.event_date);
        body["event_end"] = json!(item.event_end);
        body["progress"] = if item.progress == Some(board::Progress::Ready) {
            json!("open")
        } else {
            json!(item.progress)
        };
    }
    Ok(body)
}

fn download(
    item: &Material,
    mut read: impl FnMut(&str) -> StorageResult<String>,
) -> StorageResult<Material> {
    let mut budget = 5 * 699_052;
    let mut copy = Material::new(item.kind, item.title.clone(), item.text.clone());
    copy.id = item.id;
    copy.tags.clone_from(&item.tags);
    copy.links.clone_from(&item.related);
    copy.relations.clone_from(&item.relations);
    if item.kind == Kind::Knowledge {
        copy.category.clone_from(&item.category);
        copy.status = item.status;
        copy.event_date.clone_from(&item.event_date);
        copy.event_end.clone_from(&item.event_end);
        copy.progress = item.progress;
    }
    if item.has_image {
        copy.png = Some(sanitise(&read("image")?, &mut budget)?);
        copy.has_image = true;
    }
    for image in &item.images {
        let mut picture = image.clone();
        picture.png = Some(sanitise(&read(&format!("images/{}", image.id))?, &mut budget)?.into());
        copy.images.push(picture);
    }
    if !local(&copy) {
        return Err(unavailable().into());
    }
    Ok(copy)
}

impl Job {
    pub(super) fn transfer(
        &mut self,
        api: &Api,
        target: &Target,
        data: &Snapshot,
    ) -> StorageResult<()> {
        let [entry] = &self.selected[..] else {
            return Err(unavailable().into());
        };
        let path = &self.pin.path;
        if path.is_symlink() || path.parent().is_none_or(std::path::Path::is_symlink) {
            return Err(unavailable().into());
        }
        let book = Book::read(path)?;
        if book.generation() != self.pin.generation
            || entry.fingerprint(&book)? != entry.revision
            || !entry.pinned(&book, data, &self.pin.profile, self.mode)
        {
            return Err(unavailable().into());
        }
        let endpoint = format!("{}/{}", target.path(), entry.id);
        let server = data.items.iter().find(|m| m.id == entry.id);
        if !self.keep.is_empty() && self.mode != Mode::Download {
            return Err(unavailable().into());
        }
        if self.mode == Mode::Upload {
            let body = upload(
                book.items.get(entry.position).ok_or_else(unavailable)?,
                server,
            )?;
            if api.put(&format!("{endpoint}/private-sync"), &body)?
                != entry.base.checked_add(1).ok_or_else(unavailable)?
            {
                return Err(unavailable().into());
            }
        } else {
            let server = server.ok_or_else(unavailable)?;
            let mut copy = download(server, |image| {
                api.get(&format!("{endpoint}/{image}?base={}", entry.base))
            })?;
            for field in &self.keep {
                let here = book
                    .items
                    .get(entry.position)
                    .filter(|item| item.id == entry.id && field.differs(item, server))
                    .ok_or_else(unavailable)?;
                field.retain(here, &mut copy);
            }
            if !local(&copy) || copy.circular(&book.items) {
                return Err(unavailable().into());
            }
            self.downloaded = Some(copy);
        }
        self.accepted.insert(entry.id);
        Ok(())
    }
}

impl Desktop {
    pub(super) fn finish_transfer(&mut self, mut job: Job) -> bool {
        let [entry] = &job.selected[..] else {
            return false;
        };
        let m = &self.materials;
        let Some(data) = m.server() else { return false };
        if !job.pin.valid(self)
            || !self.server.still_saved(&job.pin.profile.url)
            || !job.accepted.contains(&entry.id)
        {
            return false;
        }
        if job.mode == Mode::Upload {
            return data.items.iter().any(|item| {
                item.id == entry.id
                    && item.version == entry.base.saturating_add(1)
                    && remote(item, data, job.mode)
            });
        }
        if !entry.pinned(&m.book, data, &job.pin.profile, job.mode)
            || m.edit.is_some()
            || m.share.is_some()
            || m.review.is_some()
            || m.confirm.is_some()
            || self.live.is_some()
            || self.importing_zip
            || self.archive_load.is_some()
        {
            return false;
        }
        let Some(mut copy) = job.downloaded.take() else {
            return false;
        };
        if copy.circular(&m.book.items) {
            return false;
        }
        let m = &mut self.materials;
        let mut installed = false;
        let result = m.book.change(&job.pin.path, |book| {
            if copy.circular(&book.items)
                || !entry
                    .fingerprint(book)
                    .is_ok_and(|digest| digest == entry.revision)
            {
                return;
            }
            if let Some(previous) = book.items.get(entry.position) {
                copy.created = previous.created;
            }
            book.remember_claim(&copy);
            book.tool_access.remove(&entry.id);
            if entry.position == book.items.len() {
                book.items.push(copy);
            } else {
                book.items[entry.position] = copy;
            }
            installed = true;
        });
        if result.is_err() || !installed {
            return false;
        }
        m.board.invalidate(entry.id);
        m.journal.maps.invalidate(entry.id);
        m.image = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> StorageResult<(Profile, Book, Snapshot)> {
        let user = Uuid::new_v4();
        let p = serde_json::from_value(json!({
            "url":"https://test.invalid","root":"demo","campaign":Uuid::new_v4(),"recordings":false,
            "workspace":{"id":Uuid::new_v4(), "user_id":user,"name":"Demo","role":"owner"}
        }))?;
        let mut book = Book::default();
        let peer = Material::new(Kind::Note, "Pier".into(), "North".into());
        let mut quest = Material::new(Kind::Knowledge, "Bell".into(), "Find the bell".into());
        quest.category = "Quest".into();
        quest.tags.push("fog".into());
        quest.event_date = Some("2026-02-01".into());
        quest.event_end = Some("2026-02-04".into());
        quest.progress = Some(board::Progress::Ready);
        quest.links.push(peer.id);
        quest.relations.insert(peer.id, Relation::Investigates);
        book.items = vec![quest, peer];
        let mut items = book.items.clone();
        for item in &mut items {
            item.author = Some(user);
            item.version = 5;
            item.private_sync = true;
            item.private_pull = true;
            item.has_source = Some(false);
            item.related = std::mem::take(&mut item.links);
        }
        Ok((p, book, Snapshot::for_test(user, "owner", items)))
    }

    #[test]
    fn local_epoch_cannot_be_published() -> StorageResult<()> {
        let (_, mut book, _) = fixture()?;
        let item = &mut book.items[0];
        item.event_date = Some("0000-02-29".into());
        assert!(item.valid());
        assert!(!portable(item));
        assert!(upload(item, None).is_err());
        Ok(())
    }

    #[test]
    fn rich_transfers_require_reviewed_revisions_and_linked_peers() -> StorageResult<()> {
        let (p, mut book, mut data) = fixture()?;
        let plan = rows(&book, &data, &p, Mode::Upload);
        assert_eq!(plan.len(), 2);
        let a = &plan[0];
        let b = book.items[1].id;
        let body = upload(&book.items[0], Some(&data.items[0]))?;
        assert_eq!(body["related"], json!([b]));
        assert_eq!(body["private_relations"][b.to_string()], "investigates");
        assert_eq!(body["expected_related"], json!([b]));
        assert_eq!(body["progress"], "open");
        assert_eq!(body["base"], 5);
        assert_eq!(body["visibility"], "private");
        assert_eq!(body["tags"], json!(["fog"]));
        assert_eq!(body["event_end"], "2026-02-04");
        for forbidden in [
            "secrets",
            "author",
            "session",
            "sources",
            "pins",
            "profile",
            "local_files",
        ] {
            assert!(body.get(forbidden).is_none());
        }
        let draft = download(&data.items[0], |_| panic!("no images"))?;
        assert_eq!(draft.links, vec![b]);
        assert_eq!(draft.relation(b), Relation::Investigates);
        assert_eq!(draft.tags, book.items[0].tags);
        assert_eq!(draft.date_range(), book.items[0].date_range());
        assert!(
            draft.author.is_none() && draft.version == 0 && draft.visibility == Audience::Private
        );
        data.items[0].version += 1;
        assert!(!a.pinned(&book, &data, &p, Mode::Upload));
        data.items[0].version -= 1;
        data.items[1].private_pull = false;
        assert!(!a.pinned(&book, &data, &p, Mode::Download));
        assert!(a.pinned(&book, &data, &p, Mode::Upload));
        data.items[1].private_sync = false;
        assert!(!a.pinned(&book, &data, &p, Mode::Upload));
        data.items[1].private_sync = true;
        book.drafts[0] = Some(book.items[0].clone());
        assert!(!a.pinned(&book, &data, &p, Mode::Upload));
        book.drafts[0] = None;
        book.items[0].relations.insert(b, Relation::DependsOn);
        assert!(!a.pinned(&book, &data, &p, Mode::Upload));
        Ok(())
    }

    #[test]
    fn image_payloads_are_reencoded_and_do_not_propagate_profile_or_private_paths()
    -> StorageResult<()> {
        let mut png = vec![];
        let mut encoder = png::Encoder::new(&mut png, 1, 1);
        encoder.add_text_chunk("Description".into(), "private path".into())?;
        encoder.write_header()?.write_image_data(&[1])?;
        let encoded = STANDARD.encode(png);
        let image = Uuid::new_v4();
        let mut item = Material::new(Kind::Handout, "Tide".into(), format!("![[image:{image}]]"));
        item.has_image = true;
        item.png = Some(encoded.clone());
        item.images.push(gallery::Illustration {
            id: image,
            alt: "Bell".into(),
            png: Some(encoded.clone().into()),
        });
        assert!(local(&item));
        let body = upload(&item, None)?;
        assert_eq!(body["base"], 0);
        assert_eq!(body["create_only"], true);
        assert_eq!(body["png"], body["images"][0]["png"]);
        assert_ne!(body["png"], encoded);
        item.png = None;
        item.images[0].png = None;
        let restored = download(&item, |_| Ok(encoded.clone()))?;
        assert_eq!(restored.png.as_deref(), body["png"].as_str());
        assert_eq!(restored.images[0].png.as_deref(), restored.png.as_deref());
        assert!(download(&item, |_| Ok("bad data".into())).is_err());
        Ok(())
    }
}
