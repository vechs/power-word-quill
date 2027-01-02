//! The branded app bar and left drawer share the native GPUI gesture recognizer.
use super::*;

impl Reader {
    fn campaign_paused(&self) -> bool {
        self.remote
            && self
                .campaign
                .as_ref()
                .is_some_and(|id| self.state.campaign_paused(id))
    }

    fn campaign_status(&self) -> (Glyph, &'static str) {
        let paused = self.campaign_paused();
        quill_design::navigation::cloud_status(
            self.state.status == Status::Connected,
            paused,
            (self.state.loading && self.campaign.is_some(), false),
        )
    }

    /// The phone journal can be open while an authenticated client is still
    /// connected. Label the displayed data, not the background transport.
    pub(super) fn library_label(&self) -> Option<String> {
        if self.page == Page::Knowledge && self.campaign.is_none() {
            return Some(tr("On this phone").into());
        }
        if !self.state.paired {
            return None;
        }
        let source = if self.remote {
            tr("PWQ Server")
        } else {
            tr("Paired desktop")
        };
        let status = match self.state.status {
            _ if self.campaign_paused() => tr("Sync paused"),
            Status::Connecting | Status::AwaitingApproval => tr("Connecting…"),
            _ => tr(self.campaign_status().1),
        };
        Some(format!("{source} · {status}"))
    }

    pub(super) fn campaign_label(&self) -> Option<String> {
        let campaign = self.campaign_name()?;
        match self.state.workspace.as_ref().filter(|_| self.remote) {
            Some(workspace) => Some(format!("{} · {}", campaign, workspace.name)),
            None => Some(campaign.clone()),
        }
    }

    // The visible library may be Local Sync while a server session is saved.
    // Never use the paired desktop's name or credentials for the account menu.
    fn server_state(&self) -> Option<Arc<ClientState>> {
        if self.remote {
            Some(Arc::clone(&self.state))
        } else {
            self.alternate.as_ref().map(|client| client.state())
        }
    }

