//! Attach a single, explicitly reviewed server line. Private dates, labels,
//! reference documents and highlight annotations never enter the request.
use super::*;
use std::collections::HashSet;

const CHANGED: &str = "The session changed. Review the latest edits.";

impl Reader {
    fn link_citation(&mut self, entry: &str, session: &str, line: &str) {
        if !self.knowledge.sharing
            || !self.visible_campaign()
            || !self.selected_entry().is_some_and(|e| {
                e.id == entry
                    && !e.shared
                    && e.sources
                        .iter()
                        .any(|src| src.session == session && src.line == line)
            })
        {
            return;
        }
        let k = &mut self.knowledge;
        k.citation = self.state.material_citation(session, line);
        k.notice = if k.citation.is_some() {
            String::new()
        } else {
            tr(CHANGED).into()
        };
    }

    pub(super) fn publication_sources(&self, entry: &Entry, cx: &Context<Self>) -> Option<Div> {
        if entry.shared {
            return None;
        }
        if let Some(source) = &self.knowledge.citation {
            let mut panel =
                card().child(label(tr("Source transcript")).text_color(rgb(colours().accent)));
            if let Some(line) = source.current(&self.state) {
                let session = self.session().map_or("", |s| s.name.as_str());
                panel = panel
                    .child(label(format!(
                        "{session} · v{} · {} · {}",
                        source.version(),
                        line.time,
                        line.speaker
                    )))
                    .child(gpui::text!(
                        id = "citation-content",
                        rules::preview_text(&line.text, 240)
                    ));
            } else {
                panel = panel.child(label(tr(CHANGED)));
            }
            return Some(panel.child(action(
                "remove-citation",
                tr("Remove source"),
                false,
                cx,
                |r| {
                    r.knowledge.citation = None;
                    r.knowledge.notice.clear();
                },
            )));
        }
        let open = self.session().filter(|s| !s.live && !self.state.loading)?;
        let mut seen = HashSet::new();
        let mut choices = Vec::new();
        // Highlights and dialogue may refer to the same source. Check
        // transcript identity only on selection, not per source each frame.
        for src in &entry.sources {
            if src.session != open.id || src.line.is_empty() || !seen.insert(&src.line) {
                continue;
            }
            let name = format!("{} · {}", tr("Link source"), src.label);
            let selected = entry.id.clone();
            let session = src.session.clone();
            let line = src.line.clone();
            choices.push(
                action(
                    ("link-citation", choices.len()),
                    name,
                    false,
                    cx,
                    move |r| {
                        r.link_citation(&selected, &session, &line);
                    },
                )
                .max_w_full(),
            );
        }
        (!choices.is_empty()).then(|| {
            stack()
                .child(label(tr("Source transcript")))
                .children(choices)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_private_entrys_own_link_to_the_current_session_can_be_staged() {
        let mut reader = Reader::new(Preferences::default());
        let workspace = Uuid::new_v4().to_string();
        let campaign = Uuid::new_v4().to_string();
        let session = format!("{campaign}/{}", Uuid::new_v4());
        let line = Uuid::new_v4().to_string();
        let mut entry = Entry::new("Notebook", "Unverified");
        entry.sources.push(Source {
            session: session.clone(),
            line: line.clone(),
            label: "Local excerpt".into(),
            ..Default::default()
        });
        reader.campaign = Some(campaign.clone());
        reader.remote = true;
        reader.state = Arc::new(ClientState {
            paired: true,
            status: Status::Connected,
            account_id: "demo".into(),
            session: Some(session.clone()),
            workspace: Some(quill_sync::Workspace {
                id: workspace.clone(),
                name: "Demo".into(),
                role: "player".into(),
                user_id: Uuid::new_v4().to_string(),
                display_name: None,
                username: String::new(),
            }),
            catalog: Some(quill_sync::Catalog {
                id: workspace,
                sessions: vec![Session {
                    id: session.clone(),
                    campaign_id: campaign.clone(),
                    revision: "4".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            lines: Arc::new(vec![quill_sync::Line {
                id: line.clone(),
                text: "Current".into(),
                ..Default::default()
            }]),
            shared: Arc::new(SharedMaterials {
                campaign,
                writable: true,
                ..Default::default()
            }),
            ..Default::default()
        });
        reader.knowledge.scope = reader.scope();
        reader.knowledge.entries.push(entry.clone());
        reader.knowledge.selected = Some(entry.id.clone());
        reader.link_citation(&entry.id, &session, &line);
        reader.knowledge.sharing = true;
        reader.link_citation(&entry.id, &session, "other");
        assert!(reader.knowledge.citation.is_none());
        reader.link_citation(&entry.id, &session, &line);
        assert_eq!(
            reader
                .knowledge
                .citation
                .as_ref()
                .and_then(|s| s.current(&reader.state))
                .expect("selected")
                .text,
            "Current"
        );
        Arc::make_mut(&mut reader.state).account_id = "other".into();
        assert!(
            reader
                .knowledge
                .citation
                .as_ref()
                .and_then(|s| s.current(&reader.state))
                .is_none()
        );
    }
}
