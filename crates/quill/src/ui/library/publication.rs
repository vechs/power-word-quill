//! A private document and a server copy may diverge independently. Stage a
//! replacement against the current author and server version for review.
use super::*;
use view::{row, stack};

/// An acknowledgement applies only to one exact revision and set of readers.
#[derive(PartialEq, Eq)]
pub(super) struct AudienceChange {
    id: Uuid,
    author: Uuid,
    version: u64,
    audience: Audience,
    recipients: BTreeSet<Uuid>,
}

impl Material {
    pub(super) fn audience_change(&self, data: &Snapshot) -> Option<AudienceChange> {
        let author = self.author?;
        let saved = data
            .items
            .iter()
            .find(|v| v.id == self.id && v.version == self.version && v.author == Some(author))?;
        let recipients: BTreeSet<_> = self.recipients.iter().copied().collect();
        (saved.visibility != self.visibility
            || saved.recipients.iter().copied().collect::<BTreeSet<_>>() != recipients)
            .then_some(AudienceChange {
                id: self.id,
                version: self.version,
                author,
                audience: self.visibility,
                recipients,
            })
    }
}

impl Material {
    pub(super) fn changes_from(&self, saved: &Self) -> Vec<&'static str> {
        let mut fields = vec![];
        if self.title != saved.title {
            fields.push("Title");
        }
        if self.text != saved.text {
            fields.push("Text");
        }
        if self.line != saved.line || self.session != saved.session {
            fields.push("Source transcript");
        }
        if self.kind == Kind::Knowledge {
            if self.category != saved.category {
                fields.push("Collection");
            }
            if self.status != saved.status {
                fields.push("Status");
            }
        } else if self.tags != saved.tags {
            fields.push("Tags");
        }
        fields
    }

    fn staged_update(&self, server: &Snapshot) -> Option<Self> {
        if self.author.is_some() || !self.valid() || !server.may_edit(self) {
            return None;
        }
        let saved = server.items.iter().find(|v| {
            v.id == self.id
                && v.kind == self.kind
                && v.author == Some(server.user)
                && server.may_edit(v)
                && v.version > 0
        })?;
        let mut update = saved.clone();
        update.title.clone_from(&self.title);
        update.text.clone_from(&self.text);
        if self.kind == Kind::Knowledge {
            update.category.clone_from(&self.category);
            update.status = self.status;
        } else {
            update.tags.clone_from(&self.tags);
        }
        update.line = self.line;
        update.session = self.session;
        update.time.clone_from(&self.time);
        update.digest.clone_from(&self.digest);
        update.source_version = self.source_version;
        Some(update)
    }

    fn publication_summary(&self, data: &Snapshot) -> String {
        let mut summary = format!(
            "{} · v{} · {}",
            tr("Server copy"),
            self.version,
            data.audience(self)
        );
        if let Some(at) = self
            .changed_at
            .as_ref()
            .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
        {
            summary.push_str(&format!(
                " · {}",
                at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
            ));
        }
        summary
    }
}

impl Desktop {
    pub(super) fn publication_panel(
        &self,
        local: &Material,
        index: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let remote = self.materials.remote.as_ref()?;
        let data = remote.data.as_ref()?;
        let saved = data
            .items
            .iter()
            .find(|m| m.id == local.id && m.kind == local.kind && m.author == Some(data.user))?;
        let fields = local.changes_from(saved);
        let mut panel = stack().gap_1().child(
            label(format!(
                "{} · {} · {}",
                remote.target.name,
                remote.target.url,
                saved.publication_summary(data)
            ))
            .whitespace_normal(),
        );
        if fields.is_empty() {
            return Some(panel.child(label(tr("Published text matches"))));
        }
        let changed = fields.into_iter().map(tr).collect::<Vec<_>>().join(" · ");
        let mut actions = row().child(label(changed).text_color(color(ACCENT)));
        if !remote.busy && data.may_edit(saved) && data.may_edit(local) && local.valid() {
            let id = local.id;
            let version = saved.version;
            actions = actions.child(
                button(("compare-material", index), tr("Compare and update")).on_click(
                    cx.listener(move |app, _, _, cx| {
                        let m = &mut app.materials;
                        if let Some(data) = m.server()
                            && let Some(update) =
                                m.find((false, id)).and_then(|v| v.staged_update(data))
                            && update.version == version
                        {
                            m.begin_share(update);
                            m.confirm = None;
                            cx.notify();
                        }
                    }),
                ),
            );
        }
        panel = panel.child(actions);
        Some(panel)
    }