    pub(super) fn profile_name(state: &ClientState) -> Option<&str> {
        let workspace = state.workspace.as_ref()?;
        Some(
            workspace
                .display_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&workspace.username),
        )
    }

    pub(super) fn account_action(&mut self, logout: bool) {
        // A draft or a stale menu must never turn a server action into an
        // operation on a Local Sync connection. Check after switching hosts.
        self.goto(Page::Server);
        if !self.remote || self.page != Page::Server {
            return;
        }
        if logout {
            if self.state.workspace.is_some() {
                self.dialog = Some(Dialog::Forget);
            }
        } else if self.state.workspace.is_none()
            && self.state.workspaces.is_empty()
            && self.state.status != Status::Connecting
            && self.client.is_some()
        {
            self.open_login();
        }
    }

    fn open_login(&mut self) {
        #[cfg(target_os = "android")]
        {
            self.invitation_error = !android::server_login();
        }
    }

    pub(super) fn account_menu(&self, cx: &Context<Self>) -> Div {
        let signed_in = self
            .server_state()
            .is_some_and(|state| state.workspace.is_some());
        let item = |id, name: &'static str, action: fn(&mut Self)| {
            Controls::new(colours(), 1.2)
                .menu_item(id, tr(name))
                .aria_label(tr(name))
                .min_h(px(metrics::TOUCH))
                .flex()
                .items_center()
                .on_click(cx.listener(move |reader, _, _, cx| {
                    action(reader);
                    cx.notify();
                }))
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .id("dismiss-account")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|reader, _, _, cx| {
                        reader.account_open = false;
                        cx.notify();
                    })),
            )
            .child(
                card()
                    .absolute()
                    .right_2()
                    .top(px(metrics::TOUCH + 8.))
                    .w(px(212.))
                    .max_w_full()
                    .p_1()
                    .occlude()
                    .children(self.device_shortcuts(quill_design::plugins::Slot::AccountMenu, cx))
                    .when(signed_in, |list| {
                        list.child(item("account-server", "PWQ Server", |reader| {
                            reader.goto(Page::Server)
                        }))
                    })
                    .child(if signed_in {
                        item("account-signout", "Sign out", |reader| {
                            reader.account_action(true)
                        })
                    } else {
                        item("account-signin", "Sign in", |reader| {
                            reader.account_action(false)
                        })
                    }),
            )
    }

    pub(super) fn open_personal(&mut self) {
        if self.guard_wizard_exit() {
            return;
        }
        if self.knowledge_dirty() {
            return;
        }
        if let Some(client) = &self.client {
            client.close_session();
            if self.remote {
                client.watch_materials(None);
            }
        }
        self.campaign = None;
        self.selected = None;
        self.reference = None;
        self.goto(Page::Knowledge);
    }

    pub(super) fn open_campaign_menu(&mut self) {
        if self.guard_wizard_exit() {
            return;
        }
        if self.knowledge_dirty() {
            self.knowledge_back();
            return;
        }
        self.campaign_open = true;
        self.swipe = None;
        if self.remote
            && self.state.status == Status::Connected
            && let Some(client) = &self.client
        {
            client.workspace_options(&self.state.account_id, None);
        }
    }

    pub(super) fn campaign_menu(&self, cx: &Context<Self>) -> Div {
        let ui = Controls::new(colours(), 1.);
        let section = |glyph: Glyph, title: &'static str| {
            div()
                .flex()
                .gap_2()
                .items_center()
                .min_h(px(metrics::TOUCH))
                .flex_none()
                .child(ui.glyph(glyph.path(), 20., colours().die))
                .child(div().font_weight(FontWeight::BOLD).child(title))
        };
        let mut content = div().flex().flex_col().p_2().gap_1().child(
            section(Glyph::Home, tr("Personal"))
                .id("personal")
                .role(Role::Button)
                .aria_label(format!("{} · {}", tr("Personal"), tr("On this phone")))
                .child(label(tr("On this phone")))
                .on_click(cx.listener(|r, _, _, cx| {
                    r.open_personal();
                    cx.notify();
                })),
        );
        if self.remote
            && let Some(current) = &self.state.workspace
        {
            content = content
                .child(section(Glyph::Group, tr("Switch workspace")))
                .child(label(current.name.clone()).pl_3());
            if self.state.status == Status::Connected {
                for (ix, w) in self
                    .state
                    .workspaces
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| w.id != current.id)
                {
                    let scope = self.state.account_id.clone();
                    let id = w.id.clone();
                    content = content.child(
                        div()
                            .id(("switch-workspace", ix))
                            .role(Role::Button)
                            .aria_label(w.name.clone())
                            .flex()
                            .items_center()
                            .min_h(px(metrics::TOUCH))
                            .pl_3()
                            .child(w.name.clone())
                            .on_click(cx.listener(move |r, _, _, cx| {
                                if r.remote
                                    && r.state.account_id == scope
                                    && !r.knowledge_dirty()
                                    && r.state.status == Status::Connected
                                    && let Some(client) = &r.client
                                {
                                    client.workspace_options(&scope, Some(&id));
                                    r.campaign_open = false;
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
        }
        if self.state.paired {
            content = content
                .child(section(Glyph::D20, tr("Campaigns")))
                .child(self.campaigns(cx).pl_2());
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .id("dismiss-campaign")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|reader, _, _, cx| {
                        reader.campaign_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("campaign-list")
                    .absolute()
                    .left_2()
                    .right_2()
                    .top(px(metrics::TOUCH + 8.))
                    .max_h(gpui::relative(0.76))
                    .max_w(px(420.))
                    .occlude()
                    .overflow_y_scroll()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(colours().border))
                    .bg(rgb(colours().paper))
                    .child(content),
            )
    }

    pub(super) fn header(&self, width: f32, cx: &Context<Self>) -> Div {
        let state = self.server_state();
        let name = state.as_deref().and_then(Self::profile_name);
        let palette = colours();
        let icons = Controls::new(palette, 1.5);
        let icon = |name: &'static str, glyph: Glyph, action: fn(&mut Self)| {
            icons
                .tinted_icon_button(name, tr(name), glyph.path(), palette.text)
                .size(px(metrics::TOUCH))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(move |reader, _, _, cx| {
                    action(reader);
                    cx.notify();
                }))
        };
        let layer = |glyph: Glyph, color| {
            svg()
                .path(glyph.path())
                .absolute()
                .inset_0()
                .size_full()
                .text_color(rgb(color))
        };
        let campaign = self.campaign_name().map(String::as_str);
        let title = campaign.unwrap_or_else(|| {
            if self.page == Page::Knowledge {
                tr("Personal")
            } else {
                self.state
                    .workspace
                    .as_ref()
                    .map_or(tr("Campaigns"), |w| w.name.as_str())
            }
        });
        let source = self
            .library_label()
            .unwrap_or_else(|| self.connection().title().into());
        let mut selector = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .rounded_lg()
            .border_1()
            .border_color(rgb(palette.border))
            .child(
                div()
                    .id("campaign-chooser")
                    .role(Role::Button)
                    .aria_label(format!("{} · {title} · {source}", tr("Choose campaign")))
                    .aria_expanded(self.campaign_open)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .min_h(px(metrics::TOUCH))
                    .pl_2()
                    .pr_1()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(14.))
                                    .child(title.to_owned()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(rgb(palette.muted))
                                    .child(
                                        source.split(" · ").next().unwrap_or_default().to_owned(),
                                    ),
                            ),
                    )
                    .child(icons.glyph(Glyph::ChevronDown.path(), 16., palette.text))
                    .on_click(cx.listener(|reader, _, _, cx| {
                        reader.open_campaign_menu();
                        cx.notify();
                    })),
            );
        let segment = || {
            div()
                .flex_none()
                .border_l_1()
                .border_color(rgb(palette.border))
        };
        if let Some(id) = self
            .campaign
            .as_ref()
            .filter(|_| self.remote && !self.state.account_id.is_empty())
        {
            let paused = self.state.campaign_paused(id);
            let (glyph, status) = self.campaign_status();
            let action = tr(if paused {
                "Resume sync"
            } else {
                "Work offline"
            });
            let scope = self.state.account_id.clone();
            let id = id.clone();
            selector = selector.child(
                segment().child(
                    icons
                        .tinted_icon_button(
                            "campaign-connection",
                            format!("{} · {action}", tr(status)),
                            glyph.path(),
                            if glyph == Glyph::CloudOffline {
                                palette.muted
                            } else {
                                palette.die
                            },
                        )
                        .size(px(metrics::TOUCH))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(cx.listener(move |reader, _, _, cx| {
                            if reader.guard_wizard_exit() {
                                cx.notify();
                                return;
                            }
                            if reader.remote
                                && reader.dialog.is_none()
                                && reader.campaign.as_ref() == Some(&id)
                                && reader.state.account_id == scope
                                && reader.state.campaign_paused(&id) == paused
                                && let Some(client) = &reader.client
                            {
                                client.campaign_connection(&scope, &id, Some(!paused));
                                cx.notify();
                            }
                        })),
                ),
            );
        } else {
            selector = selector.child(segment().child(icon(
                self.connection().title(),
                self.campaign_status().0,
                |r| r.goto(r.connection()),
            )));
        }
        if self.can_edit_campaign() {
            let (label, glyph) = quill_design::navigation::campaign_control(true);
            let scope = self.state.account_id.clone();
            let campaign = self.campaign.clone();
            selector = selector.child(
                segment().child(
                    icons
                        .tinted_icon_button("campaign-edit", tr(label), glyph.path(), palette.die)
                        .size(px(metrics::TOUCH))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(cx.listener(move |reader, _, _, cx| {
                            if reader.state.account_id == scope
                                && reader.campaign == campaign
                                && reader.dialog.is_none()
                                && reader.can_edit_campaign()
                            {
                                reader.goto(Page::CampaignSettings);
                                cx.notify();
                            }
                        })),
                ),
            );
        }
        div()
            .flex()
            .flex_none()
            .py_1()
            .items_center()
            .border_b_1()
            .border_color(rgb(palette.border))
            .child(icon("Menu", Glyph::Menu, |reader| reader.drawer = true))
            .when(width >= 336., |bar| {
                bar.child(
                    div()
                        .relative()
                        .flex_none()
                        .size(px(28.))
                        .mr_1()
                        .child(layer(Glyph::Die, palette.die))
                        .child(layer(Glyph::Quill, palette.quill)),
                )
            })
            .child(selector)
            .when_some(
                self.header_light_mode().filter(|_| width >= 384.),
                |bar, light| {
                    bar.child(icon(
                        if light { "Dark" } else { "Light" },
                        if light { Glyph::Sun } else { Glyph::Moon },
                        |r| {
                            if let Some(light) = r.header_light_mode() {
                                r.change_appearance(appearance::Edit::Light(!light));
                            }
                        },
                    ))
                },
            )
            .child(
                icons
                    .avatar(
                        name,
                        if name.is_some() {
                            tr("PWQ Server")
                        } else {
                            tr("Sign in")
                        },
                    )
                    .size(px(metrics::TOUCH))
                    .mr_2()
                    .aria_expanded(self.account_open)
                    .on_click(cx.listener(|reader, _, _, cx| {
                        reader.account_open = !reader.account_open;
                        cx.notify();
                    })),
            )
    }

    pub(super) fn swipe(&mut self, phase: TouchPhase, start: f32, dx: f32) -> bool {
        if matches!(phase, TouchPhase::Started) {
            self.swipe = (!self.account_open
                && !self.campaign_open
                && self.dialog.is_none()
                && if self.drawer {
                    dx < 0.
                } else {
                    start < 80. && dx > 0.
                })
            .then_some(0.);
        }
        if matches!(phase, TouchPhase::Cancelled | TouchPhase::Ended) {
            self.swipe = None;
            return false;
        }
        let Some(total) = self.swipe.as_mut() else {
            return false;
        };
        *total += dx;
        if total.abs() >= 48. {
            self.drawer = *total > 0.;
            self.swipe = None;
        }
        true
    }

    pub(super) fn swipe_target(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let ScrollDelta::Pixels(delta) = event.delta else {
                        return;
                    };
                    let consumed = view.update(cx, |reader, cx| {
                        let open = reader.drawer;
                        let consumed = reader.swipe(
                            event.touch_phase,
                            (event.position.x - bounds.origin.x).into(),
                            delta.x.into(),
                        );
                        if reader.drawer != open {
                            cx.notify();
                        }
                        consumed
                    });
                    if consumed {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                })
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(super) fn drawer(&self, cx: &Context<Self>) -> Div {
        let destination_button = |page: Page, notebook: bool| {
            let destination = if notebook {
                Some(Destination::Notebook)
            } else {
                page.destination()
            };
            let title = destination.map_or_else(|| page.title(), |dest| tr(dest.title()));
            let active = self.page == page
                && (page != Page::Knowledge || self.notebook_active() == notebook);
            div()
                .id((if notebook { "nav-notebook" } else { "nav" }, page as usize))
                .role(Role::Button)
                .aria_label(title)
                .aria_selected(active)
                .flex()
                .items_center()
                .min_h(px(48.))
                .px_3()
                .rounded_lg()
                .flex_none()
                .when(active, |d| {
                    d.bg(rgb(colours().accent)).text_color(rgb(colours().paper))
                })
                .when(page == Page::Plugins, |d| {
                    d.gap_2().child(Controls::new(colours(), 1.).glyph(
                        Glyph::Book.path(),
                        18.,
                        if active {
                            colours().paper
                        } else {
                            colours().accent
                        },
                    ))
                })
                .when_some(destination, |v, destination| {
                    v.gap_2().child(Controls::new(colours(), 1.).glyph(
                        destination.icon().path(),
                        18.,
                        if active {
                            colours().paper
                        } else {
                            colours().accent
                        },
                    ))
                })
                .child(title)
                .on_click(cx.listener(move |reader, _, _, cx| {
                    match page {
                        Page::Knowledge => reader.library_tab(notebook),
                        Page::Sessions => reader.resume_sessions(),
                        _ => reader.goto(page),
                    }
                    cx.notify();
                }))
        };
        let button = |page| destination_button(page, false);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x0e0914a8))
            .flex()
            .child(
                div()
                    .id("navigation")
                    .w(px(298.))
                    .max_w(gpui::relative(0.85))
                    .h_full()
                    .overflow_y_scroll()
                    .bg(rgb(colours().paper))
                    .border_r_1()
                    .border_color(rgb(colours().border))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .p_3()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(title(tr("Menu")))
                                    .child(Self::button(
                                        "close-menu",
                                        tr("Close"),
                                        false,
                                        cx,
                                        |s| s.drawer = false,
                                    )),
                            )
                            .when_some(self.library_label(), |panel, source| {
                                panel.child(label(source).px_3().pb_1())
                            })
                            .when(
                                !self.show_primary_tabs() && !self.knowledge_dirty(),
                                |panel| {
                                    panel
                                        .when(self.campaign.is_some(), |p| {
                                            p.child(button(Page::Sessions))
                                        })
                                        .child(destination_button(Page::Knowledge, true))
                                        .child(button(Page::Knowledge))
                                },
                            )
                            .when(self.wizard_destination(), |panel| {
                                panel.child(button(Page::Wizard))
                            })
                            .when_some(self.campaign_label(), |panel, name| {
                                panel
                                    .child(label(name).pt_2().pb_1())
                                    .child(button(Page::References))
                            })
                            .when_some(self.session(), |panel, session| {
                                panel
                                    .child(label(session.name.clone()).pt_2().pb_1())
                                    .when(self.page != Page::Transcript, |p| {
                                        p.child(button(Page::Review))
                                    })
                                    .child(button(Page::Actors))
                                    .child(button(Page::Highlights))
                            })
                            .child(
                                div()
                                    .border_t_1()
                                    .border_color(rgb(colours().border))
                                    .my_2(),
                            )
                            .children(
                                self.device_shortcuts(quill_design::plugins::Slot::Navbar, cx),
                            )
                            .child(button(Page::Plugins))
                            .child(button(Page::Sync))
                            .child(button(Page::Settings)),
                    ),
            )
            .child(
                div()
                    .id("dismiss-nav")
                    .flex_1()
                    .h_full()
                    .on_click(cx.listener(|reader, _, _, cx| {
                        reader.drawer = false;
                        cx.notify();
                    })),
            )
    }

    fn invite(&mut self, _scan: bool) {
        #[cfg(target_os = "android")]
        {
            self.invitation_error = !android::invitation(_scan);
        }
    }

    pub(super) fn open_management_page(url: &str) -> bool {
        #[cfg(target_os = "android")]
        {
            android::open_browser(url)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = url;
            false
        }
    }

    pub(super) fn management_links(&self, for_campaign: bool, cx: &Context<Self>) -> Div {
        let mut links = div().flex().flex_col().gap_1();
        let Some(client) = &self.client else {
            return links;
        };
        let Some(workspace) = &self.state.workspace else {
            return links;
        };
        if !self.remote || self.state.status != Status::Connected {
            return links;
        }
        let destinations: &[Destination] = if for_campaign && self.can_edit_campaign() {
            &[Destination::CampaignAdmin]
        } else if for_campaign {
            &[]
        } else if workspace.role == "owner" {
            &[Destination::Handoffs, Destination::WorkspaceAdmin]
        } else {
            &[Destination::Handoffs]
        };
        let mut any = false;
        for &page in destinations {
            if client
                .management_url(&self.state.account_id, page.route())
                .is_none()
            {
                continue;
            }
            if !any {
                links = links.child(label(tr("Open in Browser"))).child(label(tr("Check the selected campaign and workspace in your browser before making changes.")));
                any = true;
            }
            let account = self.state.account_id.clone();
            let campaign = self.campaign.clone();
            links = links.child(Self::button(
                page.route(),
                tr(page.title()),
                false,
                cx,
                move |reader| {
                    if reader.remote
                        && reader.state.account_id == account
                        && reader.campaign == campaign
                        && (!for_campaign || reader.can_edit_campaign())
                        && let Some(url) = reader
                            .client
                            .as_ref()
                            .and_then(|c| c.management_url(&account, page.route()))
                    {
                        Self::open_management_page(&url);
                    }
                },
            ));
        }
        links
    }

    pub(super) fn server_page(&self, cx: &Context<Self>) -> Div {
        let state = &self.state;
        let body = div().flex().flex_col().gap_3().when(state.status==Status::Incompatible,|v|
            v.child(label("This app and server use different API versions. Check for a compatible release.")));
        if self.client.is_none() {
            return body.child(
                card()
                    .child("Secure storage unavailable")
                    .child(label("Unlock this device and restart the app.")),
            );
        }
        if let Some(workspace) = &state.workspace {
            return body
                .child(
                    card()
                        .child(workspace.name.clone())
                        .child(label(workspace.role.clone()))
                        .child(label(format!(
                            "{} sessions saved on this phone",
                            state.cached.len()
                        ))),
                )
                .when(state.status == Status::StorageError, |s| {
                    s.child(label(
                        "Could not save changes. Check available space and restart.",
                    ))
                })
                .child(self.management_links(false, cx))
                .child(Self::button(
                    "server-approve",
                    "Scan desktop sign-in QR",
                    false,
                    cx,
                    |_s| {
                        #[cfg(target_os = "android")]
                        {
                            _s.invitation_error = !android::scan_desktop();
                        }
                    },
                ))
                .when_some(state.approved_desktop, |view, ok| {
                    view.child(label(if ok {
                        "Desktop sign-in approved."
                    } else {
                        "Check that both devices use the same server and scan a fresh code."
                    }))
                })
                .child(Self::button(
                    "server-sign-out",
                    "Sign out and clear downloads",
                    false,
                    cx,
                    |s| s.dialog = Some(Dialog::Forget),
                ));
        }
        if !state.workspaces.is_empty() {
            return body
                .child(label(
                    "Choose a workspace. Opened sessions are saved for offline reading.",
                ))
                .children(state.workspaces.iter().enumerate().map(|(i, w)| {
                    let key = w.id.clone();
                    div()
                        .id(("workspace", i))
                        .role(Role::Button)
                        .aria_label(w.name.clone())
                        .child(card().child(w.name.clone()).child(label(w.role.clone())))
                        .on_click(cx.listener(move |s, _, _, _| {
                            if let Some(client) = &s.client {
                                client.select_workspace(&key);
                            }
                        }))
                }))
                .child(Self::button("cancel-login", tr("Cancel"), false, cx, |s| {
                    if let Some(c) = &s.client {
                        c.forget()
                    }
                }));
        }
        if state.status == Status::Connecting {
            return body
                .child(label("Checking server access…"))
                .child(Self::button(
                    "cancel-sign-in",
                    tr("Cancel"),
                    false,
                    cx,
                    |s| {
                        #[cfg(target_os = "android")]
                        android::cancel_sign_in();
                        if let Some(client) = &s.client {
                            client.forget();
                        }
                    },
                ));
        }
        body.child(
            card()
                .child("Read your campaigns from anywhere")
                .child(label(
                    "Choose a sign-in location. Your Local Sync pairing stays separate.",
                )),
        )
        .when(
            self.invitation_error || state.status == Status::PairingFailed,
            |s| {
                s.child(label(
                    "Could not sign in. Check your server, credentials and workspace membership.",
                ))
            },
        )
        .when(state.status == Status::StorageError, |s| {
            s.child(label(
                "Could not save securely. Check available space and restart.",
            ))
        })
        .child(Self::button(
            "server-login",
            "Connect to server",
            true,
            cx,
            Self::open_login,
        ))
    }

    pub(super) fn sync_page(&self, cx: &Context<Self>) -> Div {
        let state = &self.state;
        let mut body = div().flex().flex_col().gap_3();
        if self.client.is_none() {
            return body.child(
                card()
                    .child("Secure storage unavailable")
                    .child(label("Unlock this device and restart the app.")),
            );
        }
        let info = match state.status {
            Status::AwaitingApproval => "Compare the device ID below and approve on your desktop.",
            Status::Connecting => "Connecting to Power Word Quill…",
            Status::Incompatible => "Check the server and app versions.",
            Status::PairingFailed => {
                "Pairing failed. Generate a new code and try again on the same Wi-Fi network."
            }
            Status::StorageError => "Unable to save securely. Check available space and restart.",
            Status::Connected => "Connected to your desktop",
            Status::Offline if state.paired => {
                "Offline. Open a saved session or reconnect on the same network."
            }
            Status::Offline => {
                "On your desktop, open Settings → Connected Devices and choose Pair Device."
            }
        };
        body = body.child(card().child(gpui::text!(tr(info))).when(
            !state.fingerprint.is_empty(),
            |d| {
                d.child(
                    label(format!("Device ID   {}", state.fingerprint))
                        .text_color(rgb(colours().accent)),
                )
            },
        ));
        if self.invitation_error {
            body = body.child(label("Could not open the pairing dialog."));
        }
        if state.paired {
            body.child(label(format!(
                "{} sessions saved on this device",
                state.cached.len()
            )))
            .child(Self::button(
                "forget-device",
                tr("Forget desktop"),
                false,
                cx,
                |s| s.dialog = Some(Dialog::Forget),
            ))
        } else if matches!(state.status, Status::AwaitingApproval | Status::Connecting) {
            body.child(Self::button("cancel", tr("Cancel"), false, cx, |s| {
                if let Some(c) = &s.client {
                    c.forget();
                }
            }))
        } else {
            body.child(Self::button("scan", tr("Scan QR code"), true, cx, |s| s.invite(true)))
                .child(Self::button("code", tr("Enter pairing code"), false, cx, |s| s.invite(false)))
                .child(label(tr("Only pair with a desktop you trust. Opened sessions are saved for offline reading.")))
                .child(Self::button("switch-server",tr("Connect to PWQ Server"),false,cx,|s|s.goto(Page::Server)))
                .child(Self::button("phone-knowledge",tr("Open Knowledge on this phone"),false,cx,|s|s.goto(Page::Knowledge)))
                .child(label(tr("Nearby desktops")).pt_2().text_color(rgb(colours().accent)))
                .when(state.nearby.is_empty(), |d| d.child(label(tr("Searching on this network…"))))
                .children(state.nearby.iter().map(|host| card().child(host.clone())))
        }
    }
}
