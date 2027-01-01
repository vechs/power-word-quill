//! Virtualized transcript and read-only campaign data.
use super::*;
use std::collections::BTreeSet;

pub(super) fn row_summary(line: &quill_sync::Line, details: &str) -> String {
    [line.speaker.as_str(), &line.time, details, &line.text]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn heading(name: &str, time: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(colours().accent))
                .child(name.to_owned()),
        )
        .child(label(time.to_owned()).flex_none())
}

impl Reader {
    fn campaign_items(&self) -> impl Iterator<Item = (&String, &String)> {
        self.state.catalog.iter().flat_map(|c| {
            c.sessions
                .iter()
                .map(|s| (&s.campaign, &s.campaign_id))
                .chain(c.references.iter().map(|r| (&r.campaign, &r.campaign_id)))
        })
    }

    pub(super) fn campaign_name(&self) -> Option<&String> {
        let id = self.campaign.as_ref()?;
        self.campaign_items()
            .find_map(|(name, key)| (id == key).then_some(name))
    }

    pub(super) fn campaigns(&self, cx: &Context<Self>) -> Div {
        let items: BTreeSet<_> = self.campaign_items().collect();
        let controls = Controls::new(colours(), 1.);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(items.is_empty(), |p| {
                p.child(label(if self.state.catalog.is_some() {
                    "No sessions or references to display yet."
                } else {
                    "Waiting for a shared campaign…"
                }))
            })
            .children(items.into_iter().enumerate().map(|(index, (name, id))| {
                let key = id.clone();
                let selected = self.campaign.as_ref() == Some(id);
                let scope = self.state.account_id.clone();
                let desktop = self.state.desktop_id.clone();
                div()
                    .id((
                        if self.campaign_open {
                            "pick-campaign"
                        } else {
                            "campaign"
                        },
                        index,
                    ))
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .aria_selected(selected)
                    .min_h(px(metrics::TOUCH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .rounded_lg()
                    .bg(rgb(if selected {
                        colours().accent
                    } else {
                        colours().panel
                    }))
                    .text_color(rgb(if selected {
                        colours().paper
                    } else {
                        colours().text
                    }))
                    .child(controls.glyph(
                        Glyph::D20.path(),
                        20.,
                        if selected {
                            colours().paper
                        } else {
                            colours().die
                        },
                    ))
                    .child(div().flex_1().min_w_0().child(name.clone()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if s.state.account_id != scope
                            || s.state.desktop_id != desktop
                            || !s.campaign_items().any(|(_, id)| id == &key)
                            || s.knowledge_dirty()
                        {
                            return;
                        }
                        if s.campaign.as_ref() != Some(&key) {
                            if let Some(c) = &s.client {
                                c.close_session();
                                if s.remote {
                                    c.campaign_connection(&s.state.account_id, &key, None);
                                }
                            }
                            s.campaign = Some(key.clone());
                            s.reference = None;
                        }
                        s.goto(Page::Sessions);
                        cx.notify();
                    }))
            }))
    }

    pub(super) fn sessions(&self, cx: &Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_2();
        let Some(catalog) = &self.state.catalog else {
            return body
                .child(label("Waiting for a shared campaign…"))
                .child(Self::button(
                    "manage-sync",
                    self.connection().title(),
                    false,
                    cx,
                    |s| s.goto(s.connection()),
                ));
        };
        let selected = |s: &&Session| Some(&s.campaign_id) == self.campaign.as_ref();
        body.child(
            label(self.campaign_name().cloned().unwrap_or_default())
                .text_color(rgb(colours().accent)),
        )
        .when(!catalog.sessions.iter().any(|s| selected(&s)), |body| {
            body.child(label("No sessions to read yet."))
        })
        .children(
            catalog
                .sessions
                .iter()
                .filter(selected)
                .enumerate()
                .map(|(i, session)| {
                    let saved = self.state.cached.contains(&session.id);
                    let online = self.state.status == Status::Connected
                        && !self.state.campaign_paused(&session.campaign_id);
                    let id = session.id.clone();
                    let count = self.state.draft_count(&id);
                    let status = if self.opening.as_ref() == Some(&id) {
                        "Opening…"
                    } else if !online && !saved {
                        "Connect to download"
                    } else if session.live && online {
                        "●  Live transcript"
                    } else if saved {
                        "Saved offline"
                    } else {
                        "Open session"
                    };
                    let status = if count > 0 {
                        format!("{} · {} {}", status, tr("Offline corrections"), count)
                    } else {
                        status.to_owned()
                    };
                    div()
                        .id(("session", i))
                        .role(Role::Button)
                        .aria_label(format!("{}. {status}", session.name))
                        .child(
                            card()
                                .child(session.name.clone())
                                .child(label(status).text_color(rgb(if session.live && online {
                                    colours().encounter
                                } else {
                                    colours().muted
                                }))),
                        )
                        .when(online || saved, |button| {
                            button.on_click(cx.listener(move |reader, _, _, cx| {
                                if let Some(client) = &reader.client {
                                    if reader.state.session.as_ref() == Some(&id) {
                                        reader.goto(Page::Transcript);
                                    } else {
                                        client.open(&id);
                                        reader.opening = Some(id.clone());
                                    }
                                    cx.notify();
                                }
                            }))
                        })
                }),
        )
    }

    pub(super) fn references(&self, cx: &Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_2();
        let Some(catalog) = &self.state.catalog else {
            return body;
        };
        let refs = catalog
            .references
            .iter()
            .filter(|r| Some(&r.campaign_id) == self.campaign.as_ref());
        body.child(label("Article titles only"))
            .when(refs.clone().next().is_none(), |p| {
                p.child(label("No references in this campaign."))
            })
            .children(refs.enumerate().map(|(index, book)| {
                let expanded = self.reference == Some(index);
                div()
                    .id(("book", index))
                    .role(Role::Button)
                    .aria_label(book.name.clone())
                    .aria_expanded(expanded)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.reference = (!expanded).then_some(index);
                        cx.notify();
                    }))
                    .child(
                        card()
                            .child(heading(
                                &book.name,
                                if book.active { "Active" } else { "Inactive" },
                            ))
                            .child(label(format!(
                                "{} article titles  ·  {}",
                                book.articles.len(),
                                if expanded { "Hide" } else { "Show" }
                            )))
                            .when(expanded, |d| {
                                d.children(book.articles.iter().enumerate().map(|(ix, name)| {
                                    label(name.clone())
                                        .id(("article", ix))
                                        .role(Role::Label)
                                        .aria_label(name.clone())
                                        .border_t_1()
                                        .border_color(rgb(colours().border))
                                        .py_2()
                                }))
                            }),
                    )
            }))
    }

    fn open_note(&mut self, id: &str) {
        if matches!(self.page, Page::Highlights | Page::Transcript)
            && self.dialog.is_none()
            && !self.drawer
            && self
                .state
                .lines
                .iter()
                .any(|line| line.notes.iter().any(|note| note.id == id))
        {
            self.dialog = Some(Dialog::Colour(id.to_owned()));
        }
    }

    fn note(note: &Note, prefs: Preferences, owner: &gpui::Entity<Self>) -> Div {
        let number = note.colour;
        let color = prefs.colour(number);
        let p = colours();
        let tint = quill_design::transcript::tint(color, p.panel, p.text, false);
        let text = if prefs.vision != 0 && number != 0 {
            format!("[{number}]  {}", note.text)
        } else {
            note.text.clone()
        };
        div()
            .relative()
            .mt_1()
            .border_l_2()
            .border_color(rgb(color))
            .bg(rgb(quill_design::mix(p.panel, color, tint)))
            .p_2()
            .text_size(px(prefs.text_size() - 1.))
            .child(text)
            .child(Self::hold(note.id.clone(), owner.clone()))
    }

    pub(super) fn transcript_panel(&self, cx: &Context<Self>) -> Div {
        let entries = Arc::clone(&self.state.lines);
        let selected = self.selected.clone();
        let prefs = self.display();
        let owner = cx.entity();
        let live = self.session().is_some_and(|s| s.live) && self.state.status == Status::Connected;
        let loading = self.state.loading;
        let state = Arc::clone(&self.state);
        let queued = state
            .session
            .as_deref()
            .map_or(0, |id| state.draft_count(id));
        let session_name = self
            .session()
            .map_or_else(|| tr("Transcript").to_owned(), |s| s.name.clone());
        let control = |id, name, glyph: Glyph, activate: fn(&mut Self)| {
            Controls::new(colours(), 1.)
                .icon_button(id, tr(name), glyph.path())
                .min_h(px(metrics::TOUCH))
                .min_w(px(metrics::TOUCH))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(move |reader, _, _, cx| {
                    if reader.page == Page::Transcript && reader.session().is_some() {
                        activate(reader);
                        cx.notify();
                    }
                }))
        };
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .px_1()
            .py_2()
            .gap_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        title(session_name.clone())
                            .id("reading-session")
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label(session_name)
                            .truncate(),
                    )
                    .child(label(if loading {
                        "Updating…".to_owned()
                    } else if state.edits.is_some() {
                        format!("{} entries", entries.len())
                    } else if state.offline_speech() {
                        format!("{} entries · {}", entries.len(), tr("Offline"))
                    } else {
                        format!("{} entries  ·  {}", entries.len(), tr("Read only"))
                    })),
            )
            .child(control(
                "session-list",
                "Sessions",
                Glyph::ChevronDown,
                |r| r.goto(Page::Sessions),
            ))
            .child(control(
                "session-find",
                "Search transcript",
                Glyph::Search,
                |r| {
                    r.goto(Page::Review);
                    r.review.filters_open = true;
                    r.prompt_review();
                },
            ))
            .child(control(
                "session-review",
                "Review session",
                Glyph::Checklist,
                |r| r.goto(Page::Review),
            ))
            .when(
                self.remote && self.state.recorded_session().is_some(),
                |d| {
                    d.child(control(
                        "recordings",
                        "Audio",
                        Destination::Audio.icon(),
                        |_reader| {
                            #[cfg(target_os = "android")]
                            if let Some(id) = _reader.state.recorded_session() {
                                android::open_recordings(&_reader.state.account_id, id);
                            }
                        },
                    ))
                },
            )
            .when(live, |d| {
                d.child(Self::button("follow", tr("Live"), true, cx, |reader| {
                    reader.transcript.set_follow_mode(FollowMode::Tail);
                }))
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .when(queued > 0 && !loading, |d| {
                d.child(Self::button(
                    "queued-corrections",
                    format!("{} · {}", tr("Offline corrections"), queued),
                    false,
                    cx,
                    |s| {
                        if let Some((index, draft)) = s.state.next_speech_draft() {
                            s.review_speech(draft, index);
                        }
                    },
                ))
            })
            .when(entries.is_empty(), |body| {
                body.child(
                    label(if loading {
                        "Loading transcript…"
                    } else {
                        "No transcript entries available."
                    })
                    .px_3(),
                )
            })
            .child(
                list(self.transcript.clone(), move |index, _, _| {
                    let Some(line) = entries.get(index) else {
                        return div().into_any_element();
                    };
                    let tag = corrections::classification(&line.tag);
                    let details = [line.actor.as_deref().unwrap_or_default(), tag]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    let summary = row_summary(line, &details);
                    div()
                        .id(("speech", index))
                        .role(Role::Group)
                        .aria_label(summary)
                        .px_3()
                        .pb_2()
                        .child(
                            card()
                                .when(selected.as_ref() == Some(&line.id), |row| {
                                    row.border_color(rgb(colours().accent))
                                })
                                .child(heading(&line.speaker, &line.time).when(
                                    state.can_draft_speech(&line.id),
                                    |header| {
                                        header.child(Self::edit_pencil(index, &entries, &owner))
                                    },
                                ))
                                .when(state.has_draft(&line.id), |row| {
                                    row.child(
                                        label(tr("Private draft"))
                                            .text_color(rgb(colours().accent)),
                                    )
                                })
                                .when(!details.is_empty(), |row| row.child(label(details)))
                                .child(
                                    div()
                                        .text_size(px(prefs.text_size()))
                                        .child(line.text.clone()),
                                )
                                .children(line.notes.iter().enumerate().map(|(i, note)| {
                                    let id = note.id.clone();
                                    let colour = if note.colour == 0 {
                                        tr("Theme quill").into()
                                    } else {
                                        note.colour.to_string()
                                    };
                                    let view = owner.clone();
                                    Self::note(note, prefs, &owner)
                                        .id(("sticky", i))
                                        .role(Role::Button)
                                        .aria_label(format!(
                                            "{} {colour} · {}",
                                            tr("Sticky note colour"),
                                            note.text
                                        ))
                                        .min_h(px(48.))
                                        .on_click(move |_, _, cx| {
                                            view.update(cx, |reader, cx| {
                                                reader.open_note(&id);
                                                cx.notify();
                                            })
                                        })
                                })),
                        )
                        .into_any_element()
                })
                .w_full()
                .flex_1()
                .min_h_0(),
            )
    }

    fn jump(
        &self,
        index: usize,
        content: Div,
        description: &str,
        id: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id(("jump", id))
            .role(Role::Button)
            .aria_label(format!(
                "{} · {} · {description}",
                tr("Jump to transcript entry"),
                self.state.lines[index].time
            ))
            .on_click(cx.listener(move |reader, _, _, cx| {
                reader.reveal(index);
                cx.notify();
            }))
            .child(content)
    }

    pub(super) fn notebook(&self, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap_2();
        let mut actors = BTreeSet::new();
        let mut count = 0;
        if self.page == Page::Highlights {
            body = body.child(label(tr(
                "Tap to jump. Hold to choose a sticky note colour.",
            )));
        }
        for (index, line) in self.state.lines.iter().enumerate() {
            if self.page == Page::Actors {
                if let Some(actor) = &line.actor
                    && actors.insert(actor)
                {
                    let content = card()
                        .child(heading(actor, &line.time))
                        .child(label(line.speaker.clone()));
                    body = body.child(self.jump(index, content, actor, count, cx));
                    count += 1;
                }
            } else {
                for note in &line.notes {
                    let content = card()
                        .relative()
                        .child(heading(&line.speaker, &line.time))
                        .child(Self::note(note, self.display(), &cx.entity()))
                        .when(note.text != line.text, |d| {
                            d.child(label(line.text.clone()))
                        })
                        .child(Self::hold(note.id.clone(), cx.entity()));
                    body = body.child(self.jump(index, content, &note.text, count, cx));
                    count += 1;
                }
            }
        }
        body.when(count == 0, |d| {
            d.child(label("Nothing here in this session yet."))
        })
    }

    fn hold(id: String, view: gpui::Entity<Self>) -> impl IntoElement {
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hit, window, _| {
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.phase == TouchPhase::Started
                        && hit.is_hovered_at(event.start_position, window)
                    {
                        window.capture_long_press(&view);
                        window.prevent_default();
                        cx.stop_propagation();
                        view.update(cx, |reader, cx| {
                            reader.open_note(&id);
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spoken_description_includes_speaker_time_and_only_visible_metadata() {
        let line = quill_sync::Line {
            speaker: "Robin".into(),
            time: "09:12".into(),
            text: "Go now.".into(),
            ..Default::default()
        };
        assert_eq!(row_summary(&line, ""), "Robin · 09:12 · Go now.");
        assert_eq!(
            row_summary(&line, "Pilot · Narration"),
            "Robin · 09:12 · Pilot · Narration · Go now."
        );
    }
    #[test]
    fn stale_note_taps_cannot_replace_an_open_sheet_or_reopen_removed_notes() {
        let mut reader = Reader::new(Preferences::default());
        reader.page = Page::Transcript;
        Arc::make_mut(&mut reader.state).lines = Arc::new(vec![quill_sync::Line {
            notes: vec![Note {
                id: "active".into(),
                ..Default::default()
            }],
            ..Default::default()
        }]);
        reader.open_note("gone");
        assert!(reader.dialog.is_none());
        reader.dialog = Some(Dialog::Forget);
        reader.open_note("active");
        assert!(matches!(reader.dialog, Some(Dialog::Forget)));
        reader.dialog = None;
        reader.open_note("active");
        assert!(matches!(reader.dialog,Some(Dialog::Colour(id)) if id=="active"));
    }
}
