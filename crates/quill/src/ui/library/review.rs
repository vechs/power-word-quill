//! Peer edits and private author history. Requests use the same authenticated
//! snapshot and workspace-specific worker as publishing and discussion.
mod presence;
use super::*;
use crate::server::Api;
use serde::Deserialize;
use serde_json::Value;
use view::{row, stack};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Anchor {
    id: Uuid,
    base: u64,
    user: Uuid,
    author: Uuid,
}
impl Anchor {
    fn for_item(item: &Material, s: &Snapshot) -> Option<Self> {
        if !s.may_discuss() {
            return None;
        }
        Some(Self {
            id: item.id,
            base: item.version,
            user: s.user,
            author: item.author?,
        })
    }
    fn owner(self) -> bool {
        self.user == self.author
    }
    fn current(self, s: &Snapshot) -> Option<&Material> {
        s.items.iter().find(|m| Self::for_item(m, s) == Some(self))
    }
}

#[derive(Deserialize)]
struct Proposal {
    id: Uuid,
    name: String,
    at: String,
}
#[derive(Deserialize)]
struct Prior {
    revision: u64,
    name: Option<String>,
    at: String,
    restored_from: Option<u64>,
    also: Option<String>,
}
#[derive(Deserialize)]
struct Index {
    proposals: Vec<Proposal>,
    history: Vec<Prior>,
}
#[derive(Deserialize)]
struct Changes {
    pair: Option<[Uuid; 2]>,
    title: Option<String>,
    text: Option<String>,
}

#[derive(Clone, Copy)]
enum Page {
    Index(Option<u64>),
    Proposal(Uuid),
    Joint([Uuid; 2]),
    Revision(u64),
}
enum Response {
    Index(Index),
    Detail(Changes),
}
pub(super) struct Job {
    anchor: Anchor,
    page: Page,
    write: Option<Value>,
    response: Option<Response>,
}

impl Job {
    pub(super) fn failed_message(&self) -> &'static str {
        if matches!(self.page, Page::Joint(_)) {
            tr(
                "Could not combine these suggestions. Check for overlapping edits or review each separately.",
            )
        } else {
            tr("Review failed. Check access and compare the latest version.")
        }
    }
    pub(super) fn id(&self) -> Uuid {
        self.anchor.id
    }
    fn read(anchor: Anchor, page: Page) -> Self {
        Self {
            anchor,
            page,
            write: None,
            response: None,
        }
    }

    pub(super) fn run(&mut self, api: &Api, path: &str) -> StorageResult<()> {
        let path = format!("{path}/{}/review", self.anchor.id);
        if let Some(data) = &self.write {
            api.put(&path, data)?;
            return Ok(());
        }
        let path = format!("{path}?base={}", self.anchor.base);
        self.response = Some(match self.page {
            Page::Index(None) => Response::Index(api.get(&path)?),
            Page::Index(Some(before)) => {
                Response::Index(api.get(&format!("{path}&before={before}"))?)
            }
            Page::Proposal(id) => Response::Detail(api.get(&format!("{path}&proposal={id}"))?),
            Page::Joint(pair) => {
                let [first, second] = pair;
                let changes: Changes =
                    api.get(&format!("{path}&proposal={first}&alongside={second}"))?;
                // Older servers ignore the second parameter.
                if changes.pair != Some(pair) || !self.anchor.owner() || first == second {
                    return Err(std::io::Error::other("Missing joint review").into());
                }
                Response::Detail(changes)
            }
            Page::Revision(v) => Response::Detail(api.get(&format!("{path}&revision={v}"))?),
        });
        Ok(())
    }
}

struct ComparedField {
    comparison: comparison::Comparison,
    after: String,
}

impl ComparedField {
    fn from_change(before: &str, after: Option<String>) -> Option<Self> {
        let after = after.filter(|value| value != before)?;
        Some(Self {
            comparison: comparison::Comparison::new(before.to_owned(), &after),
            after,
        })
    }
}

enum Content {
    Index(Index),
    Suggest(Field, Field),
    Compare(Box<[Option<ComparedField>; 2]>),
}
pub(super) struct Panel {
    anchor: Anchor,
    page: Page,
    content: Content,
    take: [bool; 2],
    confirm: bool,
    presence: presence::Presence,
    chosen: Vec<Uuid>,
}

fn patch(item: &Material, title: &str, text: &str) -> Option<Value> {
    let mut data = json!({"action":"propose","base":item.version});
    if title != item.title {
        if title.trim().is_empty() || title.len() > 240 {
            return None;
        }
        data["title"] = json!(title);
    }
    if text != item.text {
        if text.trim().is_empty() || text.len() > 1_048_576 {
            return None;
        }
        data["text"] = json!(text);
    }
    (title != item.title || text != item.text).then_some(data)
}

