//! Online, revision-scoped peer review. No private journal entries, editorial
//! metadata or suggested text are included in a cache or transfer.
use super::*;
use quill_sync::{
    SharedMaterial,
    peer::{ActionKind, Anchor, Answer, Content, Count, Listing, ReviewCount, Target},
};
use std::{
    ops::Range,
    sync::mpsc::{Receiver, TryRecvError},
};

const PAIR_ERROR: &str =
    "Could not combine these suggestions. Check for overlapping edits or review each separately.";
const ERROR: &str = "Review failed. Check access and compare the latest version.";

pub(super) struct Panel {
    anchor: Anchor,
    view: View,
    waiting: Option<Receiver<Answer>>,
    confirm: bool,
    discarding: bool,
    page: usize,
    proposals: u64,
    chosen: Vec<(Uuid, String)>,
    presence: Option<(ReviewCount, Count)>,
}

enum View {
    Loading,
    List(Listing),
    Suggest([String; 2]),
    Compare(Box<Comparison>),
}

struct Comparison {
    target: Target,
    fields: [Option<Change>; 2],
    selected: [bool; 2],
}

struct Change {
    after: String,
    removed: Vec<Range<usize>>,
    added: Vec<Range<usize>>,
}

impl Change {
    fn new(before: &str, after: Option<String>) -> Option<Self> {
        let after = after.filter(|value| value != before)?;
        let (removed, added) = rules::changes(before, &after);
        Some(Self {
            after,
            removed,
            added,
        })
    }
}

impl Comparison {
    fn new(target: Target, content: Content, item: &SharedMaterial) -> Self {
        let fields = [
            Change::new(&item.title, content.title),
            Change::new(&item.text, content.text),
        ];
        // The server combines complete proposals. Unlike an individual
        // suggestion, the combined preview can only be accepted as a whole.
        let selected = fields
            .each_ref()
            .map(|f| matches!(target, Target::Joint(_)) && f.is_some());
        Self {
            target,
            fields,
            selected,
        }
    }
    fn joint(&self) -> bool {
        matches!(self.target, Target::Joint(_))
    }
    fn choosing(&self) -> bool {
        self.selected.contains(&true)
    }
    fn verb(&self, author: bool) -> Option<&'static str> {
        match self.target {
            Target::Proposal(_) if !author => Some("Withdraw"),
            Target::Proposal(_) if !self.choosing() => Some("Reject"),
            Target::Proposal(_) => Some("Apply selected"),
            Target::Revision(_) if self.choosing() => Some("Restore"),
            Target::Joint(_) if author && self.choosing() => Some("Publish together"),
            _ => None,
        }
    }
    fn initial_page(&self, before: &str) -> usize {
        let Some(body) = &self.fields[1] else {
            return 0;
        };
        [(&body.removed, before), (&body.added, body.after.as_str())]
            .into_iter()
            .filter_map(|(ranges, text)| {
                let offset = ranges.first()?.start;
                let mut end = 0;
                journal::sections(text).iter().position(|chunk| {
                    end += chunk.len();
                    offset < end
                })
            })
            .min()
            .unwrap_or_default()
    }
}

