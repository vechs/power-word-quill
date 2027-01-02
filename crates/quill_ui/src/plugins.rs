//! Native controls for declarative pages. Both native shells pass an input
//! adapter for text. Neither loads plugin code or a browser surface.
use super::*;
use quill_design::plugins::{Control, Kind, Page};

impl Controls {
    /// Stable action identity belongs to the surface, not to remote content.
    pub fn plugin_page(self, index: usize, page: &Page) -> Stateful<Div> {
        let label = format!("{} · {}", page.publisher, page.title);
        self.control(("plugin-page", index))
            .flex()
            .items_center()
            .gap_2()
            .aria_label(label.clone())
            .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
            .child(self.glyph(page.icon.path(), metrics::ICON, self.palette.accent))
            .child(div().flex_1().whitespace_normal().child(label))
    }

    /// Text uses each host's keyboard and focus handling. Select and toggle
    /// dispatch only staged values through a host-owned listener.
    pub fn plugin_control(
        self,
        index: usize,
        control: &Control,
        value: &str,
        change: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static,
        text_input: impl FnOnce() -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let label = control.label.clone();
        let field = match &control.kind {
            Kind::Toggle => {
                let checked = value == "true";
                return self
                    .control(("plugin-toggle", index))
                    .role(Role::CheckBox)
                    .aria_label(label.clone())
                    .aria_toggled(checked.into())
                    .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.glyph(
                        if checked {
                            Glyph::Check.path()
                        } else {
                            Glyph::Remove.path()
                        },
                        metrics::ICON,
                        if checked {
                            self.palette.accent
                        } else {
                            self.palette.muted
                        },
                    ))
                    .child(div().flex_1().whitespace_normal().child(label))
                    .on_click(move |_, window, cx| change((!checked).to_string(), window, cx))
                    .into_any_element();
            }
            Kind::Select(options) => {
                let selected = options.iter().position(|s| s == value).unwrap_or_default();
                let items = options.clone();
                self.select(
                    ("plugin-select", index),
                    label.clone(),
                    options.clone(),
                    selected,
                    move |index, w, cx| {
                        if let Some(value) = items.get(index) {
                            change(value.clone(), w, cx)
                        }
                    },
                )
                .into_any_element()
            }
            Kind::Text => text_input(),
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label)
            .child(field)
            .into_any_element()
    }
}

use quill_design::{
    plugins::{Section, offers::Summary},
    usage::Gauge,
};

impl Controls {
    /// A plain, wrapping group label with an optional catalogue icon.
    pub fn plugin_section(self, page: &Page, section: Section, fallback: &str) -> Div {
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .when_some(page.section_icon(section), |row, icon| {
                row.child(self.glyph(icon.path(), metrics::ICON, self.palette.accent))
            })
            .child(
                div()
                    .min_w_0()
                    .whitespace_normal()
                    .child(page.section_title(section).unwrap_or(fallback).to_owned()),
            )
    }

    fn plugin_meter(self, title: Div, gauge: &Gauge, tr: fn(&'static str) -> &'static str) -> Div {
        let amount = match gauge.label.as_str() {
            "Not included" => tr("Not included"),
            "Usage unavailable" => tr("Usage unavailable"),
            value => value,
        };
        div()
            .bg(rgb(self.palette.panel))
            .border_1()
            .border_color(rgb(self.palette.border))
            .rounded_lg()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .child(title)
                    .child(self.caption(amount.to_owned()).whitespace_normal()),
            )
            .when_some(gauge.percent, |metric, percent| {
                metric.child(
                    div()
                        .w_full()
                        .rounded_md()
                        .bg(rgb(self.palette.border))
                        .child(
                            div()
                                .h(px(4.))
                                .rounded_md()
                                .bg(rgb(self.palette.die))
                                .w(gpui::relative(f32::from(percent) / 100.)),
                        ),
                )
            })
            .when_some(gauge.remaining.as_ref(), |metric, remaining| {
                metric.child(self.caption(format!("{} · {remaining}", tr("Remaining"))))
            })
            .when_some(gauge.warning, |metric, warning| {
                metric.child(
                    self.caption(tr(warning))
                        .text_color(rgb(self.palette.accent)),
                )
            })
    }

