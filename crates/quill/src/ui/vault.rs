use super::*;

#[derive(Default)]
pub(super) struct Monitor {
    token: Option<String>,
    next: Option<Instant>,
    running: bool,
    last_error: Option<String>,
}

impl Monitor {
    pub(super) fn reset(&mut self) {
        self.next = None;
        self.token = None;
        self.last_error = None;
    }
}

impl Desktop {
    pub(super) fn poll_vault(&mut self, cx: &mut Context<Self>) {
        if self.vault_scan.running
            || self.importing_references
            || self.importing_zip
            || self
                .vault_scan
                .next
                .is_some_and(|next| Instant::now() < next)
        {
            return;
        }
        let (Some(id), Some(library)) = (self.active, self.library()) else {
            return;
        };
        let vault = self.settings.whisper_vaults.get(&id).cloned();
        let previous = self.vault_scan.token.clone();
        if vault.is_none() && previous.is_some() {
            return;
        }
        let source = vault.clone();
        let folder = library.folder.clone();
        self.vault_scan.running = true;
        let job = self.runtime.spawn_blocking(move || {
            reference_files::refresh(&folder, source.as_deref(), previous.as_deref())
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                view.vault_scan.running = false;
                if view.active != Some(id)
                    || view.settings.whisper_vaults.get(&id) != vault.as_ref()
                    || view
                        .library()
                        .is_none_or(|current| current.folder != library.folder)
                {
                    return;
                }
                view.vault_scan.next = Some(Instant::now() + Duration::from_secs(4));
                match result {
                    Ok(Some((token, warnings))) => {
                        view.vault_scan.last_error = None;
                        if let Some(updated) =
                            view.result(ReferenceLibrary::load(&library.folder), cx)
                        {
                            view.reference_reader.refresh(&updated, cx);
                            view.references = updated;
                            view.invalidate_passages();
                            view.vault_scan.token = Some(token);
                        }
                        if let Some(issue) = warnings.first() {
                            view.error = Some(crate::i18n::tr_format!(
                                "Vault reference · {issue}",
                                [issue]
                            ));
                        }
                        cx.notify();
                    }
                    Ok(None) => view.vault_scan.last_error = None,
                    Err(error) => {
                        if view.vault_scan.last_error.as_ref() != Some(&error) {
                            view.error = Some(crate::i18n::tr_format!(
                                "Vault references · {error}",
                                [error]
                            ));
                            view.vault_scan.last_error = Some(error);
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach();
    }
}
