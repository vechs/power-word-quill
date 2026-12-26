//! Inert formatting shared by the Notebook reader, editor preview and Journal.
use super::*;
use view::{choice, row, stack};

pub(super) fn tags(value: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    value
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty() && seen.insert(t.to_lowercase()))
        .map(str::to_owned)
        .collect()
}

pub(super) fn watched_field(
    id: Uuid,
    text: &str,
    cx: &mut Context<Desktop>,
) -> (Uuid, Field, Subscription) {
    let input = field(text.to_owned(), cx);
    let watch = cx.subscribe(&input, |app, _, _: &TextChanged, cx| {
        app.material_changed(cx)
    });
    (id, input, watch)
}

pub(super) fn markup<K>(
    text: &str,
    links: &mut Vec<(std::ops::Range<usize>, K)>,
) -> (String, Vec<(std::ops::Range<usize>, gpui::HighlightStyle)>) {
    let mut spans = vec![];
    let mut output = String::new();
    let mut removed = Vec::new();
    let mut tail = text;
    while let Some(i) = tail.find('*') {
        output.push_str(&tail[..i]);
        tail = &tail[i..];
        let bold = tail.starts_with("**");
        let delim = if bold { "**" } else { "*" };
        let Some((value, rest)) = tail[delim.len()..].split_once(delim) else {
            break;
        };
        if value.is_empty() {
            output.push_str(delim);
            tail = &tail[delim.len()..];
            continue;
        }
        // Link ranges refer to the original UTF-8 text, including Markdown.
        // Track removed ASCII delimiter bytes to keep click targets aligned.
        let start = output.len();
        let marker = text.len() - tail.len();
        removed.extend(marker..marker + delim.len());
        let closing = marker + delim.len() + value.len();
        removed.extend(closing..closing + delim.len());
        output.push_str(value);
        spans.push((
            start..output.len(),
            gpui::HighlightStyle {
                font_weight: bold.then_some(gpui::FontWeight::BOLD),
                font_style: (!bold).then_some(gpui::FontStyle::Italic),
                ..Default::default()
            },
        ));
        tail = rest;
    }
    output.push_str(tail);
    for (link, _) in links.iter_mut() {
        link.start -= removed.partition_point(|&i| i < link.start);
        link.end -= removed.partition_point(|&i| i < link.end);
    }
    links.retain(|(range, _)| !range.is_empty());
    (output, spans)
}

fn wrap(
    text: &str,
    selection: std::ops::Range<usize>,
    before: &str,
    after: &str,
    hint: &str,
) -> String {
    let mut chars: Vec<_> = text.encode_utf16().collect();
    if selection.end > chars.len() || selection.start > selection.end {
        return text.into();
    }
    let value = if selection.is_empty() {
        hint.to_owned()
    } else {
        String::from_utf16_lossy(&chars[selection.clone()])
    };
    let replacement = if after.is_empty() {
        let newline = if selection.start > 0 && chars[selection.start - 1] != 10 {
            "\n"
        } else {
            ""
        };
        format!(
            "{newline}{before}{}",
            value.replace('\n', &format!("\n{before}"))
        )
    } else {
        format!("{before}{value}{after}")
    };
    chars.splice(selection, replacement.encode_utf16());
    String::from_utf16_lossy(&chars)
}

impl Material {
    pub(super) fn template_draft(&self) -> Option<Self> {
        if self.author.is_some() {
            return None;
        }
        let mut draft = Material::new(self.kind, String::new(), self.text.clone());
        draft.category.clone_from(&self.category);
        draft.tags.clone_from(&self.tags);
        Some(draft)
    }
}

