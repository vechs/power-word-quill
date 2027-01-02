//! A single signed-in server account can publish several local campaigns.
//! Selection only changes which settings appear. Match callbacks by ID even
//! when another campaign has been opened during an upload.
use super::*;
use std::path::Path;

// Legacy profiles lack stable identity, so they can only share their original workspace.
fn compatible(first: &Workspace, other: &Workspace) -> bool {
    match (first.user_id, other.user_id) {
        (Some(a), Some(b)) => !a.is_nil() && a == b,
        (None, None) => first.id == other.id,
        _ => false,
    }
}

fn valid_links(links: &[Profile]) -> bool {
    let Some(first) = links.first() else {
        return false;
    };
    let mut seen = std::collections::BTreeSet::new();
    links.iter().all(|p| {
        p.url == first.url
            && compatible(&first.workspace, &p.workspace)
            && p.root == first.root
            && seen.insert(p.campaign)
            && p.workspace.owns(p.campaign)
    })
}

impl Saved {
    // Never let an old Recheck button import a new account or expand the
    // publication list. Switching campaigns can reorder the same links.
    fn matches<'a>(&self, origin: &str, mut profiles: impl Iterator<Item = &'a Profile>) -> bool {
        let saved = match self {
            Self::Account { signed_in } => return signed_in == origin && profiles.next().is_none(),
            Self::Publishing(profile) => std::slice::from_ref(profile.as_ref()),
            Self::Campaigns { campaigns } => campaigns.as_slice(),
        };
        if !valid_links(saved) || saved[0].url != origin {
            return false;
        }
        let mut pending = saved
            .iter()
            .map(|p| (p.campaign, p))
            .collect::<std::collections::BTreeMap<_, _>>();
        profiles.all(|p| {
            pending.remove(&p.campaign).is_some_and(|expected| {
                expected.url == p.url
                    && expected.root == p.root
                    && expected.workspace.id == p.workspace.id
                    && expected.workspace.user_id == p.workspace.user_id
                    && expected.recordings == p.recordings
                    && expected.scope == p.scope
            })
        }) && pending.is_empty()
    }
}

impl Panel {
    pub(in crate::ui) fn still_saved(&self, url: &str) -> bool {
        self.account.as_deref() == Some(url)
            && Saved::read().is_some_and(|saved| {
                saved.matches(url, self.links().filter_map(|link| link.profile.as_ref()))
            })
    }

