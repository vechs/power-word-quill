//! Shared local destinations for sign-in and release compatibility checks.
use super::*;
pub(in crate::ui) use signin::Servers;

fn path() -> StorageResult<PathBuf> {
    Ok(Settings::path()?.with_file_name("saved-servers.json"))
}

pub(in crate::ui) fn load() -> Servers {
    path()
        .and_then(|p| store::read::<Servers>(&p))
        .ok()
        .flatten()
        .unwrap_or_default()
        .validated()
}

impl Desktop {
    pub(super) fn persist_servers(&mut self) {
        if path()
            .and_then(|p| store::write(&p, &self.saved_servers))
            .is_err()
        {
            self.error = Some(tr("Could not save the server list on this device.").into());
        }
    }

    pub(super) fn save_destination(&mut self, cx: &mut Context<Self>) {
        if self.server.busy || self.server.account.is_some() || self.server.location.is_some() {
            return;
        }
        let base = self.server.address.read(cx).as_str().to_owned();
        let name = self.server.server_name.read(cx).as_str().to_owned();
        if let Some(url) = self.saved_servers.save(&base, &name) {
            let selected = self
                .saved_servers
                .custom()
                .find(|s| s.url == url)
                .map(signin::SavedServer::location);
            self.persist_servers();
            self.server.destination(selected, cx);
        } else {
            self.error = Some(
                tr("Enter a valid self-hosted server URL that is not a built-in destination.")
                    .into(),
            );
        }
        cx.notify();
    }

    pub(in crate::ui) fn remove_destination(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.server.busy || self.server.account.is_some() || !self.saved_servers.remove(url) {
            return;
        }
        self.persist_servers();
        if self
            .server
            .location
            .as_ref()
            .is_some_and(|entry| entry.url == url)
        {
            self.server.destination(self.saved_servers.preferred(), cx);
        }
        self.reset_update_warning();
        cx.notify();
    }

    pub(in crate::ui) fn forget_update_servers(&mut self, cx: &mut Context<Self>) {
        if self.installing_release() {
            return;
        }
        self.saved_servers
            .clear_history(self.server.connected_origin());
        self.persist_servers();
        self.reset_update_warning();
        cx.notify();
    }
}
