//! The server can suggest a relay address, never supply a player token or
//! authorise a Foundry account. Only the player can confirm the pair in Foundry.
use super::*;
use std::sync::atomic::AtomicBool;

#[derive(Deserialize, PartialEq)]
struct Relay {
    configured: bool,
    world: String,
    relay_url: String,
    revision: u64,
}

impl Relay {
    fn valid(&self) -> bool {
        self.configured
            && self.revision > 0
            && (1..=64).contains(&self.world.len())
            && self
                .world
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && self.relay_url.len() <= 512
            && url::Url::parse(&self.relay_url).is_ok_and(|parsed| {
                parsed.scheme() == "https"
                    && parsed.origin().ascii_serialization() == self.relay_url
            })
    }

    fn setup(&self, url: &str, token: &str) -> Option<String> {
        if !self.valid()
            || self.relay_url != url
            || token.len() != 64
            || !token
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return None;
        }
        Some(json!({"pwq":1, "relay":self.relay_url, "world":self.world,"token":token}).to_string())
    }
}

struct Target {
    workspace: Uuid,
    campaign: Uuid,
    stop: Arc<AtomicBool>,
    field: gpui::EntityId,
}

impl Target {
    fn open(app: &Desktop) -> Option<(Self, crate::server::Api)> {
        let Some(Dialog::Foundry { url, parent, .. }) = &app.dialog else {
            return None;
        };
        let Dialog::Campaign {
            existing: Some(campaign),
            ..
        } = &**parent
        else {
            return None;
        };
        if Some(*campaign) != app.active {
            return None;
        }
        let (server, workspace, stop) =
            app.server
                .material_link(&app.settings.root, *campaign, app.materials.selection)?;
        let api = app.server.client_for(server, &stop)?;
        Some((
            Self {
                workspace: workspace.id,
                campaign: *campaign,
                stop,
                field: url.entity_id(),
            },
            api,
        ))
    }

    fn same(&self, other: &Self) -> bool {
        self.field == other.field
            && self.workspace == other.workspace
            && self.campaign == other.campaign
            && Arc::ptr_eq(&self.stop, &other.stop)
    }
}

pub(in crate::ui) struct Preset {
    target: Target,
    relay: Relay,
    pub(super) copied: bool,
}

impl Preset {
    // A new address must never receive the previous address's token, even when
    // the player edits the draft while a refresh is in flight.
    fn can_copy(&self, parent: &Dialog, url: &str, token: &str) -> bool {
        matches!(parent, Dialog::Campaign {foundry, ..} if self.relay.relay_url == url
            && foundry.current.as_ref().is_none_or(|old|
                old.secret != token || old.url.trim_end_matches('/') == url))
    }
}

impl Desktop {
    pub(super) fn load_relay(&self, copy: bool, cx: &Context<Self>) {
        let Some((target, api)) = Target::open(self) else {
            return;
        };
        let path = format!(
            "workspaces/{}/campaigns/{}/foundry-relay",
            target.workspace, target.campaign
        );
        let request = self
            .runtime
            .spawn_blocking(move || api.get::<Relay>(&path).ok().filter(Relay::valid));
        cx.spawn(async move |this, cx| {
            let result = request.await.ok().flatten();
            let _ = this.update(cx, |app, cx| app.accept_relay(target, result, copy, cx));
        })
        .detach();
    }

    fn accept_relay(
        &mut self,
        target: Target,
        result: Option<Relay>,
        copy: bool,
        cx: &mut Context<Self>,
    ) {
        if !Target::open(self).is_some_and(|(current, _)| current.same(&target)) {
            return;
        }
        let Some(Dialog::Foundry {
            parent,
            url,
            secret,
            preset,
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        if copy {
            let draft = url.read(cx).as_str().trim();
            if let Some(prior) = preset.as_mut()
                && target.same(&prior.target)
                && result.as_ref() == Some(&prior.relay)
                && prior.can_copy(parent, draft, secret)
                && let Some(bundle) = prior.relay.setup(draft, secret)
            {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(bundle));
                prior.copied = true;
            } else {
                *preset = None;
                self.error = Some(
                    tr("Campaign relay unavailable. Check your connection and reopen the form.")
                        .into(),
                );
            }
        } else if let Some(relay) = result {
            // Never overwrite a saved address or text already entered.
            if url.read(cx).as_str().is_empty()
                && matches!(&**parent, Dialog::Campaign {foundry,..} if !foundry.registered())
            {
                url.update(cx, |field, cx| field.emplace(&relay.relay_url, cx));
            }
            *preset = Some(Box::new(Preset {
                target,
                relay,
                copied: false,
            }));
        }
        cx.notify();
    }

    pub(super) fn relay_choice(&self, cx: &Context<Self>) -> Option<Div> {
        let Dialog::Foundry {
            url,
            parent,
            secret,
            preset: Some(preset),
            ..
        } = self.dialog.as_ref()?
        else {
            return None;
        };
        if !Target::open(self).is_some_and(|(target, _)| target.same(&preset.target)) {
            return None;
        }
        let relay = &preset.relay;
        let matches = preset.can_copy(parent, url.read(cx).as_str().trim(), secret);
        let action = if matches {
            button(
                "copy-player-setup",
                if preset.copied {
                    tr("Player setup copied")
                } else {
                    tr("Copy player setup")
                },
            )
            .on_click(cx.listener(|app, _, _, cx| app.load_relay(true, cx)))
        } else {
            button("choose-campaign-relay", tr("Use campaign relay")).on_click(cx.listener(
                |app, _, _, cx| {
                    let Some((target, _)) = Target::open(app) else {
                        return;
                    };
                    if let Some(next) = app.result(generate(), cx)
                        && let Some(Dialog::Foundry {
                            url,
                            secret,
                            copied,
                            preset: Some(preset),
                            ..
                        }) = &mut app.dialog
                        && target.same(&preset.target)
                    {
                        url.update(cx, |field, cx| field.emplace(&preset.relay.relay_url, cx));
                        *secret = next;
                        *copied = false;
                        preset.copied = false;
                        cx.notify();
                    }
                },
            ))
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    label(format!("{} · {}", relay.world, relay.relay_url))
                        .flex_1()
                        .whitespace_normal(),
                )
                .child(action),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_is_only_for_the_exact_visible_https_origin_and_world() {
        let mut relay = Relay {
            configured: true,
            world: "Table-1".into(),
            relay_url: "https://relay.example.org".into(),
            revision: 2,
        };
        let token = "f".repeat(64);
        let setup = relay
            .setup(&relay.relay_url, &token)
            .expect("approved preset");
        assert_eq!(
            serde_json::from_str::<Value>(&setup).expect("bundle"),
            json!({"pwq":1,"relay":relay.relay_url,"world":"Table-1","token":token})
        );
        assert!(relay.setup("https://changed.example.org", &token).is_none());
        assert!(relay.setup(&relay.relay_url, &"A".repeat(64)).is_none());
        relay.configured = false;
        assert!(!relay.valid());
        relay.configured = true;
        relay.world = "bad/world".into();
        assert!(!relay.valid());
        relay.world = "coast".into();
        for bad in [
            "http://relay.org",
            "https://u:p@relay.org",
            "https://relay.org/path",
            "https://relay.org?token=bad",
        ] {
            bad.clone_into(&mut relay.relay_url);
            assert!(!relay.valid());
        }
    }
}
