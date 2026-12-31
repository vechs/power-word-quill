//! Recovery uses a revision vector scoped to one server, account, workspace
//! and campaign. It records what was copied without turning recovery into a
//! subscription, publishing any local drafts or retaining the account token.
use super::*;
use quill_design::composer::Kind;
use quill_sync::knowledge::ClaimStatus;

#[derive(Deserialize)]
pub(super) struct Manifest {
    version: u32,
    account: Uuid,
    campaigns: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: Uuid,
    name: String,
    grant: Option<Uuid>,
    documents: BTreeMap<Uuid, u64>,
    image_count: Option<usize>,
    document_counts: Option<Counts>,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
struct Counts {
    notes: usize,
    handouts: usize,
    knowledge: usize,
}

impl Counts {
    fn total(self) -> Option<usize> {
        self.notes
            .checked_add(self.handouts)?
            .checked_add(self.knowledge)
    }

    fn count(&mut self, kind: Kind) {
        match kind {
            Kind::Note => self.notes += 1,
            Kind::Handout => self.handouts += 1,
            Kind::Knowledge => self.knowledge += 1,
        }
    }
}

#[derive(Clone)]
pub(super) struct Revision {
    account: Uuid,
    grant: Option<Uuid>,
    documents: BTreeMap<Uuid, u64>,
    image_count: Option<usize>,
    document_counts: Option<Counts>,
}

// This is deliberately not a deserialised desktop notebook. No local paths,
// author, access, secret blocks or tools can be supplied by a server.
#[derive(Deserialize)]
pub(crate) struct Document {
    pub id: Uuid,
    version: u64,
    pub kind: Kind,
    pub title: String,
    pub text: String,
    pub category: Option<String>,
    #[serde(default)]
    pub status: ClaimStatus,
    #[serde(default)]
    pub tags: Vec<String>,
    pub session: Option<Uuid>,
    pub line: Option<Uuid>,
    pub time: Option<String>,
    #[serde(default)]
    pub citations: Vec<Citation>,
    pub event_date: Option<String>,
    pub event_end: Option<String>,
    pub progress: Option<String>,
    #[serde(default)]
    pub related: Vec<Uuid>,
    pub attachments: Option<Attachments>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Attachments {
    pub cover: Option<String>,
    #[serde(default)]
    pub images: Vec<Picture>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Picture {
    pub id: Uuid,
    pub alt: String,
    pub png: String,
}

#[derive(Deserialize)]
pub(crate) struct Citation {
    pub line: Uuid,
    pub time: String,
}

impl Inventory {
    pub(super) fn plans(&mut self, workspace: Uuid) -> StorageResult<BTreeMap<Uuid, Plan>> {
        let mut plans = BTreeMap::new();
        let Some(manifest) = &mut self.recovery else {
            return Ok(plans);
        };
        if manifest.version != 1 || manifest.account.is_nil() {
            return Err(invalid().into());
        }
        for entry in std::mem::take(&mut manifest.campaigns) {
            if entry.id.is_nil()
                || plans.contains_key(&entry.id)
                || entry.name.trim().is_empty()
                || entry
                    .document_counts
                    .is_some_and(|counts| counts.total() != Some(entry.documents.len()))
                || entry
                    .documents
                    .iter()
                    .any(|(id, rev)| id.is_nil() || *rev == 0)
            {
                return Err(invalid().into());
            }
            plans.insert(
                entry.id,
                Plan {
                    workspace,
                    id: entry.id,
                    name: entry.name,
                    rooms: false,
                    documents: false,
                    attachments: false,
                    sessions: vec![],
                    reviewed: BTreeMap::new(),
                    revision: Some(Revision {
                        account: manifest.account,
                        grant: entry.grant,
                        documents: entry.documents,
                        image_count: entry.image_count,
                        document_counts: entry.document_counts,
                    }),
                },
            );
        }
        Ok(plans)
    }
}

impl Plan {
    pub(crate) fn account(&self) -> Option<Uuid> {
        self.revision.as_ref().map(|r| r.account)
    }

    pub(crate) fn image_count(&self) -> Option<usize> {
        self.revision.as_ref().and_then(|r| r.image_count)
    }

    // Absent on older servers. Never infer kind from the title or tags.
    pub(crate) fn document_breakdown(&self) -> Option<[(&'static str, usize); 3]> {
        let counts = self.revision.as_ref()?.document_counts?;
        Some([
            ("Notes", counts.notes),
            ("Handouts", counts.handouts),
            ("Knowledge", counts.knowledge),
        ])
    }

    pub(crate) fn document_count(&self) -> usize {
        self.revision.as_ref().map_or(0, |rev| rev.documents.len())
    }

    pub(super) fn check_revision(&self, current: &Inventory) -> StorageResult<()> {
        let Some(revision) = &self.revision else {
            return Ok(());
        };
        let manifest = current.recovery.as_ref().ok_or_else(invalid)?;
        let entry = manifest
            .campaigns
            .iter()
            .find(|entry| entry.id == self.id)
            .ok_or_else(invalid)?;
        let campaign = self.id.to_string();
        // The caller compares each reviewed session and recording. Also
        // reject newly completed sessions and any changed or revoked grant.
        if manifest.version != 1
            || revision.account != manifest.account
            || entry.name != self.name
            || entry.grant != revision.grant
            || (self.documents
                && (entry.documents != revision.documents
                    || revision.document_counts.is_some()
                        && entry.document_counts != revision.document_counts))
            || (self.attachments && entry.image_count != revision.image_count)
            || current
                .catalog
                .sessions
                .iter()
                .filter(|s| s.campaign_id == campaign && !s.live)
                .count()
                != self.sessions.len()
        {
            return Err(invalid().into());
        }
        Ok(())
    }

    pub(super) fn download_documents(
        &self,
        api: &Api,
        progress: &Progress,
    ) -> StorageResult<Vec<Document>> {
        if !self.documents {
            return Ok(vec![]);
        }
        let workspace = self.workspace;
        let campaign = self.id;
        self.collect_pages(progress, |after| {
            let cursor = match (self.attachments, after) {
                (true, Some(id)) => format!("?attachments=true&after={id}"),
                (true, None) => "?attachments=true".into(),
                (false, Some(id)) => format!("?after={id}"),
                (false, None) => String::new(),
            };
            api.get_payload(&format!(
                "workspaces/{workspace}/campaigns/{campaign}/recovery{cursor}"
            ))
        })
    }

    fn collect_pages(
        &self,
        progress: &Progress,
        mut get: impl FnMut(Option<Uuid>) -> StorageResult<Vec<u8>>,
    ) -> StorageResult<Vec<Document>> {
        let revision = self.revision.as_ref().ok_or_else(invalid)?;
        let mut documents = vec![];
        let mut counts = Counts::default();
        let mut expected = revision.documents.iter();
        let mut after = None;
        let mut budget = 64 * 1024 * 1024usize;
        while expected.len() > 0 {
            progress.check()?;
            let payload = get(after)?;
            budget = budget.checked_sub(payload.len()).ok_or_else(invalid)?;
            let page: Vec<Document> = serde_json::from_slice(&payload)?;
            if page.is_empty() || page.len() > if self.attachments { 1 } else { 8 } {
                return Err(invalid().into());
            }
            for doc in page {
                if expected.next() != Some((&doc.id, &doc.version))
                    || doc.attachments.is_some() != self.attachments
                    || doc.attachments.as_ref().is_some_and(|a| {
                        a.images.len() > 4 || (!a.images.is_empty() && doc.kind == Kind::Knowledge)
                    })
                    || doc.text.len() > 1_048_576
                    || doc.title.len() > 240
                    || doc.citations.len() > 128
                    || doc.related.len() > 128
                    || doc.line.is_some() != doc.session.is_some()
                    || doc
                        .session
                        .is_some_and(|id| !self.reviewed.contains_key(&format!("{}/{id}", self.id)))
                    || doc
                        .related
                        .iter()
                        .any(|id| *id == doc.id || !revision.documents.contains_key(id))
                {
                    return Err(invalid().into());
                }
                after = Some(doc.id);
                counts.count(doc.kind);
                documents.push(doc);
                progress.documents.fetch_add(1, Ordering::Relaxed);
            }
        }
        if revision
            .document_counts
            .is_some_and(|expected| expected != counts)
        {
            return Err(invalid().into());
        }
        if self.attachments
            && let Some(expected) = revision.image_count
        {
            let actual = documents
                .iter()
                .filter_map(|d| d.attachments.as_ref())
                .map(|a| usize::from(a.cover.is_some()) + a.images.len())
                .sum::<usize>();
            if actual != expected {
                return Err(invalid().into());
            }
        }
        Ok(documents)
    }

    pub(super) fn record_snapshot(
        &self,
        folder: &Path,
        api: &Api,
        audio: bool,
    ) -> StorageResult<()> {
        let Some(revision) = &self.revision else {
            return Ok(());
        };
        let sessions = self
            .sessions
            .iter()
            .map(|s| (&s.id, &s.revision))
            .collect::<BTreeMap<_, _>>();
        let tracks = self
            .reviewed
            .iter()
            .map(|(id, tracks)| {
                (
                    id,
                    tracks
                        .iter()
                        .filter(|t| if t.room.is_some() { self.rooms } else { audio })
                        .map(|t| t.upload_id)
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        store::write(
            &folder.join("recovery.json"),
            &json!({
                "version":1, "origin_hash":digest(api.url.as_bytes()),
                "workspace":self.workspace,"campaign":self.id,"account":revision.account,
                "grant":revision.grant,"sessions":sessions,"tracks":tracks,
                "documents":self.documents.then_some(&revision.documents),
                "attachments":self.documents && self.attachments
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_pins_document_kinds_to_visible_revisions() -> StorageResult<()> {
        let workspace = Uuid::new_v4();
        let cid = Uuid::new_v4();
        let note = Uuid::new_v4();
        let mut data = json!({"id":workspace,"name":"Harbour","sessions":[],"references":[],
            "recovery":{"version":1,"account":Uuid::new_v4(),"campaigns":[
                {"id":cid,"name":"Coast","grant":null,"documents":{note.to_string():2},
                 "document_counts":{"notes":0,"handouts":1,"knowledge":0}}
            ]}
        });
        let mut inventory: Inventory = serde_json::from_value(data.clone())?;
        let mut plan = inventory
            .plans(workspace)?
            .remove(&cid)
            .ok_or_else(invalid)?;
        plan.documents = true;
        assert_eq!(
            plan.document_breakdown(),
            Some([("Notes", 0), ("Handouts", 1), ("Knowledge", 0)])
        );
        let progress = Progress::default();
        let page =
            |kind: &str| json!([{"id":note,"version":2,"kind":kind,"title":"Piers","text":"Fog."}]);
        plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&page("handout"))?))?;
        assert!(
            plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&page("note"))?))
                .is_err()
        );
        let counts = &mut data["recovery"]["campaigns"][0]["document_counts"];
        counts["handouts"] = json!(0);
        counts["notes"] = json!(1);
        assert!(
            plan.check_revision(&serde_json::from_value(data.clone())?)
                .is_err()
        );
        data["recovery"]["campaigns"][0]["document_counts"]["knowledge"] = json!(usize::MAX);
        let mut invalid: Inventory = serde_json::from_value(data)?;
        assert!(invalid.plans(workspace).is_err());
        Ok(())
    }

    #[test]
    fn campaign_checkpoint_rejects_missing_permissions_new_sessions_and_account_switches()
    -> StorageResult<()> {
        let workspace = Uuid::new_v4();
        let cid = Uuid::new_v4();
        let id = Uuid::new_v4();
        let data = json!({"id":workspace,"name":"Harbour","sessions":[],"references":[],
            "recovery":{"version":1,"account":Uuid::new_v4(),"campaigns":[
                {"id":cid,"name":"Coast","grant":null,"documents":{id.to_string():2}}
            ]}
        });
        let mut inventory: Inventory = serde_json::from_value(data.clone())?;
        let mut plan = inventory
            .plans(workspace)?
            .remove(&cid)
            .ok_or_else(invalid)?;
        plan.documents = true;
        assert_eq!(plan.image_count(), None);
        assert_eq!(plan.track_count(false), 0);
        let mut current: Inventory = serde_json::from_value(data)?;
        plan.check_revision(&current)?;
        current.catalog.sessions.push(Session {
            campaign_id: cid.to_string(),
            ..Default::default()
        });
        assert!(plan.check_revision(&current).is_err());
        current.catalog.sessions.clear();
        current.recovery.as_mut().ok_or_else(invalid)?.campaigns[0]
            .documents
            .clear();
        assert!(plan.check_revision(&current).is_err());
        plan.documents = false;
        plan.check_revision(&current)?;
        current.recovery.as_mut().ok_or_else(invalid)?.account = Uuid::new_v4();
        assert!(plan.check_revision(&current).is_err());

        let progress = Progress::default();
        assert!(
            plan.collect_pages(&progress, |_| Ok(b"[]".to_vec()))
                .is_err()
        );
        let stale = json!([{"id":id,"version":3,"kind":"note","title":"Bell","text":"A bell."}]);
        assert!(
            plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&stale)?))
                .is_err()
        );
        let mut illustrated =
            json!([{"id":id,"version":2,"kind":"note","title":"Bell","text":"A bell."}]);
        plan.documents = true;
        plan.attachments = true;
        // Older servers omit the projection. Don't report a complete copy.
        assert!(
            plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&illustrated)?))
                .is_err()
        );
        plan.revision.as_mut().ok_or_else(invalid)?.image_count = Some(1);
        illustrated[0]["attachments"] = json!({"images":[]});
        assert!(
            plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&illustrated)?))
                .is_err()
        );
        illustrated[0]["attachments"] = json!({"cover":"encoded"});
        assert_eq!(
            plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&illustrated)?))?
                .len(),
            1
        );
        plan.attachments = false;
        assert!(
            plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&illustrated)?))
                .is_err()
        );
        let invalid_link = json!([{"id":id,"version":2,"kind":"note","title":"Bell","text":"Ring","related":[Uuid::new_v4()]}]);
        assert!(
            plan.collect_pages(&progress, |_| Ok(serde_json::to_vec(&invalid_link)?))
                .is_err()
        );
        Ok(())
    }
}
