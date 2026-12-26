//! One explicit campaign search. Never fetch additional server pages, copy
//! private details or build a persistent index of permissioned content.
use super::*;
use quill_core::search::{self, Query};
mod links;
mod view;
pub(in crate::ui) use links::PendingLink;

const LIMIT: usize = 50;

#[derive(Clone)]
enum Source {
    Line {
        session: Uuid,
        id: Uuid,
        revision: Option<String>,
    },
    Material {
        key: Key,
        author: Option<Uuid>,
        kind: Kind,
        version: u64,
        comment: Option<(Uuid, usize)>,
    },
    Reference(Citation),
    Foundry(world::SearchKey),
}

struct Record {
    source: Source,
    workspace: &'static str,
    title: String,
    body: String,
    offset: usize,
    length: usize,
    concept: Option<String>,
    topics: Vec<String>,
}

impl Record {
    fn new(source: Source, workspace: &'static str, title: &str, text: &str) -> Self {
        Self {
            source,
            workspace,
            title: title.into(),
            body: text.into(),
            offset: 0,
            length: text.len(),
            concept: None,
            topics: Vec::new(),
        }
    }

    fn still_matches(&self, text: &str) -> bool {
        self.length == text.len()
            && text
                .get(self.offset..)
                .is_some_and(|tail| tail.starts_with(&self.body))
    }

