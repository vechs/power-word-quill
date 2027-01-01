//! Local update discovery only. Sign-out still removes the account and its credential.
use super::*;
use crate::server::origin;

#[derive(Default)]
pub(in crate::ui) struct History(BTreeSet<String>);

impl History {
    fn path() -> StorageResult<PathBuf> {
        Ok(Settings::path()?.with_file_name("update-servers.json"))
    }

    pub(in crate::ui) fn load() -> Self {
        Self::path()
            .and_then(|path| Self::read(&path))
            .unwrap_or_default()
    }

    fn read(path: &std::path::Path) -> StorageResult<Self> {
        let saved = store::read::<Vec<String>>(path)?.unwrap_or_default();
        Ok(Self(saved.iter().filter_map(|url| origin(url)).collect()))
    }

    fn remember(&mut self, url: &str, path: &std::path::Path) -> StorageResult<()> {
        if let Some(base) = origin(url)
            && self.0.insert(base)
        {
            store::write(path, &self.0)?;
        }
        Ok(())
    }

    pub(super) fn previous(&self, active: Option<&str>) -> impl Iterator<Item = &String> {
        self.0
            .iter()
            .filter(move |url| Some(url.as_str()) != active)
    }

    fn forget(&mut self, path: &std::path::Path, active: Option<&str>) -> StorageResult<()> {
        let keep: BTreeSet<_> = active.and_then(origin).into_iter().collect();
        store::write(path, &keep)?;
        self.0 = keep;
        Ok(())
    }
}

impl Desktop {
    pub(in crate::ui) fn remember_update_server(&mut self, url: &str) {
        // A read-only settings folder must not prevent login. Keep the in-memory entry.
        if let Ok(path) = History::path()
            && self.update_servers.remember(url, &path).is_err()
        {
            self.error =
                Some(tr("Could not save the server address for future update checks.").into());
        }
    }

    pub(super) fn forget_update_servers(&mut self, cx: &mut Context<Self>) {
        if self.installing_release() {
            return;
        }
        let result = History::path().and_then(|path| {
            self.update_servers
                .forget(&path, self.server.connected_origin())
        });
        if self.result(result, cx).is_some() {
            self.reset_update_warning();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_only_valid_server_urls_and_forget_without_touching_login() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("servers.json");
        store::write(
            &path,
            &[
                "https://old.example/pwq/",
                "https://user:password@private.example",
                "https://host.example/?token=bad",
                "https://pwq.app/demo",
                "file:///tmp",
            ],
        )?;
        let mut history = History::read(&path)?;
        history.remember("https://OLD.example/pwq", &path)?;
        history.remember("https://old.example/other", &path)?;
        let mut restored = History::read(&path)?;
        let active = Some("https://old.example/other");
        assert_eq!(restored.previous(None).count(), 2);
        assert_eq!(
            restored.previous(active).next().map(String::as_str),
            Some("https://old.example/pwq")
        );
        restored.forget(&path, active)?;
        assert_eq!(History::read(&path)?.previous(None).count(), 1);
        restored.forget(&path, None)?;
        assert!(History::read(&path)?.0.is_empty());
        Ok(())
    }
}
