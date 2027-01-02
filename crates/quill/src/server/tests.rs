use super::*;

#[test]
fn reordered_jsonb_keys_are_not_user_edits() -> StorageResult<()> {
    let id = Uuid::new_v4();
    let mark = Uuid::new_v4();
    let a = json!({"id":id,"notes":[{"id":mark,"text":"Hello","colour":4}]});
    let b = json!({"notes":[{"colour":4,"text":"Hello","id":mark}],"id":id});
    assert!(review::rows(&[a])? == review::rows(&[b])?);
    Ok(())
}

#[test]
fn native_requests_and_credentials_stay_under_the_selected_prefix() {
    let api = Api::new(
        "https://example.org/games/pwq/",
        "1".repeat(64),
        Arc::default(),
    )
    .expect("valid server");
    assert_eq!(
        api.request("workspaces").expect("request"),
        "https://example.org/games/pwq/api/v1/workspaces"
    );
    assert_ne!(credential(&api.url), credential("https://example.org"));
    assert_ne!(
        credential(&api.url),
        credential("https://example.org/games/other")
    );
}

#[test]
fn only_a_clean_server_base_can_receive_the_token() {
    assert!(
        Api::new(
            "https://quill.example.org",
            "clipboard".into(),
            Arc::default()
        )
        .is_none()
    );
    assert_eq!(
        origin("https://quill.example.org/").as_deref(),
        Some("https://quill.example.org")
    );
    assert_eq!(
        origin("http://127.0.0.1:56000").as_deref(),
        Some("http://127.0.0.1:56000")
    );
    for bad in [
        "http://192.168.0.20",
        "http://public.example.org",
        "https://user@pwq.invalid",
        "https://example.org/api/..",
        "https://example.org/?token=1",
        "https://example.org/#x",
        "file:///tmp",
    ] {
        assert!(origin(bad).is_none());
    }
}

#[test]
fn splice_never_counts_a_row_twice() -> StorageResult<()> {
    let a = json!({"id":Uuid::new_v4(),"text":"one"});
    let b = json!({"id":Uuid::new_v4(),"text":"two"});
    let c = json!({"id":Uuid::new_v4(),"text":"three"});
    let base = review::rows(&[a.clone(), b.clone()])?;
    assert_eq!(splice(&base, &base), (2, 0));
    assert_eq!(splice(&base, &review::rows(&[a.clone(), c, b])?), (1, 1));
    assert_eq!(splice(&base, &review::rows(&[a])?), (1, 0));
    Ok(())
}

pub(super) struct Fixture {
    dir: tempfile::TempDir,
    campaign: Uuid,
    session: Uuid,
    library: store::Library,
    source: Arc<dyn quill_sync::Library>,
    line: store::Line,
}

impl Fixture {
    pub(super) fn new() -> StorageResult<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let campaign = campaigns::create(root, "Ferry", "Demo")?;
        let library = store::Library {
            folder: root.join(campaign.name).join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let source = sync_archive::library(root.to_owned(), Arc::new(Mutex::new(None)));
        let line: store::Line = serde_json::from_value(json!({
            "id":Uuid::new_v4(),"session":session,"sessionStart":100.,"time":102.5,
            "speaker":"Taylor","actor":"Guide","text":"A river","tag":"ic","source":"Discord",
            "recordingOffset":1.25,"durationMs":3200
        }))?;
        let path = library.package(session)?;
        store::write(&path.join("recording-start.json"), &100.)?;
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&line, 0.)?;
        feed.publish_due(store::now())?;
        library.add_highlight(&line, 2..7)?;
        Ok(Self {
            dir,
            campaign: campaign.id,
            session,
            library,
            source,
            line,
        })
    }
    fn snapshot(&self) -> StorageResult<review::Snapshot> {
        let session = self.source.catalog()?.sessions.remove(0);
        review::Snapshot::read(&self.library, self.session, &session)
    }
}

#[test]
fn revision_queries_accept_full_legacy_catalogues_without_crossing_campaigns() -> StorageResult<()>
{
    let cid = Uuid::new_v4().to_string();
    let id = format!("{cid}/{}", Uuid::new_v4());
    let entry = json!({"campaign_id":cid,"id":id,"revision":"9"});
    let compact: Revisions = serde_json::from_value(json!({"sessions":[entry]}))?;
    let mut old = entry.clone();
    old["name"] = json!("Ship");
    let legacy: Revisions = serde_json::from_value(json!({"name":"Workspace","references":[],
        "sessions":[old,{"campaign_id":Uuid::new_v4(),"id":"another","revision":"12"}]}))?;
    assert_eq!(compact.versions(&cid)?, legacy.versions(&cid)?);
    assert_eq!(compact.versions(&cid)?[id.as_str()], 9);
    for bad in [
        json!([entry, entry]),
        json!([{ "id":id,"campaign_id":cid,"revision":"0" }]),
        json!([{ "id":"mismatched","campaign_id":cid,"revision":"1" }]),
    ] {
        let revisions: Revisions = serde_json::from_value(json!({"sessions":bad}))?;
        assert!(revisions.versions(&cid).is_err());
    }
    Ok(())
}

#[test]
fn server_publication_skips_unrelated_archives_but_local_sync_checks_all() -> StorageResult<()> {
    let f = Fixture::new()?;
    let source =
        sync_archive::scoped_library(f.dir.path().to_owned(), Arc::default(), Some(f.campaign));
    let other = campaigns::create(f.dir.path(), "Elsewhere", "Demo")?;
    let folder = f.dir.path().join(&other.name).join(".callnotes");
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("References.json"), b"unreadable")?;
    assert!(f.source.catalog().is_err());
    let catalog = source.catalog()?;
    assert_eq!(catalog.sessions.len(), 1);
    assert_eq!(catalog.sessions[0].campaign_id, f.campaign.to_string());
    assert!(
        source
            .transcript(&format!("{}/{}", other.id, f.session))
            .is_err()
    );
    std::fs::write(f.library.folder.join("References.json"), b"unreadable")?;
    assert!(source.catalog().is_err());
    Ok(())
}

#[test]
fn remote_patches_use_stable_ids_and_identify_simultaneous_field_edits() -> StorageResult<()> {
    let f = Fixture::new()?;
    let snap = f.snapshot()?;
    let baseline = review::rows(&snap.lines)?;
    let mut lines = snap.lines;
    assert_eq!(lines[0]["recording_offset_ms"], 1250);
    assert_eq!(lines[0]["start_ms"], 2500);
    assert_eq!(lines[0]["utc_ms"], 978_307_302_500_i64);
    assert_eq!(lines[0]["notes"][0]["start"], 2);
    assert_eq!(lines[0]["notes"][0]["end"], 7);
    assert!(
        !lines[0]
            .as_object()
            .expect("object")
            .contains_key("originalText")
    );
    lines[0]["tag"] = json!("rules");
    lines[0]["speaker"] = json!("River");
    f.library
        .correct(&f.line, json!({"speaker":"Sam","actor":"Scout"}))?;
    let remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines,
    };
    let proposal = Review::new(f.snapshot()?, &remote, &baseline)?;
    assert_eq!(proposal.changes.len(), 2);
    assert!(
        proposal
            .changes
            .iter()
            .any(|c| c.field_label() == "Speaker" && c.conflict)
    );
    assert!(
        proposal
            .changes
            .iter()
            .any(|c| c.field_label() == "Classification" && !c.conflict)
    );
    Ok(())
}

