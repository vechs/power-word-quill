//! The server can suggest a relay address, never supply a player token or
//! authorise a Foundry account. Only the player can confirm the pair in Foundry.
use super::*;
use quill_design::vtt::{Capability, supports};
use std::sync::atomic::AtomicBool;

#[derive(Deserialize, PartialEq, Default)]
struct Relay {
    provider: String,
    configured: bool,
    world: String,
    relay_url: String,
    revision: u64,
}

impl Relay {
    fn owlbear(&self) -> bool {
        supports(&self.provider, Capability::CharacterSelection)
            && self.revision > 0
            && !self.configured
            && self.world.is_empty()
            && self.relay_url.is_empty()
    }

    fn valid(&self) -> bool {
        supports(&self.provider, Capability::Library)
            && self.configured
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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Refresh,
    Copy,
    Paste,
}

#[derive(Clone)]
struct Target {
    user: Option<Uuid>,
    server: String,
    gm: bool,
    owner: bool,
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
                user: workspace.user_id,
                server: server.to_owned(),
                gm: workspace
                    .campaign_roles
                    .get(campaign)
                    .unwrap_or(&workspace.role)
                    == "gm",
                owner: workspace.owns(*campaign),
                workspace: workspace.id,
                campaign: *campaign,
                stop,
                field: url.entity_id(),
            },
            api,
        ))
    }

    fn same(&self, other: &Self) -> bool {
        self.user == other.user
            && self.server == other.server
            && self.gm == other.gm
            && self.owner == other.owner
            && self.field == other.field
            && self.workspace == other.workspace
            && self.campaign == other.campaign
            && Arc::ptr_eq(&self.stop, &other.stop)
    }
}

pub(in crate::ui) struct Preset {
    target: Target,
    relay: Relay,
    pub(super) copied: bool,
    loading: bool,
    labels: Vec<String>,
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
    pub(in crate::ui) fn linked_tabletop(&self, existing: Option<Uuid>) -> bool {
        existing.is_some_and(|id| {
            self.active == Some(id)
                && self
                    .server
                    .material_link(&self.settings.root, id, self.materials.selection)
                    .is_some()
        })
    }

    fn live_preset(&self) -> Option<&Preset> {
        let Some(Dialog::Foundry {
            preset: Some(p), ..
        }) = &self.dialog
        else {
            return None;
        };
        Target::open(self)
            .filter(|(target, _)| target.same(&p.target))
            .map(|_| p.as_ref())
    }

    pub(in crate::ui) fn registration_visible(&self) -> bool {
        match &self.dialog {
            Some(Dialog::Foundry {
                preset: None,
                secret,
                ..
            }) => !secret.is_empty(),
            Some(Dialog::Foundry { secret, .. }) => {
                !secret.is_empty()
                    && self
                        .live_preset()
                        .is_some_and(|p| !p.loading && p.relay.valid())
            }
            _ => false,
        }
    }

    pub(super) fn provider_panel(&self, cx: &Context<Self>) -> Div {
        let mut panel = div().flex().flex_col().gap_2();
        let Some(p) = self.live_preset() else {
            return panel.child(label(tr("Result unavailable. Close and reopen to retry.")));
        };
        if p.loading {
            return panel.child(label(tr("Loading…")));
        }
        let mut actions = div().flex().flex_wrap().gap_2().child(
            button("tabletop-refresh", tr("Refresh"))
                .on_click(cx.listener(|v, _, _, cx| v.load_relay(Action::Refresh, cx))),
        );
        if p.target.gm || p.target.owner {
            actions = actions.child(
                action_button("tabletop-open", "link.svg", tr("Campaign settings")).on_click(
                    cx.listener(|v, _, _, cx| {
                        if let Some(p) = v.live_preset()
                            && (p.target.gm || p.target.owner)
                            && crate::server::origin(&p.target.server).as_deref()
                                == Some(&p.target.server)
                        {
                            cx.open_url(&format!("{}/campaign-admin", p.target.server));
                        }
                    }),
                ),
            );
        }
        if p.relay.valid() {
            return panel
                .child(label(tr("Foundry VTT")).text_color(color(ACCENT)))
                .child(actions);
        }
        if p.relay.owlbear() {
            panel = panel.child(
                label(format!("Owlbear Rodeo · {}", tr("Read only"))).text_color(color(ACCENT)),
            );
            if p.target.gm {
                panel=panel.child(label(tr("Paste a character selection for a private preview. Closing this window clears it.")).whitespace_normal());
                actions = actions.child(
                    button("tabletop-paste", tr("Paste"))
                        .on_click(cx.listener(|v, _, _, cx| v.load_relay(Action::Paste, cx))),
                );
                if !p.labels.is_empty() {
                    actions =
                        actions.child(button("tabletop-clear", tr("Clear previews")).on_click(
                            cx.listener(|v, _, _, cx| {
                                if let Some(Dialog::Foundry {
                                    preset: Some(p), ..
                                }) = &mut v.dialog
                                {
                                    p.labels.clear();
                                }
                                cx.notify();
                            }),
                        ));
                }
            } else {
                panel = panel.child(
                    label(tr("Only a campaign GM can preview an Owlbear selection."))
                        .whitespace_normal(),
                );
            }
            return panel.child(actions).children(
                p.labels
                    .iter()
                    .map(|v| label(v.clone()).whitespace_normal()),
            );
        }
        let notice = if p.relay.provider == "none" {
            tr("No tabletop shared with this campaign.")
        } else {
            tr("Could not verify access. Refresh before trying again.")
        };
        actions = actions.child(
            button("local-registration", tr("Use local Foundry settings")).on_click(cx.listener(
                |v, _, _, cx| {
                    if !v
                        .live_preset()
                        .is_some_and(|p| !p.loading && p.relay.provider != "owlbear")
                    {
                        return;
                    }
                    if let Some(Dialog::Foundry { preset, secret, .. }) = &mut v.dialog {
                        if secret.is_empty() {
                            match generate() {
                                Ok(key) => *secret = key,
                                Err(err) => {
                                    v.error = Some(err.to_string());
                                    cx.notify();
                                    return;
                                }
                            }
                        }
                        *preset = None;
                    }
                    cx.notify();
                },
            )),
        );
        panel
            .child(label(notice).whitespace_normal())
            .child(actions)
    }

