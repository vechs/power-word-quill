//! The server owns link eligibility, expiry and revocation. A receipt crosses
//! directly from the worker to the clipboard after a fresh context check.
use super::*;
use quill_design::handout::{self, Action as Link};
use remote::Target;
use serde::Deserialize;
use view::{row, stack};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Pin {
    user: Uuid,
    id: Uuid,
    version: u64,
}

impl Pin {
    fn new(item: &Material, data: &Snapshot) -> Option<Self> {
        (item.kind == Kind::Handout
            && data.gm()
            && item.author == Some(data.user)
            && item.visibility == Audience::Campaign
            && item.version > 0)
            .then_some(Self {
                user: data.user,
                id: item.id,
                version: item.version,
            })
    }
}

#[derive(Deserialize)]
struct Status {
    version: u64,
    enabled: bool,
    eligible: bool,
    id: Option<Uuid>,
    expires: Option<String>,
}

#[derive(Deserialize)]
struct Issued {
    version: u64,
    code: String,
    id: Uuid,
    expires: String,
}

enum State {
    Waiting,
    Notice(&'static str),
    Ready,
    Live(Uuid, jiff::Timestamp, bool),
    ConfirmRevoke(Uuid),
}

impl State {
    fn action(&self) -> Option<Link> {
        match self {
            Self::Ready => Some(Link::Issue),
            Self::Live(..) => Some(Link::ReviewRevoke),
            Self::ConfirmRevoke(_) => Some(Link::Revoke),
            Self::Waiting | Self::Notice(_) => None,
        }
    }
}

pub(super) struct Panel {
    target: Target,
    pin: Pin,
    request: Uuid,
    state: State,
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

fn send(
    api: &crate::server::Api,
    target: &Target,
    pin: Pin,
    action: Link,
    revoke: Option<Uuid>,
) -> StorageResult<(State, Option<Zeroizing<String>>)> {
    let path = format!("{}/{}/public-link", target.path(), pin.id);
    let state = match action {
        Link::Check => {
            let status: Status = api.get(&path)?;
            if status.version != pin.version {
                return Err(invalid().into());
            }
            if let Some(id) = status.id {
                State::Live(id, status.expires.ok_or_else(invalid)?.parse()?, false)
            } else if !status.enabled {
                State::Notice("Public links are disabled on this server.")
            } else if !status.eligible {
                State::Notice("This handout and your campaign access must both allow copying.")
            } else {
                State::Ready
            }
        }
        Link::Issue => {
            let receipt: Issued = api.post_json(
                &path,
                &serde_json::json!({
                    "base": pin.version, "minutes": handout::MINUTES, "confirm_public": true
                }),
            )?;
            let code = Zeroizing::new(receipt.code);
            if receipt.version != pin.version
                || code.len() != 64
                || !code.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(invalid().into());
            }
            return Ok((
                State::Live(receipt.id, receipt.expires.parse()?, true),
                Some(code),
            ));
        }
        Link::Revoke => {
            api.remove_material(&format!("{path}/{}", revoke.ok_or_else(invalid)?))?;
            State::Notice("Public link revoked.")
        }
        Link::ReviewRevoke => return Err(invalid().into()),
    };
    Ok((state, None))
}

impl Desktop {
    fn current_handout(&self, cx: &Context<Self>) -> Option<Pin> {
        let m = &self.materials;
        if self.workspace != Workspace::Notebook || m.share.is_some() || m.edit.is_some() {
            return None;
        }
        let entries = m.notebook_entries(cx);
        let item = entries
            .iter()
            .copied()
            .find(|i| Some(i.key()) == m.selected[0])
            .or_else(|| entries.first().copied())?;
        Pin::new(item, m.server()?)
    }

