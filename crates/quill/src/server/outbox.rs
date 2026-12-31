//! The journal and saved acknowledgements are the outbox. A preview does not
//! store another copy of the transcript or issue any authenticated request.
use super::*;

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Outbox {
    /// Included sessions for which the current policy allows at least one
    /// recording source. This is not an upload or availability receipt.
    pub selected_audio: usize,
    pub confirmed: usize,
    pub excluded: usize,
    pub new: usize,
    pub changed: usize,
    pub withdrawals: usize,
}

impl Profile {
    // A marker must target the exact acknowledged publication, including
    // references and local edits. Never substitute the newest server version.
    pub(crate) fn marker_version(&self, id: Uuid) -> StorageResult<u64> {
        if self.scope.paused || !self.scope.includes(id) {
            return Err(invalid().into());
        }
        let mut catalog = sync_archive::scoped_library(
            self.root.clone(),
            Arc::new(Mutex::new(None)),
            Some(self.campaign),
        )
        .catalog()?;
        let campaign = self.campaign.to_string();
        let target = format!("{campaign}/{id}");
        let session = catalog
            .sessions
            .iter()
            .find(|s| s.id == target && s.campaign_id == campaign && !s.live)
            .ok_or_else(invalid)?;
        catalog.references.retain(|r| r.campaign_id == campaign);
        let revision = stamp(&(session, stamp(&catalog.references)?))?;
        let heads: BTreeMap<Uuid, Head> =
            store::read(&self.directory()?.join("heads.json"))?.ok_or_else(invalid)?;
        Ok(heads
            .get(&id)
            .filter(|h| !h.deleted && h.version > 0 && h.revision == revision)
            .ok_or_else(invalid)?
            .version)
    }

    pub fn pending_sessions(&self, live: Option<(Uuid, Uuid)>) -> StorageResult<Outbox> {
        let source = sync_archive::scoped_library(
            self.root.clone(),
            Arc::new(Mutex::new(live)),
            Some(self.campaign),
        );
        let catalog = source.catalog()?;
        let heads = store::read(&self.directory()?.join("heads.json"))?.unwrap_or_default();
        let folder = campaigns::load(&self.root)?
            .into_iter()
            .find(|c| c.id == self.campaign)
            .ok_or_else(invalid)?;
        let bin = self.root.join(folder.name).join(".callnotes/Bin");
        self.outbox(catalog, &heads, &bin)
    }

    fn outbox(
        &self,
        mut catalog: Catalog,
        heads: &BTreeMap<Uuid, Head>,
        bin: &Path,
    ) -> StorageResult<Outbox> {
        let mut pending = Outbox::default();
        let mut active = std::collections::BTreeSet::new();
        let campaign = self.campaign.to_string();
        catalog.references.retain(|row| row.campaign_id == campaign);
        let refs = stamp(&catalog.references)?;
        let uploads = self.uploads_audio();
        for session in &catalog.sessions {
            if session.campaign_id != campaign {
                continue;
            }
            let (cid, sid) = session.id.split_once('/').ok_or_else(invalid)?;
            let id = Uuid::parse_str(sid)?;
            if cid != campaign || id.is_nil() || !active.insert(id) {
                return Err(invalid().into());
            }
            if self.scope.includes(id) {
                if uploads && self.shares_recording(id) {
                    pending.selected_audio += 1;
                }
                match heads.get(&id) {
                    Some(head) if !head.deleted => {
                        if head.revision != stamp(&(session, &refs))? {
                            pending.changed += 1;
                        } else {
                            pending.confirmed += 1;
                        }
                    }
                    _ => pending.new += 1,
                }
            } else {
                pending.excluded += 1;
            }
        }
        pending.withdrawals = heads
            .iter()
            .filter(|&(id, head)| {
                !head.deleted
                    && self.scope.includes(*id)
                    && !active.contains(id)
                    && archive::package(bin, *id).is_dir()
            })
            .count();
        Ok(pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_preview_is_scoped_and_requires_a_positive_bin_marker() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let cid = Uuid::new_v4();
        let id = Uuid::new_v4();
        let session = Session {
            campaign_id: cid.to_string(),
            id: format!("{cid}/{id}"),
            ..Default::default()
        };
        let mut profile = Profile {
            campaign: cid,
            url: "https://quill.example".into(),
            workspace: serde_json::from_value(
                json!({"id":Uuid::new_v4(),"name":"Demo","role":"owner"}),
            )?,
            root: root.path().to_owned(),
            recordings: false,
            scope: Scope {
                paused: true,
                ..Default::default()
            },
        };
        let sample = Catalog {
            sessions: vec![session],
            ..Default::default()
        };
        assert_eq!(
            profile
                .outbox(sample.clone(), &BTreeMap::new(), root.path())?
                .new,
            1
        );
        let heads = BTreeMap::from([(
            id,
            Head {
                version: 1,
                ..Default::default()
            },
        )]);
        assert_eq!(
            profile.outbox(sample.clone(), &heads, root.path())?.changed,
            1
        );
        assert_eq!(
            profile.outbox(Catalog::default(), &heads, root.path())?,
            Outbox::default()
        );
        std::fs::create_dir_all(archive::package(root.path(), id))?;
        assert_eq!(
            profile
                .outbox(Catalog::default(), &heads, root.path())?
                .withdrawals,
            1
        );
        // Check allocation even while paused without probing audio paths.
        profile.scope.selected_recordings = Some([id, Uuid::new_v4()].into_iter().collect());
        assert_eq!(
            profile
                .outbox(sample.clone(), &heads, root.path())?
                .selected_audio,
            1
        );
        profile.scope.omit_microphone = true;
        profile.scope.omit_speaker = true;
        profile.scope.omit_mixed = true;
        assert_eq!(
            profile
                .outbox(sample.clone(), &heads, root.path())?
                .selected_audio,
            0
        );
        profile.scope.omit_microphone = false;
        profile.scope.sessions = Some(Default::default());
        assert_eq!(
            profile.outbox(Catalog::default(), &heads, root.path())?,
            Outbox::default()
        );
        assert_eq!(
            profile.outbox(sample, &heads, root.path())?,
            Outbox {
                excluded: 1,
                ..Default::default()
            }
        );
        Ok(())
    }
}
