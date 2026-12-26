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
    topics: Vec<String>,
}

impl Record {
    fn new(source: Source, workspace: &'static str, title: &str, text: &str) -> Self {
        Self {
            source,
            workspace,
            title: title.into(),
            body: text.into(),
            topics: Vec::new(),
        }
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
                version: item.version,
                comment: None,
            },
            workspace,
            &item.title,
            &item.text,
        );
        record.topics.clone_from(&item.tags);
        if item.kind == Kind::Knowledge {
            record.topics.push(item.category.clone());
        }
        record
    }

    fn label(&self) -> &'static str {
        match self.workspace {
            "sessions" => tr("Sessions"),
            "notebook" => tr("Notebook"),
            "knowledge" => tr("Knowledge"),
            "references" => tr("References"),
            "comments" => tr("Discussion"),
            _ => tr("Foundry VTT"),
        }
    }
}

#[derive(Default)]
struct Results {
    hits: Vec<Record>,
    counts: BTreeMap<&'static str, usize>,
    limited: bool,
    transcript_error: bool,
}

impl Results {
    fn add(&mut self, mut record: Record) {
        let count = self.counts.entry(record.workspace).or_default();
        if *count >= LIMIT {
            self.limited = true;
            return;
        }
        *count += 1;
        record.body = record.body.chars().take(200).collect();
        record.topics.clear();
        self.hits.push(record);
    }
}

pub(in crate::ui) struct CampaignSearch {
    campaign: Uuid,
    open: bool,
    field: Field,
    applied: String,
    saved: Vec<String>,
    show_saved: bool,
    scroll: gpui::ScrollHandle,
    request: Option<Uuid>,
    generation: u64,
    server: Option<remote::Target>,
    results: Results,
}

impl Desktop {
    fn search_target(&self) -> Option<remote::Target> {
        let target = remote::Target::open(self)?;
        self.materials
            .remote
            .as_ref()
            .filter(|r| r.target.same(&target) && r.data.is_some() && r.next > Instant::now())
            .map(|_| target)
    }

    fn campaign_records(&self, campaign: Uuid, connected: bool) -> Vec<Record> {
        let mut records = Vec::new();
        let book = &self.materials;
        for item in book.all().filter(|item| item.author.is_none() || connected) {
            let key = item.key();
            let source = |comment| Source::Material {
                key,
                version: item.version,
                comment,
            };
            records.push(Record::material(item));
            if self.discussion_key(key) == Some(key) {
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
        self.world.search_documents(campaign, |key, name, text| {
            records.push(Record::new(Source::Foundry(key), "foundry", name, text));
        });
        records
    }

    fn run_campaign_search(&mut self, cx: &mut Context<Self>) {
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
        let server = self.search_target();
        let records = self.campaign_records(campaign, server.is_some());
        let refs = self.references.clone();
        let scan = query.uses_flags().then(|| self.review_scan(None)).flatten();
        let lists = self
            .current_campaign()
            .zip(self.cast.as_ref())
            .filter(|_| query.uses_lists())
            .map(|(campaign, cast)| search::Lists::new(campaign, cast));
        let snapshot = self
            .transcript
            .as_ref()
            .filter(|t| {
                t.pages.is_some() || self.live.is_some() || t.count() <= store::pages::PAGE_SIZE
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
        state.generation = self.materials.book.generation();
        state.server = server;
        state.show_saved = false;
        state.results = Results::default();
        state.scroll = gpui::ScrollHandle::new();
        let job = self.runtime.spawn_blocking(move || {
            let mut results = Results::default();
            for record in records {
                if query.matches_document(
                    record.workspace,
                    &record.title,
                    &record.body,
                    &record.topics,
                ) {
                    results.add(record);
                }
            }
            for doc in refs.documents.iter().filter(|d| d.active && !d.archived()) {
                for (section, s) in doc.sections.iter().enumerate() {
                    let title = format!("{} · {}", doc.title, s.heading);
                    if query.matches_document("references", &title, &s.body, &[]) {
                        results.add(Record::new(
                            Source::Reference(Citation {
                                document: doc.id,
                                section,
                            }),
                            "references",
                            &title,
                            &s.body,
                        ));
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
                    query,
                    &data,
                    &refs,
                    lists,
                    findings,
                    &library.folder,
                    LIMIT + 1,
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
                    results.add(Record::new(source, "sessions", &title, &line.text));
                }
                Ok(())
            };
            results.transcript_error = lines().is_err();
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
        if self.active != Some(state.campaign) {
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
                                && line.text.starts_with(&record.body)
                        }))
            }),
            Source::Material {
                key,
                version,
                comment,
            } => {
                let scope = if key.0 {
                    state
                        .server
                        .as_ref()
                        .zip(self.search_target())
                        .is_some_and(|(a, b)| a.same(&b))
                } else {
                    state.generation == self.materials.book.generation()
                };
                scope
                    && self
                        .materials
                        .find(*key)
                        .is_some_and(|item| item.version == *version)
                    && comment.is_none_or(|(id, after)| {
                        self.discussion_key(*key) == Some(*key)
                            && self
                                .materials
                                .visible_comments(*key)
                                .any(|(other, start, _)| other == id && after == start)
                    })
            }
            Source::Reference(citation) => self.references.get(citation).is_some_and(|(d, s)| {
                d.active
                    && !d.archived()
                    && record.title == format!("{} · {}", d.title, s.heading)
                    && s.body.starts_with(&record.body)
            }),
            Source::Foundry(key) => self.world.permits_result(state.campaign, key),
        }
    }

    fn open_result(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .campaign_search
            .as_ref()
            .and_then(|s| {
                s.results
                    .hits
                    .get(index)
                    .filter(|hit| self.visible_result(s, hit))
            })
            .map(|hit| hit.source.clone());
        let Some(target) = selected else {
            self.inform(tr("Source unavailable"), cx);
            return;
        };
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
    fn material_search_includes_tags_but_never_private_fields_or_secrets() {
        let mut item = Material::new(Kind::Knowledge, "Beacon".into(), "Last ferry".into());
        item.profile.fields = "secret".into();
        item.tags.push("dock".into());
        item.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "secret".into(),
            revealed: true,
        });
        let r = Record::material(&item);
        let finds = |query| {
            Query::compile(query).expect("query").matches_document(
                r.workspace,
                &r.title,
                &r.body,
                &r.topics,
            )
        };
        assert!(finds("topic:dock workspace:knowledge title:beac"));
        assert!(!finds("secret"));
        assert!(!finds("workspace:notebook"));
        let mut results = Results::default();
        for _ in 0..=LIMIT {
            results.add(Record::material(&item));
        }
        assert_eq!(results.hits.len(), LIMIT);
        assert!(results.limited);
    }
}
