//! A publication pins one saved Notebook or Knowledge version. Recheck the
//! same source on Send, without retaining secret blocks or attachments.
use super::*;

#[derive(Clone)]
pub(in crate::ui) struct FoundrySource {
    pub id: Uuid,
    pub version: u64,
    pub title: String,
    pub body: String,
    kind: Kind,
    author: Option<Uuid>,
    campaign: Uuid,
    target: Option<remote::Target>,
}

impl FoundrySource {
    fn from_item(item: &Material, campaign: Uuid, target: Option<remote::Target>) -> Self {
        Self {
            id: item.id,
            version: item.version,
            title: item.title.clone(),
            body: item.transfer_body().into_owned(),
            kind: item.kind,
            author: item.author,
            campaign,
            target,
        }
    }

    #[cfg(test)]
    pub(in crate::ui) fn for_test() -> Self {
        Self::from_item(
            &Material::new(Kind::Note, "Entry".into(), "Proposal".into()),
            Uuid::nil(),
            None,
        )
    }

    pub(in crate::ui) fn origin(&self) -> &'static str {
        if self.author.is_some() {
            tr("Server copy")
        } else {
            tr("Private on this device")
        }
    }

    fn matches(&self, item: &Material) -> bool {
        item.id == self.id
            && item.author == self.author
            && item.version == self.version
            && item.kind == self.kind
            && item.title == self.title
            && item.transfer_body() == self.body
    }

    fn matches_server(&self, data: &Snapshot) -> bool {
        self.author == Some(data.user)
            && data
                .items
                .iter()
                .any(|item| data.may_edit(item) && self.matches(item))
    }

    pub(in crate::ui) fn present(&self, app: &Desktop) -> bool {
        if app.active != Some(self.campaign) || app.materials.campaign != app.active {
            return false;
        }
        if let Some(target) = &self.target {
            return remote::Target::open(app).is_some_and(|live| live.same(target))
                && app.materials.remote.as_ref().is_some_and(|r| {
                    r.target.same(target)
                        && r.data.as_ref().is_some_and(|data| {
                            Some(data.user) == self.author
                                && data.items.iter().any(|v| {
                                    v.id == self.id
                                        && v.version == self.version
                                        && v.author == self.author
                                        && data.may_edit(v)
                                })
                        })
                });
        }
        self.author.is_none()
            && app
                .materials
                .find((false, self.id))
                .is_some_and(|v| v.version == self.version)
    }

    fn matches_local(&self, path: &std::path::Path) -> bool {
        self.author.is_none()
            && Book::read(path).is_ok_and(|book| book.items.iter().any(|item| self.matches(item)))
    }

    // Build the check on the UI thread, then read storage on a worker.
    pub(in crate::ui) fn verification(
        &self,
        app: &Desktop,
    ) -> Option<impl FnOnce() -> bool + Send + 'static> {
        if !self.present(app) {
            return None;
        }
        let remote = if let Some(target) = &self.target {
            Some((
                target.clone(),
                app.server.client_for(&target.url, &target.stop)?,
            ))
        } else {
            None
        };
        let local = app.materials.path.clone();
        let source = self.clone();
        Some(move || match remote {
            Some((target, api)) => {
                Snapshot::read(&api, &target).is_some_and(|data| source.matches_server(&data))
            }
            None => local.is_some_and(|path| source.matches_local(&path)),
        })
    }
}

impl Desktop {
    pub(super) fn review_material_in_foundry(
        &mut self,
        key: Key,
        version: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(campaign) = self.active else { return };
        let Some(item) = self
            .materials
            .find(key)
            .filter(|item| item.version == version)
        else {
            return;
        };
        let target = key.0.then(|| remote::Target::open(self)).flatten();
        let source = FoundrySource::from_item(item, campaign, target);
        if source.present(self) {
            self.publish_foundry(source, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_receipt_omits_images_and_secrets_and_rechecks_disk() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("Notebook.json");
        let mut item = Material::new(
            Kind::Note,
            "Tide".into(),
            format!("Clue\n![[image:{}]]\n", Uuid::new_v4()),
        );
        for revealed in [false, true] {
            item.secrets.push(SecretBlock {
                id: Uuid::new_v4(),
                text: "A secret".into(),
                revealed,
            });
        }
        let source = FoundrySource::from_item(&item, Uuid::new_v4(), None);
        assert_eq!(source.body, "Clue\n[Image omitted]\n");
        assert!(!source.matches_local(&path));
        let mut book = Book::default();
        book.change(&path, |stored| stored.items.push(item))?;
        assert!(source.matches_local(&path));
        book.change(&path, |stored| stored.items[0].title = "Late change".into())?;
        assert!(!source.matches_local(&path));
        Ok(())
    }

    #[test]
    fn foundry_source_checks_origin_version_contents_and_server_access() {
        let mut item = Material::new(Kind::Note, "Tide".into(), "Clue".into());
        let private = FoundrySource::from_item(&item, Uuid::new_v4(), None);
        assert!(private.matches(&item));
        let author = Uuid::new_v4();
        item.author = Some(author);
        assert!(!private.matches(&item));
        let pinned = FoundrySource::from_item(&item, Uuid::new_v4(), None);
        let check = |user, role, v| pinned.matches_server(&Snapshot::for_test(user, role, vec![v]));
        assert!(check(author, "owner", item.clone()));
        assert!(!check(author, "viewer", item.clone()));
        assert!(!check(Uuid::new_v4(), "owner", item.clone()));
        item.version += 1;
        assert!(!check(author, "owner", item.clone()));
        item.version -= 1;
        item.text.push('!');
        assert!(!check(author, "owner", item));
    }
}