    fn plugin_action(
        self,
        page: &Page,
        section: Section,
        tr: fn(&'static str) -> &'static str,
    ) -> Stateful<Div> {
        let (id, label) = if section == Section::Manage {
            ("usage-browser", tr("Manage account in browser"))
        } else {
            ("usage-compare", tr("Compare plans"))
        };
        self.control(id)
            .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
            .flex()
            .items_center()
            .gap_2()
            .aria_label(page.section_title(section).unwrap_or(label).to_owned())
            .child(self.plugin_section(page, section, label))
    }

    /// Render already filtered usage in the declared order. Auxiliary storage
    /// and reset details stay with their meter even when sections move.
    pub fn plugin_usage(
        self,
        page: &Page,
        summary: Option<&Summary>,
        compare: bool,
        action: impl Fn(Section, &mut gpui::Window, &mut gpui::App) + 'static,
        tr: fn(&'static str) -> &'static str,
    ) -> Div {
        let mut panel = div().flex().flex_col().gap_2();
        // A native sync credential may inspect the settings declaration but
        // not the full billing snapshot. Only the declared browser handoff
        // remains available in this case. Never offer comparison or payment.
        let Some(summary) = summary else {
            return panel.child(self.caption(tr("Usage unavailable"))).when(
                page.is_plan() && page.sections.contains(&Section::Manage),
                |panel| {
                    panel.child(
                        self.plugin_action(page, Section::Manage, tr)
                            .on_click(move |_, w, cx| action(Section::Manage, w, cx)),
                    )
                },
            );
        };
        let action = std::rc::Rc::new(action);
        let tier = summary.tier.as_str();
        let usage = &summary.usage;
        let mut metrics = usage.metrics.iter().peekable();
        for &section in &page.sections {
            if section == Section::Summary {
                let state = &usage.status;
                let mut status = tr(state.label).to_owned();
                if let Some(end) = state.deadline {
                    status.push_str(&end.strftime(" · %Y-%m-%d %H:%M UTC").to_string());
                }
                let title = self.plugin_section(page, section, tier);
                panel = panel
                    .child(self.heading_style().child(title))
                    .when(page.section_title(section).is_some(), |row| {
                        row.child(tier.to_owned())
                    })
                    .child(
                        self.caption(status)
                            .whitespace_normal()
                            .when(state.overdue, |line| {
                                line.text_color(rgb(self.palette.accent))
                            }),
                    );
            } else if section.metric_index().is_some()
                && let Some((name, gauge)) = metrics.next()
            {
                let mut metric =
                    self.plugin_meter(self.plugin_section(page, section, tr(name)), gauge, tr);
                if section == Section::Storage && !usage.breakdown.is_empty() {
                    let detail = usage
                        .breakdown
                        .iter()
                        .map(|(name, value)| format!("{} {value}", tr(name)))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    metric = metric.child(self.caption(detail).whitespace_normal());
                }
                panel = panel.child(metric);
                if metrics.peek().is_none()
                    && let Some(at) = usage.resets_at
                {
                    panel = panel.child(
                        self.caption(format!(
                            "{} · {}",
                            tr("Next AI reset"),
                            at.strftime("%Y-%m-%d %H:%M UTC")
                        ))
                        .whitespace_normal(),
                    );
                }
            } else if section == Section::Manage
                || (section == Section::Compare && !summary.offers.is_empty())
            {
                let invoke = std::rc::Rc::clone(&action);
                panel = panel.child(
                    self.plugin_action(page, section, tr)
                        .when(section == Section::Compare, |d| {
                            let arrow = if compare {
                                Glyph::ChevronDown
                            } else {
                                Glyph::ChevronRight
                            };
                            d.aria_expanded(compare).child(self.glyph(
                                arrow.path(),
                                metrics::ICON,
                                self.palette.accent,
                            ))
                        })
                        .on_click(move |_, window, cx| invoke(section, window, cx)),
                );
            } else if section == Section::Offers
                && (compare || !page.sections.contains(&Section::Compare))
                && !summary.offers.is_empty()
            {
                panel = panel.child(self.plugin_section(page, section, tr("Available plans")));
                for offer in &summary.offers {
                    let details = || {
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .justify_between()
                    };
                    let mut offer_row = div()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(self.palette.border))
                        .p_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            details()
                                .child(offer.name.clone())
                                .children(offer.price.clone()),
                        );
                    if offer.sandbox {
                        offer_row =
                            offer_row.child(self.caption(tr("Sandbox · Test payments only")));
                    }
                    if offer.storage.is_some() || offer.campaigns.is_some() {
                        offer_row = offer_row.child(
                            details()
                                .when_some(offer.storage, |row, n| {
                                    row.child(self.caption(format!("{} · {n} GB", tr("Storage"))))
                                })
                                .when_some(offer.campaigns.as_ref(), |row, n| {
                                    row.child(
                                        self.caption(format!("{} · {n}", tr("Owned campaigns"))),
                                    )
                                }),
                        );
                    }
                    panel = panel.child(offer_row);
                }
            }
        }
        panel
    }
}

