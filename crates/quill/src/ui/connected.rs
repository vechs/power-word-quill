//! Pairing authorises a reader for this computer's entire library.
//! Device identities stay local, independent of campaigns and exports.
use super::*;
use gpui::{Bounds, canvas, fill, point, size};
use qrcode::{Color, QrCode};
use quill_sync::{Device, Host};

const PAIR_LIFETIME: Duration = Duration::from_secs(180);

type LiveMarker = Option<(Uuid, Uuid)>;

#[derive(Default)]
pub(super) struct Devices {
    host: Option<Host>,
    folder: Option<PathBuf>,
    live: Arc<Mutex<LiveMarker>>,
    invitation: Option<Invitation>,
    trusted: Vec<Device>,
}

impl Devices {
    pub(super) fn running(&self) -> bool {
        self.host.is_some()
    }

    pub(super) fn recording(&self, session: LiveMarker) {
        if let Ok(mut id) = self.live.lock() {
            *id = session;
        }
    }

    pub(super) fn cancel(&mut self) {
        if self.invitation.take().is_some()
            && let Some(host) = &self.host
        {
            host.cancel_pairing();
        }
    }
}

// No Debug or serialization of one-use pairing credentials.
struct Invitation {
    code: String,
    qr: Rc<QrCode>,
    expires: Instant,
    pending: Option<Device>,
    copied: bool,
}

pub(super) fn pairing_qr(qr: &Rc<QrCode>) -> impl IntoElement {
    // Four-module quiet zone on every edge. Paint from memory in black
    // and white even for custom themes. Never put secrets in the image cache.
    let qr = Rc::clone(qr);
    let width = qr.width();
    let module = px(3.);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            window.paint_quad(fill(bounds, rgb(0xffffff)));
            for y in 0..width {
                let mut x = 0;
                while x < width {
                    if qr[(x, y)] == Color::Light {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    while x < width && qr[(x, y)] == Color::Dark {
                        x += 1;
                    }
                    let origin =
                        bounds.origin + point(module * (start + 4) as f32, module * (y + 4) as f32);
                    window.paint_quad(fill(
                        Bounds::new(origin, size(module * (x - start) as f32, module)),
                        rgb(0),
                    ));
                }
            }
        },
    )
    .size(module * (width + 8) as f32)
    .flex_none()
}

fn device_directory() -> StorageResult<PathBuf> {
    Ok(Settings::path()?.with_file_name("connected-devices"))
}

fn short_id(device: &Device) -> String {
    device.id.chars().take(8).collect()
}

fn device_name(device: &Device) -> String {
    // A pending device supplies its own name. Keep it on one line and out
    // of the independently rendered comparison code.
    device
        .name
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(48)
        .collect()
}

impl Desktop {
    pub(super) fn sync_devices(&mut self, cx: &mut Context<Self>) {
        if !self.settings.connected_devices {
            self.connected = Devices::default();
            if self.showing_devices() {
                self.refresh_trust(cx);
            }
            return;
        }
        let root = &self.settings.root;
        if self.connected.running() && self.connected.folder.as_ref() == Some(root) {
            return;
        }
        // The host follows the library, never the campaign picker. Recreate
        // its data source only if the whole transcript root was moved.
        self.connected = Devices::default();
        let live = self
            .live
            .as_ref()
            .filter(|v| v.started)
            .and_then(|v| self.active.map(|campaign| (campaign, v.id)));
        self.connected.recording(live);
        let source = crate::sync_archive::library(root.clone(), Arc::clone(&self.connected.live));
        let start = device_directory().and_then(|dir| Ok(Host::start(&dir, source)?));
        match start {
            Ok(host) => {
                self.connected.trusted = host.devices();
                self.connected.host = Some(host);
                self.connected.folder = Some(root.clone());
            }
            Err(_) => {
                self.error = Some(
                    tr("Could not start device sharing. Check your private network and try again.")
                        .into(),
                );
                if self.showing_devices() {
                    self.refresh_trust(cx);
                }
            }
        }
        cx.notify();
    }

    fn toggle_sharing(&mut self, enable: bool, cx: &mut Context<Self>) {
        // Like MCP, the explicit switch is immediate. Don't save other draft
        // fields, and never let Cancel or a subsequent Save undo this choice.
        self.error = None;
        self.settings.connected_devices = enable;
        if let Some(Dialog::Settings { draft, .. }) = &mut self.dialog {
            draft.connected_devices = enable;
        }
        self.sync_devices(cx);
        if self.settings.save().is_err() {
            self.connected = Devices::default();
            self.settings.connected_devices = false;
            if let Some(Dialog::Settings { draft, .. }) = &mut self.dialog {
                draft.connected_devices = false;
            }
            self.error = Some(
                tr("Sharing stopped. Could not save this choice. Check sharing after restarting.")
                    .into(),
            );
        }
        cx.notify();
    }

