//! Pick exactly one account for a comment. Preserve the explicit choice
//! through native input and never downgrade a stale mention to a plain post.
use super::*;

pub(in crate::knowledge) struct Mention {
    thread: String,
    version: u64,
    member: Option<String>,
    picking: bool,
    page: usize,
}

impl Mention {
    pub(in crate::knowledge) fn current(&self, shared: &SharedMaterials) -> bool {
        shared.writable
            && shared.discussion.as_ref().is_some_and(|d| {
                d.id == self.thread && d.version == self.version && d.following.is_some()
            })
            && self.member.as_ref().is_none_or(|id| shared.can_mention(id))
    }
    fn matches(&self, id: &str, version: u64) -> bool {
        id.strip_prefix("shared:") == Some(&self.thread) && version == self.version
    }
}

impl Reader {
    pub(in crate::knowledge) fn with_recipient(&self, op: Input) -> Input {
        let Input::Comment(id, version, reply) = op else {
            return op;
        };
        if let Some(m) = &self.knowledge.mention
            && m.matches(&id, version)
            && let Some(member) = &m.member
        {
            return Input::Notify(id, version, reply, member.clone());
        }
        Input::Comment(id, version, reply)
    }

    pub(in crate::knowledge) fn mention_name(&self, member: &str) -> Option<String> {
        candidates(&self.state.shared, &[])
            .into_iter()
            .find(|v| v.id == member)
            .map(|v| v.caption)
    }

    pub(in crate::knowledge) fn notify_member(
        &mut self,
        id: &str,
        version: u64,
        reply: Option<String>,
        member: &str,
        text: &str,
    ) {
        if !quill_sync::material_protocol::valid_comment(text) {
            self.knowledge.notice = format!(
                "Comments must be between 1 and {} bytes.",
                quill_sync::material_protocol::COMMENT_BYTES
            );
            return;
        }
        if let WriteTarget::Server(thread) = self.write_target(id, version)
            && let Some(m) = &self.knowledge.mention
            && m.matches(id, version)
            && m.current(&self.state.shared)
            && m.member.as_deref() == Some(member)
            && reply
                .as_ref()
                .is_none_or(|parent| thread.comments.iter().any(|c| &c.id == parent))
            && let Some(c) = &self.client
        {
            c.mention(&self.state, member, text.into(), reply);
            self.knowledge.mention = None;
        } else {
            self.knowledge.notice = tr("This entry changed. Review the current version.").into();
        }
    }

    pub(super) fn mention_picker(
        &self,
        thread: &quill_sync::Discussion,
        cx: &Context<Self>,
    ) -> Div {
        const PAGE_SIZE: usize = 8;
        let k = &self.knowledge;
        let shared = &self.state.shared;
        let selected = k.mention.as_ref().filter(|m| m.current(shared));
        let picking = selected.is_some_and(|m| m.picking);
        let id = thread.id.clone();
        let version = thread.version;
        let mut choices = row().child(action(
            "pick-mention",
            tr("Mention"),
            picking,
            cx,
            move |r| {
                let s = &r.state.shared;
                if !s.busy
                    && s.writable
                    && s.discussion
                        .as_ref()
                        .is_some_and(|d| d.id == id && d.version == version)
                {
                    let m = r.knowledge.mention.get_or_insert_with(|| Mention {
                        thread: id.clone(),
                        version,
                        member: None,
                        picking: false,
                        page: 0,
                    });
                    m.picking = !picking;
                }
            },
        ));
        if let Some(value) = selected
            .and_then(|m| m.member.as_ref())
            .and_then(|id| self.mention_name(id))
        {
            choices = choices.child(action(
                "mention-clear",
                format!("@{value} ×"),
                true,
                cx,
                |r| r.knowledge.mention = None,
            ));
        }
        if !picking {
            return choices;
        }
        let all = candidates(shared, &[]);
        let count = all.len().div_ceil(PAGE_SIZE);
        let page = selected.map_or(0, |m| m.page).min(count.saturating_sub(1));
        let mut list = stack().child(choices);
        if count > 1 {
            let mut buttons = row();
            for (index, name) in [
                (page.checked_sub(1), "Previous"),
                ((page + 1 < count).then_some(page + 1), "Next"),
            ] {
                if let Some(to) = index {
                    buttons = buttons.child(action(
                        ("mention-page", to),
                        tr(name),
                        false,
                        cx,
                        move |r| {
                            if let Some(m) = &mut r.knowledge.mention {
                                m.page = to;
                            }
                        },
                    ));
                }
            }
            list = list.child(buttons.child(label(format!("{} / {count}", page + 1))));
        }
        for (i, option) in all
            .into_iter()
            .skip(page * PAGE_SIZE)
            .take(PAGE_SIZE)
            .enumerate()
        {
            let member = option.id.to_owned();
            let chosen = selected.and_then(|m| m.member.as_ref()) == Some(&member);
            list = list.child(
                action(
                    ("mention-member", i),
                    option.caption,
                    chosen,
                    cx,
                    move |r| {
                        if let Some(m) = &mut r.knowledge.mention
                            && m.current(&r.state.shared)
                            && r.state.shared.can_mention(&member)
                        {
                            m.member = Some(member.clone());
                            m.picking = false;
                        }
                    },
                )
                .aria_selected(chosen),
            );
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_native_mention_is_never_retargeted_to_a_private_note() {
        let mut r = Reader::new(Preferences::default());
        r.knowledge.scope = r.scope();
        r.knowledge.mention = Some(Mention {
            thread: "pier".into(),
            version: 3,
            member: Some("robin".into()),
            picking: false,
            page: 0,
        });
        let start = |id: &str, version| Input::Comment(id.into(), version, Some("reply".into()));
        assert!(matches!(
            r.with_recipient(start("pier", 3)),
            Input::Comment(..)
        ));
        assert!(matches!(
            r.with_recipient(start("shared:pier", 4)),
            Input::Comment(..)
        ));
        let addressed = r.with_recipient(start("shared:pier", 3));
        assert!(
            matches!(&addressed,Input::Notify(_,3,Some(reply),person) if reply=="reply" && person=="robin")
        );
        r.knowledge.entries.push(Entry {
            id: "pier".into(),
            ..Default::default()
        });
        r.read_entry("pier".into());
        r.accept_input(addressed, "Fog".into(), vec![]);
        assert!(r.knowledge.entries[0].comments.is_empty());
        assert!(r.knowledge.mention.is_none());
        assert!(!r.knowledge.notice.is_empty());
    }
}