impl Controls {
    /// Read-only scope cards. Hosts resolve the authorised selection before
    /// rendering and again before allowing navigation. No identifiers cross
    /// the presentation boundary.
    pub fn plugin_dashboard(
        self,
        page: &Page,
        workspace: (&str, usize),
        campaign: Option<(&str, usize)>,
        navigate: impl Fn(Section, &mut gpui::Window, &mut gpui::App) + 'static,
        tr: fn(&'static str) -> &'static str,
    ) -> Div {
        let navigate = std::rc::Rc::new(navigate);
        let mut panel = div().flex().flex_col().gap_2();
        for &section in &page.sections {
            let (title, value) = match section {
                Section::WorkspaceOverview => (tr("Workspace"), workspace.0.to_owned()),
                Section::WorkspaceCampaigns => (tr("Campaigns"), workspace.1.to_string()),
                Section::CampaignOverview | Section::SessionCount => {
                    let Some((name, count)) = campaign else {
                        continue;
                    };
                    if section == Section::CampaignOverview {
                        (tr("Campaign"), name.to_owned())
                    } else {
                        (tr("Sessions"), count.to_string())
                    }
                }
                Section::Sessions | Section::Notebook if campaign.is_some() => {
                    let label = if section == Section::Sessions {
                        tr("Sessions")
                    } else {
                        tr("Notebook")
                    };
                    let action = std::rc::Rc::clone(&navigate);
                    panel = panel.child(
                        self.control(("plugin-destination", section as usize))
                            .aria_label(page.section_title(section).unwrap_or(label).to_owned())
                            .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
                            .child(self.plugin_section(page, section, label))
                            .on_click(move |_, win, cx| action(section, win, cx)),
                    );
                    continue;
                }
                _ => continue,
            };
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .child(self.plugin_section(page, section, title))
                    .child(self.caption(value).whitespace_normal()),
            );
        }
        panel
    }
}

/// A device-local request. Hosts resolve the selection again before writing.
#[derive(Clone, Debug, PartialEq)]
pub enum LibraryAction {
    /// Install or update an exact offer.
    Install,
    /// Suspend or restore its pages.
    Enable(bool),
    /// Ask before deleting settings.
    Confirm,
    /// Keep the installed package.
    Cancel,
    /// Remove this package and its local settings.
    Remove,
    /// Present one of the current enabled pages.
    Open(Box<Page>),
}

/// Shared native card with inert content supplied by the device.
#[derive(Clone, Copy, Debug)]
pub struct LibraryCard<'a> {
    /// Index within this rendering.
    pub index: usize,
    /// Publisher and local installation state.
    pub entry: &'a quill_design::plugins::Entry,
    /// Pages currently available to open.
    pub pages: &'a [Page],
    /// Replace ordinary controls with a removal prompt.
    pub confirming: bool,
}

impl Controls {
    /// Never use names supplied by a package as action IDs or trust indicators.
    pub fn library_card(
        self,
        card: LibraryCard<'_>,
        tr: fn(&'static str) -> &'static str,
        action: impl Fn(LibraryAction, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> Div {
        let action = std::rc::Rc::new(action);
        let entry = card.entry;
        let index = card.index;
        let button = |name, text, request: LibraryAction| {
            let action = std::rc::Rc::clone(&action);
            let control = if request == LibraryAction::Install {
                self.action((name, index), tr(text), Glyph::Add.path())
            } else {
                self.button((name, index), tr(text))
            };
            control
                .flex()
                .items_center()
                .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
                .aria_label(format!("{} · {}", tr(text), entry.name))
                .on_click(move |_, w, cx| action(request.clone(), w, cx))
        };
        let row = div().flex().items_center().flex_wrap().gap_2();
        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .p_3()
            .border_1()
            .border_color(rgb(self.palette.border))
            .rounded_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(entry.name.clone()),
                    )
                    .child(
                        self.caption(tr(if entry.official {
                            "Official"
                        } else {
                            "Community"
                        }))
                        .text_color(rgb(self.palette.accent)),
                    ),
            )
            .child(
                self.caption(format!(
                    "{} · {}",
                    entry.publisher,
                    entry.installed.as_ref().unwrap_or(&entry.version)
                ))
                .whitespace_normal(),
            );
        if card.confirming {
            return body
                .child(tr("Remove this plugin and its settings from this device?"))
                .child(
                    row.child(button("plugin-keep", "Cancel", LibraryAction::Cancel))
                        .child(button("plugin-delete", "Remove", LibraryAction::Remove)),
                );
        }
        let body = body.child(div().whitespace_normal().child(entry.description.clone()));
        let Some(_) = &entry.installed else {
            return body.child(row.child(button(
                "plugin-install",
                "Install",
                LibraryAction::Install,
            )));
        };
        let row = row
            .when(entry.update_available, |r| {
                r.child(button("plugin-update", "Update", LibraryAction::Install))
            })
            .child(button(
                "plugin-switch",
                if entry.enabled { "Disable" } else { "Enable" },
                LibraryAction::Enable(!entry.enabled),
            ))
            .child(button("plugin-remove", "Remove", LibraryAction::Confirm));
        body.children(card.pages.iter().enumerate().map(|(i, page)| {
            let request = LibraryAction::Open(Box::new(page.clone()));
            let action = std::rc::Rc::clone(&action);
            self.control(SharedString::from(format!("plugin-launch-{index}-{i}")))
                .flex()
                .items_center()
                .gap_2()
                .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
                .aria_label(format!("{} · {}", tr("Open"), page.title))
                .child(self.glyph(page.icon.path(), metrics::ICON, self.palette.accent))
                .child(
                    div()
                        .flex_1()
                        .whitespace_normal()
                        .child(page.link_title().to_owned()),
                )
                .on_click(move |_, w, cx| action(request.clone(), w, cx))
        }))
        .child(row)
    }
}