    fn ordinary_text(item: &Material) -> std::borrow::Cow<'_, str> {
        if item.images.is_empty() {
            return std::borrow::Cow::Borrowed(&item.text);
        }
        std::borrow::Cow::Owned(
            item.text
                .split_inclusive('\n')
                .map(|line| {
                    if gallery::marker(line)
                        .is_some_and(|id| item.images.iter().any(|image| image.id == id))
                    {
                        "\n"
                    } else {
                        line
                    }
                })
                .collect(),
        )
    }

    fn material(item: &Material) -> Self {
        let workspace = if item.kind == Kind::Knowledge {
            "knowledge"
        } else {
            "notebook"
        };
        let mut record = Self::new(
            Source::Material {
                key: item.key(),
                author: item.author,
                kind: item.kind,
                version: item.version,
                comment: None,
            },
            workspace,
            &item.title,
            &Self::ordinary_text(item),
        );
        record.topics.clone_from(&item.tags);
        if item.kind == Kind::Knowledge {
            record.topics.push(item.category.clone());
        }
        record
    }

    fn matches_material(&self, item: &Material) -> bool {
        let Source::Material {
            key,
            author,
            kind,
            version,
            comment,
        } = self.source
        else {
            return false;
        };
        key == item.key()
            && author == item.author
            && kind == item.kind
            && version == item.version
            && self.title == item.title
            && (comment.is_some() || self.still_matches(&Self::ordinary_text(item)))
    }

    fn label(&self) -> &'static str {
        Self::workspace_label(self.workspace)
    }

    fn workspace_label(workspace: &str) -> &'static str {
        match workspace {
            "sessions" => tr("Sessions"),
            "notebook" => tr("Notebook"),
            "knowledge" => tr("Knowledge"),
            "references" => tr("References"),
            "comments" => tr("Discussion"),
            _ => tr("Foundry VTT"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Hit {
    request: Uuid,
    index: usize,
}

#[derive(Clone, Copy, Default)]
struct SearchPage {
    workspace: Option<&'static str>,
    offset: usize,
}

impl SearchPage {
    fn includes(self, workspace: &str) -> bool {
        self.workspace.is_none_or(|w| w == workspace)
    }
}

#[derive(Default)]
struct Results {
    page: SearchPage,
    request: Uuid,
    hits: Vec<Record>,
    counts: BTreeMap<&'static str, usize>,
    limited: BTreeSet<&'static str>,
    transcript_error: bool,
}

impl Results {
    fn key(&self, index: usize) -> Hit {
        Hit {
            request: self.request,
            index,
        }
    }

    fn selected(&self, hit: Hit, workspace: Option<&str>) -> Option<&Record> {
        if self.request != hit.request {
            return None;
        }
        self.hits
            .get(hit.index)
            .filter(|r| workspace.is_none_or(|w| w == r.workspace))
    }

    // Keep the original result identity separate from its current scroll
    // position. Revocation and narrowing both remove rows from the display.
    fn step(
        &self,
        cursor: Option<Hit>,
        down: bool,
        workspace: Option<&str>,
        allowed: impl Fn(&Record) -> bool,
    ) -> Option<(Hit, usize)> {
        let visible: Vec<_> = self
            .hits
            .iter()
            .enumerate()
            .filter(|(_, r)| workspace.is_none_or(|w| w == r.workspace) && allowed(r))
            .map(|(index, _)| self.key(index))
            .collect();
        let count = visible.len();
        if count == 0 {
            return None;
        }
        let position = visible.iter().position(|&key| Some(key) == cursor);
        let next = if down {
            position.map_or(0, |i| (i + 1) % count)
        } else {
            (position.unwrap_or(0) + count - 1) % count
        };
        Some((visible[next], next))
    }

    fn add(&mut self, query: &Query, mut record: Record) {
        let count = self.counts.entry(record.workspace).or_default();
        *count += 1;
        // The transcript reader already skips to this page before loading rows.
        let offset = if record.workspace == "sessions" {
            0
        } else {
            self.page.offset
        };
        if *count <= offset {
            return;
        }
        if *count - offset > LIMIT {
            self.limited.insert(record.workspace);
            return;
        }
        let cue = query.concept_cue(&record.body);
        if let Some(hit) = cue
            .as_ref()
            .map(|(_, range)| range.start)
            .or_else(|| query.body_position(&record.body))
        {
            record.offset = record.body[..hit]
                .char_indices()
                .rev()
                .nth(23)
                .map_or(0, |(at, _)| at);
        }
        record.body = record.body[record.offset..].chars().take(200).collect();
        // Only explain cues that remain in the excerpt we can revalidate.
        // A transcript's generated speaker/session heading is never a cue.
        let cue = cue
            .and_then(|(name, range)| {
                let start = range.start.checked_sub(record.offset)?;
                record
                    .body
                    .get(start..start + range.len())
                    .map(|words| (name, words))
            })
            .or_else(|| {
                if matches!(record.source, Source::Line { .. }) {
                    return None;
                }
                let (name, range) = query.concept_cue(&record.title)?;
                Some((name, &record.title[range]))
            });
        if let Some((name, words)) = cue.filter(|(_, words)| words.chars().take(49).count() <= 48) {
            let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
            record.concept = Some(format!("concept:{name} · “{words}”"));
        }
        record.topics.clear();
        self.hits.push(record);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OptionsPanel {
    Saved,
    Concepts,
}

pub(in crate::ui) struct CampaignSearch {
    campaign: Uuid,
    open: bool,
    field: Field,
    applied: String,
    typed: String,
    cursor: Option<Hit>,
    saved: Vec<String>,
    options: Option<OptionsPanel>,
    scroll: gpui::ScrollHandle,
    request: Option<Uuid>,
    generation: u64,
    server: Option<(remote::Target, Uuid)>,
    workspace: Option<&'static str>,
    folder: PathBuf,
    results: Results,
}

impl Desktop {
    pub(super) fn visible_material_target(&self) -> Option<(remote::Target, Uuid)> {
        let target = remote::Target::open(self)?;
        self.materials
            .remote
            .as_ref()
            .filter(|r| r.target.same(&target) && r.data.is_some() && r.next > Instant::now())
            .and_then(|remote| Some((target, remote.data.as_ref()?.user)))
    }

    fn campaign_records(&self, campaign: Uuid, connected: bool, page: SearchPage) -> Vec<Record> {
        let mut records = Vec::new();
        let book = &self.materials;
        for item in book.all().filter(|item| item.author.is_none() || connected) {
            let key = item.key();
            let source = |comment| Source::Material {
                key,
                author: item.author,
                kind: item.kind,
                version: item.version,
                comment,
            };
            if page.includes(if item.kind == Kind::Knowledge {
                "knowledge"
            } else {
                "notebook"
            }) {
                records.push(Record::material(item));
            }
            if page.includes("comments") && self.discussion_key(key) == Some(key) {
                for (id, after, text) in book.visible_comments(key) {
                    records.push(Record::new(
                        source(Some((id, after))),
                        "comments",
                        &item.title,
                        text,
                    ));
                }
            }
        }
        if page.includes("foundry") {
            self.world.search_documents(campaign, |key, name, text| {
                records.push(Record::new(Source::Foundry(key), "foundry", name, text));
            });
        }
        records
    }

    fn run_campaign_search(&mut self, cx: &mut Context<Self>) {
        self.search_campaign_page(SearchPage::default(), cx);
    }

    fn change_search_page(&mut self, request: Uuid, page: SearchPage, cx: &mut Context<Self>) {
        if self.campaign_search.as_ref().is_some_and(|s| {
            s.request.is_none()
                && s.results.request == request
                && s.field.read(cx).as_str().trim() == s.typed
        }) {
            self.search_campaign_page(page, cx);
        }
    }

    fn search_campaign_page(&mut self, page: SearchPage, cx: &mut Context<Self>) {
        let Some(state) = &self.campaign_search else {
            return;
        };
        let campaign = state.campaign;
        if !state.open || self.active != Some(campaign) {
            return;
        }
        let raw = state.field.read(cx).as_str().trim();
        if raw.starts_with("pwq://") {
            let link = raw.to_owned();
            self.open_local_link(&link, cx);
            return;
        }
        let expression = self
            .highlight_view
            .categories
            .resolve(state.field.read(cx).as_str().trim());
        let Some(query) = Query::parse(&expression).filter(|_| !expression.is_empty()) else {
            self.error = Some(tr("Check search syntax").into());
            cx.notify();
            return;
        };
        let Some(library) = self.library() else {
            return;
        };
        if state.folder != library.folder
            || self.materials.campaign != Some(campaign)
            || self.materials.path != Some(library.folder.join("Notebook.json"))
        {
            self.campaign_search = None;
            self.inform(tr("Source unavailable"), cx);
            return;
        }
        let typed = raw.to_owned();
        let server = self.visible_material_target();
        let records = self.campaign_records(campaign, server.is_some(), page);
        let refs = self.references.clone();
        let lines_needed = page.includes("sessions");
        let scan = (lines_needed && query.uses_flags())
            .then(|| self.review_scan(None))
            .flatten();
        let lists = self
            .current_campaign()
            .zip(self.cast.as_ref())
            .filter(|_| lines_needed && query.uses_lists())
            .map(|(campaign, cast)| search::Lists::new(campaign, cast));
        let snapshot = self
            .transcript
            .as_ref()
            .filter(|t| {
                lines_needed
                    && (t.pages.is_some()
                        || self.live.is_some()
                        || t.count() <= store::pages::PAGE_SIZE)
            })
            .map(|data| {
                let mut snap = data.search_snapshot();
                snap.lines.clone_from(&data.lines);
                snap
            });
        let request = Uuid::new_v4();
        let Some(state) = &mut self.campaign_search else {
            return;
        };
        state.request = Some(request);
        state.applied.clone_from(&expression);
        state.typed = typed;
        state.cursor = None;
        state.generation = self.materials.book.generation();
        state.server = server;
        state.workspace = page.workspace;
        state.options = None;
        state.results = Results::default();
        state.scroll = gpui::ScrollHandle::new();
        let job = self.runtime.spawn_blocking(move || {
            let mut results = Results {
                page,
                request,
                ..Default::default()
            };
            for record in records {
                if query.matches_document(
                    record.workspace,
                    &record.title,
                    &record.body,
                    &record.topics,
                ) {
                    results.add(&query, record);
                }
            }
            if page.includes("references") {
                for doc in refs.documents.iter().filter(|d| d.active && !d.archived()) {
                    for (section, s) in doc.sections.iter().enumerate() {
                        let title = format!("{} · {}", doc.title, s.heading);
                        if query.matches_document("references", &title, &s.body, &[]) {
                            results.add(
                                &query,
                                Record::new(
                                    Source::Reference(Citation {
                                        document: doc.id,
                                        section,
                                    }),
                                    "references",
                                    &title,
                                    &s.body,
                                ),
                            );
                        }
                    }
                }
            }
            let lines = || -> StorageResult<()> {
                let data = match snapshot {
                    Some(s) => s,
                    None => library.load_view()?,
                };
                let findings = scan.map(|s| s.run(&refs)).transpose()?.unwrap_or_default();
                for line in timeline::Timeline::campaign_lines(
                    &expression,
                    &data,
                    &refs,
                    lists,
                    findings,
                    &library.folder,
                    page.offset..page.offset + LIMIT + 1,
                )? {
                    let Some(session) = data.sessions.iter().find(|s| s.id == line.session) else {
                        continue;
                    };
                    let title = format!(
                        "{} · {} · {}",
                        session.label(),
                        store::clock(line.time),
                        line.speaker
                    );
                    let source = Source::Line {
                        session: line.session,
                        id: line.id,
                        revision: data.revisions.get(&line.session).cloned(),
                    };
                    results.add(&query, Record::new(source, "sessions", &title, &line.text));
                }
                Ok(())
            };
            results.transcript_error = lines_needed && lines().is_err();
            results
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(s) = &mut app.campaign_search
                    && s.request == Some(request)
                    && app.active == Some(campaign)
                {
                    s.request = None;
                    if let Ok(results) = result {
                        s.results = results;
                    } else {
                        app.error = Some(tr("Source unavailable").into());
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn visible_result(&self, state: &CampaignSearch, record: &Record) -> bool {
        if self.active != Some(state.campaign)
            || self
                .library()
                .is_none_or(|current| current.folder != state.folder)
        {
            return false;
        }
        match &record.source {
            Source::Line {
                session,
                id,
                revision,
            } => self.transcript.as_ref().is_some_and(|data| {
                !data.binned.contains(id)
                    && data.revisions.get(session) == revision.as_ref()
                    && (revision.is_some()
                        || data.lines.iter().any(|line| {
                            line.id == *id
                                && line.session == *session
                                && record.still_matches(&line.text)
                        }))
            }),
            Source::Material { key, comment, .. } => {
                let scope = if key.0 {
                    state
                        .server
                        .as_ref()
                        .zip(self.visible_material_target())
                        .is_some_and(|((a, user), (b, current))| *user == current && a.same(&b))
                } else {
                    state.generation == self.materials.book.generation()
                };
                scope
                    && self.materials.campaign == Some(state.campaign)
                    && self.materials.path == Some(state.folder.join("Notebook.json"))
                    && !self.materials.failed
                    && self
                        .materials
                        .find(*key)
                        .is_some_and(|item| record.matches_material(item))
                    && comment.is_none_or(|(id, after)| {
                        self.discussion_key(*key) == Some(*key)
                            && self
                                .materials
                                .visible_comments(*key)
                                .any(|(other, start, text)| {
                                    other == id && after == start && record.still_matches(text)
                                })
                    })
            }
            Source::Reference(citation) => self.references.get(citation).is_some_and(|(d, s)| {
                d.active
                    && !d.archived()
                    && record.title == format!("{} · {}", d.title, s.heading)
                    && record.still_matches(&s.body)
            }),
            Source::Foundry(key) => self.world.permits_result(state.campaign, key),
        }
    }

    fn result_source(&self, hit: Hit) -> Option<Source> {
        let s = self
            .campaign_search
            .as_ref()
            .filter(|s| s.open && s.request.is_none())?;
        let record = s.results.selected(hit, s.workspace)?;
        self.visible_result(s, record)
            .then(|| record.source.clone())
    }

    fn open_result(&mut self, hit: Hit, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.result_source(hit);
        let Some(target) = selected else {
            self.inform(tr("Source unavailable"), cx);
            return;
        };
        if let Some(state) = &mut self.campaign_search {
            state.cursor = Some(hit);
        }
        match target {
            Source::Line { id, session, .. } => {
                if self.line(id).is_none_or(|line| line.session != session) {
                    self.inform(tr("Source unavailable"), cx);
                    return;
                }
                self.jump_to_entry(id, cx);
            }
            Source::Reference(citation) => {
                self.open_knowledge(cx);
                self.knowledge_references();
                self.open_reference(&citation, window, cx);
            }
            Source::Foundry(key) => {
                if !self.open_world_result(&key, cx) {
                    self.inform(tr("Source unavailable"), cx);
                    return;
                }
            }
            Source::Material { key, comment, .. } => {
                if self.materials.edit.is_some() || self.materials.share.is_some() {
                    self.error =
                        Some(tr("Finish the current notebook or knowledge draft first.").into());
                    cx.notify();
                    return;
                }
                if self
                    .materials
                    .find(key)
                    .is_some_and(|m| m.kind == Kind::Knowledge)
                {
                    self.materials.journal.sources = comment.is_none();
                    self.knowledge_read(key, cx);
                    self.open_knowledge(cx);
                } else {
                    self.materials.filters[0] = Filter::default();
                    self.select_material(0, key, cx);
                    self.open_notebook(cx);
                }
                if let Some((id, after)) = comment {
                    if !key.0 {
                        self.show_discussion(key, after, cx);
                    }
                    self.materials.discussion.highlight = Some(id);
                }
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_cursor_preserves_identity_across_narrowing_revocation_and_requery() {
        let mut rows = Results {
            request: Uuid::new_v4(),
            ..Default::default()
        };
        for (title, kind) in [
            ("One", Kind::Note),
            ("Two", Kind::Knowledge),
            ("Three", Kind::Knowledge),
        ] {
            rows.add(
                &Query::default(),
                Record::material(&Material::new(kind, title.into(), "Text".into())),
            );
        }
        let first = rows.key(0);
        let middle = rows.key(1);
        let last = rows.key(2);
        assert_eq!(rows.step(None, true, None, |_| true), Some((first, 0)));
        assert_eq!(rows.step(None, false, None, |_| true), Some((last, 2)));
        assert_eq!(
            rows.step(Some(last), true, Some("knowledge"), |_| true),
            Some((middle, 0))
        );
        assert_eq!(
            rows.step(Some(middle), false, Some("knowledge"), |_| true),
            Some((last, 1))
        );
        assert_eq!(
            rows.step(Some(first), true, None, |r| r.title != "Two"),
            Some((last, 1))
        );
        assert_eq!(rows.step(Some(middle), true, None, |_| false), None);
        assert!(rows.selected(first, Some("knowledge")).is_none());
        assert!(rows.selected(middle, Some("knowledge")).is_some());
        rows.request = Uuid::new_v4();
        assert!(rows.selected(first, None).is_none());
    }

    #[test]
    fn concept_preview_starts_near_the_actual_unicode_passage() {
        let item = Material::new(
            Kind::Knowledge,
            "Port".into(),
            format!("{} the ferry sailed", "港 ".repeat(400)),
        );
        let mut results = Results::default();
        results.add(
            &Query::compile("concept:travel").expect("concept"),
            Record::material(&item),
        );
        let hit = &results.hits[0];
        assert!(hit.body.contains("ferry"));
        assert_eq!(hit.concept.as_deref(), Some("concept:travel · “ferry”"));
        assert!(hit.still_matches(&item.text));
        assert!(!hit.still_matches("edited"));
    }

    #[test]
    fn concept_reasons_show_visible_cues_and_exclude_speaker_labels() {
        let mut results = Results::default();
        let q = Query::compile("concept:boat OR dock").expect("query");
        let source = Source::Line {
            session: Uuid::new_v4(),
            id: Uuid::new_v4(),
            revision: None,
        };
        results.add(&q, Record::new(source.clone(), "sessions", "Ferry", "Dock"));
        results.add(&q, Record::new(source, "sessions", "Crew", "We SET\nSAIL"));
        let item = Material::new(Kind::Knowledge, "Ferry".into(), "Dock".into());
        results.add(&q, Record::material(&item));
        assert!(results.hits[0].concept.is_none());
        assert_eq!(
            results.hits[1].concept.as_deref(),
            Some("concept:travel · “SET SAIL”")
        );
        assert_eq!(
            results.hits[2].concept.as_deref(),
            Some("concept:travel · “Ferry”")
        );
    }

    #[test]
    fn material_search_includes_tags_but_never_private_fields_or_secrets() {
        let mut item = Material::new(Kind::Knowledge, "Beacon".into(), "Last ferry".into());
        item.profile.fields = "secret".into();
        let image = Uuid::new_v4();
        item.images.push(gallery::Illustration {
            id: image,
            alt: "secret".into(),
            png: None,
        });
        item.text.push_str(&format!("\n![[image:{image}]]"));
        item.tags.push("dock".into());
        item.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "secret".into(),
            revealed: true,
        });
        let r = Record::material(&item);
        let finds = |query: &str| {
            Query::compile(query).expect("query").matches_document(
                r.workspace,
                &r.title,
                &r.body,
                &r.topics,
            )
        };
        assert!(finds("topic:dock workspace:knowledge title:beac"));
        assert!(!finds("secret"));
        assert!(!finds(&image.to_string()));
        assert!(!finds("workspace:notebook"));
        let mut results = Results::default();
        for _ in 0..=LIMIT {
            results.add(&Query::default(), Record::material(&item));
        }
        assert_eq!(results.hits.len(), LIMIT);
        assert!(results.limited.contains("knowledge"));
    }
    #[test]
    fn later_document_pages_keep_only_one_window_and_check_for_another() {
        let mut item = Material::new(Kind::Knowledge, "Beacon".into(), "Ferry".into());
        let mut page = Results {
            page: SearchPage {
                workspace: Some("knowledge"),
                offset: LIMIT,
            },
            ..Default::default()
        };
        assert!(!page.page.includes("comments"));
        for n in 0..2 * LIMIT {
            item.title = n.to_string();
            page.add(&Query::default(), Record::material(&item));
        }
        assert_eq!(page.hits.len(), LIMIT);
        assert_eq!(page.hits[0].title, LIMIT.to_string());
        assert_eq!(page.hits[LIMIT - 1].title, (2 * LIMIT - 1).to_string());
        assert!(page.limited.is_empty());
        page.add(&Query::default(), Record::material(&item));
        assert!(page.limited.contains("knowledge"));
        assert_eq!(page.hits.len(), LIMIT);
    }

    #[test]
    fn keyword_excerpt_and_shared_results_are_bound_to_the_viewed_revision_and_author() {
        let mut item = Material::new(
            Kind::Note,
            "Tower".into(),
            format!("{} FERRY docked", "İ港".repeat(300)),
        );
        item.author = Some(Uuid::new_v4());
        let mut results = Results::default();
        results.add(
            &Query::compile("ferry").expect("query"),
            Record::material(&item),
        );
        let hit = &results.hits[0];
        assert!(hit.body.contains("FERRY"));
        assert!(hit.matches_material(&item));
        item.text.push('!');
        assert!(!hit.matches_material(&item));
        item.text.pop();
        item.version += 1;
        assert!(!hit.matches_material(&item));
        item.version -= 1;
        item.kind = Kind::Handout;
        assert!(!hit.matches_material(&item));
        item.kind = Kind::Note;
        item.author = Some(Uuid::new_v4());
        assert!(!hit.matches_material(&item));
        item.author = None;
        assert!(!hit.matches_material(&item));
    }
}