impl Panel {
    pub(super) fn scroll_id(&self) -> usize {
        if self.discarding || self.confirm {
            return 13;
        }
        match self.view {
            View::Loading => 9,
            View::List(_) => 10,
            View::Suggest(_) => 11,
            View::Compare(_) => 14 + self.page,
        }
    }
    pub(super) fn draft(&self) -> Option<&[String; 2]> {
        if let View::Suggest(fields) = &self.view {
            Some(fields)
        } else {
            None
        }
    }
    fn choose(&mut self, id: Uuid) {
        let View::List(index) = &self.view else {
            return;
        };
        if self.waiting.is_some() || !self.anchor.author() {
            return;
        }
        if let Some(i) = self.chosen.iter().position(|(key, _)| *key == id) {
            self.chosen.remove(i);
        } else if self.chosen.len() < 2
            && let Some(proposal) = index.proposals.iter().find(|p| p.id == id)
        {
            self.chosen.push((id, proposal.name.clone()));
        }
    }
    fn pair(&self) -> Option<[Uuid; 2]> {
        match self.chosen.as_slice() {
            [(a, _), (b, _)] if a != b => Some([*a, *b]),
            _ => None,
        }
    }
    fn credits(&self) -> String {
        self.chosen
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join(" · ")
    }
    fn command(&self, item: &SharedMaterial) -> Option<ActionKind> {
        match &self.view {
            View::Suggest([title, text])
                if !self.anchor.author()
                    && title.len() <= 240
                    && !title.trim().is_empty()
                    && text.len() <= 1_048_576
                    && !text.trim().is_empty()
                    && (*title != item.title || *text != item.text) =>
            {
                Some(ActionKind::Propose {
                    title: title.clone(),
                    text: text.clone(),
                })
            }
            View::Compare(change)
                if self.confirm && change.verb(self.anchor.author()).is_some() =>
            {
                if let Target::Joint(pair) = change.target {
                    return (self.anchor.can_publish(item)
                        && self.pair() == Some(pair)
                        && change.selected == change.fields.each_ref().map(Option::is_some))
                    .then_some(ActionKind::PublishTogether(pair));
                }
                Some(ActionKind::Decide(change.target, change.selected))
            }
            _ => None,
        }
    }
    fn accept(&mut self, answer: Answer, item: &SharedMaterial) {
        self.confirm = false;
        self.discarding = false;
        self.page = 0;
        self.waiting = None;
        if !matches!(answer, Answer::Inspect(Target::Joint(_), _)) {
            self.chosen.clear();
        }
        self.view = match answer {
            Answer::List(index) if !self.anchor.author() && index.proposals.is_empty() => {
                View::Suggest([item.title.clone(), item.text.clone()])
            }
            Answer::List(index) => View::List(index),
            Answer::Inspect(key, content) => {
                let change = Comparison::new(key, content, item);
                self.page = change.initial_page(&item.text);
                View::Compare(Box::new(change))
            }
            Answer::Saved => View::Loading,
        };
    }
}