pub(super) fn test_engine(f: &Fixture) -> StorageResult<Engine> {
    let url = "http://127.0.0.1:8877";
    let workspace =
        serde_json::from_value(json!({"id":Uuid::new_v4(),"name":"Test","role":"owner"}))?;
    Ok(Engine {
        profile: Profile {
            url: url.to_owned(),
            workspace,
            root: f.dir.path().to_owned(),
            campaign: f.campaign,
            recordings: false,
            scope: Scope::default(),
        },
        api: Api::new(url, "ef".repeat(32), Arc::default()).ok_or_else(invalid)?,
        source: Arc::clone(&f.source),
        live: Arc::default(),
        heads: BTreeMap::new(),
        verified_account: false,
        metadata_checked: None,
        metadata_denials: Default::default(),
        transient: HashMap::new(),
        dir: f.dir.path().to_owned(),
        workspace: "demo".into(),
    })
}

#[test]
fn reconcile_per_field_waits_for_explicit_conflicts_and_preserves_local_choices()
-> StorageResult<()> {
    let f = Fixture::new()?;
    let mut engine = test_engine(&f)?;
    let mut lines = f.snapshot()?.lines;
    let base = review::rows(&lines)?;
    lines[0]["speaker"] = json!("North");
    lines[0]["actor"] = json!("Sailor");
    lines[0]["tag"] = json!("rules");
    f.library
        .correct(&f.line, json!({"speaker":"South","actor":"Captain"}))?;
    let remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines,
    };
    let mut review = Review::new(f.snapshot()?, &remote, &base)?;
    assert_eq!(review.changes.len(), 3);
    assert!(!review.ready());
    review.select(0, false);
    assert!(review.resolve(&mut engine, &f.library).is_err());
    assert!(engine.heads.is_empty());
    assert_eq!(f.snapshot()?.lines[0]["tag"], "ic");
    review.select(1, true);
    assert!(review.ready());
    review.resolve(&mut engine, &f.library)?;
    let result = f.snapshot()?;
    assert_eq!(result.lines[0]["speaker"], "South");
    assert_eq!(result.lines[0]["actor"], "Sailor");
    assert_eq!(result.lines[0]["tag"], "rules");
    assert_eq!(engine.heads[&f.session].version, 2);
    Ok(())
}

#[test]
fn reconcile_structural_changes_never_import_identity_or_recording_offsets() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut engine = test_engine(&f)?;
    let mut lines = f.snapshot()?.lines;
    let base = review::rows(&lines)?;
    lines[0]["recording_offset_ms"] = json!(9999);
    lines[0]["tag"] = json!("rules");
    lines.push(json!({"id":Uuid::new_v4()}));
    let remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines,
    };
    let mut review = Review::new(f.snapshot()?, &remote, &base)?;
    assert!(review.structural);
    assert_eq!(
        (review.added, review.removed, review.changed_structure),
        (1, 0, 1)
    );
    review.select(0, true);
    assert!(!review.ready());
    review.keep_structure = true;
    review.resolve(&mut engine, &f.library)?;
    let result = f.snapshot()?;
    assert_eq!(result.lines.len(), 1);
    assert_eq!(result.lines[0]["recording_offset_ms"], 1250);
    assert_eq!(result.lines[0]["tag"], "rules");
    Ok(())
}

#[test]
fn reordered_entries_compare_shared_positions_without_counting_insertions() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut second = f.line.clone();
    second.id = Uuid::new_v4();
    second.time += 2.;
    second.text = "The ferry".into();
    Feed::open(&f.library, f.session)?.speech(&second, 0.)?;
    let original = f.snapshot()?.lines;
    let baseline = review::rows(&original)?;
    let mut remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines: original.clone(),
    };
    remote
        .lines
        .insert(0, json!({"id":Uuid::new_v4(),"text":"New fragment"}));
    let insertion = Review::new(f.snapshot()?, &remote, &baseline)?;
    assert!(insertion.structural);
    assert_eq!(insertion.reordered, 0);
    assert_eq!(insertion.differences.len(), 1);
    assert!(insertion.differences[0].1.contains("New fragment"));
    remote.lines.remove(0);
    remote.lines.swap(0, 1);
    let reorder = Review::new(f.snapshot()?, &remote, &baseline)?;
    assert_eq!(
        (reorder.reordered, reorder.added, reorder.removed),
        (2, 0, 0)
    );
    assert!(reorder.structural && !reorder.ready());
    assert_eq!(reorder.differences.len(), 2);
    assert!(reorder.differences[0].0.starts_with("#2 "));
    assert!(reorder.differences[0].1.starts_with("#1 "));
    assert!(reorder.differences[0].0.contains("The ferry"));
    // After both sides reach the same order there is nothing to replace.
    let swapped = review::rows(&remote.lines)?;
    remote.lines = original;
    let aligned = Review::new(f.snapshot()?, &remote, &swapped)?;
    assert!(!aligned.structural);
    assert!(aligned.ready());
    Ok(())
}

#[test]
fn separate_highlights_on_one_line_merge_without_replacing_siblings() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut engine = test_engine(&f)?;
    f.library.add_highlight(&f.line, 0..1)?;
    let mut lines = f.snapshot()?.lines;
    let base = review::rows(&lines)?;
    let first = serde_json::from_value(lines[0]["notes"][0]["id"].clone())?;
    f.library.colour_highlight(f.session, first, Some(4))?;
    lines[0]["notes"][1]["text"] = json!("Server annotation");
    let mut remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines,
    };
    let mut review = Review::new(f.snapshot()?, &remote, &base)?;
    assert_eq!(review.changes.len(), 1);
    assert!(review.ready());
    review.resolve(&mut engine, &f.library)?;
    let merged = f.snapshot()?.lines;
    assert_eq!(merged[0]["notes"][0]["colour"], 5);
    assert_eq!(merged[0]["notes"][1]["text"], "Server annotation");

    let base = review::rows(&remote.lines)?;
    remote.lines[0]["notes"]
        .as_array_mut()
        .expect("notes")
        .clear();
    remote.version += 1;
    let mut review = Review::new(f.snapshot()?, &remote, &base)?;
    assert_eq!(review.changes.len(), 2);
    let conflict = review
        .changes
        .iter()
        .position(|c| c.conflict)
        .expect("edited locally and removed on server");
    assert!(!review.ready());
    review.select(conflict, false);
    assert!(review.ready());
    review.resolve(&mut engine, &f.library)?;
    let remaining = f.snapshot()?.lines;
    assert_eq!(remaining[0]["notes"].as_array().expect("notes").len(), 1);
    assert_eq!(remaining[0]["notes"][0]["id"], json!(first));
    assert_eq!(remaining[0]["notes"][0]["colour"], 5);
    Ok(())
}

#[test]
fn legacy_review_baselines_require_a_choice_for_ambiguous_highlights() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut lines = f.snapshot()?.lines;
    let mut legacy = serde_json::to_value(review::rows(&lines)?)?;
    legacy[0].as_object_mut().expect("baseline").remove("notes");
    let base: Vec<review::Row> = serde_json::from_value(legacy)?;
    lines[0]["notes"][0]["text"] = json!("Shared clue");
    let remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines,
    };
    let review = Review::new(f.snapshot()?, &remote, &base)?;
    assert_eq!(review.changes.len(), 1);
    assert!(!review.ready());
    Ok(())
}

#[test]
fn simultaneous_text_and_note_edits_anchor_to_the_server_quote() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut engine = test_engine(&f)?;
    let mut lines = f.snapshot()?.lines;
    let base = review::rows(&lines)?;
    lines[0]["notes"][0]["text"] = json!("Check this");
    f.library
        .correct(&f.line, json!({"text":"Another river"}))?;
    let remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines,
    };
    let mut review = Review::new(f.snapshot()?, &remote, &base)?;
    assert!(!review.ready());
    review.select(0, true);
    review.resolve(&mut engine, &f.library)?;
    let result = f.snapshot()?;
    assert_eq!(result.lines[0]["notes"][0]["start"], 8);
    assert_eq!(result.lines[0]["notes"][0]["text"], "Check this");
    Ok(())
}

