//! Session plans use the shared Notebook template and the authorised local reading set.
use super::*;
use quill_design::planning;

impl Entry {
    fn is_plan(&self) -> bool {
        self.category == "Notebook"
            && if self.shared {
                !self.handout_copy
                    && self
                        .server_tags
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case("prep"))
            } else {
                self.session_plan
            }
    }
}

impl Reader {
    pub(super) fn new_session_plan(&mut self) {
        self.new_entry("Notebook", STATUSES[0]);
        if let Some(draft) = &mut self.knowledge.draft {
            draft.title = tr("Next session").into();
            draft.text = planning::TEMPLATE.into();
            draft.session_plan = true;
        }
    }

    fn toggle_task(&mut self, id: &str, text: &str, row: usize) {
        if self.page != Page::Knowledge || !self.knowledge.preparing || self.knowledge_dirty() {
            return;
        }
        let mut items = self.knowledge.entries.clone();
        let Some(plan) = items
            .iter_mut()
            .find(|e| e.id == id && e.is_plan() && !e.shared && e.text == text)
        else {
            return;
        };
        if let Some(updated) = planning::toggle(text, row) {
            plan.text = updated;
            self.save_entries(items);
        }
    }

    pub(super) fn plans(&self, cx: &Context<Self>) -> Div {
        let mut body = stack().child(title(tr("Prepare")));
        let mut plans: Vec<_> = self
            .filtered()
            .into_iter()
            .filter(|e| e.is_plan())
            .collect();
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        plans.sort_by_key(|e| planning::schedule_order(&e.text, now));
        if plans.is_empty() {
            body = body.child(label(
                "Create a private plan or open a shared Notebook note tagged prep.",
            ));
        }
        body.children(plans.iter().enumerate().map(|(index, e)| {
            let id = e.id.clone();
            let tasks = planning::tasks(&e.text);
            let text: Arc<str> = Arc::from(e.text.as_str());
            let done = tasks.iter().filter(|task| task.checked).count();
            let summary = planning::readiness(&e.text, &tasks, tr);
            card()
                .child(journal::metadata(e))
                .child(title(e.title.clone()))
                .when_some(planning::schedule(&e.text), |v, (date, _)| {
                    v.child(label(date.to_owned()))
                })
                .child(label(format!("{done}/{} · {summary}", tasks.len())))
                .children(tasks.iter().take(6).enumerate().map(|(row, task)| {
                    let id = id.clone();
                    let text = Arc::clone(&text);
                    let colour = if task.checked {
                        colours().accent
                    } else {
                        colours().muted
                    };
                    div()
                        .id(("plan-task", index * 6 + row))
                        .when(!e.shared, |v| {
                            v.min_h(px(metrics::TOUCH))
                                .role(Role::CheckBox)
                                .aria_toggled(task.checked.into())
                                .aria_label(task.label.to_owned())
                                .on_click(cx.listener(move |reader, _, _, cx| {
                                    reader.toggle_task(&id, &text, row);
                                    cx.notify();
                                }))
                        })
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .size(px(16.))
                                .flex_none()
                                .rounded_sm()
                                .border_1()
                                .border_color(rgb(colour))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(task.checked, |v| {
                                    v.child(Controls::new(colours(), 1.).glyph(
                                        Glyph::Check.path(),
                                        12.,
                                        colour,
                                    ))
                                }),
                        )
                        .child(label(task.label.to_owned()).flex_1().min_w_0())
                }))
                .child(action(
                    ("open-plan", index),
                    tr("Open"),
                    false,
                    cx,
                    move |r| {
                        if r.knowledge
                            .entries
                            .iter()
                            .any(|entry| entry.id == id && entry.is_plan())
                        {
                            r.read_entry(id.clone());
                        }
                    },
                ))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_only_toggles_current_private_rows_and_returns_to_its_tab() {
        let dir = tempfile::tempdir().expect("test journal");
        let mut r = Reader::new(Preferences::default());
        r.journal_store =
            Some(quill_sync::JournalStore::open(dir.path(), &[7; 32]).expect("store"));
        r.goto(Page::Knowledge);
        r.knowledge.preparing = true;
        r.new_session_plan();
        let plan = r.knowledge.draft.take().expect("plan");
        let id = plan.id.clone();
        r.knowledge.entries.push(plan);
        r.toggle_task(&id, planning::TEMPLATE, 0);
        r.toggle_task(&id, planning::TEMPLATE, 0);
        let text = r.knowledge.entries[0].text.clone();
        assert!(planning::tasks(&text)[0].checked);
        r.library_tab(true);
        r.toggle_task(&id, &text, 0);
        assert_eq!(r.knowledge.entries[0].text, text);
        r.library_tab(false);
        assert!(r.knowledge.preparing);
        let entry = &mut r.knowledge.entries[0];
        entry.shared = true;
        entry.server_tags = vec!["prep".into()];
        r.toggle_task(&id, &text, 0);
        assert_eq!(r.knowledge.entries[0].text, text);
    }

    #[test]
    fn private_session_plan_is_explicit_and_handouts_are_never_plans() {
        let mut reader = Reader::new(Preferences::default());
        reader.new_session_plan();
        let draft = reader.knowledge.draft.as_ref().expect("new private plan");
        assert!(draft.is_plan());
        assert!(!draft.shared);
        assert_eq!(planning::tasks(&draft.text).len(), 3);
        let wire = serde_json::to_vec(draft).expect("serialize");
        assert!(
            serde_json::from_slice::<Entry>(&wire)
                .expect("read")
                .is_plan()
        );
        let mut published = Entry::server(
            &quill_sync::SharedMaterial {
                kind: "note".into(),
                tags: vec!["Prep".into()],
                ..Default::default()
            },
            "campaign",
        );
        assert!(published.is_plan());
        published.handout_copy = true;
        assert!(!published.is_plan());
    }
}
