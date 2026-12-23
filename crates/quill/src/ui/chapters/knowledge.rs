//! Cross-session campaign evidence in the Chapters inspector.
use super::*;
use quill_core::chapters::knowledge::{self, Category, Fact, Status};
use std::collections::HashMap;

const KINDS: [(Category, &str); 7] = [
    (Category::Characters, "Characters"),
    (Category::Locations, "Locations"),
    (Category::Factions, "Factions"),
    (Category::Items, "Items"),
    (Category::Quests, "Quests"),
    (Category::Timeline, "Timeline"),
    (Category::Lore, "Lore"),
];
const STATES: [(Status, &str); 6] = [
    (Status::Unverified, "Unverified"),
    (Status::Statement, "Character statement"),
    (Status::Theory, "Player theory"),
    (Status::Confirmed, "Confirmed"),
    (Status::Contradiction, "Contradictory"),
    (Status::Dismissed, "Dismissed"),
];
const PAGE: usize = 12;

pub(super) struct Pane {
    pub(super) folder: PathBuf,
    token: Uuid,
    busy: bool,
    editor: Option<Editor>,
    search: Field,
    _change: Subscription,
    kind: Option<Category>,
    state: Option<Status>,
    hits: Vec<Hit>,
    matches: Vec<usize>,
    page: usize,
}

struct Hit {
    fact: Fact,
    index: usize,
    session_name: String,
    search: String,
}

struct Editor {
    previous: Option<Fact>,
    draft: Fact,
    subject: Field,
    detail: Field,
}

impl Editor {
    fn new(fact: Fact, create: bool, cx: &mut Context<Desktop>) -> Self {
        Self {
            subject: field(&fact.subject, cx),
            detail: field(&fact.detail, cx),
            previous: (!create).then(|| fact.clone()),
            draft: fact,
        }
    }
}

// Avoid serializing word alignment and speaker durations to check a citation.
fn evidence(row: &Line) -> Value {
    json!({"id":row.id, "time":row.time, "text":row.text, "actor":row.actor, "speaker":row.speaker,
        "tag":row.tag, "source":row.source})
}

impl Desktop {
    fn knowledge_pane(&self, cx: &mut Context<Self>) -> Option<Pane> {
        let search = field("", cx);
        let change = cx.subscribe(&search, |v, _, _: &TextChanged, cx| {
            if let Some(p) = &mut v.chapters.knowledge {
                p.filter(cx);
                cx.notify();
            }
        });
        Some(Pane {
            folder: self.library()?.folder,
            token: Uuid::new_v4(),
            busy: false,
            editor: None,
            search,
            _change: change,
            kind: None,
            state: None,
            hits: vec![],
            matches: vec![],
            page: 0,
        })
    }

    pub(super) fn open_knowledge(&mut self, cx: &mut Context<Self>) {
        self.chapters.knowledge = self.knowledge_pane(cx);
        self.knowledge_job(false, false, cx);
    }

    pub(super) fn cite_entry(&mut self, line: Uuid, cx: &mut Context<Self>) {
        let Some(mut p) = self.knowledge_pane(cx) else {
            return;
        };
        let Some(row) = self.line(line) else { return };
        let Some(fact) = Fact::draft(row.session, &evidence(row)) else {
            return;
        };
        p.editor = Some(Editor::new(fact, true, cx));
        self.chapters.knowledge = Some(p);
        self.dialog = None;
        self.assistant.open = false;
        self.inspector = Page::Chapters;
        cx.notify();
    }