    pub(super) fn links(&self) -> impl Iterator<Item = &Publication> {
        std::iter::once(&self.current).chain(self.others.iter())
    }
    fn links_mut(&mut self) -> impl Iterator<Item = &mut Publication> {
        std::iter::once(&mut self.current).chain(self.others.iter_mut())
    }
    pub(super) fn publication(&self, id: Uuid) -> Option<&Publication> {
        self.links()
            .find(|l| l.profile.as_ref().is_some_and(|p| p.campaign == id))
    }
    pub(super) fn publication_mut(&mut self, id: Uuid) -> Option<&mut Publication> {
        self.links_mut()
            .find(|l| l.profile.as_ref().is_some_and(|p| p.campaign == id))
    }
    pub(in crate::ui) fn focus_publication(&mut self, active: Option<Uuid>) {
        if self.publishes(active) {
            return;
        }
        if let Some(slot) = self.others.iter_mut().find(|l| {
            l.profile
                .as_ref()
                .is_some_and(|p| Some(p.campaign) == active)
        }) {
            std::mem::swap(&mut self.current, slot);
            self.metadata_read = None;
            self.metadata = None;
            self.clear_confirmation();
        }
    }
    pub(super) fn restore_profiles(
        &mut self,
        mut links: Vec<Profile>,
        active: Option<Uuid>,
    ) -> String {
        if !valid_links(&links) {
            return String::new();
        }
        let first = links.remove(0);
        let url = first.url.clone();
        self.current = Publication {
            profile: Some(first),
            ..Default::default()
        };
        self.others = links
            .into_iter()
            .map(|p| Publication {
                profile: Some(p),
                ..Default::default()
            })
            .collect();
        self.focus_publication(active);
        url
    }
    pub(super) fn save_profiles(&self, updated: &Profile) -> StorageResult<()> {
        let mut links: Vec<_> = self
            .links()
            .filter_map(|l| l.profile.as_ref())
            .filter(|p| p.campaign != updated.campaign)
            .cloned()
            .collect();
        links.push(updated.clone());
        if !valid_links(&links) {
            return Err(std::io::Error::other(tr("Campaign unavailable")).into());
        }
        store::write(&config_file()?, &Saved::Campaigns { campaigns: links })
    }
    pub(super) fn connect_publications(&mut self, api: &Api) {
        for link in self.links_mut() {
            if let Some(profile) = &link.profile {
                match Engine::new(profile.clone(), api.clone()) {
                    Ok(engine) => {
                        link.engine = Some(engine);
                        link.status = "Connecting…";
                    }
                    Err(issue) => {
                        link.engine = None;
                        link.status = issue.status();
                    }
                }
            }
        }
    }
    pub(super) fn next_upload(
        &mut self,
        root: &Path,
        campaigns: &[Campaign],
    ) -> Option<(Uuid, Engine)> {
        let now = Instant::now();
        // Pick the oldest due link. A busy recording or an unresolved
        // conflict must never starve another campaign or start parallel jobs.
        let link = self
            .links_mut()
            .filter(|link| {
                link.next <= now
                    && link.engine.is_some()
                    && link.review.is_none()
                    && link.profile.as_ref().is_some_and(|p| {
                        !p.scope.paused
                            && p.root == root
                            && campaigns.iter().any(|c| c.id == p.campaign)
                    })
            })
            .min_by_key(|link| link.next)?;
        let profile = link.profile.as_ref()?;
        let mut engine = link.engine.take()?;
        match link.retry_requested.take() {
            Some(Retry::All) => engine.retry_now(),
            Some(Retry::Reviewed(kind)) => engine.retry_reviewed(kind),
            None => {}
        }
        engine.observe(&link.activity);
        engine.apply_scope(profile, Arc::clone(&link.publication_stop));
        Some((profile.campaign, engine))
    }
}