    pub(super) fn load_relay(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some((target, api)) = Target::open(self) else {
            return;
        };
        let Some(Dialog::Foundry { preset, .. }) = &mut self.dialog else {
            return;
        };
        let prior = preset.get_or_insert_with(|| {
            Box::new(Preset {
                target: target.clone(),
                relay: Relay::default(),
                copied: false,
                loading: false,
                labels: Vec::new(),
            })
        });
        if prior.loading
            || !target.same(&prior.target)
            || action == Action::Paste && (!target.gm || !prior.relay.owlbear())
        {
            return;
        }
        prior.loading = true;
        prior.labels.clear();
        self.error = None;
        let (w, c, user) = (target.workspace, target.campaign, target.user);
        let request = self.runtime.spawn_blocking(move || {
            let path = format!("workspaces/{w}/campaigns/{c}/vtt");
            let relay = api.get::<Relay>(&path).ok()?;
            if action == Action::Paste {
                let spaces = api
                    .get::<Vec<crate::server::Workspace>>("workspaces")
                    .ok()?;
                if !spaces.iter().any(|s| {
                    s.id == w
                        && user.is_some()
                        && s.user_id == user
                        && !s.departed_campaigns.contains(&c)
                        && s.campaign_roles.get(&c).unwrap_or(&s.role) == "gm"
                }) {
                    return None;
                }
            }
            Some(relay)
        });
        cx.spawn(async move |this, cx| {
            let result = request.await.ok().flatten();
            let _ = this.update(cx, |app, cx| app.accept_relay(&target, result, action, cx));
        })
        .detach();
        cx.notify();
    }

    fn accept_relay(
        &mut self,
        target: &Target,
        result: Option<Relay>,
        action: Action,
        cx: &mut Context<Self>,
    ) {
        if !self
            .live_preset()
            .is_some_and(|p| p.loading && p.target.same(target))
        {
            return;
        }
        let Some(Dialog::Foundry {
            parent,
            url,
            secret,
            preset: Some(p),
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        p.loading = false;
        p.copied = false;
        let same = result.as_ref() == Some(&p.relay);
        p.relay = result.unwrap_or_default();
        if action == Action::Paste && same && target.gm && p.relay.owlbear() {
            // Read only after a fresh grant check. Never send selection data
            // through the API, store it in an input, or write a private file.
            if let Some(labels) = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .and_then(|s| quill_design::vtt::owlbear_selection(&s))
            {
                p.labels = labels;
            } else {
                self.error = Some(tr("Paste a valid Owlbear character selection.").into());
            }
        }
        if action == Action::Copy {
            let draft = url.read(cx).as_str().trim();
            if same
                && p.can_copy(parent, draft, secret)
                && let Some(bundle) = p.relay.setup(draft, secret)
            {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(bundle));
                p.copied = true;
            } else {
                self.error = Some(
                    tr("Campaign relay unavailable. Check your connection and reopen the form.")
                        .into(),
                );
            }
        } else if action == Action::Refresh && p.relay.valid() {
            if secret.is_empty()
                && let Ok(key) = generate()
            {
                *secret = key;
            }
            if url.read(cx).as_str().is_empty()
                && matches!(&**parent,Dialog::Campaign{foundry,..} if !foundry.registered())
            {
                url.update(cx, |field, cx| field.emplace(&p.relay.relay_url, cx));
            }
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
            .on_click(cx.listener(|app, _, _, cx| app.load_relay(Action::Copy, cx)))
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
    fn private_owlbear_preview_never_produces_a_player_registration() {
        let mut relay = Relay {
            provider: "owlbear".into(),
            revision: 1,
            ..Relay::default()
        };
        assert!(relay.owlbear());
        assert!(relay.setup("", &"a".repeat(64)).is_none());
        relay.revision = 0;
        assert!(!relay.owlbear());
        relay.revision = 2;
        relay.relay_url = "https://relay.example.org".into();
        relay.world = "Table-1".into();
        relay.configured = true;
        assert!(!relay.owlbear());
        assert!(!relay.valid());
        assert!(relay.setup(&relay.relay_url, &"a".repeat(64)).is_none());
    }
    #[test]
    fn setup_is_only_for_the_exact_visible_https_origin_and_world() {
        let mut relay = Relay {
            provider: "foundry".into(),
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
