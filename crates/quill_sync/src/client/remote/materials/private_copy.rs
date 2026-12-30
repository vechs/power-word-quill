//! An explicit, text-only mirror. Never widen a private copy's audience or
//! erase attachments, links or hidden fields when the destination changes.
use super::*;

pub(super) struct Write {
    pub(super) account: String,
    pub(super) author: String,
    pub(super) id: String,
    pub(super) base: u64,
    role: String,
    title: String,
    text: String,
}

impl SharedMaterials {
    /// A new ID must be vacant. An existing copy must be the author's
    /// unchanged, plain Only Me note, even if some fields were redacted.
    pub fn private_copy_target(&self, id: &str, base: u64) -> bool {
        if !self.writable || !uuid(id) || !uuid(&self.user_id) || !uuid(&self.campaign) {
            return false;
        }
        let mut matches = self.items.iter().filter(|item| item.id == id);
        let Some(item) = matches.next() else {
            return base == 0;
        };
        matches.next().is_none()
            && base > 0
            && item.version == base
            && item.author == self.user_id
            && item.kind == "note"
            && item.visibility == "private"
            && item.private_sync
            && item.recipients.is_empty()
            && item.session.is_none()
            && item.line.is_none()
            && item.source_version.is_none()
            && item.tags.is_empty()
            && item.related.is_empty()
            && item.images.is_empty()
            && !item.has_image
            && item.secrets.is_empty()
            && item.pending_edits == 0
    }
}

impl Write {
    pub(super) fn payload(&self, shared: &SharedMaterials) -> io::Result<Value> {
        if self.author != shared.user_id
            || self.role != shared.role
            || !shared.private_copy_target(&self.id, self.base)
            || self.title.trim().is_empty()
            || self.title.len() > 240
            || self.text.trim().is_empty()
            || self.text.len() > 1_048_576
            || self.title.contains('\0')
            || self.text.contains('\0')
        {
            return Err(invalid());
        }
        Ok(json!({
            "kind":"note","title":self.title,"text":self.text,
            "visibility":"private","recipients":[],"base":self.base,
            "create_only":self.base == 0,"tags":[],"related":[],
            "private_relations":{},"expected_related":[],"png":"","images":[]
        }))
    }
}

impl Client {
    /// Queue the explicitly reviewed title and body under a previously
    /// reserved server UUID. Success means queued, never an acknowledgement.
    pub fn link_private_copy(
        &self,
        reviewed: &ClientState,
        id: &str,
        base: u64,
        title: &str,
        text: &str,
    ) -> bool {
        let shared = &reviewed.shared;
        let current = self.state();
        if shared.busy
            || reviewed.campaign_paused(&shared.campaign)
            || current.campaign_paused(&shared.campaign)
            || !current.shared.private_copy_target(id, base)
        {
            return false;
        }
        let copy = Write {
            account: reviewed.account_id.clone(),
            author: shared.user_id.clone(),
            role: shared.role.clone(),
            id: id.into(),
            base,
            title: title.into(),
            text: text.into(),
        };
        copy.payload(shared).is_ok()
            && self.reviewed_write(reviewed, Operation::PrivateCopy(Box::new(copy)))
    }
}

// Return only an acknowledgement. No server content or grants are cached
// by this channel, and dropping the foreground comparison discards the reply.
pub(crate) struct VerifyCopy {
    anchor: peer::Anchor,
    title: String,
    body: String,
    result: mpsc::Sender<()>,
}

impl VerifyCopy {
    fn allowed(&self, state: &ClientState) -> bool {
        let shared = &state.shared;
        !shared.busy
            && !state.campaign_paused(&shared.campaign)
            && self.anchor.current(state).is_some_and(|item| {
                item.private_pull
                    && shared.private_copy_target(&item.id, item.version)
                    && self.title == digest(item.title.as_bytes())
                    && self.body == digest(item.text.as_bytes())
            })
    }
}

impl Client {
    /// Recheck the reviewed private revision and its effective copy permission
    /// over HTTPS. A disconnected receiver never authorises a local save.
    pub fn verify_private_copy(
        &self,
        reviewed: &ClientState,
        id: &str,
        version: u64,
    ) -> Option<mpsc::Receiver<()>> {
        let anchor = peer::Anchor::new(reviewed, id, version)?;
        let item = anchor.current(reviewed)?;
        let (result, rx) = mpsc::channel();
        let check = VerifyCopy {
            title: digest(item.title.as_bytes()),
            body: digest(item.text.as_bytes()),
            anchor,
            result,
        };
        if !check.allowed(reviewed) || !check.allowed(&self.state()) {
            return None;
        }
        self.actions
            .send(Action::VerifyCopy(Box::new(check)))
            .ok()?;
        Some(rx)
    }
}

impl Remote {
    pub(crate) fn verify_copy(&mut self, check: &VerifyCopy) -> io::Result<()> {
        if self.reader.network.active
            && check.allowed(&self.reader.ui)
            && self
                .account
                .as_ref()
                .is_some_and(|a| a.scope() == self.reader.ui.account_id)
        {
            self.refresh_materials()?;
            if check.allowed(&self.reader.ui) {
                let _ = check.result.send(());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_owned_notes_can_follow_a_create_only_write() {
        let mut shared = SharedMaterials {
            campaign: Uuid::new_v4().to_string(),
            role: "player".into(),
            user_id: Uuid::new_v4().to_string(),
            writable: true,
            ..Default::default()
        };
        let mut copy = Write {
            account: "account".into(),
            author: shared.user_id.clone(),
            role: shared.role.clone(),
            id: Uuid::new_v4().to_string(),
            base: 0,
            title: "Harbour".into(),
            text: "At dawn".into(),
        };
        assert_eq!(
            copy.payload(&shared).expect("new copy"),
            json!({"kind":"note","title":"Harbour","text":"At dawn","base":0,
                   "visibility":"private","recipients":[],"create_only":true,
                   "tags":[],"related":[],"private_relations":{},"expected_related":[],
                   "png":"","images":[]})
        );
        shared.items.push(SharedMaterial {
            id: copy.id.clone(),
            version: 1,
            author: shared.user_id.clone(),
            visibility: "private".into(),
            kind: "note".into(),
            private_sync: true,
            ..Default::default()
        });
        assert!(copy.payload(&shared).is_err());
        copy.base = 1;
        let body = copy.payload(&shared).expect("update");
        assert_eq!(body["base"], 1);
        assert_eq!(body["create_only"], false);
        let changes: [fn(&mut SharedMaterial); 8] = [
            |m| m.author = Uuid::new_v4().to_string(),
            |m| m.version += 1,
            |m| m.visibility = "campaign".into(),
            |m| m.pending_edits = 1,
            |m| m.private_sync = false,
            |m| m.has_image = true,
            |m| m.tags.push("tag".into()),
            |m| m.related.push(Uuid::new_v4().to_string()),
        ];
        for change in changes {
            let mut other = shared.clone();
            change(&mut other.items[0]);
            assert!(copy.payload(&other).is_err());
        }
        shared.items.clear();
        assert!(copy.payload(&shared).is_err());
    }
}