impl Panel {
    pub(super) fn valid(&self, s: &Snapshot) -> bool {
        self.anchor.current(s).is_some()
    }
    pub(super) fn receive(job: Job, s: &Snapshot, cx: &mut Context<Desktop>) -> Option<Self> {
        let anchor = job.anchor;
        let item = anchor.current(s)?;
        let content = match job.response? {
            Response::Index(index) if !anchor.owner() && index.proposals.is_empty() => {
                Content::Suggest(field(item.title.clone(), cx), field(item.text.clone(), cx))
            }
            Response::Index(index) => Content::Index(index),
            Response::Detail(details) => Content::Compare(Box::new([
                ComparedField::from_change(&item.title, details.title),
                ComparedField::from_change(&item.text, details.text),
            ])),
        };
        Some(Self {
            anchor,
            page: job.page,
            content,
            take: [false; 2],
            confirm: false,
            presence: Default::default(),
            chosen: vec![],
        })
    }

    fn decision(&self) -> Option<Value> {
        let base = self.anchor.base;
        let [title, text] = self.take;
        Some(match self.page {
            Page::Proposal(proposal) if !self.anchor.owner() => {
                json!({"action":"withdraw","base":base,"proposal":proposal})
            }
            Page::Proposal(proposal) => {
                json!({"action":"decide","base":base,"proposal":proposal,"title":title,"text":text})
            }
            Page::Joint(pair) if self.anchor.owner() && pair[0] != pair[1] => {
                json!({"action":"combine","base":base,"pair":pair})
            }
            Page::Revision(revision) if self.anchor.owner() && (title || text) => {
                json!({"action":"restore","base":base,"revision":revision,"title":title,"text":text})
            }
            _ => return None,
        })
    }
}

impl Desktop {
    fn request_review(&mut self, job: Job, cx: &mut Context<Self>) {
        if self
            .materials
            .server()
            .and_then(|s| job.anchor.current(s))
            .is_some()
        {
            if self.materials.busy() {
                self.inform(tr("Working…"), cx);
            } else {
                self.request_materials(Action::Review(Box::new(job)), cx);
            }
            cx.notify();
        }
    }