impl Reader {
    fn peer_anchor(&self, e: &Entry) -> Option<Anchor> {
        if !e.shared
            || !self.visible_campaign()
            || self.page != Page::Knowledge
            || self.knowledge.tab != Tab::Journal
            || self.knowledge.sharing
        {
            return None;
        }
        Anchor::new(&self.state, e.id.strip_prefix("shared:")?, e.version)
    }
    pub(super) fn peer_button(&self, e: &Entry, cx: &Context<Self>) -> Option<gpui::Stateful<Div>> {
        let anchor = self.peer_anchor(e)?;
        let mut name = tr(if anchor.author() {
            "Review & history"
        } else {
            "Suggest changes"
        })
        .to_owned();
        if anchor.author()
            && let Some(item) = anchor.current(&self.state)
            && item.pending_edits > 0
        {
            name.push_str(&format!(" · {}", item.pending_edits));
        }
        Some(action("peer-review", name, false, cx, move |r| {
            r.request_peer(&anchor, ActionKind::List(None))
        }))
    }
    fn close_peer(&mut self) {
        self.knowledge.review = None;
        self.knowledge.input = None;
        self.knowledge.notice.clear();
    }
    pub(super) fn validate_peer(&mut self) {
        let Some(panel) = &self.knowledge.review else {
            return;
        };
        // A withdrawn suggestion does not necessarily advance the material
        // version. Invalidate author comparisons when the pending count changes.
        let valid = self
            .selected_entry()
            .and_then(|e| self.peer_anchor(e))
            .as_ref()
            == Some(&panel.anchor)
            && panel.anchor.current(&self.state).is_some_and(|item| {
                !panel.anchor.author() || item.pending_edits == panel.proposals
            });
        if !valid {
            // A confirmed write can update the snapshot before the UI polls.
            let saved = panel
                .waiting
                .as_ref()
                .is_some_and(|rx| matches!(rx.try_recv(), Ok(Answer::Saved)));
            self.close_peer();
            self.knowledge.notice = tr(if saved {
                "Saved to server."
            } else {
                "This entry changed. Review the current version."
            })
            .into();
        }
    }
    pub(super) fn leave_peer(&mut self) {
        let Some(panel) = &mut self.knowledge.review else {
            return;
        };
        if panel.waiting.is_some() {
            return;
        }
        if panel.confirm || panel.discarding {
            panel.confirm = false;
            panel.discarding = false;
        } else if panel.draft().is_some_and(|[heading, text]| {
            panel
                .anchor
                .current(&self.state)
                .is_some_and(|item| *heading != item.title || *text != item.text)
        }) {
            panel.discarding = true;
        } else {
            self.close_peer();
        }
    }
    pub(super) fn edit_suggestion(&mut self, title: bool, value: String) {
        self.validate_peer();
        if let Some(p) = &mut self.knowledge.review
            && p.waiting.is_none()
            && !p.discarding
            && let View::Suggest([heading, body]) = &mut p.view
        {
            if title {
                *heading = value.trim().to_owned()
            } else {
                *body = value
            }
        }
    }
    fn request_peer(&mut self, anchor: &Anchor, action: ActionKind) {
        if self.state.shared.busy {
            self.knowledge.notice = tr("Working…").into();
            return;
        }
        if self
            .selected_entry()
            .and_then(|e| self.peer_anchor(e))
            .as_ref()
            != Some(anchor)
            || self.knowledge.draft.is_some()
            || self.knowledge.update.is_some()
            || self.knowledge.input.is_some()
            || self
                .knowledge
                .review
                .as_ref()
                .is_some_and(|p| &p.anchor != anchor || p.waiting.is_some())
        {
            return;
        }
        let Some(client) = &self.client else { return };
        let joint = matches!(
            action,
            ActionKind::Inspect(Target::Joint(_)) | ActionKind::PublishTogether(_)
        );
        let waiting = client.material_review(anchor, action);
        self.knowledge.notice.clear();
        let panel = self.knowledge.review.get_or_insert_with(|| Panel {
            anchor: anchor.clone(),
            view: View::Loading,
            waiting: None,
            confirm: false,
            discarding: false,
            page: 0,
            chosen: vec![],
            presence: None,
            proposals: anchor.current(&self.state).map_or(0, |m| m.pending_edits),
        });
        if !joint {
            panel.chosen.clear();
        }
        panel.waiting = Some(waiting);
    }
    fn submit_peer(&mut self) {
        self.validate_peer();
        let Some(panel) = &self.knowledge.review else {
            return;
        };
        let Some(item) = panel.anchor.current(&self.state) else {
            return;
        };
        let Some(command) = panel.command(item) else {
            self.knowledge.notice = tr("Change the title or text before submitting.").into();
            return;
        };
        self.request_peer(&panel.anchor.clone(), command);
    }
    fn toggle_count(&mut self, anchor: &Anchor) {
        self.validate_peer();
        let Some(p) = self
            .knowledge
            .review
            .as_mut()
            .filter(|p| &p.anchor == anchor)
        else {
            return;
        };
        if p.presence.take().is_some() {
            return;
        }
        self.knowledge.notice.clear();
        if let Some(count) = self.client.as_ref().and_then(|c| c.join_review(anchor)) {
            p.presence = Some((count, Count::Joining));
        } else {
            self.knowledge.notice =
                tr("Review count unavailable. You can continue editing.").into();
        }
    }
    fn poll_count(&mut self) -> bool {
        let Some(p) = &mut self.knowledge.review else {
            return false;
        };
        let Some((handle, last)) = &mut p.presence else {
            return false;
        };
        let next = handle.poll();
        if next == Count::Ended {
            p.presence = None;
            self.knowledge.notice =
                tr("Review count unavailable. You can continue editing.").into();
            return true;
        }
        std::mem::replace(last, next) != next
    }
    pub(super) fn poll_peer(&mut self) -> bool {
        let changed = self.poll_count();
        self.poll_decision() || changed
    }
    fn poll_decision(&mut self) -> bool {
        let Some(p) = &mut self.knowledge.review else {
            return false;
        };
        let Some(rx) = &p.waiting else { return false };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                // Never retry a write automatically, including a lost acknowledgement.
                let message = if p.pair().is_some() && matches!(p.view, View::List(_)) {
                    PAIR_ERROR
                } else {
                    ERROR
                };
                self.close_peer();
                self.knowledge.notice = tr(message).into();
            }
            Ok(Answer::Saved) => {
                self.close_peer();
                self.knowledge.notice = tr("Saved to server.").into();
            }
            Ok(data) => {
                if let Some(item) = p.anchor.current(&self.state) {
                    p.accept(data, item);
                } else {
                    self.close_peer();
                }
            }
        }
        true
    }

    pub(super) fn peer_panel(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let Some(item) = p.anchor.current(&self.state) else {
            return label(tr(ERROR));
        };
        let mut panel = stack()
            .child(title(item.title.clone()))
            .child(label(format!("{} · v{}", tr("Server copy"), item.version)));
        if p.waiting.is_some() {
            return panel.child(label(tr("Working…")));
        }
        let cancel = action("peer-cancel", tr("Cancel"), false, cx, Self::leave_peer);
        if p.discarding {
            return panel.child(label(tr("Discard unsaved changes?"))).child(
                row().child(cancel).child(action(
                    "peer-discard",
                    tr("Discard"),
                    true,
                    cx,
                    Self::close_peer,
                )),
            );
        }
        if let View::Compare(change) = &p.view
            && p.confirm
        {
            let verb = tr(change.verb(p.anchor.author()).unwrap_or("Confirm"));
            panel = panel.child(title(verb));
            if change.joint() {
                panel = panel.child(label(p.credits()));
            }
            if change.choosing() {
                let labels = ["Title", "Text"]
                    .into_iter()
                    .zip(change.selected)
                    .filter(|(_, on)| *on)
                    .map(|(name, _)| tr(name))
                    .collect::<Vec<_>>();
                panel = panel
                    .child(label(labels.join(" · ")).text_color(rgb(colours().accent)))
                    .child(label(tr(
                        "Publish to the current audience and clear outstanding suggestions?",
                    )));
            }
            return panel.child(row().child(cancel).child(action(
                "peer-confirm",
                tr("Confirm"),
                true,
                cx,
                Self::submit_peer,
            )));
        }
        let mut controls = row().child(action(
            "peer-close",
            tr("Close"),
            false,
            cx,
            Self::leave_peer,
        ));
        if matches!(p.view, View::Compare(_))
            || matches!(&p.view, View::List(l) if l.history.first().is_some_and(|v|v.revision+1<item.version))
        {
            let a = p.anchor.clone();
            controls = controls.child(action("peer-index", tr("Back"), false, cx, move |r| {
                r.request_peer(&a, ActionKind::List(None))
            }));
        }
        panel = panel.child(controls);
        if p.anchor.allows_count(&self.state) {
            let (caption, message) = if let Some((_, count)) = &p.presence {
                let others = match count {
                    Count::Others(n) => format!("{} · {n}", tr("Other reviewers")),
                    _ => tr("Connecting…").into(),
                };
                ("Leave review count", others)
            } else {
                ("Review together", tr("Others see a count only.").to_owned())
            };
            let a = p.anchor.clone();
            panel = panel.child(
                row()
                    .child(action(
                        "peer-count",
                        tr(caption),
                        p.presence.is_some(),
                        cx,
                        move |r| r.toggle_count(&a),
                    ))
                    .child(
                        label(message.clone())
                            .id("peer-count-status")
                            .role(Role::Status)
                            .aria_label(message),
                    ),
            );
        }
        match &p.view {
            View::Loading => panel,
            View::Suggest([heading, text]) => panel
                .child(label(tr("Suggest changes")))
                .child(action("peer-title", tr("Title"), false, cx, |r| {
                    r.prompt(Input::Suggest(true))
                }))
                .child(gpui::text!(id = "peer-draft-title", heading.clone()))
                .child(action("peer-text", tr("Edit body"), false, cx, |r| {
                    r.prompt(Input::Suggest(false))
                }))
                .child(div().line_clamp(10).child(gpui::text!(
                    id = "peer-draft",
                    rules::preview_text(text, 480)
                )))
                .child(action(
                    "peer-send",
                    tr("Send to author"),
                    true,
                    cx,
                    Self::submit_peer,
                )),
            View::List(list) => {
                panel = panel.child(label(format!(
                    "{} · {}",
                    tr("Review"),
                    list.proposals.len()
                )));
                let can_pair = list.proposals.len() > 1 && p.anchor.can_publish(item);
                if can_pair {
                    panel = panel.child(label(tr("Select two suggestions to compare together.")));
                }
                for (i, x) in list.proposals.iter().enumerate() {
                    let mut line = row();
                    let id = x.id;
                    if can_pair {
                        let anchor = p.anchor.clone();
                        let checked = p.chosen.iter().any(|(selected, _)| *selected == id);
                        if checked || p.chosen.len() < 2 {
                            line = line.child(
                                action(
                                    ("peer-add", i),
                                    if checked { "✓" } else { "○" },
                                    checked,
                                    cx,
                                    move |r| {
                                        if let Some(p) = &mut r.knowledge.review
                                            && p.anchor == anchor
                                        {
                                            p.choose(id);
                                        }
                                    },
                                )
                                .aria_label(format!("{} · {}", tr("Compare together"), x.name))
                                .aria_selected(checked),
                            );
                        } else {
                            line = line.child(div().w(px(48.)));
                        }
                    }
                    let a = p.anchor.clone();
                    let target = Target::Proposal(id);
                    panel = panel.child(line.child(action(
                        ("peer-proposal", i),
                        format!("{} · {}", x.name, x.at),
                        false,
                        cx,
                        move |r| r.request_peer(&a, ActionKind::Inspect(target)),
                    )));
                }
                if can_pair && let Some(pair) = p.pair() {
                    let a = p.anchor.clone();
                    panel = panel.child(action(
                        "peer-joint",
                        tr("Compare together"),
                        true,
                        cx,
                        move |r| {
                            if r.knowledge.review.as_ref().is_some_and(|p| {
                                p.pair() == Some(pair) && matches!(p.view, View::List(_))
                            }) {
                                r.request_peer(&a, ActionKind::Inspect(Target::Joint(pair)));
                            }
                        },
                    ));
                }
                if p.anchor.author() {
                    panel =
                        panel.child(label(format!("{} · {}", tr("History"), list.history.len())));
                    for (i, x) in list.history.iter().enumerate() {
                        let a = p.anchor.clone();
                        let v = x.revision;
                        let mut name = format!("v{v} · {}", x.at);
                        for user in x.name.iter().chain(x.also.iter()) {
                            name.push_str(&format!(" · {user}"));
                        }
                        if let Some(old) = x.restored_from {
                            name.push_str(&format!(" · ↶ v{old}"));
                        }
                        panel = panel.child(action(("peer-prior", i), name, false, cx, move |r| {
                            r.request_peer(&a, ActionKind::Inspect(Target::Revision(v)))
                        }));
                    }
                    if list.history.len() == 25
                        && let Some(last) = list.history.last()
                        && last.revision > 1
                    {
                        let before = last.revision;
                        let a = p.anchor.clone();
                        panel =
                            panel.child(action("peer-older", tr("Next"), false, cx, move |r| {
                                r.request_peer(&a, ActionKind::List(Some(before)))
                            }));
                    }
                }
                panel
            }
            View::Compare(change) => self.peer_comparison(panel, p, change, item, cx),
        }
    }

    fn peer_comparison(
        &self,
        mut panel: Div,
        p: &Panel,
        change: &Comparison,
        item: &SharedMaterial,
        cx: &Context<Self>,
    ) -> Div {
        let prior = match change.target {
            Target::Joint(_) => p.credits(),
            Target::Revision(v) => format!("{} · v{v}", tr("History")),
            Target::Proposal(_) => tr("Suggestion").into(),
        };
        let mut count = 0;
        for (i, (field, before)) in change
            .fields
            .iter()
            .zip([&item.title, &item.text])
            .enumerate()
        {
            let Some(changed) = field else { continue };
            let name = tr(if i == 0 { "Title" } else { "Text" });
            let mut header = row().child(label(name).text_color(rgb(colours().accent)));
            if !change.joint() && p.anchor.can_publish(item) {
                let choice = change.selected[i];
                let caption = format!(
                    "{} {}",
                    if choice { "✓" } else { "○" },
                    tr("Use this change")
                );
                header = header.child(
                    action(("peer-take", i), caption.clone(), choice, cx, move |r| {
                        if let Some(p) = &mut r.knowledge.review
                            && p.waiting.is_none()
                            && let View::Compare(c) = &mut p.view
                        {
                            c.selected[i] = !choice;
                            p.confirm = false;
                        }
                    })
                    .aria_label(format!("{name} · {caption}"))
                    .aria_selected(choice),
                );
            }
            panel = panel.child(header);
            let page = if i == 1 { p.page } else { 0 };
            for (j, (value, ranges, caption)) in [
                (before, &changed.removed, tr("Current")),
                (&changed.after, &changed.added, &prior),
            ]
            .into_iter()
            .enumerate()
            {
                let sections = journal::sections(value);
                count = count.max(sections.len());
                if let Some(part) = sections.get(page) {
                    let start = sections[..page].iter().map(|s| s.len()).sum();
                    panel = panel.child(card().child(label(caption.to_owned())).child(marked(
                        i * 2 + j,
                        part,
                        start,
                        ranges,
                        j == 1,
                        self.prefs.text_size(),
                    )));
                }
            }
        }
        if count == 0 {
            panel = panel.child(label(tr("Your draft matches the server copy.")));
        }
        panel = panel.children(journal::page_controls(p.page, count, cx, |k, index| {
            if let Some(p) = &mut k.review {
                p.page = index
            }
        }));
        if let Some(verb) = change.verb(p.anchor.author()) {
            panel = panel.child(action(
                "peer-decision",
                tr(verb),
                change.choosing(),
                cx,
                |r| {
                    if let Some(p) = &mut r.knowledge.review {
                        p.confirm = true;
                    }
                },
            ));
        }
        panel
    }
}

