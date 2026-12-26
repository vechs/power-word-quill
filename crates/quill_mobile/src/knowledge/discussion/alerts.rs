//! Alerts are account-specific. Never carry a sequence alone across versions.
use super::*;
use quill_sync::{Discussion, DiscussionAlert, SharedComment};

#[derive(Clone)]
pub(in crate::knowledge) struct Jump {
    id: String,
    version: u64,
    alert: DiscussionAlert,
}

impl Jump {
    pub(in crate::knowledge) fn valid(&self, e: &Entry, s: &SharedMaterials) -> bool {
        e.shared
            && e.id.strip_prefix("shared:") == Some(&self.id)
            && e.version == self.version
            && s.items
                .iter()
                .any(|v| v.id == self.id && v.version == self.version)
    }
    fn resolve<'a>(&self, d: &'a Discussion) -> Option<&'a SharedComment> {
        if d.id != self.id || d.version != self.version {
            return None;
        }
        d.comments
            .iter()
            .find(|c| c.id == self.alert.id && c.seq == self.alert.seq)
    }
}

impl Reader {
    pub(in crate::knowledge) fn alert_links(&self, e: &Entry, cx: &Context<Self>) -> Option<Div> {
        if !self.visible_campaign() || !e.shared || e.unread == 0 {
            return None;
        }
        let id = e.id.strip_prefix("shared:")?;
        let item = self
            .state
            .shared
            .items
            .iter()
            .find(|v| v.id == id && v.version == e.version)?;
        Some(row().children(item.alerts.iter().enumerate().map(|(i, a)| {
            let jump = Jump {
                id: id.to_owned(),
                version: e.version,
                alert: a.clone(),
            };
            let name = tr(if a.mention { "@You" } else { "Comment" });
            action(
                ("jump-alert", i),
                format!("{name} #{}", a.seq),
                false,
                cx,
                move |r| {
                    let s = &r.state.shared;
                    if r.visible_campaign()
                        && !s.busy
                        && r.selected_entry().is_some_and(|e| jump.valid(e, s))
                        && s.items
                            .iter()
                            .any(|v| v.id == jump.id && v.alerts.contains(&jump.alert))
                        && let Some(client) = &r.client
                    {
                        let page = (jump.alert.seq - 1) / (COMMENT_PAGE as u64);
                        if !s
                            .discussion
                            .as_ref()
                            .is_some_and(|d| jump.resolve(d).is_some())
                        {
                            client.discussion(&jump.id, jump.version, page * COMMENT_PAGE as u64);
                        }
                        r.knowledge.alert = Some(jump.clone());
                        r.knowledge.mention = None;
                    }
                },
            )
        })))
    }

    pub(in crate::knowledge) fn read_alert(
        &self,
        e: &Entry,
        jump: &Jump,
        cx: &Context<Self>,
    ) -> Div {
        let mut body = stack().child(action("alert-back", tr("Back"), false, cx, |r| {
            r.knowledge.alert = None
        }));
        let shared = &self.state.shared;
        if !self.visible_campaign() || !jump.valid(e, shared) {
            return body.child(label(tr("Source unavailable")));
        }
        body = body.child(title(e.title.clone()));
        let Some((d, c)) = shared
            .discussion
            .as_ref()
            .and_then(|d| Some((d, jump.resolve(d)?)))
        else {
            return body.child(label(tr(if shared.busy {
                "Working…"
            } else {
                "Source unavailable"
            })));
        };
        body = body.child(comment_card(
            c.seq,
            &author(shared, &c.author),
            &c.created_at,
            c.reply_to_seq,
            &c.text,
        ));
        let through = c.id.clone();
        if c.unread && d.following.is_some() {
            body = body.child(action(
                "alert-through",
                format!("{} #{}", tr("Mark read through"), c.seq),
                false,
                cx,
                move |r| r.read_through(&through),
            ));
        }
        if shared.writable {
            let parent = c.id.clone();
            let id = e.id.clone();
            let version = e.version;
            body = body.child(action("alert-reply", tr("Reply"), true, cx, move |r| {
                r.prompt(Input::Comment(id.clone(), version, Some(parent.clone())))
            }));
        }
        body
    }

    fn active_thread(&self) -> Option<&Discussion> {
        let e = self.selected_entry()?;
        if !e.shared || !self.visible_campaign() || self.state.shared.busy {
            return None;
        }
        self.state
            .shared
            .discussion
            .as_ref()
            .filter(|t| e.id.strip_prefix("shared:") == Some(&t.id) && e.version == t.version)
    }

    fn read_through(&self, comment: &str) {
        if let Some(thread) = self.active_thread()
            && thread.comments.iter().any(|c| c.id == comment)
            && let Some(client) = &self.client
        {
            client.mark_discussion_read(&self.state, comment);
        }
    }

    pub(super) fn subscription(&self, d: &Discussion, cx: &Context<Self>) -> Option<Div> {
        let following = d.following?;
        let id = d.id.clone();
        let version = d.version;
        let mut controls = row().child(action(
            "subscribe",
            tr(if following {
                "Unfollow"
            } else {
                "Follow discussion"
            }),
            following,
            cx,
            move |r| {
                if let Some(thread) = r.active_thread()
                    && thread.id == id
                    && thread.version == version
                    && thread.following == Some(following)
                    && let Some(client) = &r.client
                {
                    client.follow_discussion(&r.state, !following);
                }
            },
        ));
        if let Some(last) = d
            .comments
            .last()
            .filter(|_| d.comments.iter().any(|v| v.unread))
        {
            let id = last.id.clone();
            controls = controls.child(action(
                "read-page",
                format!("{} #{}", tr("Mark read through"), last.seq),
                false,
                cx,
                move |r| r.read_through(&id),
            ));
        }
        Some(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jump_requires_same_message_in_same_publication_and_version() {
        let mut d:Discussion=serde_json::from_value(serde_json::json!({"comments":[{"id":"alert","seq":51,"author":"player","created_at":"today","text":"Lantern","unread":true,"mentioned":true}],"total":51,"more":false,"reactions":[],"following":false})).expect("thread");
        d.id = "doc".into();
        d.version = 7;
        let jump = Jump {
            id: d.id.clone(),
            version: d.version,
            alert: DiscussionAlert {
                id: "alert".into(),
                seq: 51,
                mention: true,
            },
        };
        assert!(jump.resolve(&d).expect("message").mentioned);
        d.version += 1;
        assert!(jump.resolve(&d).is_none());
        d.version -= 1;
        d.comments[0].id = "other".into();
        assert!(jump.resolve(&d).is_none());
        d.comments[0].id = "alert".into();
        d.comments[0].seq = 50;
        assert!(jump.resolve(&d).is_none());
        d.comments[0].seq = 51;
        d.id = "different".into();
        assert!(jump.resolve(&d).is_none());
    }
}