    pub(super) fn before_publication(
        &self,
        proposed: &Material,
        data: &Snapshot,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let saved = data.items.iter().find(|m| {
            m.id == proposed.id && m.version == proposed.version && m.author == Some(data.user)
        })?;
        let mut previous = stack()
            .p_3()
            .gap_1()
            .rounded_md()
            .bg(color(SIDEBAR))
            .child(label(saved.publication_summary(data)).whitespace_normal())
            .child(heading(saved.title.clone()))
            .child(div().whitespace_normal().child(saved.text.clone()));
        if saved.kind == Kind::Knowledge {
            previous = previous.child(label(format!(
                "{} · {}",
                tr(&saved.category),
                saved.status.label()
            )));
        } else if !saved.tags.is_empty() {
            previous = previous.child(label(saved.tags.join(", ")).whitespace_normal());
        }
        previous = previous.children(self.material_source(saved, 1, cx));
        if self.materials.edit.is_none() {
            previous = previous.child(
                label(tr("The server image, relations and secrets are kept.")).whitespace_normal(),
            );
        }
        Some(previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audience_acknowledgement_requires_the_exact_recipient_set_and_revision() {
        let user = Uuid::new_v4();
        let mut item = Material::new(Kind::Note, "Letter".into(), "Hello".into());
        item.author = Some(user);
        item.visibility = Audience::Selected;
        item.recipients = vec![Uuid::new_v4(), Uuid::new_v4()];
        let mut data = Snapshot::for_test(user, "gm", vec![item.clone()]);
        item.recipients.reverse();
        assert!(item.audience_change(&data).is_none());
        item.recipients.pop();
        let confirmation = item.audience_change(&data);
        assert!(confirmation.is_some());
        item.recipients.push(Uuid::new_v4());
        assert!(item.audience_change(&data) != confirmation);
        item.recipients.pop();
        item.version += 1;
        data.items[0].version = item.version;
        assert!(item.audience_change(&data) != confirmation);
        item.author = None;
        assert!(item.audience_change(&data).is_none());
    }

    #[test]
    fn update_is_author_bound_and_preserves_the_server_audience_and_secrets() {
        let user = Uuid::new_v4();
        let mut local = Material::new(Kind::Note, "Local".into(), "New".into());
        let mut published = local.clone();
        published.author = Some(user);
        published.version = 9;
        published.text = "Old".into();
        published.visibility = Audience::Selected;
        published.recipients.push(Uuid::new_v4());
        published.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Server secret".into(),
            revealed: false,
        });
        local.png = Some("private".into());
        local.links.push(Uuid::new_v4());
        local.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Private".into(),
            revealed: true,
        });
        let mut server = Snapshot::for_test(user, "gm", vec![published]);
        let update = local.staged_update(&server).expect("matching author");
        assert_eq!(update.text, "New");
        assert_eq!(server.items[0].text, "Old");
        assert_eq!(update.version, 9);
        assert!(update.visibility == Audience::Selected);
        assert_eq!(update.recipients, server.items[0].recipients);
        assert!(update.png.is_none() && update.links.is_empty());
        assert_eq!(update.secrets, server.items[0].secrets);
        assert_eq!(update.changes_from(&server.items[0]), ["Text"]);
        server.items[0].author = Some(Uuid::new_v4());
        assert!(local.staged_update(&server).is_none());
    }
}
