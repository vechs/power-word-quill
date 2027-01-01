//! All campaign sections edit the same draft. Moving between them never saves it.
use super::*;
use quill_design::{Glyph, navigation::Page as Destination};
use quill_sync::signin::management_url;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Characters,
    Members,
    Tabletop,
    Local,
}

impl Section {
    pub(super) fn fields(self) -> &'static str {
        match self {
            Self::Characters => "campaign-characters",
            Self::Members => "campaign-membership",
            Self::Tabletop => "campaign-tabletop",
            Self::Local => "campaign-local",
        }
    }

    fn presentation(self) -> (&'static str, Glyph) {
        match self {
            Self::Characters => (tr("Characters"), Glyph::Group),
            Self::Members => (tr("Members"), Glyph::UserTag),
            Self::Tabletop => (tr("Virtual tabletop"), Glyph::Anvil),
            Self::Local => (tr("Transcription"), Glyph::WandMagic),
        }
    }
}

impl Desktop {
    pub(super) fn campaign_section(&mut self, target: Section) {
        if let Some(Dialog::Campaign { section, .. }) = self.dialog.as_mut() {
            *section = target;
        }
    }

    pub(super) fn campaign_sections(&self, cx: &Context<Self>) -> Option<Div> {
        let Dialog::Campaign {
            existing, section, ..
        } = self.dialog.as_ref()?
        else {
            return None;
        };
        let linked = self.linked_tabletop(*existing);
        let active = if !linked && *section == Section::Members {
            Section::Characters
        } else {
            *section
        };
        Some(
            div().flex_none().child(
                div()
                    .id("campaign-sections")
                    .role(Role::TabList)
                    .aria_label(tr("Campaign settings"))
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(
                        [
                            Section::Characters,
                            Section::Members,
                            Section::Tabletop,
                            Section::Local,
                        ]
                        .into_iter()
                        .filter(|s| *s != Section::Members || linked)
                        .map(|target| {
                            let (title, icon) = target.presentation();
                            let selected = target == active;
                            control(("campaign-section", target as usize))
                                .role(Role::Tab)
                                .aria_selected(selected)
                                .aria_label(title)
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .when(selected, |b| {
                                    b.bg(color(SELECTED)).text_color(color(ACCENT))
                                })
                                .child(glyph(
                                    icon.path(),
                                    15.,
                                    if selected { ACCENT } else { MUTED },
                                ))
                                .child(title)
                                .on_click(cx.listener(move |app, _, window, cx| {
                                    app.campaign_section(target);
                                    window.focus(&app.dialog_scope.start, cx);
                                    cx.notify();
                                }))
                        }),
                    ),
            ),
        )
    }

    pub(super) fn campaign_membership(&self, id: Option<Uuid>, cx: &Context<Self>) -> Div {
        let Some((url, workspace)) = self.member_scope(id) else {
            return div().child(label(tr(
                "Check the selected campaign and workspace in your browser before making changes.",
            )));
        };
        let mut panel = div().flex().flex_col().gap_3()
            .child(heading(workspace.name.clone()))
            .child(label(url.to_owned()).whitespace_normal())
            .child(label(tr("Check the selected campaign and workspace in your browser before making changes.")).whitespace_normal());
        for page in [Destination::CampaignAdmin, Destination::WorkspaceAdmin] {
            if page == Destination::WorkspaceAdmin && workspace.role != "owner" {
                continue;
            }
            let Some(address) = management_url(url, page.route()) else {
                continue;
            };
            let workspace_id = workspace.id;
            let title = tr(page.title());
            panel = panel.child(
                action_button(page.route(), page.icon().path(), title)
                    .child(div().flex_1())
                    .child(glyph("export.svg", 14., ACCENT))
                    .aria_label(format!("{title} · {}", tr("Open in Browser")))
                    .tooltip(|_, cx| {
                        cx.new(|_| ReferenceTooltip(tr("Open in Browser").into()))
                            .into()
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.member_scope(id).is_some_and(|(base, w)| {
                            w.id == workspace_id
                                && management_url(base, page.route()).as_ref() == Some(&address)
                                && (page != Destination::WorkspaceAdmin || w.role == "owner")
                        }) {
                            cx.open_url(&address);
                        }
                    })),
            );
        }
        panel
    }

    fn member_scope(&self, id: Option<Uuid>) -> Option<(&str, &crate::server::Workspace)> {
        let id = id.filter(|id| self.active == Some(*id))?;
        let (url, workspace, _) =
            self.server
                .material_link(&self.settings.root, id, self.materials.selection)?;
        (crate::server::origin(url).as_deref() == Some(url)).then_some((url, workspace))
    }

    pub(super) fn open_transfers(&self, cx: &Context<Self>) {
        if self.server.can_manage()
            && let Some(base) = self.server.connected_origin()
            && let Some(address) = management_url(base, Destination::Handoffs.route())
        {
            cx.open_url(&address);
        }
    }
}