#[test]
fn hidden_marks_are_opt_in_even_after_server_edits() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mark = f.library.load(false)?.highlights.remove(0).1;
    assert!(f.library.add_local_highlight(&f.line, 2..7).is_err());
    f.library
        .note_highlight(f.session, &mark, "", "GM only", true)?;
    f.library.add_local_highlight(&f.line, 0..1)?;
    let read = || f.library.load(false);
    let data = read()?;
    assert!(data.highlights.iter().all(|(_, h)| h.local_only));
    assert!(f.library.add_highlight(&f.line, 2..7).is_err());
    assert_eq!(f.snapshot()?.lines[0]["notes"], json!([]));
    let markdown = store::markdown("Session", &[&f.line], &data.highlights, &Default::default());
    assert!(markdown.contains("A river"));
    assert!(!markdown.contains("Highlights") && !markdown.contains("GM only"));
    let mut marks = data
        .highlights
        .iter()
        .map(|(_, h)| h.clone())
        .collect::<Vec<_>>();
    let incoming = |id| json!([{"id":id, "colour":2, "text":"Shared"}]);
    let mut quotes = review::QuoteBudget::default();
    assert!(
        review::merge_notes(
            &mut marks,
            f.line.id,
            &incoming(mark.id),
            &f.line.text,
            &mut quotes
        )
        .is_err()
    );
    review::merge_notes(
        &mut marks,
        f.line.id,
        &incoming(Uuid::new_v4()),
        &f.line.text,
        &mut quotes,
    )?;
    assert_eq!(marks.iter().filter(|h| h.local_only).count(), 2);
    review::merge_notes(&mut marks, f.line.id, &json!([]), &f.line.text, &mut quotes)?;
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].shared_note.as_deref(), Some("GM only"));
    f.library
        .note_highlight(f.session, &marks[0], "", "Cleared for sharing", false)?;
    let notes = f.snapshot()?.lines.remove(0)["notes"].clone();
    assert_eq!(notes.as_array().expect("notes").len(), 1);
    assert_eq!(notes[0]["text"], "Cleared for sharing");
    Ok(())
}

#[test]
fn server_highlights_cannot_overwrite_or_republish_private_annotations() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut engine = test_engine(&f)?;
    let mark = f.library.load(false)?.highlights.remove(0).1;
    f.library
        .note_highlight(f.session, &mark, "private detail", "public clue", false)?;
    let mut lines = f.snapshot()?.lines;
    assert!(!serde_json::to_string(&lines)?.contains("private detail"));
    assert_eq!(lines[0]["notes"][0]["text"], "public clue");
    let base = review::rows(&lines)?;
    lines[0]["notes"][0]["text"] = json!("new clue");
    let mut remote = Remote {
        version: 2,
        campaign_id: f.campaign,
        id: f.session,
        lines,
    };
    Review::new(f.snapshot()?, &remote, &base)?.resolve(&mut engine, &f.library)?;
    let saved = f.library.load(false)?.highlights.remove(0).1;
    assert_eq!(saved.note.as_deref(), Some("private detail"));
    assert_eq!(saved.shared_note.as_deref(), Some("new clue"));
    let base = review::rows(&remote.lines)?;
    remote.version += 1;
    remote.lines[0]["notes"] = json!([]);
    Review::new(f.snapshot()?, &remote, &base)?.resolve(&mut engine, &f.library)?;
    assert_eq!(f.snapshot()?.lines[0]["notes"], json!([]));
    let retained = f.library.load(false)?.highlights.remove(0).1;
    assert!(retained.local_only);
    assert_eq!(retained.note.as_deref(), Some("private detail"));
    assert!(retained.shared_note.is_none());
    f.library.note_highlight(
        f.session,
        &retained,
        "private detail",
        "explicitly shared",
        false,
    )?;
    assert_eq!(
        f.snapshot()?.lines[0]["notes"][0]["text"],
        "explicitly shared"
    );
    Ok(())
}