    pub(super) fn showing_devices(&self) -> bool {
        matches!(
            self.dialog,
            Some(Dialog::Settings {
                page: SettingsPage::Devices,
                ..
            })
        )
    }

    pub(super) fn devices_tab(&mut self, tab: SettingsPage, cx: &mut Context<Self>) {
        if tab == SettingsPage::Devices {
            self.refresh_trust(cx);
            self.discover_developer(cx);
        } else {
            self.connected.cancel();
        }
    }

    fn refresh_trust(&mut self, cx: &mut Context<Self>) {
        self.connected.trusted = if let Some(host) = &self.connected.host {
            host.devices()
        } else {
            let devices = device_directory().and_then(|dir| Ok(quill_sync::trust_devices(&dir)?));
            self.result(devices, cx).unwrap_or_default()
        };
    }

    fn begin_pairing(&mut self, cx: &mut Context<Self>) {
        let Some(host) = &self.connected.host else {
            return;
        };
        self.error = None;
        let expires = Instant::now() + PAIR_LIFETIME;
        match host.pair().and_then(|code| {
            let qr = QrCode::new(code.as_bytes()).map_err(io::Error::other)?;
            Ok(Invitation {
                code,
                qr: Rc::new(qr),
                expires,
                pending: None,
                copied: false,
            })
        }) {
            Ok(invitation) => self.connected.invitation = Some(invitation),
            Err(_) => {
                host.cancel_pairing();
                self.error = Some(tr("Could not generate a pairing code.").into());
            }
        }
        cx.notify();
    }

    pub(super) fn poll_pairing(&mut self, cx: &mut Context<Self>) {
        if self.connected.invitation.is_none() {
            return;
        }
        if !self.showing_devices() {
            self.connected.cancel();
            return;
        }
        let (Some(invite), Some(host)) = (&mut self.connected.invitation, &self.connected.host)
        else {
            return;
        };
        let pending = host.pending();
        if Instant::now() >= invite.expires || (invite.pending.is_some() && pending.is_none()) {
            self.connected.cancel();
            self.inform(tr("Pairing expired. Generate a new code to try again."), cx);
        } else if invite.pending.as_ref().map(|d| &d.id) != pending.as_ref().map(|d| &d.id) {
            invite.pending = pending;
            cx.notify();
        }
    }

    fn decide_pairing(&mut self, id: &str, approve: bool, cx: &mut Context<Self>) {
        let Some(host) = self.connected.host.as_ref() else {
            return;
        };
        if host.decide(id, approve).is_err() {
            self.error = Some(tr("Pairing failed. Generate a new code to try again.").into());
            self.connected.cancel();
        } else {
            self.connected.invitation = None;
        }
        self.refresh_trust(cx);
        cx.notify();
    }

    fn revoke_pairing(&mut self, id: &str, cx: &mut Context<Self>) {
        let result = match &self.connected.host {
            Some(host) => host.revoke(id).map_err(Into::into),
            None => device_directory().and_then(|dir| Ok(quill_sync::revoke_device(&dir, id)?)),
        };
        if self.result(result, cx).is_some() {
            self.refresh_trust(cx);
        }
    }