impl Desktop {
    pub(super) fn notebook_tools(&self, edit: &Editor, cx: &Context<Self>) -> Div {
        let mut tools = row();
        if !edit.preview {
            if edit.item.author.is_none()
                && edit.item.kind == Kind::Knowledge
                && edit.body.read(cx).as_str().is_empty()
                && !quill_sync::knowledge::outline(&edit.item.category).is_empty()
            {
                tools = tools.child(button("insert-outline", tr("Insert outline")).on_click(
                    cx.listener(|app, _, window, cx| {
                        let Some(e) = &app.materials.edit else { return };
                        if e.item.author.is_some()
                            || e.item.kind != Kind::Knowledge
                            || !e.body.read(cx).as_str().is_empty()
                        {
                            return;
                        }
                        let text = quill_sync::knowledge::outline(&e.item.category)
                            .iter()
                            .map(|key| format!("## {}\n\n", tr(key)))
                            .collect::<String>();
                        let body = e.body.clone();
                        body.update(cx, |input, cx| input.emplace(&text, cx));
                        body.focus_handle(cx).focus(window, cx);
                    }),
                ));
            }
            for (i, (name, icon, before, after)) in [
                (tr("Heading"), "type-heading.svg", "## ", ""),
                (tr("Bold"), "type-bold.svg", "**", "**"),
                (tr("Italic"), "type-italic.svg", "*", "*"),
                (tr("List"), "type-list.svg", "- ", ""),
                (tr("Callout"), "type-callout.svg", "> ", ""),
            ]
            .into_iter()
            .enumerate()
            {
                let field = edit.body.clone();
                tools = tools.child(
                    tool_button(("format-note", i), icon, name)
                        .p(px(6.))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            field.update(cx, |state, cx| {
                                let end = state.as_str().encode_utf16().count();
                                let range = state.selected_range(window, cx).unwrap_or(end..end);
                                let value = wrap(state.as_str(), range, before, after, tr("Text"));
                                state.emplace(&value, cx);
                            });
                            field.focus_handle(cx).focus(window, cx);
                        })),
                );
            }
        }
        tools.child(
            tool_button(
                "note-preview",
                if edit.preview {
                    "edit.svg"
                } else {
                    "preview.svg"
                },
                if edit.preview {
                    tr("Edit")
                } else {
                    tr("Preview")
                },
            )
            .p(px(6.))
            .when(edit.preview, |b| b.bg(color(SELECTED)))
            .on_click(cx.listener(|app, _, _, cx| {
                if let Some(e) = &mut app.materials.edit {
                    e.preview = !e.preview;
                    cx.notify();
                }
            })),
        )
    }

    pub(super) fn notebook_fields(&self, edit: &Editor, cx: &Context<Self>) -> Div {
        let mut page = stack().child(input(
            "note-tags",
            &edit.tags,
            tr("Tags, separated by commas"),
        ));
        if !self
            .materials
            .server()
            .map_or_else(|| edit.item.author.is_none(), Snapshot::gm)
        {
            return page;
        }
        for (i, (id, text, _)) in edit.secrets.iter().enumerate() {
            let block = *id;
            page = page.child(
                card().p_3().child(
                    stack()
                        .child(
                            row()
                                .child(heading(tr("Secret block")))
                                .child(label(tr("New or edited secrets start hidden.")))
                                .child(button(("remove-secret", i), tr("Remove")).on_click(
                                    cx.listener(move |app, _, _, cx| {
                                        if let Some(e) = &mut app.materials.edit {
                                            e.secrets.retain(|s| s.0 != block);
                                            app.material_changed(cx);
                                        }
                                    }),
                                )),
                        )
                        .child(field_view(text, tr("Secret block"), true, false)),
                ),
            );
        }
        page.when(edit.secrets.len() < 32, |p| {
            p.child(
                row().child(
                    button("note-secret", tr("Add secret block")).on_click(cx.listener(
                        |app, _, _, cx| {
                            if let Some(e) = &mut app.materials.edit {
                                e.secrets.push(watched_field(Uuid::new_v4(), "", cx));
                                app.material_changed(cx);
                            }
                        },
                    )),
                ),
            )
        })
    }

    pub(super) fn relation_picker(&self, item: &Material, cx: &Context<Self>) -> Div {
        let mut links = row();
        let mut n = 0;
        if let Some(data) = self.materials.server() {
            for (i, other) in data
                .items
                .iter()
                .enumerate()
                .filter(|(_, o)| o.id != item.id)
            {
                let id = other.id;
                n += 1;
                links = links.child(
                    choice(
                        ("relation", i),
                        other.title.clone(),
                        item.related.contains(&id),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(s) = &mut app.materials.share {
                            if s.related.contains(&id) {
                                s.related.retain(|v| *v != id);
                            } else if s.related.len() < 64 {
                                s.related.push(id);
                            }
                            cx.notify();
                        }
                    })),
                );
            }
        }
        if n == 0 {
            return div();
        }
        stack().child(heading(tr("Related"))).child(links)
    }

    pub(super) fn notebook_extras(&self, item: &Material, review: bool, cx: &Context<Self>) -> Div {
        let m = &self.materials;
        let mut body = stack();
        if !item.tags.is_empty() {
            body = body.child(
                row().children(
                    item.tags
                        .iter()
                        .map(|t| label(format!("#{t}")).text_color(color(ACCENT))),
                ),
            );
        }
        for (i, secret) in item.secrets.iter().enumerate() {
            let key = (item.key(), item.version, secret.id);
            let reveal = !secret.revealed;
            let title = if reveal { tr("Reveal") } else { tr("Hide") };
            let mut head = row()
                .child(heading(tr("Secret block")))
                .child(label(if reveal {
                    tr("Hidden from players")
                } else {
                    tr("Visible to readers")
                }));
            if !review
                && m.server()
                    .is_some_and(|d| d.gm() && item.author == Some(d.user))
                && !m.busy()
            {
                if m.secret_confirmation == Some(key) {
                    head = head
                        .child(
                            button(("verify-secret", i), format!("{} · {title}", tr("Confirm")))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if app.materials.secret_confirmation.take() == Some(key) {
                                        app.request_materials(
                                            Action::Reveal(key.0.1, key.1, key.2, reveal),
                                            cx,
                                        );
                                    }
                                })),
                        )
                        .child(
                            button(("cancel-secret", i), tr("Cancel")).on_click(cx.listener(
                                |app, _, _, cx| {
                                    app.materials.secret_confirmation = None;
                                    cx.notify();
                                },
                            )),
                        );
                } else {
                    head = head.child(button(("toggle-secret", i), title).on_click(cx.listener(
                        move |app, _, _, cx| {
                            app.materials.secret_confirmation = Some(key);
                            cx.notify();
                        },
                    )));
                }
            }
            body = body.child(
                stack()
                    .p_3()
                    .border_1()
                    .border_color(color(BORDER))
                    .rounded_lg()
                    .bg(color(SELECTED))
                    .child(head)
                    .child(secret.text.clone()),
            );
        }
        if review {
            return body;
        }
        for (back, label_text) in [(false, tr("Related")), (true, tr("Backlinks"))] {
            let mut links = row();
            let mut any = false;
            for (i, other) in m
                .all()
                .enumerate()
                .filter(|(_, v)| v.key().0 == item.key().0)
            {
                let target = other.key();
                let linked = if back {
                    other.links.contains(&item.id) || other.related.contains(&item.id)
                } else {
                    item.related.contains(&other.id)
                };
                if !linked {
                    continue;
                }
                any = true;
                links = links.child(
                    button(
                        (if back { "note-back" } else { "note-to" }, i),
                        format!("↗ {}", other.title),
                    )
                    .truncate()
                    .on_click(cx.listener(move |app, _, _, cx| app.open_material_link(target, cx))),
                );
            }
            if any {
                body = body.child(heading(label_text)).child(links);
            }
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn template_only_reuses_private_body_kind_category_and_tags() {
        let mut item = Material::new(Kind::Knowledge, "Old".into(), "## Goals".into());
        item.category = "Quest".into();
        item.tags.push("weekly".into());
        item.links.push(Uuid::new_v4());
        item.status = Status::Confirmed;
        item.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Private".into(),
            revealed: true,
        });
        item.line = Some(Uuid::new_v4());
        item.png = Some("old".into());
        let draft = item.template_draft().expect("private template");
        assert_ne!(draft.id, item.id);
        assert!(draft.title.is_empty() && draft.status == Status::default());
        assert!(draft.secrets.is_empty() && draft.links.is_empty() && draft.line.is_none());
        assert!(draft.png.is_none() && draft.visibility == Audience::Private);
        assert_eq!(draft.text, "## Goals");
        assert_eq!(draft.tags, ["weekly"]);
        assert!(draft.category == "Quest" && draft.kind == Kind::Knowledge);
        item.author = Some(Uuid::new_v4());
        assert!(item.template_draft().is_none());
    }

    #[test]
    fn copying_shared_notes_omits_secrets_and_server_pointers() {
        let mut item = Material::new(Kind::Note, "Harbour".into(), "Published".into());
        item.author = Some(Uuid::new_v4());
        item.related.push(Uuid::new_v4());
        item.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Gate code".into(),
            revealed: false,
        });
        let copy = item.into_private();
        assert!(copy.related.is_empty() && copy.secrets.is_empty());
        assert_eq!(copy.text, "Published");
    }

    #[test]
    fn link_ranges_follow_formatting_and_unicode_aliases() {
        let (raw, mut links) = quill_sync::knowledge::inline_links(
            "**East** *[[Beacon|灯台]]* and Beacon",
            &[("Beacon", 1)],
        );
        let (plain, runs) = markup(&raw, &mut links);
        assert_eq!(plain, "East 灯台 and Beacon");
        assert_eq!(links[0].0, runs[1].0);
        assert_eq!(&plain[links[1].0.clone()], "Beacon");
    }

    #[test]
    fn selection_preserves_unicode_and_formatting() {
        let text = wrap("🌊 East", 3..7, "**", "**", "Text");
        assert_eq!(text, "🌊 **East**");
        let (plain, runs) = markup::<()>(&text, &mut vec![]);
        assert_eq!(&plain[runs[0].0.clone()], "East");
        assert_eq!(markup::<()>("*open", &mut vec![]).0, "*open");
        assert_eq!(tags("Rumour, rumour, , harbour"), ["Rumour", "harbour"]);
    }
}