impl Desktop {
    pub(super) fn publication_list(&self, mut group: Div, cx: &Context<Self>) -> Div {
        for l in self.server.links() {
            let Some(p) = &l.profile else {
                continue;
            };
            let id = p.campaign;
            if self.active == Some(id) {
                continue;
            }
            let Some(campaign) = self
                .campaigns
                .iter()
                .find(|c| c.id == id && self.settings.root == p.root)
            else {
                group = group.child(label(tr("Campaign unavailable")));
                continue;
            };
            let message = if p.scope.paused {
                tr("Sync paused")
            } else if l.review.is_some() {
                tr("Review server edits")
            } else {
                l.progress.as_deref().unwrap_or_else(|| tr(l.status))
            };
            let mut caption = format!("{} → {} · {message}", campaign.name, p.workspace.name);
            if let Some(time) = &l.last_synced {
                caption.push_str(&format!(" · {} {time}", tr("Last synced")));
            }
            group = group.child(
                button(SharedString::from(format!("open-sharing-{id}")), caption)
                    .whitespace_normal()
                    .when(self.live.is_some(), |b| b.opacity(0.6).aria_disabled(true))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.live.is_none() && app.campaigns.iter().any(|c| c.id == id) {
                            app.select_campaign(id, cx);
                            cx.notify();
                        }
                    })),
            );
        }
        group
    }

    pub(super) fn refresh_workspaces(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.server.account.clone() else {
            return;
        };
        if self.server.busy || !self.check_saved_login(&url, cx) {
            return;
        }
        let Some(api) = self.server.client_for(&url, &self.server.stop) else {
            return;
        };
        self.server.busy = true;
        self.server.confirm = None;
        let stop = Arc::clone(&self.server.stop);
        let job = self
            .runtime
            .spawn_blocking(move || diagnosis::workspaces(&api));
        cx.spawn(async move |this, cx| {
            let result = job.await.unwrap_or(Err(LoginIssue::Interrupted));
            let _ = this.update(cx, |app, cx| {
                if stop.load(Ordering::Acquire) || !Arc::ptr_eq(&stop, &app.server.stop) {
                    return;
                }
                app.server.busy = false;
                if !app.check_saved_login(&url, cx) {
                    return;
                }
                let Some(api) = app.server.client_for(&url, &stop) else {
                    return;
                };
                if let Ok(mut workspaces) = result {
                    if app.server.choices.is_none() {
                        app.saved_servers.connected(&url, None);
                        app.persist_servers();
                    }
                    if let Some(profile) = &app.server.current.profile {
                        workspaces.retain(|w| compatible(&profile.workspace, w));
                    }
                    let username = workspaces
                        .first()
                        .map(|w| w.username.clone())
                        .unwrap_or_else(|| {
                            app.server.account_name().unwrap_or_default().to_owned()
                        });
                    app.server.choices = Some(Choices {
                        username,
                        url,
                        api,
                        workspaces,
                    });
                } else if let Err(issue) = result
                    && app.showing_server()
                {
                    app.error = Some(tr(issue.status()).into());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn workspace_refresh(&self, group: Div, cx: &Context<Self>) -> Div {
        group.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(heading(tr("Workspace")))
                .when(!self.server.busy, |g| {
                    g.child(
                        refresh_button("reload-workspaces")
                            .on_click(cx.listener(|app, _, _, cx| app.refresh_workspaces(cx))),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_binds_the_login_and_sharing_choices_across_keyring_waits()
    -> Result<(), serde_json::Error> {
        let url = "https://example.org";
        let first: Profile = serde_json::from_value(serde_json::json!({
            "url":url,"root":"test","campaign":Uuid::new_v4(),"recordings":false,
            "workspace":{"id":Uuid::new_v4(),"name":"One","role":"owner"}
        }))?;
        let account = Saved::Account {
            signed_in: url.into(),
        };
        assert!(account.matches(url, std::iter::empty()));
        assert!(!account.matches("https://other.example.org", std::iter::empty()));
        assert!(!account.matches(url, std::iter::once(&first)));
        let legacy = Saved::Publishing(Box::new(first.clone()));
        assert!(legacy.matches(url, std::iter::once(&first)));
        let mut second = first.clone();
        second.campaign = Uuid::new_v4();
        let saved = Saved::Campaigns {
            campaigns: vec![first.clone(), second.clone()],
        };
        assert!(saved.matches(url, [&second, &first].into_iter()));
        assert!(!saved.matches(url, [&first, &first].into_iter()));
        assert!(!saved.matches(url, std::iter::once(&first)));
        assert!(!saved.matches("https://other.example.org", [&first, &second].into_iter()));
        second.scope.paused = true;
        assert!(!saved.matches(url, [&first, &second].into_iter()));
        second.scope.paused = false;
        second.recordings = true;
        assert!(!saved.matches(url, [&first, &second].into_iter()));
        Ok(())
    }

    #[test]
    fn workspace_boundaries_require_stable_account_and_distinct_campaigns()
    -> Result<(), serde_json::Error> {
        let profile: Profile = serde_json::from_value(serde_json::json!({
            "url":"https://example.org","root":"test","campaign":Uuid::new_v4(),"recordings":false,
            "workspace":{"id":Uuid::new_v4(),"name":"One","role":"owner"}
        }))?;
        let mut links = vec![profile.clone(), profile];
        assert!(!valid_links(&links));
        links[1].campaign = Uuid::new_v4();
        assert!(valid_links(&links));
        links[1].url = "https://other.example.org".into();
        assert!(!valid_links(&links));
        links[1].url = links[0].url.clone();
        links[1].workspace.id = Uuid::new_v4();
        assert!(!valid_links(&links));
        let user = Uuid::new_v4();
        links[0].workspace.user_id = Some(user);
        assert!(!valid_links(&links));
        links[1].workspace.user_id = Some(user);
        assert!(valid_links(&links));
        let saved = Saved::Campaigns {
            campaigns: links.clone(),
        };
        assert!(saved.matches(&links[0].url, links.iter().rev()));
        links[1].workspace.id = Uuid::new_v4();
        assert!(!saved.matches(&links[0].url, links.iter()));
        links[1].workspace.user_id = Some(Uuid::new_v4());
        assert!(!valid_links(&links));
        links[1].workspace.user_id = Some(user);
        links[1].campaign = links[0].campaign;
        assert!(!valid_links(&links));
        Ok(())
    }
}