#[test]
#[ignore = "needs a disposable local PWQ Server workspace and PWQ_TEST_TOKEN_FILE"]
fn hosted_sync_roundtrip() -> StorageResult<()> {
    assert!(std::env::var_os("CALL_NOTES_PREVIEW_HOME").is_some());
    let f = Fixture::new()?;
    let url = std::env::var("PWQ_TEST_URL")?;
    let token = std::fs::read_to_string(std::env::var("PWQ_TEST_TOKEN_FILE")?)?;
    let workspace_id = Uuid::parse_str(&std::env::var("PWQ_TEST_WORKSPACE")?)?;
    assert!(url.starts_with("http://127.0.0.1:"));
    let connect = || Api::new(&url, token.trim().into(), Arc::default()).ok_or_else(invalid);
    let api = connect()?;
    let workspace = api
        .workspaces()?
        .into_iter()
        .find(|w| w.id == workspace_id)
        .ok_or_else(invalid)?;
    let profile = Profile {
        url: url.clone(),
        workspace,
        root: f.dir.path().to_owned(),
        campaign: f.campaign,
        recordings: true,
        scope: Scope::default(),
    };
    let mut switched = profile.clone();
    switched.workspace.user_id = Some(Uuid::new_v4());
    assert_ne!(profile.directory()?, switched.directory()?);
    let mut wrong_account = Engine::new(switched, api.clone())?;
    assert!(matches!(
        wrong_account.cycle(None, true)?,
        Update::AccountMismatch
    ));
    let mut engine = Engine::new(profile.clone(), api)?;
    let path = format!("{}/sessions/{}/{}", engine.workspace, f.campaign, f.session);
    engine.profile.scope.sessions = Some(Default::default());
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    engine.profile.scope.sessions = None;
    assert!(matches!(engine.cycle(None, true)?, Update::Uploaded));
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    // Exercise the actual desktop projection, including a restart, a
    // conditional fetch, a competing writer and a stale review.
    let mut linked = profile.clone();
    linked.scope.metadata = true;
    linked.scope.views = true;
    linked.scope.searches = true;
    quill_core::search::set_saved(&f.library.folder, "actor:(Leaf Ash)", true)?;
    let mut publisher = Engine::new(linked.clone(), connect()?)?;
    assert!(matches!(publisher.cycle(None, true)?, Update::Idle));
    let route = format!("{}/campaigns/{}/sync", engine.workspace, f.campaign);
    let index: Value = engine.api.get(&route)?;
    for key in [
        "actors",
        "roster",
        "chapters",
        "references",
        "views",
        "searches",
    ] {
        assert_eq!(index["resources"][key], "1");
    }
    let mut restarted = Engine::new(linked.clone(), connect()?)?;
    assert!(matches!(restarted.cycle(None, true)?, Update::Idle));
    // A second device adds a search while this device is offline. Review
    // the union before saving. Opaque desktop expressions remain intact.
    let search_route = format!("{route}/searches");
    let changed = json!({"account":linked.workspace.user_id,"operation":Uuid::new_v4(),"base":1,
        "body":{"actor:(Leaf Ash)":true,"tag:ic":true}});
    assert_eq!(engine.api.put(&search_route, &changed)?, 2);
    quill_core::search::set_saved(&f.library.folder, "source:speaker", true)?;
    restarted.metadata_checked = None;
    assert!(matches!(
        restarted.cycle(None, true)?,
        Update::MetadataReview
    ));
    let key = linked
        .checkpoints()?
        .into_iter()
        .find(|c| c.kind == "searches")
        .and_then(|c| c.review)
        .ok_or_else(invalid)?;
    let item = linked.metadata_comparison(Some(key))?.ok_or_else(invalid)?;
    assert_eq!(item.kind, "searches");
    item.apply(&linked, metadata::Choice::Merge, &mut Settings::default())?;
    restarted.metadata_checked = None;
    assert!(matches!(restarted.cycle(None, true)?, Update::Idle));
    let saved: Value = engine.api.get(&search_route)?;
    assert_eq!(
        saved["body"],
        json!({"actor:(Leaf Ash)":true,"tag:ic":true,"source:speaker":true})
    );
    let send = |base, name| {
        engine.api.put(
            &format!("{route}/roster"),
            &json!({
                "account":linked.workspace.user_id,"operation":Uuid::new_v4(),"base":base,
                "body":{"members":[name],"gm":null,"defaults":{}}
            }),
        )
    };
    assert_eq!(send(1, "Robin")?, 2);
    restarted.metadata_checked = None;
    assert!(matches!(
        restarted.cycle(None, true)?,
        Update::MetadataReview
    ));
    let comparison = linked.metadata_comparison(None)?.ok_or_else(invalid)?;
    assert!(comparison.verify(&linked, &engine.api).is_ok());
    assert_eq!(send(2, "Sam")?, 3);
    assert!(comparison.verify(&linked, &engine.api).is_err());
    restarted.metadata_checked = None;
    assert!(matches!(
        restarted.cycle(None, true)?,
        Update::MetadataReview
    ));
    assert!(
        comparison
            .apply(&linked, metadata::Choice::Desktop, &mut Settings::default())
            .is_err()
    );
    let comparison = linked.metadata_comparison(None)?.ok_or_else(invalid)?;
    assert!(comparison.verify(&linked, &engine.api).is_ok());
    comparison.apply(&linked, metadata::Choice::Desktop, &mut Settings::default())?;
    restarted.metadata_checked = None;
    assert!(matches!(restarted.cycle(None, true)?, Update::Idle));
    let index: Value = engine.api.get(&route)?;
    assert_eq!(index["resources"]["roster"], "4");
    let first = engine.api.get::<Remote>(&path)?;
    assert_eq!(first.version, 1);
    assert_eq!(first.lines.len(), 1);
    f.library.add_local_highlight(&f.line, 2..5)?;
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    let mark = f
        .library
        .load(false)?
        .highlights
        .into_iter()
        .find(|(_, h)| h.local_only)
        .expect("private mark")
        .1;
    f.library
        .note_highlight(f.session, &mark, "Private note", "Unpublished", true)?;
    drop(engine);
    let mut engine = Engine::new(profile.clone(), connect()?)?;
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    let unchanged = engine.api.get::<Remote>(&path)?;
    assert_eq!(unchanged.version, first.version);
    assert_eq!(unchanged.lines, first.lines);
    let destination = tempfile::tempdir()?;
    let stale_plan = engine.api.recovery_options(workspace_id)?.remove(0);
    let mut second = f.line.clone();
    second.id = Uuid::new_v4();
    second.time += 4.;
    second.text = "Cross it.".into();
    Feed::open(&f.library, f.session)?.speech(&second, 0.)?;
    let event: store::Line = serde_json::from_value(json!({
        "id":Uuid::new_v4(),"session":f.session,"sessionStart":100.,"time":108.,
        "speaker":"Taylor","actor":"Guide","text":"Check","tag":"unclassified","source":"Foundry",
        "recordingOffset":7.5, "foundry":{
            "id":"synthetic-relay-identifier","kind":"check","user":"Taylor","token":"Guide",
            "text":"Check","total":43,"d20":13,"dieStyle":{"body":123456},
            "dice":{"keep":"highest","faces":[{"sides":20,"value":13,"state":"kept"},
                {"sides":20,"value":6,"state":"dropped"}]}
        }
    }))?;
    Feed::open(&f.library, f.session)?.speech(&event, 0.)?;
    drop(engine);
    let mut engine = Engine::new(profile, connect()?)?;
    assert!(matches!(engine.cycle(None, true)?, Update::Uploaded));
    let second = engine.api.get::<Remote>(&path)?;
    assert_eq!(second.version, 2);
    assert_eq!(second.lines.len(), 3);
    assert_eq!(second.lines[2]["event_details"]["total"], 43);
    assert!(
        !second.lines[2]
            .to_string()
            .contains("synthetic-relay-identifier")
    );
    let earlier = Review::new(f.snapshot()?, &second, &[])?;
    assert!(matches!(
        earlier.recheck(&engine)(),
        Verification::Current(_)
    ));
    let mut notes = second.lines[0]["notes"].clone();
    notes[0]["text"] = json!("Look here");
    notes[0]["colour"] = json!(9);
    let body = json!({"base":2,"operation_id":Uuid::new_v4(),
        "changes":[{"id":f.line.id,"speaker":"Alex","tag":"rules","notes":notes}]});
    let response = engine
        .api
        .agent
        .post(engine.api.request(&format!("{path}/edit"))?)
        .header("Authorization", engine.api.bearer()?)
        .header("Content-Type", "application/json")
        .send(serde_json::to_vec(&body)?)?;
    assert_eq!(Api::decode::<Committed>(response)?.version, 3);
    assert!(matches!(earlier.recheck(&engine)(), Verification::Changed));
    let Update::Review(mut stale) = engine.cycle(None, true)? else {
        panic!("expected edit")
    };
    f.library.correct(&f.line, json!({"actor":"Scout"}))?;
    f.library
        .add_coloured_highlight(&f.line, 0..1, Some(2), Some("Private clue"))?;
    let Verification::Current(check) = stale.recheck(&engine)() else {
        panic!("expected current server copy")
    };
    assert!(stale.apply(check, &mut engine, &f.library).is_err());
    let Update::Review(mut proposal) = engine.cycle(None, true)? else {
        panic!("expected fresh edit")
    };
    // Even a successful check must not cross a login generation or a
    // different comparison of the same session.
    let confirmed = |review: &Review, engine: &Engine| {
        let Verification::Current(check) = review.recheck(engine)() else {
            panic!("expected current server copy")
        };
        check
    };
    let other = Review::new(f.snapshot()?, &engine.api.get(&path)?, &[])?;
    assert!(
        proposal
            .apply(confirmed(&other, &engine), &mut engine, &f.library)
            .is_err()
    );
    let prior_login = confirmed(&proposal, &engine);
    engine.api = connect()?;
    assert!(
        proposal
            .apply(prior_login, &mut engine, &f.library)
            .is_err()
    );
    proposal.apply(confirmed(&proposal, &engine), &mut engine, &f.library)?;
    let local = f.snapshot()?;
    assert_eq!(local.lines[0]["actor"], "Scout");
    assert_eq!(local.lines[0]["speaker"], "Alex");
    assert_eq!(local.lines[0]["tag"], "rules");
    assert_eq!(local.lines[0]["notes"][0]["text"], "Look here");
    assert!(matches!(engine.cycle(None, true)?, Update::Uploaded));
    let merged = engine.api.get::<Remote>(&path)?;
    assert_eq!(merged.version, 4);
    assert_eq!(merged.lines[0]["actor"], "Scout");
    assert_eq!(merged.lines[0]["speaker"], "Alex");
    assert_eq!(merged.lines[0]["notes"][0]["text"], "Look here");
    assert_eq!(merged.lines[0]["notes"][1]["colour"], 3);
    let published = serde_json::to_string(&merged.lines)?;
    for private in [
        "Private clue",
        "Private note",
        "Unpublished",
        &mark.id.to_string(),
    ] {
        assert!(!published.contains(private));
    }
    assert!(
        f.library
            .load(false)?
            .highlights
            .iter()
            .any(|(_, h)| h.id == mark.id && h.local_only)
    );
    let track = f
        .library
        .package(f.session)?
        .join("recording.microphone.wav");
    // An old session can have just a mixed track. A source exclusion
    // must not cause the mixed file to be published as a fallback.
    let legacy = track.with_file_name("recording.wav");
    std::fs::write(&legacy, b"private legacy mix")?;
    let excluded = Scope {
        selected_recordings: Some([f.session].into_iter().collect()),
        omit_microphone: true,
        omit_mixed: true,
        ..Scope::default()
    };
    engine.profile.apply_choices(&excluded, true);
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    assert!(
        engine
            .api
            .get::<Vec<Value>>(&format!("{path}/audio"))?
            .is_empty()
    );
    std::fs::remove_file(&legacy)?;
    let mut sample = vec![0x15u8; 4 * 1024 * 1024 + 32];
    sample[..44].copy_from_slice(&quill_core::recording::wav_header(4194336 - 44));
    sample[4 * 1024 * 1024..].fill(0x39);
    std::fs::write(&track, &sample)?;
    let speaker = track.with_file_name("recording.discord.wav");
    std::fs::write(&speaker, b"excluded recording")?;
    let mut policy = Scope {
        selected_recordings: Some(Default::default()),
        omit_speaker: true,
        ..Scope::default()
    };
    engine.profile.apply_choices(&policy, true);
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    assert!(
        engine
            .api
            .get::<Vec<Value>>(&format!("{path}/audio"))?
            .is_empty()
    );
    policy.selected_recordings = Some([f.session].into_iter().collect());
    engine.profile.apply_choices(&policy, true);
    engine.profile.scope.omit_microphone = true;
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    engine.profile.scope.omit_microphone = false;
    for offset in [4194304, 4194336] {
        if offset == 4194336 {
            // Deselecting stops the next chunk and keeps the transcript live.
            engine.profile.scope.selected_recordings = Some(Default::default());
            assert!(matches!(engine.cycle(None, true)?, Update::Idle));
            assert!(
                engine
                    .api
                    .get::<Vec<Value>>(&format!("{path}/audio"))?
                    .is_empty()
            );
            assert_eq!(engine.api.get::<Remote>(&path)?.version, 4);
            engine.profile.apply_choices(&policy, true);
        }
        assert!(
            matches!(engine.cycle(None, true)?, Update::Audio("microphone", sent, 4194336) if sent == offset)
        );
    }
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    let tracks: Vec<Value> = engine.api.get(&format!("{path}/audio"))?;
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0]["size"], 4 * 1024 * 1024 + 32);
    let uploaded = engine
        .api
        .agent
        .get(engine.api.request(&format!("{path}/audio/microphone"))?)
        .header("Authorization", engine.api.bearer()?)
        .call()?
        .body_mut()
        .with_config()
        .limit(5 * 1024 * 1024)
        .read_to_vec()?;
    assert!(uploaded == sample);
    std::fs::remove_file(&speaker)?;
    assert!(
        stale_plan
            .stage(&engine.api, destination.path(), false)
            .is_err()
    );
    assert!(campaigns::load(destination.path())?.is_empty());
    let plan = engine.api.recovery_options(workspace_id)?.remove(0);
    let cancelled = recovery::Progress::default();
    cancelled.cancel();
    assert!(
        plan.stage_with_progress(&engine.api, destination.path(), true, &cancelled)
            .is_err()
    );
    assert!(campaigns::load(destination.path())?.is_empty());
    assert_eq!(plan.recording_bytes(false), 0);
    assert_eq!(plan.recording_bytes(true), 4194336);
    let progress = recovery::Progress::default();
    let staged = plan.stage_with_progress(&engine.api, destination.path(), true, &progress)?;
    assert_eq!(progress.completed(), (1, 4194336));
    assert!(!staged.missing_clock);
    let copy = staged.install(destination.path())?;
    assert_eq!(copy.id, f.campaign);
    let recovered = store::Library {
        folder: destination.path().join(&copy.name).join(".callnotes"),
    };
    let transcript = recovered.load(false)?;
    assert_eq!(transcript.lines.len(), 3);
    let roll = transcript.lines[2].foundry.as_ref().ok_or_else(invalid)?;
    assert_eq!(roll.id, event.id.to_string());
    assert_eq!(roll.roll(), Some((13, 30, 43)));
    assert_eq!(roll.dice, event.foundry.as_ref().ok_or_else(invalid)?.dice);
    assert_eq!(roll.die_style.map(|s| s.body), Some(123456));
    assert_eq!(transcript.lines[2].recording_offset, Some(7.5));
    assert_eq!(transcript.lines[0].id, f.line.id);
    assert_eq!(transcript.lines[0].time, f.line.time);
    assert_eq!(transcript.lines[0].recording_offset, Some(1.25));
    assert_eq!(
        transcript.highlights[0].1.shared_note.as_deref(),
        Some("Look here")
    );
    assert!(transcript.highlights[0].1.note.is_none());
    assert_eq!(
        std::fs::metadata(
            recovered
                .package(f.session)?
                .join("recording.microphone.wav")
        )?
        .len(),
        4194336
    );
    assert!(plan.stage(&engine.api, destination.path(), false).is_err());
    std::fs::write(
        &track,
        [quill_core::recording::wav_header(8), b"updated!".to_vec()].concat(),
    )?;
    assert!(matches!(
        engine.cycle(None, true)?,
        Update::Audio("microphone", 52, 52)
    ));
    let replacement: Vec<Value> = engine.api.get(&format!("{path}/audio"))?;
    assert_ne!(tracks[0]["upload_id"], replacement[0]["upload_id"]);
    archive::move_session(&f.library.folder, f.session, true)?;
    engine.profile.scope.sessions = Some(Default::default());
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    assert_eq!(engine.api.get::<Remote>(&path)?.version, 4);
    engine.profile.scope.sessions = Some([f.session].into_iter().collect());
    engine.profile.scope.paused = true;
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    engine.profile.scope.paused = false;
    assert!(matches!(engine.cycle(None, true)?, Update::Uploaded));
    assert!(engine.api.get::<Remote>(&path).is_err());
    archive::move_session(&f.library.folder, f.session, false)?;
    assert!(matches!(engine.cycle(None, true)?, Update::Uploaded));
    assert_eq!(engine.api.get::<Remote>(&path)?.version, 6);
    // A real public metadata change still updates the server without new dialogue.
    archive::rename_session(&f.library.folder, f.session, "Crossing")?;
    assert!(matches!(engine.cycle(None, true)?, Update::Uploaded));
    assert_eq!(engine.api.get::<Remote>(&path)?.version, 7);
    // Withdrawing an existing public mark is a real change. Preserve its
    // sibling and the withdrawn text locally, without exposing it again.
    let shared = f
        .library
        .load(false)?
        .highlights
        .into_iter()
        .find(|(_, h)| h.shared_note.as_deref() == Some("Look here"))
        .expect("shared mark")
        .1;
    f.library
        .note_highlight(f.session, &shared, "", "Look here", true)?;
    assert!(matches!(engine.cycle(None, true)?, Update::Uploaded));
    let withdrawn = engine.api.get::<Remote>(&path)?;
    assert_eq!(withdrawn.version, 8);
    assert_eq!(
        withdrawn.lines[0]["notes"].as_array().expect("notes").len(),
        1
    );
    assert!(!withdrawn.lines[0].to_string().contains("Look here"));
    assert!(matches!(engine.cycle(None, true)?, Update::Idle));
    if std::env::var_os("PWQ_TEST_MICROPHONE_ROOM").is_some() {
        // Room administration, campaign creation and collection defaults
        // require browser sign-in. Keep the desktop credential on recovery.
        let browser = Api::new(
            &url,
            std::fs::read_to_string(std::env::var("PWQ_TEST_BROWSER_TOKEN_FILE")?)?,
            Arc::default(),
        )
        .ok_or_else(invalid)?;
        assert!(engine.api.get::<Value>("devices").is_err());
        microphone_roundtrip(&engine.api, &browser, &path, workspace_id)?;
        if std::env::var_os("PWQ_TEST_REVOKE_DISPOSABLE_LOGIN").is_some() {
            recover_notebook_only(&engine.api, &browser, workspace_id)?;
            let latest = Review::new(f.snapshot()?, &engine.api.get(&path)?, &[])?;
            assert!(matches!(
                latest.recheck(&engine)(),
                Verification::Current(_)
            ));
            engine.api.revoke()?;
            assert!(matches!(latest.recheck(&engine)(), Verification::Changed));
            assert!(engine.api.rejected());
        }
    }
    Ok(())
}