fn marked(
    index: usize,
    part: &str,
    start: usize,
    ranges: &[Range<usize>],
    addition: bool,
    size: f32,
) -> gpui::Stateful<Div> {
    let style = gpui::HighlightStyle {
        color: Some(
            rgb(if addition {
                colours().encounter
            } else {
                colours().accent
            })
            .into(),
        ),
        underline: addition.then_some(gpui::UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        strikethrough: (!addition).then_some(gpui::StrikethroughStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    };
    let end = start + part.len();
    let styles = ranges.iter().filter_map(|r| {
        let from = r.start.max(start);
        let to = r.end.min(end);
        (from < to).then(|| (from - start..to - start, style))
    });
    div()
        .id(("peer-field", index))
        .role(Role::Label)
        .aria_label(part.to_owned())
        .text_size(px(size))
        .line_height(px(size * 1.45))
        .child(gpui::StyledText::new(part.to_owned()).with_highlights(styles))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(own: bool) -> Reader {
        let user = Uuid::new_v4().to_string();
        let campaign = Uuid::new_v4().to_string();
        let item = SharedMaterial {
            id: Uuid::new_v4().to_string(),
            version: 3,
            author: if own {
                user.clone()
            } else {
                Uuid::new_v4().to_string()
            },
            kind: "note".into(),
            title: "Harbour".into(),
            text: "Dawn".into(),
            pending_edits: u64::from(own),
            ..Default::default()
        };
        let mut r = Reader::new(Preferences::default());
        r.remote = true;
        r.campaign = Some(campaign.clone());
        r.page = Page::Knowledge;
        r.state = Arc::new(ClientState {
            status: Status::Connected,
            account_id: "demo".into(),
            paired: true,
            shared: Arc::new(quill_sync::SharedMaterials {
                campaign: campaign.clone(),
                role: "player".into(),
                user_id: user,
                writable: true,
                items: vec![item.clone()],
                ..Default::default()
            }),
            ..Default::default()
        });
        r.knowledge.scope = r.scope();
        let e = Entry::server(&item, &campaign);
        r.knowledge.entries.push(e.clone());
        r.read_entry(e.id.clone());
        let anchor = r.peer_anchor(&e).expect("available");
        r.knowledge.review = Some(Panel {
            anchor,
            view: View::Loading,
            waiting: None,
            confirm: false,
            discarding: false,
            page: 0,
            chosen: vec![],
            presence: None,
            proposals: item.pending_edits,
        });
        r
    }
    #[test]
    fn contributor_stages_only_changed_text_and_cannot_reuse_late_inputs() {
        let mut r = fixture(false);
        let item = r.state.shared.items[0].clone();
        let p = r.knowledge.review.as_mut().expect("panel");
        p.accept(
            Answer::List(Listing {
                history: vec![],
                proposals: vec![],
            }),
            &item,
        );
        assert!(p.command(&item).is_none());
        r.accept_input(Input::Suggest(false), "Two lanterns".into(), vec![]);
        assert_eq!(r.knowledge.entries[0].text, "Dawn");
        r.knowledge_back();
        let panel = r.knowledge.review.as_ref().expect("pending");
        assert!(panel.discarding);
        assert!(
            matches!(panel.command(&item),Some(ActionKind::Propose{text,..}) if text=="Two lanterns")
        );
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).role = "viewer".into();
        r.accept_input(Input::Suggest(false), "Stale".into(), vec![]);
        assert!(r.knowledge.review.is_none());
        assert_eq!(r.knowledge.entries[0].text, "Dawn");
    }
    #[test]
    fn author_publishes_only_confirmed_choices_and_drops_withdrawn_proposals() {
        let mut r = fixture(true);
        let item = &r.state.shared.items[0];
        let target = Target::Proposal(Uuid::new_v4());
        let panel = r.knowledge.review.as_mut().expect("panel");
        panel.accept(
            Answer::Inspect(
                target,
                Content {
                    title: Some("Beacon".into()),
                    text: Some("Two lanterns".into()),
                },
            ),
            item,
        );
        assert!(panel.command(item).is_none());
        let View::Compare(diff) = &mut panel.view else {
            panic!("comparison")
        };
        assert_eq!(diff.selected, [false; 2]);
        assert_eq!(diff.verb(true), Some("Reject"));
        diff.selected[1] = true;
        assert!(panel.command(item).is_none());
        panel.confirm = true;
        assert!(
            matches!(panel.command(item),Some(ActionKind::Decide(t,[false,true])) if t==target)
        );
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).items[0].pending_edits = 0;
        r.validate_peer();
        assert!(r.knowledge.review.is_none());
    }
    #[test]
    fn joint_review_is_an_explicit_whole_pair_and_never_a_partial_approval() {
        let mut r = fixture(true);
        let item = &r.state.shared.items[0];
        let panel = r.knowledge.review.as_mut().expect("panel");
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        panel.accept(
            Answer::List(Listing {
                proposals: ids
                    .into_iter()
                    .zip(["Robin", "Ash", "Sky"])
                    .map(|(id, name)| quill_sync::peer::Proposal {
                        id,
                        name: name.into(),
                        at: "Today".into(),
                    })
                    .collect(),
                history: vec![],
            }),
            item,
        );
        panel.choose(Uuid::new_v4());
        panel.choose(ids[0]);
        panel.choose(ids[1]);
        panel.choose(ids[2]);
        assert_eq!(panel.pair(), Some([ids[0], ids[1]]));
        panel.choose(ids[0]);
        assert!(panel.pair().is_none());
        panel.choose(ids[2]);
        let pair = [ids[1], ids[2]];
        assert_eq!(panel.pair(), Some(pair));
        panel.accept(
            Answer::Inspect(
                Target::Joint(pair),
                Content {
                    title: Some("Signal".into()),
                    text: Some("Night".into()),
                },
            ),
            item,
        );
        assert_eq!(panel.credits(), "Ash · Sky");
        assert!(panel.command(item).is_none());
        panel.confirm = true;
        assert!(
            matches!(panel.command(item),Some(ActionKind::PublishTogether(ids)) if ids == pair)
        );
        panel.chosen.swap(0, 1);
        assert!(panel.command(item).is_none());
        panel.chosen.swap(0, 1);
        let View::Compare(diff) = &mut panel.view else {
            panic!("comparison")
        };
        diff.selected[0] = false;
        assert!(panel.command(item).is_none());
        panel.accept(
            Answer::List(Listing {
                proposals: vec![],
                history: vec![],
            }),
            item,
        );
        assert!(panel.chosen.is_empty() && !panel.confirm);
    }
    #[test]
    fn history_requires_choice_and_jumps_to_first_differing_unicode_page() {
        let mut r = fixture(true);
        let mut item = r.state.shared.items[0].clone();
        let body = "灯台 ".repeat(4000);
        item.text = format!("{body}朝");
        let p = r.knowledge.review.as_mut().expect("panel");
        p.accept(
            Answer::Inspect(
                Target::Revision(1),
                Content {
                    title: Some(item.title.clone()),
                    text: Some(format!("{body}夜")),
                },
            ),
            &item,
        );
        assert!(p.page > 0);
        p.confirm = true;
        assert!(p.command(&item).is_none());
        let View::Compare(diff) = &mut p.view else {
            panic!("comparison")
        };
        assert!(diff.fields[0].is_none());
        diff.selected[1] = true;
        assert!(matches!(
            p.command(&item),
            Some(ActionKind::Decide(Target::Revision(1), [false, true]))
        ));
    }
    #[test]
    fn stale_saves_show_success_only_if_the_exact_request_was_acknowledged() {
        for saved in [false, true] {
            let mut r = fixture(true);
            let (tx, rx) = std::sync::mpsc::channel();
            r.knowledge.review.as_mut().expect("review").waiting = Some(rx);
            if saved {
                tx.send(Answer::Saved).expect("result");
            }
            Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).items[0].version += 1;
            r.validate_peer();
            assert!(r.knowledge.review.is_none());
            assert_eq!(r.knowledge.notice == "Saved to server.", saved);
        }
    }
}
