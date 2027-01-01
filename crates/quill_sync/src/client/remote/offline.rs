//! Campaign switches are serialised with requests by the reader worker.
//! Store the selected scope alongside pauses so restart cannot resume it.
use super::*;
use std::collections::BTreeSet;

/// Opaque server account preferences for this reader.
#[derive(Default, Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Offline {
    pub(super) account: String,
    #[serde(default)]
    pub(super) queue: edits::drafts::Queue,
    pub(super) selected: Option<String>,
    paused: BTreeSet<String>,
}

impl ClientState {
    /// Whether the server reader has been explicitly paused for this campaign.
    pub fn campaign_paused(&self, campaign: &str) -> bool {
        !self.account_id.is_empty()
            && self.account_id == self.offline.account
            && self.offline.paused.contains(campaign)
    }
}

impl Client {
    /// Change the visible server campaign, or explicitly pause or resume it.
    /// Local Sync ignores this command. The account is checked again on receipt.
    pub fn campaign_connection(&self, account: &str, campaign: &str, paused: Option<bool>) {
        let _ = self
            .actions
            .send(Action::Campaign(account.into(), campaign.into(), paused));
    }
}

impl Remote {
    pub(super) fn paused(&self) -> bool {
        let ui = &self.reader.ui;
        ui.offline
            .selected
            .as_deref()
            .is_some_and(|id| ui.campaign_paused(id))
    }

    pub(super) fn choose_campaign(
        &mut self,
        account: &str,
        campaign: &str,
        pause: Option<bool>,
    ) -> io::Result<()> {
        let ui = &self.reader.ui;
        if account.is_empty()
            || account != ui.account_id
            || !uuid(campaign)
            || !ui
                .catalog
                .as_ref()
                .is_some_and(|c| c.sessions.iter().any(|s| s.campaign_id == campaign))
        {
            return Ok(());
        }
        let mut next = ui.offline.clone();
        if pause.is_some() && next.selected.as_deref() != Some(campaign) {
            return Ok(());
        }
        next.account = account.into();
        next.selected = Some(campaign.into());
        match pause {
            Some(true) => {
                next.paused.insert(campaign.into());
            }
            Some(false) => {
                next.paused.remove(campaign);
            }
            None => {}
        }
        if next == ui.offline {
            return Ok(());
        }
        let previous = self.paused();
        self.reader
            .cache
            .write("offline", &next)
            .inspect_err(|_| self.reader.ui.status = Status::StorageError)?;
        if self.reader.ui.offline.selected != next.selected {
            self.reader.action(Action::Open(None))?;
            self.reader.ui.shared = Arc::default();
        }
        self.reader.ui.offline = next;
        self.reader.ui.edits = None;
        self.reader.ui.access = None;
        self.review = None;
        self.playback = None;
        if self.paused() {
            self.reader.ui.status = Status::Offline;
            self.reader.ui.loading = false;
            self.socket = None;
            self.suspend_materials();
        } else if previous {
            self.reader.ui.status = Status::Connecting;
        }
        self.refresh = Instant::now();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn encrypted_pause_is_campaign_scoped_and_survives_restart() -> io::Result<()> {
        let home = tempfile::tempdir()?;
        let key = [13; 32];
        let w = Uuid::new_v4();
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let mut app = Remote::restore(home.path(), &key)?;
        let user = Account {
            origin: "https://example.invalid".into(),
            token: "fixture".into(),
            workspace: serde_json::from_value(
                json!({"id":w,"name":"Fixture","role":"editor","user_id":Uuid::new_v4()}),
            )?,
        };
        let account = user.scope();
        let sessions=[&a,&b].map(|c|json!({"id":format!("{c}/{}",Uuid::new_v4()),"campaign_id":c,"campaign":"Test","name":"One","revision":"5","live":false}));
        let catalog = serde_json::from_value(
            json!({"id":w,"name":"Test","references":[],"sessions":sessions}),
        )?;
        app.reader.cache.write("account", &user)?;
        app.reader
            .receive(Ok(Received::Data(Event::Catalog(catalog))))?;
        let mut app = Remote::restore(home.path(), &key)?;
        app.choose_campaign(&account, &a, None)?;
        app.choose_campaign("wrong", &a, Some(true))?;
        assert!(!app.paused());
        app.choose_campaign(&account, &a, Some(true))?;
        let mut app = Remote::restore(home.path(), &key)?;
        assert!(app.paused());
        app.action(Action::Active(true))?;
        app.tick()?;
        assert_eq!(app.reader.ui.status, Status::Offline);
        app.choose_campaign(&account, &b, None)?;
        assert!(!app.paused());
        app.choose_campaign(&account, &a, Some(false))?;
        assert!(app.reader.ui.campaign_paused(&a));
        app.choose_campaign(&account, &a, None)?;
        assert!(app.paused());
        app.choose_campaign(&account, &a, Some(false))?;
        assert!(!Remote::restore(home.path(), &key)?.paused());
        Ok(())
    }
}
