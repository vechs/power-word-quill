//! The branded app bar and left drawer share the native GPUI gesture recognizer.
use super::*;

const MENU: &[u8] = br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="none" stroke="black" stroke-width="2" stroke-linecap="round" d="M3 5h18M3 12h18M3 19h18"/></svg>"#;
const SETTINGS: &[u8] = br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><g fill="none" stroke="black" stroke-width="1.8" stroke-linejoin="round"><path d="M10 2h4l.6 2.5 2.4 1.4 2.6-.8 2 3.6-2 1.8v3l2 1.8-2 3.6-2.6-.8-2.4 1.4L14 22h-4l-.6-2.5L7 18.1l-2.6.8-2-3.6 2-1.8v-3l-2-1.8 2-3.6 2.6.8 2.4-1.4Z"/><circle cx="12" cy="12" r="3.5"/></g></svg>"#;

impl Reader {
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
            Status::Connected => tr("Connected"),
            Status::Connecting | Status::AwaitingApproval => tr("Connecting…"),
            _ => tr("Offline"),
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

    pub(super) fn header(&self, cx: &Context<Self>) -> Div {
        let icon = |name: &'static str, data: &'static [u8], action: fn(&mut Self)| {
            div()
                .id(name)
                .role(Role::Button)
                .aria_label(tr(name))
                .size(px(48.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(svg().data(data).size(px(22.)).text_color(rgb(INK)))
                .on_click(cx.listener(move |reader, _, _, cx| {
                    action(reader);
                    cx.notify();
                }))
        };
        let layer = |data: &[u8], color| {
            svg()
                .data(data)
                .absolute()
                .inset_0()
                .size_full()
                .text_color(rgb(color))
        };
        let online = self.state.status == Status::Connected
            && (self.page != Page::Knowledge || self.campaign.is_some());
        div()
            .flex()
            .flex_none()
            .gap_2()
            .py_1()
            .items_center()
            .border_b_1()
            .border_color(rgb(RULE))
            .child(icon("Menu", MENU, |reader| reader.drawer = true))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(34.))
                    .child(layer(include_bytes!("../../quill/assets/die.svg"), GOLD))
                    .child(layer(include_bytes!("../../quill/assets/quill.svg"), QUILL)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_family("Noto Serif")
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(18.))
                            .child("Power Word Quill"),
                    )
                    .when_some(self.library_label(), |bar, status| {
                        bar.child(
                            div()
                                .id("reader-source")
                                .role(Role::Status)
                                .aria_label(status.clone())
                                .text_size(px(12.))
                                .text_color(rgb(if online { MINT } else { MUTED }))
                                .child(status),
                        )
                    }),
            )
            .child(icon("Settings", SETTINGS, |reader| {
                reader.goto(Page::Settings)
            }))
    }

    pub(super) fn swipe(&mut self, phase: TouchPhase, start: f32, dx: f32) -> bool {
        if matches!(phase, TouchPhase::Started) {
            self.swipe = (self.dialog.is_none()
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
        let catalog = self.state.catalog.as_ref();
        let button = |page: Page| {
            let active = self.page == page;
            div()
                .id(("nav", page as usize))
                .role(Role::Button)
                .aria_label(page.title())
                .aria_selected(active)
                .flex()
                .items_center()
                .min_h(px(48.))
                .px_3()
                .rounded_lg()
                .flex_none()
                .when(active, |d| d.bg(rgb(GOLD)).text_color(rgb(PAGE)))
                .child(page.title())
                .on_click(cx.listener(move |reader, _, _, cx| {
                    reader.goto(page);
                    cx.notify();
                }))
        };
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
                    .bg(rgb(PAGE))
                    .border_r_1()
                    .border_color(rgb(RULE))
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
                            .when(catalog.is_some(), |panel| {
                                panel.child(button(Page::Campaigns))
                            })
                            .child(button(Page::Knowledge))
                            .when(
                                self.campaign.is_some() && !self.knowledge_dirty(),
                                |panel| {
                                    panel.child(Self::button(
                                        "phone-journal",
                                        tr("On this phone"),
                                        false,
                                        cx,
                                        |r| {
                                            if let Some(c) = &r.client {
                                                c.close_session();
                                                if r.remote {
                                                    c.watch_materials(None);
                                                }
                                            }
                                            r.campaign = None;
                                            r.selected = None;
                                            r.reference = None;
                                            r.goto(Page::Knowledge);
                                        },
                                    ))
                                },
                            )
                            .when_some(self.campaign_label(), |panel, name| {
                                panel
                                    .child(label(name).pt_2().pb_1())
                                    .child(button(Page::Sessions))
                                    .child(button(Page::References))
                            })
                            .when_some(self.session(), |panel, session| {
                                panel
                                    .child(label(session.name.clone()).pt_2().pb_1())
                                    .child(button(Page::Transcript))
                                    .child(button(Page::Review))
                                    .child(button(Page::Actors))
                                    .child(button(Page::Highlights))
                            })
                            .child(div().border_t_1().border_color(rgb(RULE)).my_2())
                            .child(button(Page::Sync))
                            .child(button(Page::Server))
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

    pub(super) fn server_page(&self, cx: &Context<Self>) -> Div {
        let state = &self.state;
        let body = div().flex().flex_col().gap_3();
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
                .child(Self::button(
                    "server-campaigns",
                    tr("View campaigns"),
                    true,
                    cx,
                    |s| s.goto(Page::Campaigns),
                ))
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
            |_s| {
                #[cfg(target_os = "android")]
                {
                    _s.invitation_error = !android::server_login();
                }
            },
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
        body = body.child(
            card()
                .child(gpui::text!(tr(info)))
                .when(!state.fingerprint.is_empty(), |d| {
                    d.child(
                        label(format!("Device ID   {}", state.fingerprint)).text_color(rgb(GOLD)),
                    )
                }),
        );
        if self.invitation_error {
            body = body.child(label("Could not open the pairing dialog."));
        }
        if state.paired {
            body.child(Self::button(
                "sessions",
                tr("View campaigns"),
                true,
                cx,
                |s| s.goto(Page::Campaigns),
            ))
            .child(label(format!(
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
                .child(label(tr("Nearby desktops")).pt_2().text_color(rgb(GOLD)))
                .when(state.nearby.is_empty(), |d| d.child(label(tr("Searching on this network…"))))
                .children(state.nearby.iter().map(|host| card().child(host.clone())))
        }
    }
}
