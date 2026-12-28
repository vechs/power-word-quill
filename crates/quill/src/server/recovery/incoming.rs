//! One new, completed, authorised session per cycle. Never replace an existing
//! package or use the absence of a local file as evidence of a deletion.
use super::*;
use std::fs;

pub(crate) struct Incoming {
    staging: tempfile::TempDir,
    folder: PathBuf,
    campaign: Uuid,
    session: Uuid,
    version: u64,
    baseline: tempfile::NamedTempFile,
}

fn vacant(folder: &Path, id: Uuid) -> StorageResult<bool> {
    if folder.is_symlink() || folder.parent().is_none_or(Path::is_symlink) {
        return Err(invalid().into());
    }
    let legacy = format!("{}.jsonl", id.to_string().to_uppercase());
    for dir in [
        folder.to_owned(),
        folder.join("Bin"),
        folder.join("SharedAudio"),
    ] {
        if dir.is_symlink() {
            return Err(invalid().into());
        }
        // Also honour lowercase UUIDs from legacy archives on Linux.
        if !dir.try_exists()? {
            continue;
        }
        for item in fs::read_dir(dir)? {
            let path = item?.path();
            if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("jsonl" | "session")
            ) && path
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|s| Uuid::parse_str(s).ok())
                == Some(id)
            {
                return Ok(false);
            }
        }
    }
    let feed = folder.parent().ok_or_else(invalid)?.join(legacy);
    Ok(!feed.is_symlink() && !feed.try_exists()?)
}

impl Engine {
    pub(in crate::server) fn incoming(
        &mut self,
        folder: &Path,
        remote: &Revisions,
        sessions: &BTreeMap<Uuid, &Session>,
    ) -> StorageResult<Option<Incoming>> {
        let campaign = self.profile.campaign;
        let cid = campaign.to_string();
        self.transient
            .retain(|id, _| remote.sessions.iter().any(|r| r.id == *id));
        for item in remote.sessions.iter().filter(|r| r.campaign_id == cid) {
            let id = Uuid::parse_str(item.id.split_once('/').ok_or_else(invalid)?.1)?;
            if !self.profile.scope.includes(id)
                || self.heads.contains_key(&id)
                || sessions.contains_key(&id)
                || self.transient.get(&item.id) == Some(&item.revision)
                || self.dir.join(format!("{id}.json")).try_exists()?
                || !vacant(folder, id)?
            {
                continue;
            }
            let published: Published = self
                .api
                .get(&format!("{}/sessions/{campaign}/{id}", self.workspace))?;
            if published.id != id
                || published.campaign_id != campaign
                || published.version.to_string() != item.revision
            {
                return Err(invalid().into());
            }
            if published.live {
                self.transient
                    .insert(item.id.clone(), item.revision.clone());
                continue;
            }
            let staged = self.prepare_session(folder, &published)?;
            // Verify both the current grant and the exact downloaded revision
            // after writing the potentially large journal. No audio or secrets.
            if !self.owner_matches()? {
                return Err(invalid().into());
            }
            let current: Revisions = self
                .api
                .get(&format!("{}/catalog?revisions={campaign}", self.workspace))?;
            if current.versions(&cid)?.get(item.id.as_str()) != Some(&published.version) {
                return Err(invalid().into());
            }
            self.api.check_active()?;
            return Ok(Some(staged));
        }
        Ok(None)
    }

    fn prepare_session(&self, folder: &Path, published: &Published) -> StorageResult<Incoming> {
        let campaign = self.profile.campaign;
        let id = published.id;
        if published.live
            || published.campaign_id != campaign
            || id.is_nil()
            || published.version == 0
        {
            return Err(invalid().into());
        }
        let staging = tempfile::Builder::new()
            .prefix(".pwq-pull-")
            .tempdir_in(&self.profile.root)?;
        let library = store::Library {
            folder: staging.path().join(".callnotes"),
        };
        published.write(&library, store::now())?;
        // A recovery can normalise time, offset or markup. Fingerprint the
        // *local* projection so that these changes never echo to the server.
        let session = Session {
            name: published.name.clone(),
            revision: digest(storage::session_revision(&library.folder, id)?.as_bytes()),
            ..Default::default()
        };
        let snapshot = review::Snapshot::read(&library, id, &session)?;
        archive::directory(&self.dir)?;
        let mut baseline = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(
            &mut baseline,
            &Baseline {
                rows: review::rows(&snapshot.lines)?,
                pending: None,
            },
        )?;
        baseline.as_file().sync_all()?;
        Ok(Incoming {
            staging,
            folder: folder.to_owned(),
            campaign,
            session: id,
            version: published.version,
            baseline,
        })
    }