    pub(super) fn peer_review(
        &self,
        item: &Material,
        index: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let snapshot = self.materials.server()?;
        let anchor = Anchor::for_item(item, snapshot)?;
        let m = &self.materials;
        if m.share.is_some() || m.edit.is_some() {
            return None;
        }
        let active = m.review.as_ref().filter(|panel| panel.anchor == anchor);
        let mut view = stack().gap_2();
        let mut nav = row();
        if m.remote
            .as_ref()
            .is_some_and(|r| r.reviewing == Some(item.id))
        {
            return Some(view.child(label(tr("Working…"))));
        }
        let Some(panel) = active else {
            let mut title = if anchor.owner() {
                tr("Review & history")
            } else {
                tr("Suggest changes")
            }
            .to_owned();
            if anchor.owner() && item.pending_edits > 0 {
                title.push_str(&format!(" · {}", item.pending_edits));
            }
            return Some(
                view.child(button(("peer-review", index), title).self_start().on_click(
                    cx.listener(move |app, _, _, cx| {
                        app.request_review(Job::read(anchor, Page::Index(None)), cx);
                    }),
                )),
            );
        };
        nav = nav.child(button("close-peer", tr("Close")).on_click(cx.listener(
            |app, _, _, cx| {
                app.materials.review = None;
                cx.notify();
            },
        )));
        let page_button = |id: SharedString, name: String, page: Page| {
            button(id, name).on_click(
                cx.listener(move |app, _, _, cx| app.request_review(Job::read(anchor, page), cx)),
            )
        };
        if !matches!(panel.page, Page::Index(None)) {
            nav = nav.child(page_button(
                "back-peer".into(),
                tr("Back").into(),
                Page::Index(None),
            ));
        }
        view = view.p_3().rounded_lg().bg(color(SIDEBAR)).child(nav);
        if item.visibility != Audience::Private {
            view = view.child(panel.presence_controls(cx));
        }
        match &panel.content {
            Content::Index(list) => {
                view = view.child(heading(format!(
                    "{} · {}",
                    tr("Review"),
                    list.proposals.len()
                )));
                let may_combine =
                    anchor.owner() && snapshot.may_edit(item) && list.proposals.len() > 1;
                if may_combine {
                    view = view.child(
                        label(tr("Select two suggestions to compare together."))
                            .whitespace_normal(),
                    );
                }
                for p in &list.proposals {
                    let id = p.id;
                    let mut entry = row();
                    if may_combine {
                        let chosen = panel.chosen.contains(&id);
                        let toggle = checkbox(
                            SharedString::from(format!("combine-{id}")),
                            format!("{} · {}", tr("Compare together"), p.name),
                            chosen,
                        );
                        entry = entry.child(if chosen || panel.chosen.len() < 2 {
                            toggle.on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(active) =
                                    app.materials.review.as_mut().filter(|p| p.anchor == anchor)
                                    && let Content::Index(list) = &active.content
                                    && list.proposals.iter().any(|p| p.id == id)
                                {
                                    if active.chosen.contains(&id) {
                                        active.chosen.retain(|x| *x != id);
                                    } else if active.chosen.len() < 2 {
                                        active.chosen.push(id);
                                    }
                                    cx.notify();
                                }
                            }))
                        } else {
                            toggle.opacity(0.4).aria_disabled(true)
                        });
                    }
                    view = view.child(entry.child(page_button(
                        format!("proposal-{}", p.id).into(),
                        format!("{} · {}", p.name, p.at),
                        Page::Proposal(p.id),
                    )));
                }
                if may_combine && let [first, second] = panel.chosen.as_slice() {
                    view = view.child(page_button(
                        "review-joint".into(),
                        tr("Compare together").into(),
                        Page::Joint([*first, *second]),
                    ));
                }
                if anchor.owner() {
                    view = view.child(heading(tr("History")));
                    for prior in &list.history {
                        let rev = prior.revision;
                        let mut name = format!("v{rev} · {}", prior.at);
                        if let Some(user) = &prior.name {
                            name.push_str(&format!(" · {user}"))
                        }
                        if let Some(user) = &prior.also {
                            name.push_str(&format!(" + {user}"))
                        }
                        if let Some(from) = prior.restored_from {
                            name.push_str(&format!(" · ↶ v{from}"))
                        }
                        view = view.child(page_button(
                            format!("revision-{rev}").into(),
                            name,
                            Page::Revision(rev),
                        ));
                    }
                    if list.history.len() == 25
                        && let Some(last) = list.history.last()
                    {
                        view = view.child(page_button(
                            "next-revisions".into(),
                            tr("Next").into(),
                            Page::Index(Some(last.revision)),
                        ));
                    }
                }
            }
            Content::Suggest(title, text) => {
                view = view
                    .child(input("propose-title", title, tr("Title")))
                    .child(card().p_3().min_h(px(120.)).child(field_view(
                        text,
                        tr("Text"),
                        true,
                        false,
                    )))
                    .child(
                        button("propose-text", tr("Send to author"))
                            .self_start()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let m = &app.materials;
                                let Some(panel) = m.review.as_ref().filter(|v| v.anchor == anchor)
                                else {
                                    return;
                                };
                                let Content::Suggest(title, text) = &panel.content else {
                                    return;
                                };
                                let Some(original) = m.server().and_then(|s| anchor.current(s))
                                else {
                                    return;
                                };
                                let Some(data) = patch(
                                    original,
                                    title.read(cx).as_str().trim(),
                                    text.read(cx).as_str(),
                                ) else {
                                    app.error = Some(
                                        tr("Change the title or text before submitting.").into(),
                                    );
                                    cx.notify();
                                    return;
                                };
                                let mut job = Job::read(anchor, panel.page);
                                job.write = Some(data);
                                app.request_review(job, cx);
                            })),
                    );
            }
            Content::Compare(changes) => {
                let restoring = matches!(panel.page, Page::Revision(_));
                let joint = matches!(panel.page, Page::Joint(_));
                for (i, field) in changes.iter().enumerate() {
                    let Some(ComparedField { comparison, after }) = field else {
                        continue;
                    };
                    let name = if i == 0 { tr("Title") } else { tr("Text") };
                    let mut title = row().child(heading(name));
                    if !joint && anchor.owner() && snapshot.may_edit(item) {
                        title = title.child(
                            choice(("select-field", i), tr("Use this change"), panel.take[i])
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if let Some(p) =
                                        app.materials.review.as_mut().filter(|p| p.anchor == anchor)
                                    {
                                        p.take[i] = !p.take[i];
                                        p.confirm = false;
                                        cx.notify();
                                    }
                                })),
                        );
                    }
                    view = view.child(title).child(
                        div().flex().gap_2().flex_wrap().children(
                            [
                                (tr("Current copy"), comparison.text(None)),
                                (
                                    if restoring {
                                        tr("History")
                                    } else {
                                        tr("Suggestion")
                                    },
                                    comparison.text(Some(after)),
                                ),
                            ]
                            .into_iter()
                            .map(|(label_text, body)| {
                                stack()
                                    .flex_1()
                                    .min_w(px(145.))
                                    .child(label(label_text))
                                    .child(body)
                            }),
                        ),
                    );
                }
                if panel.decision().is_some() {
                    let caption = if !anchor.owner() {
                        tr("Withdraw")
                    } else if joint {
                        tr("Publish together")
                    } else if restoring {
                        tr("Restore")
                    } else if panel.take == [false; 2] {
                        tr("Reject")
                    } else {
                        tr("Apply selected")
                    };
                    let mut controls = row().child(button("peer-check", caption).on_click(
                        cx.listener(move |app, _, _, cx| {
                            if let Some(p) =
                                app.materials.review.as_mut().filter(|p| p.anchor == anchor)
                            {
                                p.confirm = !p.confirm;
                                cx.notify();
                            }
                        }),
                    ));
                    if panel.confirm {
                        if joint || panel.take != [false; 2] {
                            controls=controls.child(label(tr("Publish to the current audience and clear outstanding suggestions?")).whitespace_normal());
                        }
                        controls = controls.child(button("peer-confirm", tr("Confirm")).on_click(
                            cx.listener(move |app, _, _, cx| {
                                if let Some(p) = app
                                    .materials
                                    .review
                                    .as_ref()
                                    .filter(|p| p.anchor == anchor && p.confirm)
                                    && let Some(write) = p.decision()
                                {
                                    let mut job = Job::read(anchor, p.page);
                                    job.write = Some(write);
                                    app.request_review(job, cx);
                                }
                            }),
                        ));
                    }
                    view = view.child(controls);
                }
            }
        }
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Material {
        let mut v = Material::new(Kind::Note, "Map".into(), "Ink".into());
        v.author = Some(Uuid::new_v4());
        v.version = 4;
        v
    }

    #[test]
    fn proposed_patch_excludes_metadata_and_unchanged_fields() {
        let mut v = fixture();
        v.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Private".into(),
            revealed: false,
        });
        assert_eq!(
            patch(&v, "Bay", "Ink"),
            Some(json!({"base":4,"action":"propose","title":"Bay"}))
        );
        assert_eq!(
            patch(&v, "Map", "Blue"),
            Some(json!({"base":4,"action":"propose","text":"Blue"}))
        );
        assert!(patch(&v, "Map", "Ink").is_none());
        assert!(patch(&v, &"é".repeat(121), "Ink").is_none());
        assert!(patch(&v, "Map", "  ").is_none());
    }

    #[test]
    fn review_is_pinned_to_account_author_role_and_version() {
        let mut v = fixture();
        let mut s = Snapshot::for_test(Uuid::new_v4(), "player", vec![v.clone()]);
        let key = Anchor::for_item(&v, &s).expect("can propose");
        assert!(!key.owner());
        assert!(key.current(&s).is_some());
        assert!(
            key.current(&Snapshot::for_test(s.user, "viewer", vec![v.clone()]))
                .is_none()
        );
        s.items[0].version += 1;
        assert!(key.current(&s).is_none());
        s.items[0] = v.clone();
        s.items[0].author = Some(Uuid::new_v4());
        assert!(key.current(&s).is_none());
        v.author = Some(key.author);
        assert!(
            key.current(&Snapshot::for_test(Uuid::new_v4(), "player", vec![v]))
                .is_none()
        );
    }

    #[test]
    fn restoration_requires_selection_and_peer_can_only_withdraw() {
        let id = Uuid::new_v4();
        let mut panel = Panel {
            anchor: Anchor {
                id: Uuid::new_v4(),
                author: id,
                user: id,
                base: 7,
            },
            page: Page::Revision(3),
            content: Content::Compare(Box::new([
                ComparedField::from_change("New", Some("Old".into())),
                None,
            ])),
            take: [false; 2],
            confirm: false,
            presence: Default::default(),
            chosen: vec![],
        };
        assert!(panel.decision().is_none());
        panel.take[0] = true;
        assert_eq!(
            panel.decision(),
            Some(json!({"action":"restore","base":7,"revision":3,"title":true,"text":false}))
        );
        let proposal = Uuid::new_v4();
        panel.page = Page::Proposal(proposal);
        assert_eq!(
            panel.decision(),
            Some(json!({"action":"decide","base":7,"proposal":proposal,"title":true,"text":false}))
        );
        let pair = [proposal, Uuid::new_v4()];
        panel.page = Page::Joint(pair);
        assert_eq!(
            panel.decision(),
            Some(json!({"action":"combine","base":7,"pair":pair}))
        );
        panel.anchor.user = Uuid::new_v4();
        assert!(panel.decision().is_none());
        panel.page = Page::Proposal(proposal);
        assert_eq!(
            panel.decision(),
            Some(json!({"action":"withdraw","base":7,"proposal":proposal}))
        );
    }
}
