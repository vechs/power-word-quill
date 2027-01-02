//! Workspace and campaign slots bind only to the current host catalogue.
use super::*;
use quill_design::{
    Glyph,
    plugins::{Page, Section, campaign_pages, workspace_pages},
};

fn card(page: &Page, name: &str, count: usize, allowed: &[&str]) -> Node {
    let mut rows = vec![
        text("h3", &page.title).glyph(page.icon.path()),
        text("small", &page.publisher),
    ];
    if !page.text.is_empty() {
        rows.push(text("p", &page.text));
    }
    let mut actions = Vec::new();
    for &section in &page.sections {
        let label = page.section_title(section);
        let icon = page.section_icon(section);
        let mut control = match section {
            Section::CampaignOverview | Section::WorkspaceOverview => {
                if let Some(title) = label {
                    rows.push(text("small", title));
                }
                text("strong", name)
            }
            Section::SessionCount | Section::WorkspaceCampaigns => {
                let mut title = label.map_or_else(
                    || {
                        caption(
                            "span",
                            if section == Section::SessionCount {
                                "Sessions"
                            } else {
                                "Campaigns"
                            },
                        )
                    },
                    |l| text("span", l),
                );
                if let Some(glyph) = icon {
                    title = title.glyph(glyph.path());
                }
                rows.push(row(vec![
                    title,
                    node("div").class("spacer"),
                    text("strong", count.to_string()),
                ]));
                continue;
            }
            Section::Sessions | Section::Notebook => {
                let (tab, default, action, glyph) = if section == Section::Sessions {
                    ("Transcript", "Sessions", "x:plugin-sessions", Glyph::D20)
                } else {
                    ("Notebook", "Notebook", "x:plugin-notebook", Glyph::Book)
                };
                if allowed.contains(&tab) {
                    let button = label
                        .map_or_else(|| command(default, action), |title| button(title, action));
                    actions.push(button.glyph(icon.unwrap_or(glyph).path()));
                }
                continue;
            }
            _ => continue,
        };
        if let Some(glyph) = icon {
            control = control.glyph(glyph.path());
        }
        rows.push(control);
    }
    if !actions.is_empty() {
        rows.push(row(actions));
    }
    group("card plugin-summary", rows)
}

impl App {
    pub(super) fn workspace_plugins(&self) -> Vec<Page> {
        if !self.administration_available()
            || !self.workspace_library_available()
            || self.catalog.is_null()
        {
            return vec![];
        }
        workspace_pages(self.directory_plugins())
    }

    pub(super) fn workspace_card(&self, page: &Page) -> Node {
        let visible = arr(&self.catalog, "sessions")
            .iter()
            .filter_map(|entry| entry["campaign_id"].as_str())
            .collect::<std::collections::HashSet<_>>();
        card(page, s(&self.workspace, "name"), visible.len(), &[])
    }

    pub(super) fn workspace_cards(&self) -> Vec<Node> {
        self.workspace_plugins()
            .iter()
            .map(|p| self.workspace_card(p))
            .collect()
    }

    pub(super) fn campaign_plugins(&self) -> Vec<Page> {
        if !self.administration_available()
            || self.campaign_paused()
            || self.connection.online == Some(false)
            || !self.selected["campaign_id"].is_string()
            || !arr(&self.catalog, "sessions").iter().any(|v| {
                v["id"] == self.selected["id"]
                    && v["campaign_id"] == self.selected["campaign_id"]
                    && v["access"] == self.selected["access"]
            })
        {
            return vec![];
        }
        campaign_pages(self.directory_plugins())
    }

    pub(super) fn campaign_card(&self, page: &Page, count: usize) -> Node {
        card(page, s(&self.selected, "campaign"), count, &self.tabs())
    }

    pub(crate) fn campaign_cards(&self, count: usize) -> Vec<Node> {
        self.campaign_plugins()
            .iter()
            .map(|page| self.campaign_card(page, count))
            .collect()
    }

    pub(crate) fn dashboard_action(&mut self, action: &str) {
        if self.modal != "x:status" {
            return;
        }
        let (binding, tab) = match action {
            "x:plugin-sessions" => (Section::Sessions, "Transcript"),
            "x:plugin-notebook" => (Section::Notebook, "Notebook"),
            _ => return,
        };
        if self.tabs().contains(&tab)
            && self
                .campaign_plugins()
                .iter()
                .any(|p| p.sections.contains(&binding))
        {
            if self.tab == tab {
                self.close();
            } else {
                self.go(tab);
            }
        }
    }
}