    fn public_action(
        &mut self,
        pin: Pin,
        action: Link,
        reviewed: Option<Uuid>,
        cx: &mut Context<Self>,
    ) {
        if self.current_handout(cx) != Some(pin) || self.materials.busy() {
            return;
        }
        let Some(target) = Target::open(self) else {
            return;
        };
        if !self
            .materials
            .remote
            .as_ref()
            .is_some_and(|r| r.target.same(&target))
        {
            return;
        }
        let mut revoke = None;
        if action != Link::Check {
            let Some(panel) = self.materials.public_link.as_mut().filter(|p| {
                Some(p.request) == reviewed
                    && p.pin == pin
                    && p.target.same(&target)
                    && p.state.action() == Some(action)
            }) else {
                return;
            };
            if let State::Live(id, ..) = panel.state {
                panel.state = State::ConfirmRevoke(id);
                cx.notify();
                return;
            }
            if let State::ConfirmRevoke(id) = panel.state {
                revoke = Some(id);
            }
        }
        let Some(api) = self.server.client_for(&target.url, &target.stop) else {
            return;
        };
        let request = Uuid::new_v4();
        self.materials.public_link = Some(Panel {
            target: target.clone(),
            pin,
            request,
            state: State::Waiting,
        });
        cx.notify();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let work = target.clone();
            let result = runtime.spawn_blocking(move || send(&api,&work,pin,action,revoke).ok()).await.ok().flatten();
            let _ = this.update(cx, |app,cx| {
                if app.current_handout(cx) != Some(pin) || target.stop.load(std::sync::atomic::Ordering::Acquire)
                    || !Target::open(app).is_some_and(|t|target.same(&t)) {return;}
                let Some(panel) = app.materials.public_link.as_mut().filter(|p|p.request==request) else {return;};
                let (state, code) = result.unwrap_or((State::Notice("Link status unknown. Check your full sign-in and refresh before trying again."),None));
                panel.state = state;
                if let Some(code) = code {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!("{}/handout#{}",target.url,code.as_str())));
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn public_link_panel(&self, item: &Material, cx: &Context<Self>) -> Option<Div> {
        let pin = Pin::new(item, self.materials.server()?)?;
        let remote = self.materials.remote.as_ref()?;
        let panel = self
            .materials
            .public_link
            .as_ref()
            .filter(|p| p.pin == pin && p.target.same(&remote.target));
        let reviewed = panel.map(|p| p.request);
        let control = |action: Link| {
            button("public-handout", tr(action.label())).on_click(
                cx.listener(move |app, _, _, cx| app.public_action(pin, action, reviewed, cx)),
            )
        };
        let Some(panel) = panel else {
            return (!remote.busy).then(|| row().child(control(Link::Check)));
        };
        let message = match &panel.state {
            State::Waiting => tr("Contacting server…").to_owned(),
            State::Notice(msg) => tr(msg).to_owned(),
            State::Ready => tr(handout::WARNING).to_owned(),
            State::Live(_, expires, copied) => format!(
                "{} · {} {}",
                if *copied {
                    tr("Link copied")
                } else {
                    tr("Public link")
                },
                tr("Expires"),
                expires.strftime("%Y-%m-%d %H:%M UTC")
            ),
            State::ConfirmRevoke(_) => tr(handout::REVOKE).to_owned(),
        };
        let actions = row()
            .children(panel.state.action().filter(|_| !remote.busy).map(control))
            .child(
                button("close-public-handout", tr("Close")).on_click(cx.listener(
                    |app, _, _, cx| {
                        app.materials.public_link = None;
                        cx.notify();
                    },
                )),
            );
        Some(
            stack()
                .p_3()
                .rounded_md()
                .bg(color(SIDEBAR))
                .child(view::chip(format!(
                    "{} · {} {}",
                    tr("Public link"),
                    tr("Version"),
                    pin.version
                )))
                .child(div().whitespace_normal().child(message))
                .child(actions),
        )
    }

    #[cfg(pwq_knowledge_capture)]
    pub(in crate::ui) fn capture_link(&mut self, cx: &mut Context<Self>) {
        assert!(self.settings.demo && self.prepare_local_book(cx));
        self.open_notebook(cx);
        let user = Uuid::new_v4();
        let mut item = Material::new(Kind::Handout,"A letter from the harbour".into(),
            "Meet at the old lighthouse when the tide turns. Bring the brass key and a lantern.\n\nThe ferry leaves at first bell.".into());
        item.visibility = Audience::Campaign;
        item.version = 3;
        item.author = Some(user);
        self.materials.selected[0] = Some(item.key());
        let remote = Remote::capture_handout(self.active.expect("demo campaign"), user, item);
        let data = remote.data.as_ref().expect("demo");
        self.materials.public_link = Some(Panel {
            target: remote.target.clone(),
            pin: Pin::new(&data.items[0], data).expect("author"),
            request: Uuid::new_v4(),
            state: State::Ready,
        });
        self.materials.remote = Some(remote);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_link_requires_the_same_gm_author_and_campaign_handout_revision() {
        let user = Uuid::new_v4();
        let data = Snapshot::for_test(user, "owner", vec![]);
        let mut item = Material::new(Kind::Handout, String::new(), String::new());
        item.author = Some(user);
        item.version = 1;
        assert!(Pin::new(&item, &data).is_none());
        item.visibility = Audience::Campaign;
        let pin = Pin::new(&item, &data).expect("eligible");
        assert!(Pin::new(&item, &Snapshot::for_test(user, "editor", vec![])).is_none());
        assert!(Pin::new(&item, &Snapshot::for_test(Uuid::new_v4(), "owner", vec![])).is_none());
        item.version += 1;
        assert!(Pin::new(&item, &data) != Some(pin));
        item.kind = Kind::Note;
        assert!(Pin::new(&item, &data).is_none());
        assert!(
            State::Live(user, jiff::Timestamp::now(), true).action() == Some(Link::ReviewRevoke)
        );
        assert!(State::ConfirmRevoke(user).action() == Some(Link::Revoke));
    }
}