// Disposable owner fixture only. Cover page boundaries, permission changes,
// zero-session recovery and a fresh private install against real PostgreSQL.
fn recover_notebook_only(api: &Api, browser: &Api, workspace: Uuid) -> StorageResult<()> {
    let post = |route: &str, data: Value| -> StorageResult<Value> {
        Api::decode(
            browser
                .agent
                .post(browser.request(route)?)
                .header("Authorization", browser.bearer()?)
                .header("Content-Type", "application/json")
                .send(serde_json::to_vec(&data)?)?,
        )
    };
    let mut created = post(
        &format!("workspaces/{workspace}/campaigns"),
        json!({"name":"Glass Harbour"}),
    )?;
    let campaign: Uuid = serde_json::from_value(created["id"].take())?;
    let path = format!("workspaces/{workspace}/campaigns/{campaign}/materials");
    let defaults = |base, allow| {
        post(
            "collections",
            json!({
                "workspace":workspace,"campaign":campaign,"action":"defaults","base":base,
                "access":"members","inherited":false,"clone":allow
            }),
        )
    };
    defaults(0, true)?;
    let mut previous = vec![];
    for n in 0..18 {
        let id = Uuid::new_v4();
        api.put(
            &format!("{path}/{id}"),
            &json!({
                "base":0,"inherit_epoch":1,"visibility":"campaign","kind":"note",
                "title":format!("Entry {n}"),"text":"The tide rises.","related":previous
            }),
        )?;
        previous = vec![id];
    }
    let mut plan = api
        .recovery_options(workspace)?
        .into_iter()
        .find(|p| p.id == campaign)
        .ok_or_else(invalid)?;
    assert!(plan.sessions.is_empty() && !plan.documents);
    assert_eq!(plan.document_count(), 18);
    let empty = tempfile::tempdir()?;
    // Without an explicit Notebook selection there is nothing to restore.
    // Reject before creating a campaign or any staging files.
    assert!(!plan.can_recover());
    assert!(plan.stage(api, empty.path(), false).is_err());
    assert!(std::fs::read_dir(empty.path())?.next().is_none());
    plan.documents = true;
    assert!(plan.can_recover());
    let destination = tempfile::tempdir()?;
    let copy = plan
        .stage(api, destination.path(), false)?
        .install(destination.path())?;
    let folder = destination.path().join(copy.name).join(".callnotes");
    let book: Value = store::read(&folder.join("Notebook.json"))?.ok_or_else(invalid)?;
    let items = book["items"].as_array().ok_or_else(invalid)?;
    assert_eq!(items.len(), 18);
    assert_eq!(
        items.iter().filter(|item| item["links"].is_array()).count(),
        17
    );
    let stamp: Value = store::read(&folder.join("recovery.json"))?.ok_or_else(invalid)?;
    assert_eq!(
        stamp["documents"].as_object().ok_or_else(invalid)?.len(),
        18
    );
    assert_eq!(stamp["campaign"], json!(campaign));
    defaults(1, false)?;
    let revoked = tempfile::tempdir()?;
    assert!(plan.stage(api, revoked.path(), false).is_err());
    assert!(campaigns::load(revoked.path())?.is_empty());
    Ok(())
}

