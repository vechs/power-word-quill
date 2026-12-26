//! Local projection for a non-GM reader. This never impersonates a member or
//! uploads a draft. An unknown relationship audience is treated as inaccessible.
use super::*;
use view::{row, stack};

fn readable(item: &Material, reader: Uuid) -> bool {
    item.author == Some(reader)
        || item.visibility == Audience::Campaign
        || (item.visibility == Audience::Selected && item.recipients.contains(&reader))
}

fn visible_secrets<'a>(
    item: &'a Material,
    saved: Option<&Material>,
) -> impl Iterator<Item = &'a SecretBlock> {
    // The server ignores submitted reveal flags. Only an unchanged block with
    // a matching ID on the current saved revision can already be public.
    item.secrets.iter().filter(move |block| {
        saved.is_some_and(|original| {
            original.secrets.iter().any(|previous| {
                previous.revealed && previous.id == block.id && previous.text == block.text
            })
        })
    })
}

impl Desktop {
    pub(super) fn reader_choices(
        &self,
        item: &Material,
        data: &Snapshot,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let mut options = row().child(label(tr("Preview as")));
        let mut any = false;
        for (i, member) in data.members.iter().enumerate() {
            let reader = member.user_id;
            if reader == data.user || member.is_gm() || !readable(item, reader) {
                continue;
            }
            any = true;
            options = options.child(button(("preview-reader", i), member.name.clone()).on_click(
                cx.listener(move |app, _, _, cx| {
                    app.materials.preview_recipient = Some(reader);
                    if let Some(share) = &app.materials.share
                        && share.author.is_some()
                        && app
                            .materials
                            .server()
                            .is_some_and(|data| share.audience_change(data).is_none())
                    {
                        app.show_discussion(share.key(), 0, cx);
                    }
                    cx.notify();
                }),
            ));
        }
        any.then_some(options)
    }

    pub(super) fn reader_preview(&self, item: &Material, reader: Uuid, cx: &Context<Self>) -> Div {
        let mut pane = stack().child(row().child(
            button("return-to-sharing", tr("Back")).on_click(cx.listener(|app, _, _, cx| {
                app.materials.preview_recipient = None;
                cx.notify();
            })),
        ));
        let Some(data) = self.materials.server() else {
            return pane.child(label(tr("Source unavailable")));
        };
        let saved = data
            .items
            .iter()
            .find(|v| v.id == item.id && v.version == item.version && v.author == Some(data.user));
        let Some(member) = data
            .members
            .iter()
            .find(|m| m.user_id == reader && !m.is_gm() && reader != data.user)
            .filter(|_| {
                readable(item, reader)
                    && data.may_edit(item)
                    && (item.author.is_none() || saved.is_some())
            })
        else {
            return pane.child(label(tr("Source unavailable")));
        };
        pane = pane
            .child(label(format!("{} · {}", tr("Preview as"), member.name)))
            .child(heading(item.title.clone()));
        if item.kind == Kind::Knowledge {
            pane = pane.child(label(format!(
                "{} · {}",
                tr(&item.category),
                item.status.label()
            )));
        } else {
            if item.has_image {
                pane = pane.child(self.material_image(item, cx));
            }
            if !item.tags.is_empty() {
                pane = pane.child(label(item.tags.join(", ")).whitespace_normal());
            }
        }
        // No local book links, source labels, secret blocks or image data may
        // enter the ordinary prose renderer through this preview.
        pane = pane.child(self.render_prose(&item.text, &[], cx));
        if item.kind != Kind::Knowledge {
            for block in visible_secrets(item, saved) {
                pane = pane.child(card().p_3().child(block.text.clone()));
            }
            let mut related = row();
            let mut known = 0;
            for other in data
                .items
                .iter()
                .filter(|v| item.related.contains(&v.id) && readable(v, reader))
            {
                known += 1;
                related = related.child(label(other.title.clone()).text_color(color(ACCENT)));
            }
            if known != 0 {
                pane = pane.child(heading(tr("Related"))).child(related);
            }
            if known < item.related.len() {
                pane = pane.child(
                    label(tr("Links without verified reader access are omitted."))
                        .whitespace_normal(),
                );
            }
        }
        if item.line.is_some() {
            // Unlike an author-side citation, never resolve an unpublished
            // transcript excerpt from the desktop archive in a player preview.
            pane = pane.child(label(format!(
                "{} · {}",
                tr("Source transcript"),
                item.time.as_deref().unwrap_or_default()
            )));
        }
        if saved.is_some() && item.audience_change(data).is_none() {
            pane = pane.child(self.preview_discussion(item, data, cx));
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_only_shows_previously_revealed_unchanged_blocks() {
        let reader = Uuid::new_v4();
        let mut note = Material::new(Kind::Note, "Letter".into(), "Public".into());
        for value in ["Revealed", "Edited", "Hidden"] {
            note.secrets.push(SecretBlock {
                id: Uuid::new_v4(),
                text: value.into(),
                revealed: value != "Hidden",
            });
        }
        assert!(!readable(&note, reader));
        note.visibility = Audience::Gm;
        assert!(!readable(&note, reader));
        note.visibility = Audience::Selected;
        assert!(!readable(&note, reader));
        note.recipients.push(reader);
        assert!(readable(&note, reader));
        let original = note.clone();
        note.secrets[1].text = "New private text".into();
        note.secrets[2].revealed = true;
        assert_eq!(visible_secrets(&note, None).count(), 0);
        assert_eq!(
            visible_secrets(&note, Some(&original))
                .map(|b| &b.text)
                .collect::<Vec<_>>(),
            [&original.secrets[0].text]
        );
    }
}
