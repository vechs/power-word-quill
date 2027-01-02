//! Explicitly project only fields reviewed by the author into the save request.
use super::*;
use quill_design::composer::{Audience, Destination, Kind, MAX_SECRETS, ReaderAccess};
use quill_design::graph::Relation;

fn edge_key(kind: Relation) -> String {
    if kind == Relation::Link {
        "true".into()
    } else {
        json!(kind).as_str().unwrap_or_default().into()
    }
}

fn private_entry(item: &Value) -> bool {
    item["private_sync"] == true
        && item["visibility"] == "private"
        && item["local"] != true
        && item["kind"] == "knowledge"
}

#[derive(Default)]
pub(super) struct Draft {
    secrets: Vec<String>,
    illustrations: Vec<String>,
    pub(super) saved: bool,
    advanced: bool,
    related: bool,
    link_first: bool,
    link_limit: usize,
    preview: bool,
    policy: Value,
    selection: (usize, usize),
    evidence: bool,
    reviewed: Option<Publication>,
}
// This roster stays in memory and is never attached to a publication.
struct Publication {
    payload: Value,
    readers: Vec<ReaderAccess<String>>,
}

// One volatile draft only. Never persist editor fields to browser storage or
// offer them in a different account, campaign, session, role or revision.
pub(super) struct Parked {
    draft: Draft,
    anchor: Anchor,
    session: Value,
    fields: HashMap<String, String>,
}
fn choices(values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|v| (v.to_string(), v.to_string()))
        .collect()
}
pub(super) fn selected(app: &App, k: &str) -> bool {
    app.get(k) == "true"
}
pub(super) fn flag(app: &App, k: &str, l: &str) -> Node {
    label(l, field("checkbox", k, "").checked(selected(app, k)))
}
pub(super) fn input(app: &App, k: &str, l: &str) -> Node {
    label(l, field("textinput", k, app.get(k)))
}
fn toggle(app: &mut App, key: &str) {
    let on = !selected(app, key);
    app.set(key, on);
}
fn default(body: &Value, key: &str, fallback: &str) -> String {
    body[key].as_str().unwrap_or(fallback).to_string()
}

impl App {
    pub(super) fn park_draft(&mut self) {
        if self.modal != "n:edit"
            || self.campaign_paused()
            || self.notebook.draft.saved
            || self.get("n:title").is_empty() && self.get("n:text").is_empty()
        {
            return;
        }
        self.notebook.draft.preview = false;
        self.notebook.draft.reviewed = None;
        self.notebook.parked = Some(Parked {
            draft: std::mem::take(&mut self.notebook.draft),
            anchor: std::mem::take(&mut self.notebook.anchor),
            session: self.selected["id"].clone(),
            fields: std::mem::take(&mut self.fields),
        });
    }
    pub(crate) fn resume_action(&self) -> Option<Node> {
        let p = self.notebook.parked.as_ref()?;
        let anchor = &p.anchor;
        if anchor.scope != self.note_scope()
            || anchor.role != self.role()
            || p.session != self.selected["id"]
            || self.role() == "viewer"
            || (p.fields.get("n:home").is_some_and(|v| v == "true") && !self.private_allowed())
            || (anchor.base > 0
                && !self.note(&anchor.id).is_some_and(|m| {
                    self.owned_note(m)
                        && version(m) == anchor.base
                        && (m["local"] == true) == anchor.local
                }))
        {
            return None;
        }
        Some(command("Resume draft", "n:resume"))
    }
    pub(crate) fn new_note(&mut self, line: &str, quote: &str) {
        self.edit_note(&Value::Null, line);
        if self.modal == "n:edit" && !quote.is_empty() {
            self.set("n:text", quote);
        }
    }
    fn edit_note(&mut self, m: &Value, line: &str) {
        if self.role() == "viewer"
            || (!m.is_null() && !self.owned_note(m))
            || (!line.is_empty() && self.selected["access"]["copy"] == false)
        {
            return;
        }
        self.open("n:edit");
        let evidence = self.tab == "Foundry" && !line.is_empty();
        let editing = !m.is_null();
        if editing {
            if !self.anchor_note(s(m, "id")) {
                self.close();
                return;
            }
        } else {
            self.notebook.anchor = Anchor {
                id: self.uid(),
                scope: self.note_scope(),
                role: self.role(),
                ..Default::default()
            };
        }
        self.notebook.confirmation = None;
        self.notebook.draft = Draft {
            evidence,
            ..Default::default()
        };
        self.set(
            "n:kind",
            default(
                m,
                "kind",
                if evidence || self.journal_tab() {
                    "knowledge"
                } else {
                    "note"
                },
            ),
        );
        self.set(
            "n:category",
            default(
                m,
                "category",
                if evidence {
                    "Event"
                } else {
                    self.journal_category()
                },
            ),
        );
        self.set("n:status", default(m, "status", "unverified"));
        self.set("n:progress", default(m, "progress", "open"));
        self.set("n:line", default(m, "line", line));
        self.set("n:home", m["local"] == true);
        let visibility = default(m, "visibility", s(&self.profile, "default_visibility"));
        self.set(
            "n:visibility",
            Audience::choices(self.role() == "owner")
                .find(|a| a.key() == visibility)
                .unwrap_or_default()
                .key(),
        );
        for k in ["title", "text", "event_date", "event_end"] {
            self.set(&format!("n:{k}"), s(m, k));
        }
        self.set(
            "n:tags",
            arr(m, "tags")
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
        );
        for k in ["related", "recipients"] {
            for id in arr(m, k).iter().filter_map(Value::as_str) {
                self.set(&format!("n:{k}:{id}"), true);
            }
        }
        if self.can_type_links(m) {
            for id in arr(m, "related").iter().filter_map(Value::as_str) {
                let relation = s(&m["private_relations"], id);
                if !relation.is_empty() {
                    self.set(&format!("n:related:{id}"), relation);
                }
            }
        }
        for b in arr(m, "secrets") {
            let id = s(b, "id");
            self.notebook.draft.secrets.push(id.into());
            self.set(&format!("n:block:{id}"), s(b, "text"));
        }
        for img in arr(m, "images") {
            let id = s(img, "id");
            self.notebook.draft.illustrations.push(id.into());
            self.set(&format!("n:alt:{id}"), s(img, "alt"));
        }
        self.open_writing();
        if self.campaign_paused() {
            return;
        }
        self.load_members();
        if !editing && !self.demo {
            self.note_request(
                &format!("n:defaults:{}", self.notebook.anchor.id),
                "GET",
                &format!(
                    "/collections/defaults?workspace={}&campaign={}",
                    s(&self.workspace, "id"),
                    s(&self.selected, "campaign_id")
                ),
                Value::Null,
            );
        }
    }
    pub(super) fn editor_reply(&mut self, tag: &str, data: &Value) {
        if tag == format!("n:defaults:{}", self.notebook.anchor.id)
            && self.modal == "n:edit"
            && self.notebook.anchor.base == 0
        {
            self.notebook.draft.policy = data.clone();
            if data["visibility"].is_string()
                && self.notebook.confirmation.is_none()
                && !selected(self, "n:audience-chosen")
                && (version(data) > 0 || self.get("n:visibility") == "private")
            {
                self.set("n:inherit", true);
            }
        }
    }