#[test]
fn only_matching_server_items_can_be_used_for_restore_or_logout() {
    let token = "aF".repeat(32);
    let account = SERVER_ACCOUNT.to_owned();
    assert!(saved_token(("Another service".into(), token.as_bytes().to_vec())).is_none());
    for bytes in [
        vec![],
        vec![0xff; 64],
        vec![b'Z'; 64],
        vec![b'0'; 63],
        vec![b'1'; 65],
    ] {
        assert!(saved_token((account.clone(), bytes)).is_none());
    }
    let token = saved_token((account, token.into_bytes())).expect("synthetic GPUI credential");
    let origin = "https://quill.example.org";
    let stop = Arc::default();
    let restored = Api::from_token(origin, token, Arc::clone(&stop)).expect("restored");
    assert!(restored.active_for(origin, &stop));
}

#[test]
fn live_server_credentials_are_scoped_to_origin_and_login_generation() {
    let url = "https://quill.example.org";
    let stop = Arc::default();
    let session = Api::new(url, "ab".repeat(32), Arc::clone(&stop)).expect("synthetic token");
    let notebook = session.clone();
    assert!(Arc::ptr_eq(&session.token, &notebook.token));
    assert!(notebook.active_for(url, &stop));
    assert!(!notebook.active_for("https://other.example.org", &stop));
    assert!(!notebook.active_for(url, &Arc::default()));
    stop.store(true, Ordering::Release);
    assert!(!notebook.active_for(url, &stop));
    assert!(notebook.request("account").is_err());
}

#[test]
fn superseded_publication_cannot_admit_requests_on_an_active_login() {
    let url = "https://example.org";
    let login_stop = Arc::default();
    let api = Api::new(url, "ab".repeat(32), Arc::clone(&login_stop)).expect("synthetic token");
    let mut publication = api.clone();
    let mut scope = Arc::<AtomicBool>::default();
    publication.publication_stop = Arc::clone(&scope);
    let old = publication.clone();
    assert!(old.check_active().is_ok());

    std::mem::take(&mut scope).store(true, Ordering::Release);
    publication.publication_stop = scope;

    assert!(old.check_active().is_err());
    assert!(publication.check_active().is_ok());
    assert!(api.check_active().is_ok());
    assert!(api.active_for(url, &login_stop));
}

#[test]
fn one_offline_campaign_cannot_read_or_replay_on_resume() {
    let login = Arc::default();
    let api = Api::new(
        "https://quill.example.org",
        "ab".repeat(32),
        Arc::clone(&login),
    )
    .expect("synthetic token");
    let mut first_stop = Arc::default();
    let first = api.campaign_client(&first_stop).expect("first");
    let second = api.campaign_client(&Arc::default()).expect("second");
    let cancelled = std::mem::take(&mut first_stop);
    cancelled.store(true, Ordering::Release);
    assert!(api.campaign_client(&cancelled).is_none());
    assert!(first.request("materials").is_err());
    assert!(api.request("account").is_ok() && second.request("materials").is_ok());
    let restored = api.campaign_client(&first_stop).expect("restored");
    assert!(restored.request("materials").is_ok() && first.request("materials").is_err());
    login.store(true, Ordering::Release);
    assert!(restored.request("materials").is_err() && second.request("materials").is_err());
}