    fn knowledge_job(&mut self, index: bool, save: bool, cx: &mut Context<Self>) {
        let (Some(library), Some(data), Some(p)) = (
            self.library(),
            &self.transcript,
            &mut self.chapters.knowledge,
        ) else {
            return;
        };
        if p.busy || library.folder != p.folder {
            return;
        }
        let edit = if save {
            let Some(editor) = &mut p.editor else { return };
            editor.draft.subject = editor.subject.read(cx).as_str().trim().to_owned();
            editor.draft.detail = editor.detail.read(cx).as_str().trim().to_owned();
            if editor.draft.subject.chars().count() > 160
                || editor.draft.detail.is_empty()
                || editor.draft.detail.chars().count() > 2000
            {
                self.error = Some(
                    tr("Enter a claim of up to 2,000 characters and a subject of up to 160.")
                        .into(),
                );
                cx.notify();
                return;
            }
            Some((editor.previous.clone(), editor.draft.clone()))
        } else {
            None
        };
        let sessions: Vec<_> = data
            .sessions
            .iter()
            .filter(|s| self.live.as_ref().is_none_or(|live| live.id != s.id) || !index)
            .map(|s| s.id)
            .collect();
        let folder = library.folder;
        p.busy = true;
        p.token = Uuid::new_v4();
        let token = p.token;
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            if let Some((old, draft)) = edit {
                knowledge::save(&folder, old.as_ref(), &draft).map_err(|e| e.to_string())?;
            }
            Ok::<_, String>(
                knowledge::collect(&folder, &sessions, index).map_err(|e| e.to_string()),
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                let library = v.library();
                let Some(p) = &mut v.chapters.knowledge else {
                    return;
                };
                if p.token != token {
                    return;
                }
                p.busy = false;
                let Some(data) = &v.transcript else { return };
                if library.is_none_or(|library| p.folder != library.folder) {
                    v.chapters.knowledge = None;
                    return;
                }
                match result {
                    Err(error) => v.error = Some(error),
                    Ok(Err(error)) => {
                        // A successful save must never be retried as an insertion
                        // if a different session fails to load afterwards.
                        p.editor = None;
                        v.error = Some(error);
                    }
                    Ok(Ok(facts)) => {
                        p.editor = None;
                        p.populate(data, facts, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn knowledge_source(&mut self, id: Uuid, session: Uuid, play: bool, cx: &mut Context<Self>) {
        if self
            .transcript
            .as_ref()
            .is_none_or(|t| t.binned.contains(&id))
            || self.line(id).is_none_or(|row| row.session != session)
        {
            return;
        }
        if self.session.is_some_and(|s| s != session) {
            self.session = Some(session);
            self.select_recording(cx);
            self.load_chapters(cx);
        }
        self.page = Page::Transcript;
        self.jump_to_entry(id, cx);
        if play {
            self.play_line(id, cx)
        }
    }
}

impl Pane {
    fn populate(&mut self, data: &Transcript, facts: Vec<Fact>, cx: &Context<Desktop>) {
        let positions: HashMap<_, _> = data
            .lines
            .iter()
            .enumerate()
            .map(|(i, row)| (row.id, i))
            .collect();
        let names: HashMap<_, _> = data.sessions.iter().map(|s| (s.id, s.label())).collect();
        self.hits = facts
            .into_iter()
            .filter_map(|fact| {
                let index = *positions.get(&fact.line)?;
                let row = &data.lines[index];
                if row.session != fact.session
                    || data.binned.contains(&row.id)
                    || !fact.current(&evidence(row))
                {
                    return None;
                }
                let session_name = names.get(&row.session)?.clone();
                let search = format!(
                    "{} {} {} {} {} {} {}",
                    fact.subject,
                    fact.detail,
                    row.speaker,
                    row.actor.as_deref().unwrap_or_default(),
                    session_name,
                    store::day(row.time),
                    row.text
                )
                .to_lowercase();
                Some(Hit {
                    fact,
                    index,
                    session_name,
                    search,
                })
            })
            .collect();
        self.filter(cx);
    }

    fn filter(&mut self, cx: &Context<Desktop>) {
        let query = self.search.read(cx).as_str().to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        self.page = 0;
        self.matches = self
            .hits
            .iter()
            .enumerate()
            .filter_map(|(i, hit)| {
                let f = &hit.fact;
                (self.kind.is_none_or(|kind| kind == f.category)
                    && self
                        .state
                        .map_or(f.status != Status::Dismissed, |s| s == f.status)
                    && terms.iter().all(|word| hit.search.contains(word)))
                .then_some(i)
            })
            .collect();
    }

    fn choices(&self, cx: &Context<Desktop>) -> Div {
        let editing = self.editor.is_some();
        let kind = self
            .editor
            .as_ref()
            .map_or(self.kind, |e| Some(e.draft.category));
        let status = self
            .editor
            .as_ref()
            .map_or(self.state, |e| Some(e.draft.status));
        let mut categories = div().flex().flex_wrap().gap_1();
        for (i, (value, name)) in KINDS.into_iter().enumerate() {
            categories = categories.child(
                choice(("knowledge-kind", i), name, kind == Some(value)).on_click(cx.listener(
                    move |v: &mut Desktop, _, _, cx| {
                        if let Some(p) = &mut v.chapters.knowledge {
                            if let Some(editor) = &mut p.editor {
                                editor.draft.category = value
                            } else {
                                p.kind = (p.kind != Some(value)).then_some(value);
                                p.filter(cx);
                            }
                            cx.notify();
                        }
                    },
                )),
            );
        }
        let mut states = div().flex().flex_wrap().gap_1();
        for (i, (value, name)) in STATES.into_iter().enumerate() {
            states = states.child(
                choice(("knowledge-state", i), name, status == Some(value)).on_click(cx.listener(
                    move |v: &mut Desktop, _, _, cx| {
                        if let Some(p) = &mut v.chapters.knowledge {
                            if let Some(editor) = &mut p.editor {
                                editor.draft.status = value
                            } else {
                                p.state = (p.state != Some(value)).then_some(value);
                                p.filter(cx);
                            }
                            cx.notify();
                        }
                    },
                )),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(editing, |d| d.child(label(tr("Category"))))
            .child(categories)
            .when(editing, |d| d.child(label(tr("Status"))))
            .child(states)
    }

    fn editor(&self, editor: &Editor, v: &Desktop, cx: &Context<Desktop>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(v.section_title(tr("Review claim")))
            .when_some(v.line(editor.draft.line), |d, line| {
                d.child(label(format!(
                    "{} · {} · {}",
                    store::day(line.time),
                    store::clock(line.time),
                    line.speaker
                )))
                .child(div().whitespace_normal().child(line.text.clone()))
            })
            .child(input(
                "claim-subject",
                &editor.subject,
                tr("Subject or aliases"),
            ))
            .child(
                card()
                    .p_2()
                    .child(field_view(&editor.detail, tr("Claim"), true, false)),
            )
            .child(self.choices(cx))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("cancel-claim", tr("Cancel")).on_click(cx.listener(
                        |v: &mut Desktop, _, _, cx| {
                            if let Some(p) = &mut v.chapters.knowledge {
                                if p.editor.as_ref().is_some_and(|e| e.previous.is_none()) {
                                    v.chapters.knowledge = None
                                } else {
                                    p.editor = None
                                }
                            }
                            cx.notify();
                        },
                    )))
                    .child(
                        button("save-claim", tr("Save"))
                            .text_color(color(ACCENT))
                            .on_click(cx.listener(|v: &mut Desktop, _, _, cx| {
                                v.knowledge_job(false, true, cx)
                            })),
                    ),
            )
    }

    pub(super) fn render(&self, v: &Desktop, cx: &Context<Desktop>) -> Div {
        if self.busy {
            return div().child(label(tr("Loading campaign knowledge…")));
        }
        if let Some(editor) = &self.editor {
            return self.editor(editor, v, cx);
        }
        let total = self.matches.len().div_ceil(PAGE).max(1);
        let panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        tool_button("return-chapters", "back.svg", tr("Back")).on_click(
                            cx.listener(|v: &mut Desktop, _, _, cx| {
                                v.chapters.knowledge = None;
                                v.load_chapters(cx);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .whitespace_normal()
                            .text_lg()
                            .child(tr("Campaign knowledge")),
                    )
                    .child(
                        tool_button("refresh-knowledge", "refresh.svg", tr("Refresh")).on_click(
                            cx.listener(|v: &mut Desktop, _, _, cx| {
                                v.knowledge_job(false, false, cx)
                            }),
                        ),
                    ),
            )
            .child(input(
                "knowledge-search",
                &self.search,
                tr("Search campaign knowledge"),
            ))
            .child(self.choices(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        button("index-knowledge", tr("Index past sessions")).on_click(cx.listener(
                            |v: &mut Desktop, _, _, cx| v.knowledge_job(true, false, cx),
                        )),
                    )
                    .child(label(format!("{} / {total}", self.page + 1)))
                    .when(self.page > 0, |d| {
                        d.child(
                            tool_button("previous-claims", "previous.svg", tr("Previous"))
                                .on_click(cx.listener(|v: &mut Desktop, _, _, cx| {
                                    if let Some(p) = &mut v.chapters.knowledge {
                                        p.page = p.page.saturating_sub(1);
                                        cx.notify()
                                    }
                                })),
                        )
                    })
                    .when(self.page + 1 < total, |d| {
                        d.child(tool_button("next-claims", "next.svg", tr("Next")).on_click(
                            cx.listener(|v: &mut Desktop, _, _, cx| {
                                if let Some(p) = &mut v.chapters.knowledge {
                                    p.page += 1;
                                    cx.notify()
                                }
                            }),
                        ))
                    }),
            );
        if self.matches.is_empty() {
            return panel.child(label(tr("No matching claims. Index past sessions or add a claim from a transcript bookmark.")).whitespace_normal());
        }
        panel.children(
            self.matches
                .iter()
                .skip(PAGE * self.page)
                .take(PAGE)
                .filter_map(|&i| {
                    let hit = &self.hits[i];
                    let fact = &hit.fact;
                    let data = v.transcript.as_ref()?;
                    let row = data.lines.get(hit.index)?;
                    let (id, session) = (fact.line, fact.session);
                    if row.id != id
                        || row.session != session
                        || data.binned.contains(&id)
                        || !fact.current(&evidence(row))
                    {
                        return None;
                    }
                    let name = label_for(KINDS, fact.category);
                    let state = label_for(STATES, fact.status);
                    let status = if fact.model {
                        format!("{state} · {}", tr("Local AI"))
                    } else {
                        state.to_string()
                    };
                    Some(
                        card()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        label(name)
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(color(TEXT)),
                                    )
                                    .child(label("·"))
                                    .child(label(status).flex_1().whitespace_normal().text_color(
                                        color(match fact.status {
                                            Status::Confirmed => ACCENT,
                                            Status::Contradiction => DANGER,
                                            _ => MUTED,
                                        }),
                                    ))
                                    .child(
                                        tool_button(
                                            ("review-claim", i),
                                            "edit.svg",
                                            tr("Review claim"),
                                        )
                                        .on_click(
                                            cx.listener(move |v: &mut Desktop, _, _, cx| {
                                                if let Some(p) = &mut v.chapters.knowledge
                                                    && let Some(h) = p.hits.get(i)
                                                {
                                                    p.editor = Some(Editor::new(
                                                        h.fact.clone(),
                                                        false,
                                                        cx,
                                                    ));
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                    ),
                            )
                            .when(!fact.subject.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_color(color(ACCENT))
                                        .whitespace_normal()
                                        .child(fact.subject.clone()),
                                )
                            })
                            .child(div().whitespace_normal().child(fact.detail.clone()))
                            .child(label(hit.session_name.clone()).whitespace_normal())
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        button(("claim-source", i), store::clock(row.time))
                                            .text_color(color(ACCENT))
                                            .aria_label(tr("Jump to transcript entry"))
                                            .on_click(cx.listener(
                                                move |v: &mut Desktop, _, _, cx| {
                                                    v.knowledge_source(id, session, false, cx)
                                                },
                                            )),
                                    )
                                    .child(
                                        tool_button(("play-claim", i), "play.svg", tr("Play"))
                                            .on_click(cx.listener(
                                                move |v: &mut Desktop, _, _, cx| {
                                                    v.knowledge_source(id, session, true, cx)
                                                },
                                            )),
                                    )
                                    .child(
                                        label(row.actor.as_ref().map_or_else(
                                            || row.speaker.clone(),
                                            |a| format!("{} · {a}", row.speaker),
                                        ))
                                        .flex_1()
                                        .whitespace_normal(),
                                    ),
                            ),
                    )
                }),
        )
    }
}

fn label_for<T: Copy + PartialEq, const N: usize>(
    pairs: [(T, &'static str); N],
    value: T,
) -> &'static str {
    pairs
        .into_iter()
        .find(|(v, _)| *v == value)
        .map_or("", |(_, name)| tr(name))
}

fn choice(id: (&'static str, usize), name: &'static str, active: bool) -> Stateful<Div> {
    button(id, tr(name))
        .aria_selected(active)
        .text_size(px(12.))
        .px_1()
        .when(active, |b| b.bg(color(BORDER)).text_color(color(ACCENT)))
}
