//! Single-assignment level edits. The server owns the roster and checks
//! membership, device and expected level again in its write transaction.
use super::*;
use serde_json::json;

/// A character assignment from a live campaign. Never stored in the phone cache.
#[derive(Clone, Deserialize)]
pub struct CharacterLevel {
    #[serde(skip)]
    account: String,
    #[serde(skip)]
    campaign: String,
    id: String,
    /// Character name.
    pub name: String,
    /// Account handle, to distinguish identical character names.
    pub username: String,
    /// Current value, or unset.
    #[serde(deserialize_with = "Option::deserialize")]
    pub level: Option<u8>,
    /// The roster grants level changes for this assignment.
    pub can_set_level: bool,
}

impl std::fmt::Debug for CharacterLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CharacterLevel").finish_non_exhaustive()
    }
}

impl CharacterLevel {
    fn accepts(&self, account: &str, campaign: &str, next: Option<u8>) -> bool {
        self.can_set_level
            && self.account == account
            && self.campaign == campaign
            && self.level != next
            && next.is_none_or(|n| (1..=20).contains(&n))
    }
}

pub(crate) struct Request {
    account: String,
    campaign: String,
    edit: Option<(CharacterLevel, Option<u8>)>,
    reply: mpsc::Sender<io::Result<Vec<CharacterLevel>>>,
}

impl Client {
    /// Read live assignments or set one previously read level and reload.
    /// On error the caller must re-read before offering any further edit.
    pub fn campaign_characters(
        &self,
        account: &str,
        campaign: &str,
        edit: Option<(&CharacterLevel, Option<u8>)>,
    ) -> mpsc::Receiver<io::Result<Vec<CharacterLevel>>> {
        let (reply, rx) = mpsc::channel();
        let _ = self.actions.send(Action::Roster(Box::new(Request {
            account: account.to_owned(),
            campaign: campaign.to_owned(),
            edit: edit.map(|(row, level)| (row.clone(), level)),
            reply,
        })));
        rx
    }
}

impl Remote {
    pub(super) fn roster(&self, req: &Request) {
        let result = self.read_roster(req);
        let _ = req.reply.send(result);
    }

    fn read_roster(&self, req: &Request) -> io::Result<Vec<CharacterLevel>> {
        let account = self.account.as_ref().ok_or_else(invalid)?;
        let ui = &self.reader.ui;
        let cid = req.campaign.as_str();
        if req.account.is_empty()
            || req.account != account.scope()
            || ui.account_id != req.account
            || ui.status != Status::Connected
            || !self.reader.network.active
            || self.paused()
            || !uuid(cid)
            || ui.offline.selected.as_deref() != Some(cid)
            || !ui.gm_campaigns.contains(cid)
        {
            return Err(invalid());
        }
        let path = format!("campaigns/{cid}/players");
        if let Some((row, next)) = &req.edit {
            if !row.accepts(&req.account, cid, *next) || !uuid(&row.id) {
                return Err(invalid());
            }
            let url = format!(
                "{}/api/v1/workspaces/{}/{path}/{}",
                account.origin, account.workspace.id, row.id
            );
            let response = self
                .http
                .put(url)
                .header(
                    "Authorization",
                    crate::signin::device_authorization(&account.token)?,
                )
                .header("Content-Type", "application/json")
                .send(
                    json!({"expected":row.level,"level":next})
                        .to_string()
                        .as_bytes(),
                )
                .map_err(|_| invalid())?;
            if response.status().as_u16() != 204 {
                return Err(invalid());
            }
        }
        let mut rows: Vec<CharacterLevel> = account.read(&self.http, &path)?;
        for row in &mut rows {
            if !uuid(&row.id) || row.level.is_some_and(|n| !(1..=20).contains(&n)) {
                return Err(invalid());
            }
            row.account.clone_from(&req.account);
            row.campaign.clone_from(&req.campaign);
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_matches_the_read_assignment_and_scope() {
        let mut row = CharacterLevel {
            account: "one".into(),
            campaign: "coast".into(),
            id: Uuid::new_v4().to_string(),
            name: "Rook".into(),
            username: "player".into(),
            level: Some(2),
            can_set_level: true,
        };
        for level in [None, Some(1), Some(20)] {
            assert!(row.accepts("one", "coast", level));
        }
        for level in [Some(0), Some(2), Some(21)] {
            assert!(!row.accepts("one", "coast", level));
        }
        assert!(!row.accepts("two", "coast", Some(3)));
        assert!(!row.accepts("one", "inland", Some(3)));
        row.can_set_level = false;
        assert!(!row.accepts("one", "coast", Some(3)));
    }
}