#[test]
fn only_an_explicit_credential_refusal_requests_a_new_sign_in() -> StorageResult<()> {
    let api = Api::new("https://quill.example.org", "ab".repeat(32), Arc::default())
        .expect("synthetic token");
    for (status, reason, expected) in [
        (403u16, "credential", Fault::Credential),
        (403, "unrecognised", Fault::Access),
        (409, "credential", Fault::Conflict),
        (503, "credential", Fault::Busy),
        (401, "credential", Fault::Expired),
    ] {
        let response = ureq::http::Response::builder()
            .status(status)
            .header("PWQ-Sync-Denied", reason)
            .body(ureq::Body::builder().data("private response"))?;
        let error = api.checked_response(response).expect_err("rejected");
        assert_eq!(Fault::classify(error.as_ref()), expected);
        assert_eq!(api.rejected(), status == 401);
        assert!(!error.to_string().contains("private response"));
    }
    Ok(())
}

#[test]
fn only_a_rejected_login_stops_all_cached_clients() {
    let url = "https://quill.example.org";
    let stop = Arc::default();
    let api = Api::new(url, "ab".repeat(32), Arc::clone(&stop)).expect("synthetic token");
    let notebook = api.clone();
    for code in [403, 404, 409, 429, 503] {
        api.observe_error(&ureq::Error::StatusCode(code));
        assert!(notebook.active_for(url, &stop));
    }
    notebook.observe_error(&ureq::Error::StatusCode(401));
    assert!(!api.active_for(url, &stop));
    assert!(api.request("workspaces").is_err());
    assert!(notebook.request("account").is_err());
}

#[test]
fn sharing_preferences_round_trip_without_widening() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut profile = test_engine(&f)?.profile;
    let mut old = serde_json::to_value(&profile)?;
    old.as_object_mut().expect("profile").remove("scope");
    assert!(
        serde_json::from_value::<Profile>(old)?
            .scope
            .includes(f.session)
    );
    profile.scope.sessions = Some(Default::default());
    profile.scope.paused = true;
    profile.scope.omit_mixed = true;
    profile.scope.omit_microphone = true;
    let saved: Profile = serde_json::from_value(serde_json::to_value(&profile)?)?;
    assert!(saved.scope.paused);
    assert!(!saved.scope.includes(f.session));
    assert!(!saved.scope.track("mixed"));
    assert!(!saved.scope.track("microphone"));
    assert!(!saved.scope.track("unknown"));
    assert!(saved.scope.track("speaker"));
    Ok(())
}

#[test]
fn audio_choices_only_narrow_a_shared_transcript_and_downgrade_safely() -> StorageResult<()> {
    let f = Fixture::new()?;
    let other = Uuid::new_v4();
    let mut profile = test_engine(&f)?.profile;
    let mut scope = Scope::default();
    assert!(!profile.audio_enabled());
    profile.apply_choices(&scope, true);
    assert!(profile.shares_recording(other));
    scope.selected_recordings = Some(Default::default());
    profile.apply_choices(&scope, true);
    assert!(!profile.uploads_audio());
    assert!(!profile.shares_recording(f.session));
    assert!(!profile.shares_recording(other));
    scope.selected_recordings = Some([f.session].into_iter().collect());
    profile.apply_choices(&scope, true);
    let bytes = serde_json::to_value(&profile)?;
    assert_eq!(bytes["recordings"], false);
    let mut saved: Profile = serde_json::from_value(bytes)?;
    assert!(saved.audio_enabled());
    assert!(saved.uploads_audio());
    assert!(saved.shares_recording(f.session));
    assert!(!saved.shares_recording(other));
    scope.sessions = Some([other].into_iter().collect());
    saved.apply_choices(&scope, true);
    assert!(!saved.shares_recording(f.session));
    assert!(!saved.shares_recording(other));
    scope.sessions = None;
    saved.apply_choices(&scope, false);
    assert!(!saved.audio_enabled());
    assert!(!saved.shares_recording(f.session));
    Ok(())
}

// The disposable integration runner supplies a temporary browser login.
// Normal device credentials cannot create microphone rooms.
fn microphone_roundtrip(
    api: &Api,
    browser: &Api,
    path: &str,
    workspace: Uuid,
) -> StorageResult<()> {
    let before = api.recovery_options(workspace)?.remove(0);
    let post = |route: &str, data: Value| -> StorageResult<Value> {
        Api::decode(
            browser
                .agent
                .post(browser.request(route)?)
                .header("Authorization", browser.bearer()?)
                .header("Content-Type", "application/json")
                .send(serde_json::to_vec(&data)?)?,
        )
    };
    let base = format!("{path}/microphone");
    let room: Uuid = serde_json::from_value(post(&base, json!({}))?["room"].clone())?;
    let route = format!("{base}/{room}");
    let take = post(
        &route,
        json!({"action":"consent","label":"River","consent":true}),
    )?;
    let upload = take["id"].as_str().ok_or_else(invalid)?;
    for action in ["stop", "approve"] {
        post(&route, json!({"action":action,"id":upload}))?;
    }
    let name = take["track"].as_str().ok_or_else(invalid)?;
    let mut wav = quill_core::recording::wav_header(3200);
    wav.resize(3244, 1);
    let result: Value = Api::decode(
        browser
            .agent
            .put(browser.request(&format!("{path}/audio/{name}"))?)
            .header("Authorization", browser.bearer()?)
            .header("Upload-Id", upload)
            .header("Content-Type", "audio/wav")
            .header("Content-Range", "bytes 0-3243/3244")
            .send(wav)?,
    )?;
    assert_eq!(result["complete"], true);
    browser.remove_material(&route)?;
    let temp = tempfile::tempdir()?;
    assert!(before.stage(api, temp.path(), true).is_err());
    let mut review = api.recovery_options(workspace)?.remove(0);
    assert!(review.has_rooms() && !review.rooms);
    assert!(review.room_labels(&review.sessions[0])[0].contains("River"));
    let regular = tempfile::tempdir()?;
    let copy = review
        .stage(api, regular.path(), true)?
        .install(regular.path())?;
    assert!(!archive::package(&regular.path().join(copy.name).join(".callnotes"), room).exists());
    assert_eq!(review.recording_bytes(false), 0);
    review.rooms = true;
    assert_eq!(review.recording_bytes(false), 3244);
    let copy = review
        .stage(api, temp.path(), false)?
        .install(temp.path())?;
    let library = store::Library {
        folder: temp.path().join(copy.name).join(".callnotes"),
    };
    assert!(library.load(false)?.sessions.iter().any(|s| s.id == room));
    let tracks =
        quill_core::recording::speaker_tracks(&library.package(room)?.join("recording.wav"))?;
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].id.to_string(), upload);
    Ok(())
}

#[test]
fn a_refused_search_does_not_block_views_or_require_a_new_login() -> StorageResult<()> {
    check_refused_search(true)
}

#[test]
fn metadata_resumes_after_access_changes_without_repeating_rejected_writes() -> StorageResult<()> {
    check_refused_search(false)
}

