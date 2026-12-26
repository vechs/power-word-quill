//! Local identifiers only. The desktop consumes these on explicit paste.
//! Nothing here registers an OS handler or grants permission to a resource.
use super::super::view::row;
use super::*;

const PREFIX: &str = "pwq://campaign/";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Anchor {
    Campaign,
    Session(Uuid),
    Entry(Uuid, Uuid),
    Audio(Uuid, Uuid, u64),
    Private(Uuid, bool),
    Revision(Uuid, Uuid),
    Comment(Uuid, bool, Uuid),
    Reference(Uuid, usize),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Link {
    campaign: Uuid,
    anchor: Anchor,
}

impl Link {
    fn encode(self) -> String {
        let base = format!("{PREFIX}{}", self.campaign);
        match self.anchor {
            Anchor::Campaign => base,
            Anchor::Session(session) => format!("{base}/session/{session}"),
            Anchor::Entry(session, id) => format!("{base}/session/{session}/entry/{id}"),
            Anchor::Audio(session, source, ms) => {
                format!("{base}/session/{session}/audio/{source}/{ms}")
            }
            Anchor::Reference(doc, index) => format!("{base}/reference/{doc}/section/{index}"),
            Anchor::Revision(id, revision) => format!("{base}/claim/{id}/revision/{revision}"),
            Anchor::Comment(id, knowledge, comment) => {
                format!(
                    "{base}/{}/{id}/comment/{comment}",
                    if knowledge { "claim" } else { "note" }
                )
            }
            Anchor::Private(id, knowledge) => {
                format!("{base}/{}/{id}", if knowledge { "claim" } else { "note" })
            }
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 200 {
            return None;
        }
        let parts = raw.strip_prefix(PREFIX)?.split('/').collect::<Vec<_>>();
        let id = |s: &str| Uuid::parse_str(s).ok().filter(|v| !v.is_nil());
        let (campaign, tail) = parts.split_first()?;
        let anchor = match tail {
            [] => Anchor::Campaign,
            ["session", s] => Anchor::Session(id(s)?),
            ["session", s, "entry", e] => Anchor::Entry(id(s)?, id(e)?),
            ["session", s, "audio", source, ms] => {
                Anchor::Audio(id(s)?, id(source)?, ms.parse().ok()?)
            }
            ["reference", doc, "section", index] => {
                Anchor::Reference(id(doc)?, index.parse().ok()?)
            }
            ["claim", e, "revision", r] => Anchor::Revision(id(e)?, id(r)?),
            ["claim", e, "comment", c] => Anchor::Comment(id(e)?, true, id(c)?),
            ["note", e, "comment", c] => Anchor::Comment(id(e)?, false, id(c)?),
            ["claim", e] => Anchor::Private(id(e)?, true),
            ["note", e] => Anchor::Private(id(e)?, false),
            _ => return None,
        };
        let link = Self {
            campaign: id(campaign)?,
            anchor,
        };
        (link.encode() == raw).then_some(link)
    }
}

pub(in crate::ui) struct PendingLink {
    request: Uuid,
    link: Link,
}

// An explicitly imported edition never reorders its sections in place.
// Vault refreshes do, so a vault document cannot support this address.
fn reference_anchor(library: &ReferenceLibrary, citation: &Citation) -> Option<Anchor> {
    let mut docs = library
        .documents
        .iter()
        .filter(|doc| doc.id == citation.document);
    let doc = docs.next()?;
    if doc.id.is_nil() || docs.next().is_some() || !(doc.replaceable() || doc.archived()) {
        return None;
    }
    doc.sections.get(citation.section)?;
    Some(Anchor::Reference(doc.id, citation.section))
}

fn private_anchor(items: &[Material], id: Uuid) -> Option<Anchor> {
    let mut copies = items.iter().filter(|m| m.key() == (false, id));
    let item = copies.next()?;
    (!id.is_nil() && copies.next().is_none())
        .then_some(Anchor::Private(id, item.kind == Kind::Knowledge))
}

fn resolve_entry(data: &Transcript, session: Uuid, id: Uuid) -> Option<Uuid> {
    if data.binned.contains(&id) {
        return None;
    }
    let mut matches = data.headers().filter(|h| {
        h.session == session
            && !data.binned.contains(&h.id)
            && (h.id == id || h.absorbed_ids.contains(&id))
    });
    let first = matches.next()?;
    matches.next().is_none().then_some(first.id)
}

// Resolve only audio reachable from a visible session. A text-only merge
// may still own access to an original track retained under SharedAudio.
fn recording_path(
    library: &Library,
    data: &Transcript,
    session: Uuid,
    source: Uuid,
) -> Option<PathBuf> {
    if !data.sessions.iter().any(|s| s.id == session) {
        return None;
    }
    if session == source {
        return Some(library.recording(session, false).ok()??.0);
    }
    let entry = data.headers().find(|h| {
        h.session == session && h.audio_session_id == Some(source) && !data.binned.contains(&h.id)
    })?;
    let mut lookup = library.audio_lookup(false);
    Some(lookup.locate_header(&entry).ok()??.0.to_owned())
}

impl Desktop {
    fn copy_anchor(&mut self, anchor: Anchor, cx: &mut Context<Self>) {
        if let Some(campaign) = self.active {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                Link { campaign, anchor }.encode(),
            ));
            self.inform(tr("Link copied"), cx);
        }
    }

    pub(in crate::ui) fn copy_answer_link(
        &mut self,
        session: Uuid,
        id: Uuid,
        cx: &mut Context<Self>,
    ) {
        self.copy_anchor(Anchor::Entry(session, id), cx);
    }

    pub(in crate::ui::library) fn copy_material_link(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.active == self.materials.campaign
            && !self.materials.failed
            && let Some(anchor) = private_anchor(&self.materials.book.items, id)
        {
            self.copy_anchor(anchor, cx);
        } else {
            self.inform(tr("Source unavailable"), cx);
        }
    }

    pub(in crate::ui::library) fn copy_revision_link(
        &mut self,
        id: Uuid,
        revision: Uuid,
        cx: &mut Context<Self>,
    ) {
        let m = &self.materials;
        if self.active == m.campaign
            && !m.failed
            && private_anchor(&m.book.items, id) == Some(Anchor::Private(id, true))
            && m.book.claim_position(id, revision).is_some()
        {
            self.copy_anchor(Anchor::Revision(id, revision), cx);
        } else {
            self.inform(tr("Source unavailable"), cx);
        }
    }

    pub(in crate::ui) fn visit_foundry_copy(
        &mut self,
        id: Uuid,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if let Some(campaign) = self.active
            && self.materials.campaign == Some(campaign)
            && self.materials.book.generation() == generation
            && let Some(anchor) = private_anchor(&self.materials.book.items, id)
            && self.follow_link(Link { campaign, anchor }, cx)
        {
            return;
        }
        self.inform(tr("Source unavailable"), cx);
    }

    pub(in crate::ui) fn reference_linkable(&self, citation: &Citation) -> bool {
        self.active.is_some() && reference_anchor(&self.references, citation).is_some()
    }

    pub(in crate::ui) fn copy_reference_link(
        &mut self,
        citation: &Citation,
        cx: &mut Context<Self>,
    ) {
        if let Some(anchor) = reference_anchor(&self.references, citation) {
            self.copy_anchor(anchor, cx);
        } else {
            self.inform(tr("Source unavailable"), cx);
        }
    }

    pub(in crate::ui::library) fn copy_comment_link(
        &mut self,
        key: Key,
        comment: Uuid,
        cx: &mut Context<Self>,
    ) {
        if self.active == self.materials.campaign
            && !self.materials.failed
            && !key.0
            && self.discussion_key(key) == Some(key)
            && self.materials.local_comment_page(key, comment).is_some()
            && let Some(Anchor::Private(id, knowledge)) =
                private_anchor(&self.materials.book.items, key.1)
        {
            self.copy_anchor(Anchor::Comment(id, knowledge, comment), cx);
        } else {
            self.inform(tr("Source unavailable"), cx);
        }
    }

    pub(super) fn copy_result_link(&mut self, hit: Hit, cx: &mut Context<Self>) {
        match self.result_source(hit) {
            Some(Source::Line { session, id, .. }) => {
                self.copy_anchor(Anchor::Entry(session, id), cx)
            }
            Some(Source::Material {
                key,
                comment: Some((id, _)),
                ..
            }) => self.copy_comment_link(key, id, cx),
            Some(Source::Reference(citation)) => self.copy_reference_link(&citation, cx),
            Some(Source::Material {
                key: (false, id),
                comment: None,
                ..
            }) => self.copy_material_link(id, cx),
            _ => self.inform(tr("Source unavailable"), cx),
        }
    }

    fn current_audio_link(&self) -> Option<Anchor> {
        let playback = self.playback.as_ref()?;
        let library = self.library()?;
        let data = self.transcript.as_ref()?;
        let session = playback.session;
        if self.live.as_ref().is_some_and(|l| l.id == session) {
            return None;
        }
        let mut sources = BTreeSet::new();
        let source = std::iter::once(session)
            .chain(
                data.headers()
                    .filter(|h| h.session == session && !data.binned.contains(&h.id))
                    .filter_map(|h| h.audio_session_id),
            )
            .find(|&id| {
                sources.insert(id)
                    && recording_path(&library, data, session, id).as_ref() == Some(&playback.path)
            })?;
        Some(Anchor::Audio(
            session,
            source,
            (playback.waypoint() * 1000.).round() as u64,
        ))
    }

    pub(super) fn campaign_links(&self, cx: &Context<Self>) -> Div {
        row()
            .child(
                button("copy-campaign-link", tr("Copy campaign link"))
                    .on_click(cx.listener(|app, _, _, cx| app.copy_anchor(Anchor::Campaign, cx))),
            )
            .when_some(self.session, |d, id| {
                d.child(
                    button("copy-session-link", tr("Copy session link")).on_click(cx.listener(
                        move |app, _, _, cx| {
                            if app.session == Some(id) {
                                app.copy_anchor(Anchor::Session(id), cx);
                            }
                        },
                    )),
                )
            })
            .when(self.playback.is_some(), |d| {
                d.child(
                    button("copy-audio-link", tr("Copy audio link")).on_click(cx.listener(
                        |app, _, _, cx| {
                            if let Some(anchor) = app.current_audio_link() {
                                app.copy_anchor(anchor, cx);
                            } else {
                                app.inform(tr("Source unavailable"), cx);
                            }
                        },
                    )),
                )
            })
            .child(
                button("open-local-link", tr("Open copied link")).on_click(cx.listener(
                    |app, _, _, cx| {
                        let raw = cx
                            .read_from_clipboard()
                            .and_then(|v| v.text())
                            .unwrap_or_default();
                        app.open_local_link(raw.trim(), cx);
                    },
                )),
            )
    }

    pub(super) fn open_local_link(&mut self, raw: &str, cx: &mut Context<Self>) {
        let Some(link) = Link::parse(raw)
            .filter(|v| self.campaigns.iter().filter(|c| c.id == v.campaign).count() == 1)
        else {
            self.inform(tr("Source unavailable"), cx);
            return;
        };
        if self.materials.edit.is_some() || self.materials.share.is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
            cx.notify();
            return;
        }
        if self.active != Some(link.campaign) {
            if self.live.is_some() || self.merging || self.emptying_bin || self.importing_zip {
                self.inform(tr("Source unavailable"), cx);
                return;
            }
            self.select_campaign(link.campaign, cx);
        }
        if self.active == Some(link.campaign)
            && let Some(request) = self.archive_load
        {
            self.nav.pending_link = Some(PendingLink { request, link });
            return;
        }
        if !self.follow_link(link, cx) {
            self.inform(tr("Source unavailable"), cx);
        }
    }

    pub(in crate::ui) fn finish_local_link(&mut self, request: Uuid, cx: &mut Context<Self>) {
        if let Some(pending) = self
            .nav
            .pending_link
            .take()
            .filter(|p| p.request == request && Some(p.link.campaign) == self.active)
            && !self.follow_link(pending.link, cx)
        {
            self.inform(tr("Source unavailable"), cx);
        }
    }

    fn follow_link(&mut self, link: Link, cx: &mut Context<Self>) -> bool {
        if self.active != Some(link.campaign)
            || self.materials.edit.is_some()
            || self.materials.share.is_some()
        {
            return false;
        }
        if let Anchor::Reference(document, section) = link.anchor {
            let target = Citation { document, section };
            if reference_anchor(&self.references, &target) != Some(link.anchor)
                || !self.prepare_local_book(cx)
            {
                return false;
            }
            self.open_knowledge(cx);
            self.knowledge_references();
            return self.show_reference(&target, cx);
        }
        if let Anchor::Revision(id, revision) = link.anchor {
            if !self.prepare_local_book(cx)
                || private_anchor(&self.materials.book.items, id) != Some(Anchor::Private(id, true))
                || self.materials.book.claim_position(id, revision).is_none()
            {
                return false;
            }
            self.knowledge_read((false, id), cx);
            self.materials.journal.linked = Some((id, revision));
            self.open_knowledge(cx);
            return true;
        }
        if let Anchor::Private(id, knowledge) | Anchor::Comment(id, knowledge, _) = link.anchor {
            let key = (false, id);
            if !self.prepare_local_book(cx)
                || private_anchor(&self.materials.book.items, id)
                    != Some(Anchor::Private(id, knowledge))
            {
                return false;
            }
            let comment = if let Anchor::Comment(_, _, comment) = link.anchor {
                // Never follow a server twin of the private discussion.
                if self.discussion_key(key) != Some(key) {
                    return false;
                }
                let Some(page) = self.materials.local_comment_page(key, comment) else {
                    return false;
                };
                Some((page, comment))
            } else {
                None
            };
            if knowledge {
                self.materials.journal.sources = comment.is_none();
                self.knowledge_read(key, cx);
                self.open_knowledge(cx);
            } else {
                self.materials.filters[0] = Filter::default();
                self.select_material(0, key, cx);
                self.open_notebook(cx);
            }
            if let Some((page, comment)) = comment {
                self.show_discussion(key, page, cx);
                self.materials.discussion.highlight = Some(comment);
            }
            return true;
        }
        let Some(data) = &self.transcript else {
            return false;
        };
        let mut recording = None;
        let selected = match link.anchor {
            Anchor::Campaign => None,
            Anchor::Session(session) if data.sessions.iter().any(|s| s.id == session) => {
                Some(session)
            }
            Anchor::Entry(session, id) => {
                let Some(target) = resolve_entry(data, session, id) else {
                    return false;
                };
                if self.line(target).is_none_or(|line| line.session != session) {
                    return false;
                }
                self.jump_to_entry(target, cx);
                return true;
            }
            Anchor::Audio(session, source, ms) => {
                if self
                    .live
                    .as_ref()
                    .is_some_and(|l| l.id == session || l.id == source)
                {
                    return false;
                }
                let Some(path) = self
                    .library()
                    .and_then(|lib| recording_path(&lib, data, session, source))
                else {
                    return false;
                };
                recording = Some((session, path, ms));
                Some(session)
            }
            _ => return false,
        };
        self.remember_source(cx);
        self.go_to(Workspace::Sessions, cx);
        self.page = Page::Transcript;
        self.set_search("", cx);
        self.session = selected;
        self.select_recording(cx);
        self.follow_live = false;
        if self.inspector == Page::Curate {
            self.load_chapters(cx);
        }
        if let Some((session, path, ms)) = recording {
            self.set_recording(session, path, cx);
            let at = ms as f64 / 1000.;
            if self.playback.as_ref().is_none_or(|p| p.duration < at) {
                return false;
            }
            self.seek_recording(at);
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(session: Uuid, id: Uuid) -> Transcript {
        let line: Line = serde_json::from_value(json!({
            "id":id, "session":session, "sessionStart":0., "time":42., "speaker":"Robin", "source":"Discord", "text":"The last ferry"
        })).expect("synthetic entry");
        Transcript {
            pages: None,
            lines: vec![line],
            revisions: Default::default(),
            binned: Default::default(),
            highlights: Vec::new(),
            sessions: vec![store::Session {
                id: session,
                start: 0.,
                latest: 42.,
                merged_name: None,
                custom_name: None,
                read_only: false,
            }],
        }
    }

    #[test]
    fn only_canonical_internal_ids_and_offsets_round_trip() {
        let campaign = Uuid::new_v4();
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        for anchor in [
            Anchor::Campaign,
            Anchor::Session(session),
            Anchor::Entry(session, id),
            Anchor::Audio(session, id, 14560),
            Anchor::Private(id, true),
            Anchor::Revision(id, session),
            Anchor::Private(id, false),
            Anchor::Comment(id, false, session),
            Anchor::Comment(id, true, session),
            Anchor::Reference(id, 0),
            Anchor::Reference(id, 47),
        ] {
            let link = Link { campaign, anchor };
            let encoded = link.encode();
            assert_eq!(Link::parse(&encoded), Some(link));
            for suffix in ["?token=x", "#page", "/../", "%2F", "/"] {
                assert!(Link::parse(&format!("{encoded}{suffix}")).is_none());
            }
        }
        assert!(
            Link::parse(&format!(
                "{PREFIX}{campaign}/session/{session}/audio/{id}/-1"
            ))
            .is_none()
        );
        assert!(Link::parse("https://example.invalid").is_none());
        assert!(Link::parse("file:///tmp/test").is_none());
        assert!(Link::parse(&format!("{PREFIX}{}", Uuid::nil())).is_none());
    }

    #[test]
    fn manual_links_pin_sections_across_editions_and_fail_closed_on_duplicates() -> StorageResult<()>
    {
        use quill_core::references::Document;
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("Guide.md");
        std::fs::write(&file, "# Ferries\nOld timetable.\n# Docks\nOld landing.")?;
        let old = Document::import(&file, None)?;
        let citation = Citation {
            document: old.id,
            section: 1,
        };
        let first = ReferenceLibrary::append(folder.path(), vec![old.clone()])?;
        let anchor = reference_anchor(&first, &citation).expect("manual section");
        assert!(
            reference_anchor(
                &first,
                &Citation {
                    section: usize::MAX,
                    ..citation
                }
            )
            .is_none()
        );
        std::fs::write(&file, "# Docks\nNew landing.")?;
        let new = Document::import(&file, None)?;
        let latest = ReferenceLibrary::replace(folder.path(), old.id, new)?;
        assert_eq!(reference_anchor(&latest, &citation), Some(anchor));
        let (original, section) = latest.get(&citation).expect("old edition");
        assert!(original.archived());
        assert!(section.body.contains("Old landing"));
        let duplicate = ReferenceLibrary::new(vec![old.clone(), old]);
        assert!(reference_anchor(&duplicate, &citation).is_none());
        assert!(reference_anchor(&ReferenceLibrary::default(), &citation).is_none());
        let campaign = Uuid::new_v4();
        for index in ["", "-1", "00", "01", "+3", "1.0", "18446744073709551616"] {
            assert!(
                Link::parse(&format!(
                    "{PREFIX}{campaign}/reference/{}/section/{index}",
                    citation.document
                ))
                .is_none()
            );
        }
        Ok(())
    }

    #[test]
    fn refreshed_vault_sections_cannot_be_linked_by_position() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("campaign");
        std::fs::create_dir_all(&folder)?;
        let vault = root.path().join("Vault");
        std::fs::create_dir_all(vault.join(".obsidian"))?;
        quill_core::obsidian::initialize(&vault)?;
        let refs = vault.join("Power Word Quill/References");
        std::fs::create_dir_all(&refs)?;
        std::fs::write(refs.join("Guide.md"), "# Docks\nLanding.")?;
        let scan = quill_core::vault_refs::Inventory::scan(Some(&vault))?;
        assert!(scan.sync(&folder, |_| Ok(vec![]))?.is_empty());
        let refs = ReferenceLibrary::load(&folder)?;
        let doc = refs.documents.first().expect("synthetic vault document");
        let citation = Citation {
            document: doc.id,
            section: 0,
        };
        assert!(refs.get(&citation).is_some());
        assert!(reference_anchor(&refs, &citation).is_none());
        Ok(())
    }

    #[test]
    fn a_private_link_requires_one_private_copy_even_with_a_server_twin() {
        let note = Material::new(Kind::Knowledge, "Guide".into(), "Ferry".into());
        let id = note.id;
        let mut server = note.clone();
        server.author = Some(Uuid::new_v4());
        let mut items = vec![server];
        assert!(private_anchor(&items, id).is_none());
        items.push(note.clone());
        assert_eq!(private_anchor(&items, id), Some(Anchor::Private(id, true)));
        items.push(note);
        assert!(private_anchor(&items, id).is_none());
    }

    #[test]
    fn anchors_follow_edits_and_absorbed_ids_without_redirecting_to_hidden_rows() {
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        let original = Uuid::new_v4();
        let mut data = sample(session, id);
        data.lines[0].text = "Revised".into();
        data.lines[0].absorbed_ids.push(original);
        assert_eq!(resolve_entry(&data, session, id), Some(id));
        assert_eq!(resolve_entry(&data, session, original), Some(id));
        assert!(resolve_entry(&data, Uuid::new_v4(), id).is_none());
        data.binned.insert(id);
        assert!(resolve_entry(&data, session, original).is_none());
        assert!(resolve_entry(&data, session, id).is_none());
    }

    #[test]
    fn audio_links_cannot_select_other_recordings_or_a_binned_only_source() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().to_owned(),
        };
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        let source = Uuid::new_v4();
        let mut data = sample(session, id);
        let package = library.package(source)?;
        let path = package.join("recording.wav");
        std::fs::write(&path, b"synthetic")?;
        std::fs::write(package.join("recording-start.json"), b"0")?;
        assert!(recording_path(&library, &data, session, source).is_none());
        data.lines[0].audio_session_id = Some(source);
        data.lines[0].recording_offset = Some(1.25);
        assert_eq!(recording_path(&library, &data, session, source), Some(path));
        data.binned.insert(id);
        assert!(recording_path(&library, &data, session, source).is_none());
        assert!(recording_path(&library, &data, source, source).is_none());
        Ok(())
    }
}