    fn audience(&self) -> &str {
        if selected(self, "n:home") {
            "private"
        } else if selected(self, "n:inherit") {
            s(&self.notebook.draft.policy, "visibility")
        } else {
            self.get("n:visibility")
        }
    }
    fn references(&self) -> Node {
        let refs = arr(&self.transcript, "references");
        let index = self.get("n:ref").parse::<usize>().unwrap_or(0);
        let mut articles = vec![("".into(), "Whole reference".into())];
        if let Some(r) = refs.get(index) {
            articles.extend(
                arr(r, "articles")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|t| (t.into(), t.into())),
            );
        }
        sheet(
            "Note from reference",
            vec![
                labelled(
                    "Reference",
                    select(
                        "n:ref",
                        self.get("n:ref"),
                        refs.iter()
                            .enumerate()
                            .map(|(i, r)| (i.to_string(), s(r, "name").into()))
                            .collect(),
                    )
                    .action("n:ref"),
                ),
                labelled(
                    "Article",
                    select("n:article", self.get("n:article"), articles),
                ),
                command("Continue", "n:cite").class("primary"),
            ],
        )
    }
    fn note_preview(&self, old: Option<&Value>) -> Vec<Node> {
        let mut view = vec![];
        let draft = &self.notebook.draft;
        let mut preview = json!({
            "title":self.get("n:title"), "text":self.get("n:text"), "png":self.get("n:cover"),
            "id":self.notebook.anchor.id, "version":self.notebook.anchor.base
        });
        if !self.get("n:cover").is_empty() {
            view.push(self.note_image(&preview, None));
        } else if let Some(m) = old
            && m["has_image"] == true
            && !selected(self, "n:remove-cover")
        {
            view.push(self.note_image(m, None));
        }
        let mut images = Vec::new();
        for id in &draft.illustrations {
            let previous =
                old.and_then(|v| arr(v, "images").iter().find(|i| i["id"] == id.as_str()));
            let mut png = self.get(&format!("n:png:{id}"));
            if png.is_empty() {
                let Some(prev) = previous else { continue };
                png = s(prev, "png");
            }
            images.push(json!({"id":id,"png":png,"alt":self.get(&format!("n:alt:{id}"))}));
        }
        preview["images"] = Value::Array(images);
        view.extend(self.note_prose(&preview));
        view
    }
    // Look up only static, localised prompts. Never derive an outline from
    // campaign content or replace an existing draft on a stale click.
    fn draft_outline(&self) -> Option<Kind> {
        if self.modal != "n:edit"
            || self.notebook.anchor.base != 0
            || self.notebook.draft.preview
            || self.notebook.draft.evidence
            || !self.get("n:text").is_empty()
            || !self.get("n:line").is_empty()
            || self.campaign_paused()
            || self.role() == "viewer"
        {
            return None;
        }
        Kind::choices(self.editor()).find(|kind| {
            kind.key() == self.get("n:kind") && !kind.outline(self.get("n:category")).is_empty()
        })
    }

    fn visible_blocks<'a>(&'a self, old: Option<&'a Value>) -> impl Iterator<Item = &'a Value> {
        old.into_iter()
            .flat_map(|m| arr(m, "secrets"))
            .filter(|block| {
                let id = s(block, "id");
                block["revealed"] == true
                    && (self.role() != "owner"
                        || self.notebook.draft.secrets.iter().any(|v| v == id)
                            && self.get(&format!("n:block:{id}")) == s(block, "text"))
            })
    }

    fn effective_readers(&self, old: Option<&Value>, payload: &Value) -> Vec<ReaderAccess<String>> {
        // Index each selection once instead of scanning both lists for every account.
        fn eligible(item: &Value) -> impl Fn(&str, bool) -> bool + '_ {
            let audience = Audience::ALL
                .into_iter()
                .find(|a| a.key() == item["visibility"])
                .unwrap_or_default();
            let selected: std::collections::HashSet<_> = arr(item, "recipients")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            move |id, gm| audience.includes_reader(gm, selected.contains(id))
        }
        let current = eligible(old.unwrap_or(&Value::Null));
        let proposed = eligible(payload);
        self.recipients()
            .filter_map(|member| {
                let id = s(member, "user_id");
                let gm = member["role"] == "owner";
                let before = current(id, gm);
                let after = proposed(id, gm);
                ReaderAccess::between(id.to_owned(), s(member, "name"), before, after)
            })
            .collect()
    }

    pub(super) fn publication_impact(&self) -> Option<Vec<Node>> {
        let review = self.notebook.draft.reviewed.as_ref()?;
        let anchor = &self.notebook.anchor;
        if self.campaign_paused()
            || anchor.scope != self.note_scope()
            || anchor.role != self.role()
            || (anchor.base > 0 && self.anchored().is_none())
            || review.readers != self.effective_readers(self.anchored(), &review.payload)
        {
            return None;
        }
        let mut nodes = vec![];
        let old = self.anchored();
        if self.notebook.members.is_empty() {
            nodes.push(caption(
                "small",
                "Reader list unavailable. Check the audience before saving.",
            ));
        } else {
            for (label, summary) in ReaderAccess::summary(
                &review.readers,
                old.is_some_and(|v| v["visibility"] == "selected"),
                review.payload["visibility"] == "selected",
            ) {
                nodes.push(row(vec![caption("strong", label), text("span", summary)]));
            }
        }
        if review.payload["visibility"] != "private" {
            if self.visible_blocks(old).next().is_some() {
                nodes.push(caption(
                    "p",
                    "Previously revealed blocks stay visible to all readers.",
                ));
            }
            if !arr(&review.payload, "images").is_empty()
                || !s(&review.payload, "png").is_empty()
                || review.payload.get("png").is_none()
                    && old.is_some_and(|m| m["has_image"] == true)
            {
                nodes.push(caption("p", "Every reader can access all attached images."));
            }
        }
        Some(nodes)
    }

    pub(super) fn clear_publication(&mut self) {
        self.notebook.draft.reviewed = None;
    }

    pub(super) fn note_editor(&self) -> Node {
        if self.modal == "n:reference" {
            return self.references();
        }
        if self.campaign_paused() {
            let mut fields = vec![
                input(self, "n:title", "Title"),
                label("Text", field("textarea", "n:text", self.get("n:text"))),
            ];
            fields.extend(self.writing_controls());
            return sheet("Offline writing", fields);
        }
        let draft = &self.notebook.draft;
        let editing = self.notebook.anchor.base > 0;
        let old = self.anchored();
        let kind = Kind::choices(self.editor())
            .find(|k| k.key() == self.get("n:kind"))
            .unwrap_or_default();
        let knowledge = kind == Kind::Knowledge;
        let home = selected(self, "n:home");
        let destination = Destination::new(home, self.demo);
        if draft.preview {
            let mut choices = vec![("".into(), "My view".into())];
            if !home {
                choices.extend(
                    self.recipients()
                        .map(|m| (s(m, "user_id").to_owned(), s(m, "name").to_owned())),
                );
            }
            let reader = self.get("n:reader");
            let mut view = vec![prose::toolbar("n", true)];
            if choices.len() > 1 {
                view.push(labelled("Preview as", select("n:reader", reader, choices)));
            }
            if !reader.is_empty()
                && (self.notebook.anchor.scope != self.note_scope()
                    || self.notebook.anchor.role != self.role()
                    || !self.recipients().any(|m| {
                        m["user_id"] == reader
                            && Audience::choices(self.role() == "owner").any(|audience| {
                                audience.key() == self.audience()
                                    && audience.includes_reader(
                                        m["role"] == "owner",
                                        selected(self, &format!("n:recipients:{reader}")),
                                    )
                            })
                    }))
            {
                view.push(caption("small", "This reader cannot see the entry."));
                return sheet("Preview", view);
            }
            view.push(text("h1", self.get("n:title")));
            view.extend(self.note_preview(old));
            // Edited secrets become hidden on save. Unedited, previously revealed
            // blocks remain visible to the current audience.
            for block in self.visible_blocks(old) {
                view.push(text("p", s(block, "text")).class("note-secret"));
            }
            return sheet("Preview", view);
        }
        let mut form = vec![];
        let mut audience = vec![
            command(destination.label_key(), "n:home")
                .glyph(destination.glyph().path())
                .disabled(editing || !self.private_allowed()),
        ];
        if !home {
            let opts = Audience::choices(self.role() == "owner")
                .map(|a| (a.key().into(), a.label_key().into()))
                .collect();
            audience.push(
                select("n:visibility", self.audience(), opts)
                    .action("n:audience")
                    .disabled(selected(self, "n:inherit"))
                    .hint("Who can read this?"),
            );
            if draft.policy["visibility"].is_string() {
                audience.push(command(
                    if selected(self, "n:inherit") {
                        "Override"
                    } else {
                        "Inherit"
                    },
                    "n:override",
                ));
                audience.push(text(
                    "small",
                    format!(
                        "{} · {}",
                        s(&self.selected, "campaign"),
                        if selected(self, "n:inherit") {
                            "Inherited"
                        } else {
                            "Custom"
                        }
                    ),
                ));
            }
        }
        let mut top = vec![
            input(self, "n:title", "Title"),
            command(kind.save_key(), "n:save")
                .glyph("accept")
                .class("primary"),
        ];
        top.extend(audience);
        form.push(group("composer-heading", top));
        if draft.link_first {
            self.related_fields(&mut form);
        }
        form.extend(self.writing_controls());
        if self.demo {
            form.push(caption(
                "small",
                "Changes in this tab disappear when the demo resets.",
            ));
        }
        if self.audience() == "selected" {
            let count = self
                .recipients()
                .filter(|m| selected(self, &format!("n:recipients:{}", s(m, "user_id"))))
                .count();
            form.push(text("small", format!("{count} selected readers")));
            for m in self.recipients() {
                form.push(flag(
                    self,
                    &format!("n:recipients:{}", s(m, "user_id")),
                    s(m, "name"),
                ));
            }
        }
        let kinds = Kind::choices(self.editor())
            .map(|k| (k.key().into(), k.label_key().into()))
            .collect();
        form.push(labelled(
            "Type",
            select("n:kind", kind.key(), kinds).disabled(editing || draft.evidence),
        ));
        let mut toolbar = prose::toolbar("n", false);
        if self.draft_outline().is_some() {
            toolbar.children.insert(
                0,
                command("Insert outline", "n:outline")
                    .glyph(quill_design::Glyph::Template.path())
                    .class("format-tool"),
            );
        }
        form.push(toolbar);
        let mut body = field("textarea", "n:text", self.get("n:text"));
        (body.start, body.end) = draft.selection;
        form.push(labelled("Text", body));
        form.push(row(vec![
            command("Details, images and links", "n:advanced").checked(draft.advanced),
            command("Discard draft", "n:discard").class("danger"),
        ]));
        form.push(caption(
            "small",
            "Closing keeps one unsaved draft in this tab until reload.",
        ));
        if !draft.advanced {
            return sheet(kind.title_key(editing), form);
        }
        form.push(input(self, "n:tags", "Tags, separated by commas"));
        form.push(labelled(
            "Cover PNG · up to 2048 × 2048 and 512 KiB",
            field("file", "n:cover", "").action("n:picked-cover").hint(
                if self.get("n:cover").is_empty() {
                    "Choose PNG"
                } else {
                    "Replace selected PNG"
                },
            ),
        ));
        if !self.get("n:cover").is_empty() {
            form.push(command("Clear selected PNG", "n:clear-cover"));
        } else if old.is_some_and(|m| m["has_image"] == true) {
            form.push(flag(self, "n:remove-cover", "Remove current image"));
        }
        self.marker_controls(&mut form);
        if !draft.link_first {
            self.related_fields(&mut form);
        }
        if !knowledge {
            for id in &draft.illustrations {
                let key = format!("n:png:{id}");
                let chosen = !self.get(&key).is_empty();
                let existing = old
                    .is_some_and(|m| arr(m, "images").iter().any(|img| img["id"] == id.as_str()));
                let mut images = vec![
                    field("file", &key, "").hint(if chosen {
                        "Replace selected PNG"
                    } else if existing {
                        "Replace PNG"
                    } else {
                        "Choose PNG"
                    }),
                    input(self, &format!("n:alt:{id}"), "Description"),
                    command("Remove", format!("n:no-image:{id}")),
                ];
                if chosen && existing {
                    images.push(command("Undo replacement", format!("n:clear-image:{id}")));
                }
                form.push(row(images));
            }
            form.push(
                command("Add illustration", "n:add-image").disabled(draft.illustrations.len() >= 4),
            );
            if self.role() == "owner" {
                for id in &draft.secrets {
                    let key = format!("n:block:{id}");
                    form.push(group(
                        "note-secret",
                        vec![
                            labelled("Secret block", field("textarea", &key, self.get(&key))),
                            command("Remove", format!("n:no-block:{id}")),
                        ],
                    ));
                }
                form.push(
                    command("Add secret block", "n:add-block")
                        .glyph("eye-closed")
                        .disabled(draft.secrets.len() >= MAX_SECRETS),
                );
                form.push(caption("small", "New or edited secrets start hidden."));
            }
        } else {
            let mut states = choices(&["unverified", "theory", "statement", "contradiction"]);
            if self.editor() {
                states.push(("confirmed".into(), "Confirmed".into()));
            }
            form.push(labelled(
                "Claim status",
                select("n:status", self.get("n:status"), states),
            ));
            form.push(labelled(
                "Category",
                select(
                    "n:category",
                    self.get("n:category"),
                    choices(&[
                        "Session",
                        "Character",
                        "Monster",
                        "Lore",
                        "Location",
                        "Faction",
                        "Item",
                        "Quest",
                        "Event",
                    ]),
                ),
            ));
            if self.get("n:category") == "Quest" {
                form.push(labelled(
                    "Progress",
                    select(
                        "n:progress",
                        self.get("n:progress"),
                        choices(&["open", "active", "blocked", "done"]),
                    ),
                ))
            }
        }
        if knowledge || self.demo {
            form.push(labelled(
                "Event date",
                field("date", "n:event_date", self.get("n:event_date")),
            ));
        }
        if knowledge && !self.demo {
            form.push(labelled(
                "End date",
                field("date", "n:event_end", self.get("n:event_end")),
            ));
        }
        let mut lines = vec![("".into(), "No source".into())];
        if self.selected["access"]["copy"] != false {
            lines.extend(arr(&self.transcript, "lines").iter().map(|l| {
                (
                    s(l, "id").into(),
                    format!(
                        "{} · {} · {}",
                        s(l, "time"),
                        s(l, "speaker"),
                        s(l, "text").chars().take(55).collect::<String>()
                    ),
                )
            }));
        }
        if !lines
            .iter()
            .any(|(id, _): &(String, String)| id == self.get("n:line"))
        {
            lines.push((self.get("n:line").into(), "Original source".into()));
        }
        form.push(labelled(
            "Source transcript",
            select("n:line", self.get("n:line"), lines).disabled(draft.evidence),
        ));
        sheet(kind.title_key(editing), form)
    }
    // The mirror endpoint replaces every attachment. Never use it for a
    // source with a cover that is not part of this editor's reviewed payload.
    fn can_type_links(&self, m: &Value) -> bool {
        !self.demo
            && self.owned_note(m)
            && private_entry(m)
            && m["has_image"] != true
            && arr(m, "images").is_empty()
            && arr(m, "related").iter().all(|id| {
                id.as_str()
                    .and_then(|k| self.note(k))
                    .is_some_and(private_entry)
            })
            && m["private_relations"].as_object().is_none_or(|map| {
                map.iter().all(|(id, key)| {
                    has(m, "related", id)
                        && Relation::ALL
                            .into_iter()
                            .skip(1)
                            .any(|r| edge_key(r) == *key)
                })
            })
    }

    fn related_fields(&self, form: &mut Vec<Node>) {
        let draft = &self.notebook.draft;
        form.push(command("Related entries", "n:related").checked(draft.related));
        if !draft.related {
            return;
        }
        let query = self.get("n:find-link").trim().to_lowercase();
        form.push(
            field("search", "n:find-link", self.get("n:find-link"))
                .hint("Search campaign")
                .action("n:find-link"),
        );
        let mut matches = self.items.iter().filter(|o| {
            o["id"] != self.notebook.anchor.id
                && (query.is_empty() || s(o, "title").to_lowercase().contains(&query))
        });
        let mut rows = vec![];
        let typed = self.anchored().is_some_and(|m| self.can_type_links(m));
        for other in matches.by_ref().take(draft.link_limit.max(24)) {
            if typed && private_entry(other) {
                let key = format!("n:related:{}", s(other, "id"));
                let options = std::iter::once(("".into(), self.message("None").into()))
                    .chain(
                        Relation::ALL
                            .into_iter()
                            .map(|r| (edge_key(r), self.message(r.label_key()).into())),
                    )
                    .collect();
                rows.push(label(
                    s(other, "title"),
                    select(&key, self.get(&key), options),
                ));
                continue;
            }
            rows.push(flag(
                self,
                &format!("n:related:{}", s(other, "id")),
                s(other, "title"),
            ));
        }
        if rows.is_empty() {
            rows.push(caption("small", "No matches"));
        }
        if matches.next().is_some() {
            rows.push(command("Show more", "n:more-links"));
        }
        form.push(group("link-choices", rows));
    }
    pub(super) fn recipients(&self) -> impl Iterator<Item = &Value> {
        let mut seen = std::collections::HashSet::new();
        let mut ambiguous = std::collections::HashSet::new();
        for member in &self.notebook.members {
            let user = s(member, "user_id");
            if !seen.insert(user) {
                ambiguous.insert(user);
            }
        }
        self.notebook.members.iter().filter(move |m| {
            let user = s(m, "user_id");
            !user.is_empty()
                && !ambiguous.contains(user)
                && m["user_id"] != self.workspace["user_id"]
                && (m["campaign_id"].is_null() || m["campaign_id"] == self.selected["campaign_id"])
        })
    }

    pub(super) fn editor_action(&mut self, op: &str, id: &str, _: &str, value: &str) {
        match op {
            "writing" => self.writing_action(id),
            "new" if id == "handout" => {
                if self.empty_notebook() && self.editor() && self.modal.is_empty() {
                    self.new_note("", "");
                    self.set("n:kind", Kind::Handout.key());
                }
            }
            "new" if id.is_empty() => self.new_note("", ""),
            "outline" => {
                if let Some(kind) = self.draft_outline() {
                    let text =
                        kind.outline_text(self.get("n:category"), |k| self.message(k).to_owned());
                    self.set("n:text", text);
                }
            }
            "resume" if self.resume_action().is_some() => {
                let Some(parked) = self.notebook.parked.take() else {
                    return;
                };
                self.open("n:edit");
                self.fields = parked.fields;
                self.notebook.draft = parked.draft;
                self.notebook.anchor = parked.anchor;
                self.open_writing();
                self.load_members();
            }
            "discard" => {
                self.notebook.draft.saved = true;
                self.close();
            }
            "markers" | "pin" | "unpin" => self.marker_action(op, id),
            "advanced" => self.notebook.draft.advanced = !self.notebook.draft.advanced,
            "override" => {
                self.set("n:audience-chosen", true);
                toggle(self, "n:inherit");
            }
            "audience" => self.set("n:audience-chosen", true),
            "find-link" => self.notebook.draft.link_limit = 0,
            "more-links" => {
                let limit = &mut self.notebook.draft.link_limit;
                *limit = (*limit).max(24).saturating_add(24);
            }
            "links" if self.modal.is_empty() => {
                if let Some(item) = self
                    .note(id)
                    .filter(|m| self.link_editor(m).is_some())
                    .cloned()
                {
                    self.edit_note(&item, "");
                    if self.modal == "n:edit" {
                        self.notebook.draft.related = true;
                        self.notebook.draft.link_first = true;
                    }
                }
            }
            "edit" => {
                if let Some(item) = self.note(id).cloned() {
                    self.edit_note(&item, "");
                }
            }
            "copy" => {
                if let Some(m) = self.note(id).cloned() {
                    self.new_note("", s(&m, "text"));
                    self.set("n:title", s(&m, "title"));
                    self.set("n:kind", "note");
                    self.notice = "Independent copy. Check the content before sharing.".into();
                }
            }
            "reference" => {
                self.open("n:reference");
                self.set("n:ref", 0);
            }
            "ref" => self.set("n:article", ""),
            "cite" => {
                if let Some(r) = arr(&self.transcript, "references")
                    .get(self.get("n:ref").parse::<usize>().unwrap_or(0))
                {
                    let name = s(r, "name");
                    let article = self.get("n:article");
                    let title = if article.is_empty() { name } else { article }.to_owned();
                    let body = if article.is_empty() {
                        title.clone()
                    } else {
                        format!("{name} · {article}")
                    };
                    self.new_note("", &body);
                    self.set("n:title", title);
                }
            }
            "home" if self.notebook.anchor.base == 0 && self.private_allowed() => {
                toggle(self, "n:home")
            }
            "related" => self.notebook.draft.related = !self.notebook.draft.related,
            "preview" => {
                self.set("n:reader", "");
                self.notebook.draft.preview = !self.notebook.draft.preview;
            }
            "selection" => {
                if let Some((a, b)) = value.split_once(',') {
                    self.notebook.draft.selection =
                        (a.parse().unwrap_or(0), b.parse().unwrap_or(0));
                }
            }
            "add-block"
                if self.role() == "owner" && self.notebook.draft.secrets.len() < MAX_SECRETS =>
            {
                let id = self.uid();
                self.notebook.draft.secrets.push(id);
            }
            "no-block" => self.notebook.draft.secrets.retain(|v| v != id),
            "add-image" if self.notebook.draft.illustrations.len() < 4 => {
                let id = self.uid();
                self.set("n:text", format!("{}\n![[image:{id}]]", self.get("n:text")));
                self.notebook.draft.illustrations.push(id);
            }
            "picked-cover" => self.set("n:remove-cover", false),
            "clear-cover" => self.set("n:cover", ""),
            "clear-image" => self.set(&format!("n:png:{id}"), ""),
            "no-image" => {
                self.fields.remove(&format!("n:png:{id}"));
                self.fields.remove(&format!("n:alt:{id}"));
                self.notebook.draft.illustrations.retain(|v| v != id);
                self.set(
                    "n:text",
                    self.get("n:text").replace(&format!("![[image:{id}]]"), ""),
                );
            }
            "save" => {
                if let Err(error) = self.save_note(false) {
                    self.notice = error.into();
                }
            }
            action => {
                if let Some(format) = quill_design::composer::format_action(action) {
                    let (a, b) = self.notebook.draft.selection;
                    self.set("n:text", format.apply(self.get("n:text"), a..b, "Text"));
                }
            }
        }
    }

    pub(super) fn save_note(&mut self, approved: bool) -> Result<(), &'static str> {
        if self.campaign_paused() {
            return Err("Resume sync before publishing.");
        }
        let reviewed = self.notebook.draft.reviewed.take();
        let anchor = &self.notebook.anchor;
        let old = self.anchored();
        let editing = anchor.base > 0;
        let title = self.get("n:title");
        let body = self.get("n:text");
        let kind = self.get("n:kind");
        let home = selected(self, "n:home");
        let audience = self.audience();
        if self.modal != "n:edit"
            || self.notebook.draft.preview
            || anchor.scope != self.note_scope()
            || anchor.role != self.role()
            || (editing
                && !old.is_some_and(|m| {
                    self.owned_note(m) && home == anchor.local && m["kind"] == kind
                }))
        {
            return Err("This entry changed. Copy your draft and reopen it.");
        }
        if title.trim().is_empty()
            || title.len() > 240
            || body.trim().is_empty()
            || body.len() > 1_048_576
        {
            return Err("Enter a title and text within the size limits.");
        }
        if home && !self.private_allowed() {
            return Err("Private storage is unavailable.");
        }
        if !Audience::choices(self.role() == "owner").any(|a| a.key() == audience) {
            return Err("Choose a valid audience for this entry.");
        }
        if !Kind::choices(self.editor()).any(|k| k.key() == kind) {
            return Err("Choose a material type you can create.");
        }
        let mut recipients = vec![];
        if audience == "selected" {
            for member in self.recipients() {
                let id = s(member, "user_id");
                if selected(self, &format!("n:recipients:{id}")) && !recipients.contains(&id) {
                    recipients.push(id);
                }
            }
            if recipients.is_empty() {
                return Err("Select at least one member.");
            }
        }
        let mut tags = vec![];
        for t in self
            .get("n:tags")
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
        if tags.len() > 32
            || tags
                .iter()
                .any(|t| t.len() > 64 || t.chars().any(char::is_control))
        {
            return Err(
                "Use up to 32 tags of up to 64 UTF-8 bytes each, without control characters.",
            );
        }
        let mut linked = std::collections::HashSet::new();
        let mut edges = serde_json::Map::new();
        let mut typed = false;
        let allowed = old.filter(|m| self.can_type_links(m));
        for (k, value) in &self.fields {
            let Some(id) = k.strip_prefix("n:related:") else {
                continue;
            };
            if matches!(value.as_str(), "" | "false") {
                continue;
            }
            let target = self
                .note(id)
                .ok_or("This entry changed. Copy your draft and reopen it.")?;
            if value != "true" {
                if allowed.is_none()
                    || !private_entry(target)
                    || !Relation::ALL
                        .into_iter()
                        .skip(1)
                        .any(|r| edge_key(r) == *value)
                {
                    return Err("This entry changed. Copy your draft and reopen it.");
                }
                edges.insert(id.into(), json!(value));
            }
            if let Some(m) = allowed {
                let previous = s(&m["private_relations"], id);
                typed |= if value == "true" {
                    !previous.is_empty()
                } else {
                    previous != value
                };
            }
            linked.insert(id);
        }
        let related = self
            .items
            .iter()
            .map(|m| s(m, "id"))
            .filter(|id| linked.contains(id))
            .collect::<Vec<_>>();
        if related.len() > 64 {
            return Err("Choose up to 64 related entries.");
        }
        let mut payload = json!({"title":title,"text":body,"kind":kind,"visibility":audience,"recipients":recipients,"tags":tags,"related":related,"base":anchor.base});
        let line = self.get("n:line");
        if typed {
            let source = allowed.ok_or("This entry changed. Copy your draft and reopen it.")?;
            if audience != "private"
                || home
                || selected(self, "n:inherit")
                || !line.is_empty()
                || !self.get("n:cover").is_empty()
                || !related
                    .iter()
                    .all(|id| self.note(id).is_some_and(private_entry))
            {
                return Err(
                    "Save typed relationships separately between Only Me knowledge entries.",
                );
            }
            payload["expected_related"] = json!(arr(source, "related"));
            payload["private_relations"] = Value::Object(edges);
            payload["png"] = json!("");
        }
        if !line.is_empty() {
            if let Some(m) =
                old.filter(|v| v["line"] == line && v["session"] != self.transcript["id"])
            {
                payload["session"] = m["session"].clone();
                payload["source_version"] = m["source_version"].clone();
            } else {
                if self.selected["access"]["copy"] == false
                    || !arr(&self.transcript, "lines")
                        .iter()
                        .any(|v| v["id"] == line)
                {
                    return Err("Recheck the selected transcript.");
                }
                payload["session"] = self.transcript["id"].clone();
                payload["source_version"] = self.transcript["version"].clone();
            }
            payload["line"] = json!(line);
        } else if old.is_some_and(|m| m["line"].is_string()) {
            // The tour merges edits into an existing object. Omitting these
            // keys would silently retain a citation the author detached.
            for k in ["line", "session", "source_version"] {
                payload[k] = Value::Null;
            }
        }
        if !home && selected(self, "n:inherit") {
            payload["inherit_epoch"] = self.notebook.draft.policy["version"].clone();
        }
        let cover = self.get("n:cover");
        if selected(self, "n:remove-cover") && !cover.is_empty() {
            return Err("Either replace the cover or remove it.");
        }
        if !cover.is_empty() || selected(self, "n:remove-cover") {
            payload["png"] = json!(cover);
        } else if home && let Some(m) = old {
            payload["png"] = m["png"].clone();
        }
        if self.demo || kind == "knowledge" {
            let date = |key| Some(self.get(key)).filter(|s| !s.is_empty());
            if !quill_design::timeline::valid_server_range(
                date("n:event_date"),
                date("n:event_end"),
            ) {
                return Err("Choose a valid date range.");
            }
            for key in ["event_date", "event_end"] {
                let date = self.get(&format!("n:{key}"));
                payload[key] = if date.is_empty() {
                    Value::Null
                } else {
                    json!(date)
                };
            }
        }
        if kind == "knowledge" {
            if !self.notebook.draft.secrets.is_empty()
                || !self.notebook.draft.illustrations.is_empty()
            {
                return Err(
                    "Remove secrets and inline illustrations before switching to Knowledge.",
                );
            }
            let category = self.get("n:category");
            payload["category"] = json!(category);
            payload["status"] = json!(self.get("n:status"));
            if category == "Quest" {
                payload["progress"] = json!(self.get("n:progress"));
            }
            if old.is_some_and(|v| v["has_image"] == true) {
                payload["reviewed_cover"] = json!(true);
            }
        } else if self.role() == "owner" {
            let mut secrets = vec![];
            for id in &self.notebook.draft.secrets {
                let content = self.get(&format!("n:block:{id}"));
                if content.trim().is_empty() {
                    return Err("Fill in or remove empty secret blocks.");
                }
                if content.len() > 16384 {
                    return Err("Keep each secret block within 16 KiB.");
                }
                secrets.push(json!({"id":id,"text":content}));
            }
            payload["secrets"] = json!(secrets);
        }
        let mut images = vec![];
        for id in &self.notebook.draft.illustrations {
            let alt = self.get(&format!("n:alt:{id}")).trim();
            if alt.is_empty() || alt.len() > 240 || alt.chars().any(char::is_control) {
                return Err("Describe each illustration in 1–240 bytes.");
            }
            let mut img = json!({"id":id,"alt":alt});
            let png = self.get(&format!("n:png:{id}"));
            if !png.is_empty() {
                img["png"] = json!(png);
            } else if let Some(prev) =
                old.and_then(|v| arr(v, "images").iter().find(|i| i["id"] == id.as_str()))
            {
                if home {
                    img["png"] = prev["png"].clone();
                }
            } else {
                return Err("Select a PNG for each new illustration.");
            }
            images.push(img);
        }
        let illustrated = !images.is_empty();
        let uploaded = images.iter().any(|i| i["png"].is_string());
        payload["images"] = Value::Array(images);
        if approved
            && !reviewed.is_some_and(|review| {
                review.payload == payload && review.readers == self.effective_readers(old, &payload)
            })
        {
            return Err("The draft or its permissions changed. Review it before saving.");
        }
        let changed = old.is_some_and(|v| {
            v["visibility"] != audience
                || recipients.len() != arr(v, "recipients").len()
                || recipients.iter().any(|id| !has(v, "recipients", id))
        });
        if !approved
            && !home
            && (changed || (audience != "private" && (!editing || !cover.is_empty() || uploaded)))
        {
            let who = Audience::ALL
                .into_iter()
                .find(|a| a.key() == audience)
                .unwrap_or_default()
                .label_key();
            let warning = if changed {
                " This clears all comments and reactions."
            } else {
                ""
            };
            self.notebook.draft.reviewed = Some(Publication {
                readers: self.effective_readers(old, &payload),
                payload,
            });
            self.confirm_note(format!("Save for {who}?{warning}"), "n:publish");
            return Ok(());
        }
        if home {
            if let Some(binding) = old.and_then(|m| m.get("only_me")) {
                payload["only_me"] = binding.clone();
            }
            payload["local"] = json!(true);
            payload["author"] = self.workspace["user_id"].clone();
            payload["id"] = json!(anchor.id);
            payload["version"] = json!(anchor.base + 1);
            payload["has_image"] = json!(!s(&payload, "png").is_empty());
            self.local_note(&json!({"id":anchor.id,"base":anchor.base,"item":payload}));
        } else {
            let mut path = self.note_endpoint();
            if typed {
                path.push_str("/private-sync");
            } else if illustrated {
                path.push_str("/illustrated");
            }
            self.note_request("n:saved", "PUT", &path, payload);
        }
        Ok(())
    }
}