    /// Commit only from the desktop writer after rechecking selection and scope.
    pub(crate) fn install_session(
        &mut self,
        staged: Incoming,
        root: &Path,
        campaign: &campaigns::Campaign,
    ) -> StorageResult<()> {
        let id = staged.session;
        self.api.check_active()?;
        if !self.profile.scope.receive_sessions
            || self.profile.scope.paused
            || !self.profile.scope.includes(id)
            || self.heads.contains_key(&id)
            || self.profile.root != root
            || campaign.id != staged.campaign
            || campaign.id != self.profile.campaign
            || root.join(&campaign.name).join(".callnotes") != staged.folder
        {
            return Err(invalid().into());
        }
        let folder = staged.folder;
        if !vacant(&folder, id)? {
            return Err(invalid().into());
        }
        let _lock = archive::session_edit(&folder, id)?;
        let source = store::Library {
            folder: staged.staging.path().join(".callnotes"),
        };
        let output = store::Library { folder };
        if !vacant(&output.folder, id)? {
            return Err(invalid().into());
        }
        let base = self.dir.join(format!("{id}.json"));
        staged.baseline.persist_noclobber(&base)?;
        let package = archive::package(&output.folder, id);
        if let Err(error) = fs::rename(archive::package(&source.folder, id), &package) {
            let _ = fs::remove_file(base);
            return Err(error.into());
        }
        self.heads.insert(
            id,
            Head {
                version: staged.version,
                ..Default::default()
            },
        );
        store::write(&self.dir.join("heads.json"), &self.heads)?;
        // Publish an already flushed file only if absent. The normal feed
        // recovery pass also handles filesystems that cannot hard-link.
        if let Err(e) = fs::hard_link(source.feed_path(id), output.feed_path(id))
            && e.kind() == io::ErrorKind::AlreadyExists
        {
            return Err(invalid().into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::tests::{Fixture, test_engine};

    #[test]
    fn incoming_requires_fresh_grants_and_a_vacant_destination() -> StorageResult<()> {
        let fixture = Fixture::new()?;
        let mut engine = test_engine(&fixture)?;
        assert!(!engine.profile.scope.receive_sessions);
        engine.profile.scope.receive_sessions = true;
        let root = engine.profile.root.clone();
        let campaign = campaigns::load(&root)?
            .into_iter()
            .find(|c| c.id == engine.profile.campaign)
            .ok_or_else(invalid)?;
        let library = store::Library {
            folder: root.join(&campaign.name).join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let anchor = Uuid::new_v4();
        let mut published = Published {
            id,
            campaign_id: campaign.id,
            version: 4,
            live: true,
            name: "Crossing".into(),
            session_start: Some(100.),
            lines: vec![
                json!({"id":anchor, "speaker":"Taylor", "tag":"unclassified", "text":"Cloud only",
                "source":"Discord", "start_ms":5500, "recording_offset_ms":3200, "notes":[]}),
            ],
        };
        assert!(engine.prepare_session(&library.folder, &published).is_err());
        published.live = false;
        let staged = engine.prepare_session(&library.folder, &published)?;
        engine.profile.scope.paused = true;
        assert!(engine.install_session(staged, &root, &campaign).is_err());
        assert!(vacant(&library.folder, id)?);
        engine.profile.scope.paused = false;
        let staged = engine.prepare_session(&library.folder, &published)?;
        let existing = library.feed_path(id);
        fs::write(&existing, "local")?;
        assert!(engine.install_session(staged, &root, &campaign).is_err());
        assert_eq!(fs::read_to_string(&existing)?, "local");
        fs::remove_file(existing)?;
        let staged = engine.prepare_session(&library.folder, &published)?;
        engine.install_session(staged, &root, &campaign)?;
        assert!(!vacant(&library.folder, id)?);
        assert_eq!(engine.heads[&id].version, 4);
        let data = library.load(false)?;
        let line = data
            .lines
            .iter()
            .find(|r| r.id == anchor)
            .ok_or_else(invalid)?;
        assert_eq!(line.session, id);
        assert_eq!(line.text, "Cloud only");
        assert!(library.feed_path(id).is_file());
        assert_eq!(data.lines.len(), 2);
        Ok(())
    }
}