    fn invitation_view(&self, invite: &Invitation, cx: &Context<Self>) -> Div {
        let cancel =
            button("cancel-pair", tr("Cancel pairing")).on_click(cx.listener(|v, _, _, cx| {
                v.connected.cancel();
                cx.notify();
            }));
        if let Some(device) = &invite.pending {
            return setting_group(tr("Authorise this device for all campaigns?"))
                .child(div().truncate().child(device_name(device)))
                .child(
                    label(tr(
                        "Only authorise if the code matches the one on your phone.",
                    ))
                    .whitespace_normal(),
                )
                .child(
                    div()
                        .text_size(ui_px(24.))
                        .text_color(color(ACCENT))
                        .child(short_id(device)),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .children([false, true].map(|approve| {
                            let id = device.id.clone();
                            button(
                                ("approve-device", usize::from(approve)),
                                if approve {
                                    tr("Authorise")
                                } else {
                                    tr("Reject")
                                },
                            )
                            .when(approve, |b| {
                                b.bg(color(ACCENT)).text_color(color(BACKGROUND))
                            })
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.decide_pairing(&id, approve, cx)),
                            )
                        })),
                );
        }
        div().flex().items_center().gap_3()
            .child(pairing_qr(&invite.qr))
            .child(setting_group(tr("Pair Device"))
                .min_w_0().flex_1()
                .child(label(tr("Scan with Power Word Quill on the same network. Keep this tab open. The code works once for three minutes.")).whitespace_normal())
                .child(div().flex().flex_wrap().gap_2()
                    .child(button("copy-pair", if invite.copied { tr("Code copied") } else { tr("Copy pairing code") }).on_click(cx.listener(|v, _, _, cx| {
                        if let Some(invite) = &mut v.connected.invitation {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(invite.code.clone()));
                            invite.copied = true;
                            cx.notify();
                        }
                    })))
                    .child(cancel)))
    }

    pub(super) fn connected_settings(&self, cx: &Context<Self>) -> Div {
        let form = div().flex().flex_col().gap_2();
        if let Some(invite) = &self.connected.invitation {
            return form.child(self.invitation_view(invite, cx));
        }
        let enabled = self.settings.connected_devices;
        let sharing = setting_group(tr("All campaigns on this computer"))
            .child(option_switch("share-library", tr("Share on local network"), enabled)
                .on_click(cx.listener(move |v, _, _, cx| v.toggle_sharing(!enabled, cx))))
            .child(label(tr("Paired devices can read and save all current and future campaigns, including live transcripts. Sharing applies immediately and resumes when you restart Power Word Quill.")).whitespace_normal())
            .when_some(self.connected.host.as_ref(), |d, host| {
                d.child(div().flex().items_center().justify_between()
                    .child(label(host.address().to_string()))
                    .child(button("pair-device", tr("Pair Device")).bg(color(ACCENT)).text_color(color(BACKGROUND))
                        .on_click(cx.listener(|v, _, _, cx| v.begin_pairing(cx)))))
            })
            .when(enabled && self.connected.host.is_none(), |d| d.child(
                 button("retry-sharing", tr("Retry sharing")).on_click(cx.listener(|v, _, _, cx| v.toggle_sharing(true, cx)))));
        let server = self.server_settings(cx);
        let form = if self.server.signed_in() {
            form.child(server).child(sharing)
        } else {
            form.child(sharing).child(server)
        };
        form.child(setting_group(tr("Paired devices"))
            .when(self.connected.trusted.is_empty(), |d| d.child(label(tr("No devices paired"))))
            .children(self.connected.trusted.iter().enumerate().map(|(index, device)| {
                let key = device.id.clone();
                div().flex().items_center().gap_2()
                    .child(div().min_w_0().flex_1().truncate().child(device_name(device)))
                    .child(label(short_id(device)))
                    .child(button(("revoke-device", index), tr("Revoke"))
                        .on_click(cx.listener(move |v, _, _, cx| v.revoke_pairing(&key, cx))))
            }))
            .when(!self.connected.trusted.is_empty(), |d| d.child(label(tr("Revoking access stops future updates. Saved copies stay on the device.")).whitespace_normal())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_sharing_is_opt_in_and_survives_campaign_changes() -> StorageResult<()> {
        let first = Uuid::new_v4();
        let mut settings: Settings = serde_json::from_value(json!({"lastCampaign": first}))?;
        assert!(!settings.connected_devices);
        settings.connected_devices = true;
        settings.last_campaign = Some(Uuid::new_v4());
        let saved: Settings = serde_json::from_value(serde_json::to_value(settings)?)?;
        assert!(saved.connected_devices);
        assert_eq!(device_directory()?.parent(), Settings::path()?.parent());
        Ok(())
    }

    #[test]
    fn pending_display_name_cannot_rearrange_the_fingerprint() {
        let device = Device {
            id: "ce4f1968bb01".into(),
            name: "Reader\r\n\u{202e}abcdef".into(),
        };
        assert_eq!(device_name(&device), "Readerabcdef");
        assert_eq!(short_id(&device), "ce4f1968");
    }

    #[test]
    fn live_marker_distinguishes_matching_session_ids_in_two_campaigns() {
        let devices = Devices::default();
        let session = Uuid::new_v4();
        for campaign in [Uuid::new_v4(), Uuid::new_v4()] {
            devices.recording(Some((campaign, session)));
            assert_eq!(
                *devices.live.lock().expect("marker"),
                Some((campaign, session))
            );
        }
        devices.recording(None);
        assert_eq!(*devices.live.lock().expect("marker"), None);
    }
}