fn check_refused_search(legacy: bool) -> StorageResult<()> {
    use quill_core::campaign_replica::Ledger;
    use std::io::{BufRead, BufReader, Read, Write};
    let f = Fixture::new()?;
    let mut engine = test_engine(&f)?;
    engine.profile.workspace.user_id = Some(Uuid::new_v4());
    engine.profile.scope.sessions = Some(Default::default());
    engine.profile.scope.views = true;
    engine.profile.scope.searches = true;
    quill_core::search::set_saved(&f.library.folder, "tag:ic", true)?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    engine.profile.url = format!("http://{}", listener.local_addr()?);
    engine.api =
        Api::new(&engine.profile.url, "ef".repeat(32), Arc::default()).ok_or_else(invalid)?;
    let mut manifest = json!({"version":1,"account":engine.profile.workspace.user_id,
        "workspace":engine.profile.workspace.id,"campaign":f.campaign,"cursor":"first",
        "unchanged":false,"resources":{},"removed":[]});
    if !legacy {
        manifest["access"] = json!("initial");
        manifest["metadata_allowed"] = json!(true);
    }
    let mut after = manifest.clone();
    after["resources"]["views"] = json!("1");
    after["cursor"] = json!("second");
    let catalog = json!({"sessions":[]});
    let campaigns = json!([{"id":f.campaign}]);
    let workspaces = json!([engine.profile.workspace]);
    let mut sequence = vec![
        ("workspaces", 200, workspaces.clone()),
        ("catalog", 200, catalog.clone()),
        ("campaigns", 200, campaigns.clone()),
        ("sync", 200, manifest),
        ("searches", 403, json!({})),
        ("views", 200, json!({"version":1})),
        ("catalog", 200, catalog.clone()),
        ("catalog", 200, catalog.clone()),
        ("campaigns", 200, campaigns.clone()),
        ("sync", 200, after.clone()),
    ];
    if legacy {
        sequence.push(("workspaces", 200, workspaces));
    } else {
        let mut restricted = after.clone();
        restricted["cursor"] = json!("restricted");
        restricted["access"] = json!("ineligible");
        restricted["metadata_allowed"] = json!(false);
        restricted["resources"] = json!({});
        sequence.extend([
            ("catalog", 200, catalog.clone()),
            ("campaigns", 200, campaigns.clone()),
            ("sync", 403, json!({})),
            ("catalog", 200, catalog.clone()),
            ("campaigns", 200, campaigns.clone()),
            ("sync", 200, restricted),
        ]);
        after["access"] = json!("restored");
        after["cursor"] = json!("third");
    }
    sequence.extend([
        ("catalog", 200, catalog.clone()),
        ("campaigns", 200, campaigns.clone()),
        ("sync", 200, after.clone()),
        ("searches", 200, json!({"version":1})),
    ]);
    if !legacy {
        // The saved search has now synced. A grant change can hide that
        // revision without deleting the server copy or the local baseline.
        after["access"] = json!("no_transcript");
        after["cursor"] = json!("fourth");
        sequence.extend([
            ("catalog", 200, catalog.clone()),
            ("campaigns", 200, campaigns.clone()),
            ("sync", 200, after.clone()),
            ("searches", 403, json!({})),
            ("catalog", 200, catalog),
            ("campaigns", 200, campaigns),
            ("sync", 200, after),
        ]);
    }
    let fixture = std::thread::spawn(move || -> io::Result<Vec<Value>> {
        let mut attempts = Vec::new();
        for (endpoint, status, answer) in sequence {
            let (mut stream, _) = listener.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request)?;
            assert_eq!(
                request
                    .split_whitespace()
                    .nth(1)
                    .and_then(|s| s.split('?').next())
                    .and_then(|s| s.rsplit('/').next()),
                Some(endpoint)
            );
            let mut length = 0;
            for line in reader.by_ref().lines() {
                let line = line?;
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().map_err(io::Error::other)?;
                }
            }
            assert!(length < 8192);
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes)?;
            if endpoint == "searches" {
                if attempts.len() < 2 {
                    assert!(request.starts_with("PUT "));
                    attempts.push(serde_json::from_slice(&bytes)?);
                } else {
                    assert!(request.starts_with("GET "));
                }
            }
            let body = answer.to_string();
            write!(
                stream,
                "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )?;
        }
        Ok(attempts)
    });
    assert!(matches!(engine.sync(None, false), Ok(Update::Partial)));
    assert_eq!(engine.blocked(), &[("searches", Fault::Access)]);
    assert!(!engine.api.rejected());
    let db = Ledger::open(&engine.dir)?;
    assert_eq!(db.read("views")?.1.version, 1);
    assert!(db.read("searches")?.1.pending.is_some());
    // Intervening transcript polls cannot mask the blocked upload.
    assert!(matches!(engine.sync(None, false), Ok(Update::Partial)));
    // Simulate a scheduled inventory refresh after unrelated content changed.
    engine.metadata_checked = None;
    assert!(matches!(engine.sync(None, false), Ok(Update::Partial)));
    assert_eq!(engine.blocked(), &[("searches", Fault::Access)]);
    assert!(db.read("searches")?.1.pending.is_some());
    if legacy {
        engine.retry_now();
    } else {
        // First the inventory is forbidden, then only private data is missing.
        // Neither is a reset of the acknowledged views or pending search.
        for reason in [Fault::Access, Fault::Credential] {
            engine.metadata_checked = None;
            assert!(matches!(engine.sync(None, false), Ok(Update::Partial)));
            assert_eq!(engine.blocked(), &[("inventory", reason)]);
            let (_, report) = engine.metadata_checked.as_ref().ok_or_else(invalid)?;
            assert_eq!(report.poll_interval(), Duration::from_secs(300));
            assert_eq!(db.read("views")?.1.version, 1);
            assert!(db.read("searches")?.1.pending.is_some());
            assert!(!engine.api.rejected());
        }
        engine.metadata_checked = None;
    }
    assert!(matches!(engine.sync(None, false), Ok(Update::Idle)));
    assert!(engine.blocked().is_empty());
    let searches = db.read("searches")?.1;
    assert_eq!(searches.version, 1);
    assert!(searches.pending.is_none());
    if !legacy {
        for _ in 0..2 {
            engine.metadata_checked = None;
            assert!(matches!(engine.sync(None, false), Ok(Update::Partial)));
            assert_eq!(engine.blocked(), &[("searches", Fault::Access)]);
            let saved = db.read("searches")?.1;
            assert_eq!(saved.version, searches.version);
            assert_eq!(saved.base, searches.base);
            assert!(saved.pending.is_none());
        }
    }
    let attempts = fixture.join().map_err(|_| invalid())??;
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0], attempts[1]);
    Ok(())
}

#[test]
fn wizard_inference_requires_a_campaign_link_and_respects_scoped_grants() {
    let campaign = Uuid::new_v4();
    let other = Uuid::new_v4();
    let mut w: Workspace = serde_json::from_value(json!({
        "id":Uuid::new_v4(),"role":"owner","name":"Synthetic"
    }))
    .expect("workspace");
    assert_eq!(w.designer_role(campaign), Some("owner"));
    assert!(!w.explicit_designer(campaign));
    w.owned_campaigns.push(campaign);
    assert!(w.explicit_designer(campaign));
    w.owned_campaigns.clear();
    w.role = "gm".into();
    w.campaign_id = Some(campaign);
    assert!(!w.explicit_designer(campaign));
    assert_eq!(w.designer_role(other), None);
    w.campaign_roles.insert(other, "gm".into());
    assert!(!w.explicit_designer(other));
    w.campaign_roles.insert(campaign, "viewer".into());
    assert_eq!(w.designer_role(campaign), None);
    w.departed_campaigns.push(other);
    assert!(!w.explicit_designer(other));
}

#[test]
fn failed_checkpoint_reads_do_not_reset_state_or_block_a_sibling() -> StorageResult<()> {
    let a = Fixture::new()?;
    let b = Fixture::new()?;
    let path = a.dir.path().join("heads.json");
    for bad in ["{", "null"] {
        std::fs::write(&path, bad)?;
        assert!(matches!(
            read_checkpoint(a.dir.path()),
            Err(Startup::Checkpoint)
        ));
        assert_eq!(std::fs::read_to_string(&path)?, bad);
        assert!(read_checkpoint(b.dir.path())?.is_empty());
    }
    std::fs::write(&path, "{}")?;
    assert!(read_checkpoint(a.dir.path())?.is_empty());
    assert!(matches!(read_checkpoint(&path), Err(Startup::Storage)));
    Ok(())
}
