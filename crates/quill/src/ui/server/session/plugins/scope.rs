//! Authorised plugin scope is temporary and bound to one open settings dialog.
use super::*;
use quill_design::plugins::{Section, campaign_pages, workspace_pages};

pub(in crate::ui::server::session) struct Selection {
    workspace: Uuid,
    name: String,
    campaign: Uuid,
    stop: Arc<AtomicBool>,
}

pub(in crate::ui::server::session) struct Snapshot {
    selection: Selection,
    campaigns: usize,
    campaign: Option<(String, usize)>,
}

#[derive(serde::Deserialize)]
struct Identity {
    id: Uuid,
    name: String,
}

#[derive(serde::Deserialize)]
struct Revisions {
    sessions: Vec<Revision>,
}

#[derive(serde::Deserialize)]
struct Revision {
    campaign_id: Uuid,
}

impl Selection {
    pub(in crate::ui::server::session) fn current(app: &Desktop) -> Option<Self> {
        let campaign = app.active?;
        let (url, workspace, stop) =
            app.server
                .material_link(&app.settings.root, campaign, app.materials.selection)?;
        if Some(url) != app.server.account.as_deref() || stop.load(Ordering::Acquire) {
            return None;
        }
        Some(Self {
            workspace: workspace.id,
            name: workspace.name.clone(),
            campaign,
            stop,
        })
    }

    pub(in crate::ui::server::session) fn snapshot(
        self,
        api: &Api,
        plugins: &serde_json::Value,
    ) -> Option<Snapshot> {
        let pages = campaign_pages(plugins);
        if self.stop.load(Ordering::Acquire)
            || (pages.is_empty() && workspace_pages(plugins).is_empty())
        {
            return None;
        }
        let workspace = self.workspace;
        let accessible: Vec<Identity> =
            api.get(&format!("workspaces/{workspace}/campaigns")).ok()?;
        let campaigns = accessible.len();
        let campaign = accessible
            .into_iter()
            .find(|c| c.id == self.campaign)
            .and_then(|campaign| {
                let count = if pages
                    .iter()
                    .any(|p| p.sections.contains(&Section::SessionCount))
                {
                    let revisions: Revisions = api
                        .get(&format!(
                            "workspaces/{workspace}/catalog?revisions={}",
                            campaign.id
                        ))
                        .ok()?;
                    revisions
                        .sessions
                        .iter()
                        .filter(|s| s.campaign_id == campaign.id)
                        .count()
                } else {
                    0
                };
                Some((campaign.name, count))
            });
        Some(Snapshot {
            selection: self,
            campaigns,
            campaign,
        })
    }
}

impl Snapshot {
    fn matches(&self, app: &Desktop) -> bool {
        Selection::current(app).is_some_and(|s| {
            s.campaign == self.selection.campaign
                && s.workspace == self.selection.workspace
                && Arc::ptr_eq(&s.stop, &self.selection.stop)
        })
    }

    pub(super) fn panel(&self, editor: &Editor, cx: &Context<Desktop>) -> Div {
        let id = editor.id;
        let activate = cx.listener(move |v, section: &Section, _, cx| {
            if let Some(Dialog::Personal(form)) = &v.dialog
                && Arc::ptr_eq(&form.scope, &v.server.stop)
                && v.server.can_manage()
                && let Some(open) = &form.plugin
                && open.id == id
                && open.page.sections.contains(section)
                && form
                    .dashboard
                    .as_ref()
                    .is_some_and(|s| s.matches(v) && s.campaign.is_some())
                && campaign_pages(&form.profile.plugins).contains(&open.page)
            {
                use quill_design::navigation::Destination;
                let destination = match section {
                    Section::Sessions => Destination::Sessions,
                    Section::Notebook => Destination::Notebook,
                    _ => return,
                };
                v.dialog = None;
                v.go_to(destination, cx);
            }
        });
        controls().plugin_dashboard(
            &editor.page,
            (&self.selection.name, self.campaigns),
            self.campaign.as_ref().map(|(name, n)| (name.as_str(), *n)),
            move |s, w, cx| activate(&s, w, cx),
            tr,
        )
    }
}

impl Desktop {
    pub(in crate::ui::server::session) fn current_dashboard<'a>(
        &self,
        form: &'a Personal,
    ) -> Option<&'a Snapshot> {
        form.dashboard.as_ref().filter(|s| s.matches(self))
    }

    pub(in crate::ui::server::session) fn plugin_pages(&self, form: &Personal) -> Vec<Page> {
        let data = &form.profile.plugins;
        let mut pages = self
            .server
            .account
            .as_deref()
            .and_then(signin::plan_url)
            .and_then(|_| form.profile.plan_page())
            .into_iter()
            .chain(account_pages(data).into_iter().filter(|p| !p.is_plan()))
            .collect::<Vec<_>>();
        if let Some(scope) = self.current_dashboard(form) {
            pages.extend(workspace_pages(data));
            if scope.campaign.is_some() {
                pages.extend(campaign_pages(data));
            }
        }
        pages
    }
}
