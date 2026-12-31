//! Local projection for a non-GM reader. This never impersonates a member or
//! uploads a draft. An unknown relationship audience is treated as inaccessible.
use super::*;
use view::{row, stack};

fn readable(item: &Material, reader: Uuid) -> bool {
    !reader.is_nil()
        && (item.author == Some(reader)
            || item
                .visibility
                .includes_reader(false, item.recipients.contains(&reader)))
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

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Citation {
    id: Uuid,
    base: u64,
    reader: Uuid,
    session: Uuid,
    line: Uuid,
    version: u64,
}

#[derive(serde::Deserialize)]
struct Excerpt {
    session: Uuid,
    line: Uuid,
    version: u64,
    text: String,
    time: String,
    truncated: bool,
}

pub(super) struct Verification {
    citation: Citation,
    excerpt: Option<Excerpt>,
}

impl Citation {
    fn saved(item: &Material, saved: &Material, reader: Uuid) -> Option<Self> {
        if item.id != saved.id
            || item.version != saved.version
            || item.author.is_none()
            || item.author != saved.author
            || !readable(saved, reader)
            || !readable(item, reader)
            || item.session != saved.session
            || item.line != saved.line
            || item.source_version != saved.source_version
        {
            return None;
        }
        Some(Self {
            id: saved.id,
            base: saved.version,
            reader,
            session: saved.session?,
            line: saved.line?,
            version: saved.source_version?,
        })
    }

    fn matches(self, excerpt: &Excerpt) -> bool {
        self.session == excerpt.session
            && self.line == excerpt.line
            && self.version == excerpt.version
            && excerpt.text.chars().count() <= 500
            && excerpt.time.len() <= 64
    }
}

impl Verification {
    pub(super) fn read(&mut self, api: &crate::server::Api, path: &str) {
        let c = self.citation;
        self.excerpt = api
            .get(&format!(
                "{path}/{}/reader-citation?base={}&reader={}",
                c.id, c.base, c.reader
            ))
            .ok()
            .filter(|excerpt| c.matches(excerpt));
    }

    pub(super) fn current(
        &self,
        proposal: Option<&Material>,
        reader: Option<Uuid>,
        data: &Snapshot,
    ) -> bool {
        let c = self.citation;
        reader == Some(c.reader)
            && data
                .members
                .iter()
                .any(|m| m.user_id == c.reader && !m.is_gm())
            && proposal.is_some_and(|item| {
                data.may_edit(item)
                    && data.items.iter().any(|saved| {
                        saved.author == Some(data.user)
                            && Citation::saved(item, saved, c.reader) == Some(c)
                    })
            })
    }
}

fn source_preview(app: &Desktop, citation: Option<Citation>, cx: &Context<Desktop>) -> Div {
    let title = heading(tr("Source transcript"));
    let mut section = stack()
        .gap_2()
        .p_3()
        .bg(color(SIDEBAR))
        .border_l_2()
        .border_color(color(ACCENT));
    let Some(citation) = citation else {
        return section.child(title).child(
            label(tr(
                "Only saved sources with verified reader access can be previewed.",
            ))
            .whitespace_normal(),
        );
    };
    if app.materials.busy() {
        return section.child(title).child(label(tr("Loading…")));
    }
    let checked = app
        .materials
        .verified_citation
        .as_deref()
        .filter(|v| v.citation == citation);
    let button = if checked.is_some() {
        tool_button(
            "preview-shared-source",
            "refresh.svg",
            tr("Check shared source"),
        )
    } else {
        button("preview-shared-source", tr("Check shared source"))
    };
    let mut header = row().child(title);
    if let Some(excerpt) = checked.and_then(|v| v.excerpt.as_ref()) {
        header = header.child(label(excerpt.time.clone()).text_color(color(ACCENT)));
    }
    section = section.child(
        header.child(button.on_click(cx.listener(move |app, _, _, cx| {
            let check = Verification {
                citation,
                excerpt: None,
            };
            let m = &app.materials;
            if m.server()
                .is_some_and(|data| check.current(m.share.as_ref(), m.preview_recipient, data))
            {
                app.request_materials(Action::Verify(Box::new(check)), cx);
            }
        }))),
    );
    match checked {
        Some(Verification {
            excerpt: Some(excerpt),
            ..
        }) => {
            let ending = if excerpt.truncated { "…" } else { "" };
            section.child(
                div()
                    .whitespace_normal()
                    .child(format!("{}{ending}", excerpt.text)),
            )
        }
        Some(_) => section.child(label(tr("Source unavailable"))),
        None => section,
    }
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
        let back = named_tool("return-to-sharing", quill_design::tools::Tool::Back).on_click(
            cx.listener(|app, _, _, cx| {
                app.materials.preview_recipient = None;
                app.materials.verified_citation = None;
                cx.notify();
            }),
        );
        let Some(data) = self.materials.server() else {
            return stack()
                .child(row().child(back))
                .child(label(tr("Source unavailable")));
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
            return stack()
                .child(row().child(back))
                .child(label(tr("Source unavailable")));
        };
        let mut pane = stack()
            .child(
                row().child(back).child(
                    label(format!("{} · {}", tr("Preview as"), member.name))
                        .whitespace_normal()
                        .text_color(color(ACCENT)),
                ),
            )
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
                pane = pane.child(
                    row().children(
                        item.tags
                            .iter()
                            .map(|tag| view::chip(tag.clone()).whitespace_normal()),
                    ),
                );
            }
        }
        // No local book links, source labels, secret blocks or image data may
        // enter the ordinary prose renderer through this preview.
        pane = pane.child(self.illustrated_prose(item, &[], cx));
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
            pane = pane.child(source_preview(
                self,
                saved.and_then(|entry| Citation::saved(item, entry, reader)),
                cx,
            ));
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
    fn citation_requires_both_audiences_and_the_same_source_revision() {
        let reader = Uuid::new_v4();
        let mut item = Material::new(Kind::Note, "Bridge".into(), "A crossing".into());
        item.visibility = Audience::Campaign;
        item.author = Some(Uuid::new_v4());
        item.session = Some(Uuid::new_v4());
        item.line = Some(Uuid::new_v4());
        item.source_version = Some(1);
        let saved = item.clone();
        let c = Citation::saved(&item, &saved, reader).expect("saved shared reference");
        let mut excerpt = Excerpt {
            session: c.session,
            line: c.line,
            version: 1,
            time: "12:30".into(),
            text: "Bridge".into(),
            truncated: false,
        };
        assert!(c.matches(&excerpt));
        excerpt.version = 2;
        assert!(!c.matches(&excerpt));
        item.visibility = Audience::Selected;
        assert!(Citation::saved(&item, &saved, reader).is_none());
        assert!(Citation::saved(&saved, &item, reader).is_none());
        item.recipients.push(reader);
        assert!(Citation::saved(&item, &saved, reader) == Some(c));
        item.line = Some(Uuid::new_v4());
        assert!(Citation::saved(&item, &saved, reader).is_none());
        item = saved.clone();
        item.source_version = None;
        assert!(Citation::saved(&item, &saved, reader).is_none());
    }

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
