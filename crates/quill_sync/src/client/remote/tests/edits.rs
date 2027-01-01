//! Exercise role hints, draft identity and the actual server edit envelope.
use super::super::edits::ServerCatalog;
use super::*;
use serde_json::{Value, json};
use std::io::Read;

const W: &str = "00000000-0000-4000-8000-000000000001";
const C: &str = "00000000-0000-4000-8000-000000000002";
const S: &str = "00000000-0000-4000-8000-000000000003";
const L: &str = "00000000-0000-4000-8000-000000000004";

fn account(origin: String) -> Account {
    Account {
        origin,
        token: "demo-token".into(),
        workspace: Workspace {
            id: W.into(),
            name: "Example".into(),
            role: "owner".into(),
            user_id: L.into(),
            display_name: None,
            username: String::new(),
        },
    }
}

fn catalog() -> Value {
    json!({"id":W, "name":"Test", "references":[], "campaign_roles":{C:"editor"}, "sessions":[{
        "campaign":"Demo", "campaign_id": C, "id":format!("{C}/{S}"), "name":"Session", "revision":"4", "live":false
    }]})
}

#[test]
fn wizard_navigation_hints_only_owners_for_visible_campaigns() {
    let mut input = catalog();
    let read = |v: &Value| serde_json::from_value::<ServerCatalog>(v.clone()).expect("catalog");
    input["role"] = json!("owner");
    assert!(read(&input).gm_campaigns().is_empty()); // campaign role overrides workspace
    input["campaign_roles"] = json!({});
    assert!(read(&input).gm_campaigns().contains(C));
    input["role"] = json!("gm");
    assert!(read(&input).gm_campaigns().is_empty());
    input["role"] = json!("viewer");
    input["owned_campaigns"] = json!([C]);
    input["campaign_roles"] = json!({C:"owner",S:"gm"});
    assert!(read(&input).gm_campaigns().contains(C));
    input["owned_campaigns"] = json!([]);
    input["campaign_roles"][C] = json!("gm");
    assert!(read(&input).gm_campaigns().is_empty());
    input["campaign_roles"][C] = json!("owner");
    assert_eq!(
        read(&input).gm_campaigns().into_iter().collect::<Vec<_>>(),
        [C]
    );
    let cached = serde_json::to_value(read(&input).into_catalog()).expect("cached");
    assert!(cached.get("campaign_roles").is_none() && cached.get("gm_campaigns").is_none());
    input["sessions"][0]["access"] = json!({
        "revision":S, "copy":false, "transcript":true, "edit":false, "audio":false, "tracks":null
    });
    assert!(read(&input).gm_campaigns().is_empty());
}

#[test]
fn only_recognised_server_speech_sources_are_available_in_memory() {
    for (source, foundry, expected) in [
        ("Microphone", false, Some(true)),
        ("microphone", false, Some(true)),
        ("Discord", false, Some(false)),
        ("speaker", false, Some(false)),
        ("Discord", true, None),
        ("Foundry", false, None),
        ("unknown", false, None),
    ] {
        let row: super::super::edits::ServerLine = serde_json::from_value(json!({
            "id":L,"time":"12:00","speaker":"Robin","text":"The crossing","tag":"ic",
            "source":source,"foundry":foundry,"notes":[],"microphone":true
        }))
        .expect("server line");
        assert_eq!(row.line.microphone, expected);
        let cache = serde_json::to_value(&row.line).expect("serialised line");
        assert!(cache.get("microphone").is_none() && cache.get("source").is_none());
        assert_eq!(
            serde_json::from_value::<Line>(cache)
                .expect("cached line")
                .microphone,
            None
        );
    }
}

#[test]
fn campaign_overrides_take_priority_and_live_sessions_are_read_only() {
    let account = account("https://demo.invalid".into());
    let mut input = catalog();
    let session = format!("{C}/{S}");
    let writable = |v: &Value| {
        serde_json::from_value::<ServerCatalog>(v.clone())
            .expect("catalog")
            .writable(&account, Some(&session))
    };
    for (role, write) in [
        ("player", false),
        ("editor", true),
        ("gm", false),
        ("observer", false),
    ] {
        input["campaign_roles"][C] = json!(role);
        assert_eq!(writable(&input), write);
    }
    input["owned_campaigns"] = json!([C]);
    assert!(writable(&input));
    input["sessions"][0]["live"] = json!(true);
    assert!(!writable(&input));
}

#[test]
fn server_limits_separate_recording_edits_and_cached_sessions() {
    let mut input = catalog();
    let account = account("https://demo.invalid".into());
    let session = format!("{C}/{S}");
    let read = |v: &Value| serde_json::from_value::<ServerCatalog>(v.clone()).expect("catalog");
    input["sessions"][0]["access"] = json!({
        "revision":S, "copy":true, "transcript":true, "audio":false, "edit":true, "tracks":null
    });
    let selected = Some(session.as_str());
    let mut ui = ClientState {
        account_id: account.scope(),
        workspace: Some(account.workspace.clone()),
        status: Status::Connected,
        paired: true,
        session: Some(session.clone()),
        catalog: Some(read(&input).into_catalog()),
        access: read(&input).access(selected),
        ..Default::default()
    };
    assert!(read(&input).writable(&account, selected));
    assert_eq!(ui.completed_session(), selected);
    assert!(ui.recorded_session().is_none());
    input["sessions"][0]["access"]["audio"] = json!(true);
    input["sessions"][0]["access"]["edit"] = json!(false);
    assert!(!read(&input).writable(&account, selected));
    ui.access = read(&input).access(selected);
    assert_eq!(ui.recorded_session(), selected);
    input["sessions"][0]["access"]["tracks"] = json!([]);
    ui.access = read(&input).access(selected);
    assert!(ui.recorded_session().is_none());
    input["sessions"][0]["access"]["copy"] = json!(false);
    assert!(read(&input).into_catalog().sessions.is_empty());
}

#[test]
fn drafts_are_private_until_save_and_never_rebase_or_edit_foundry_events() {
    save_result("409 Conflict", CorrectionOutcome::Conflict, false);
    save_result("403 Forbidden", CorrectionOutcome::Denied, false);
    save_result("200 OK", CorrectionOutcome::Saved, false);
}

#[test]
fn changing_a_highlight_preserves_ranges_and_other_notes_ignoring_private_overrides() {
    save_result("200 OK", CorrectionOutcome::Saved, true);
    save_result("409 Conflict", CorrectionOutcome::Conflict, true);
}

fn save_result(status: &'static str, expected: CorrectionOutcome, highlight: bool) {
    let dir = tempfile::tempdir().expect("cache");
    let mut server = Remote::restore(dir.path(), &[42; 32]).expect("reader");
    let (base, listener, config) = test_https(&mut server);
    let fixture = thread::spawn(move || {
        let session = format!("/api/v1/workspaces/{W}/sessions/{C}/{S}");
        let response = json!({"campaign_id":C,"id":S,"version":4,"lines":[
            {"id":L,"time":"10:31","speaker":"A","text":"First","actor":"Merchant","tag":"ic","notes":[{"text":"First","colour":3,"id":W,"start":0,"end":5},{"text":"Second","colour":6,"id":C}]},
            {"id":C,"time":"10:32","speaker":"A","text":"Roll","tag":"ic","foundry":true,"notes":[]},
            {"id":S,"time":"10:33","speaker":"A","text":"Check","tag":"ic","source":"Foundry","notes":[]}
        ]});
        let config = Arc::new(config);
        for (path, status, data) in [
            (
                format!("GET /api/v1/workspaces/{W}/catalog"),
                "200 OK",
                catalog(),
            ),
            (format!("GET {session}"), "200 OK", response),
            (String::new(), "", Value::Null), // no WebSocket upgrade
            (format!("POST {session}/edit"), status, json!({"version":5})),
        ] {
            let (tcp, _) = listener.accept().expect("request");
            if path.is_empty() {
                continue;
            }
            configure(&tcp).expect("timeouts");
            let tls = rustls::ServerConnection::new(Arc::clone(&config)).expect("handshake");
            let mut stream = StreamOwned::new(tls, tcp);
            let mut req = BufReader::new(&mut stream);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(req.read_line(&mut head).expect("request") > 0);
            }
            assert!(head.starts_with(&path));
            assert!(
                head.to_lowercase()
                    .contains("authorization: bearer demo-token\r\n")
            );
            if path.starts_with("POST") {
                let size: usize = head
                    .to_lowercase()
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: ")?.parse().ok())
                    .expect("length");
                let mut body = vec![0; size];
                req.read_exact(&mut body).expect("body");
                let edit: Value = serde_json::from_slice(&body).expect("JSON");
                assert_eq!(edit["base"], 4);
                assert!(uuid(edit["operation_id"].as_str().expect("operation")));
                if highlight {
                    assert_eq!(
                        edit["changes"],
                        json!([{"id":L,"notes":[{"text":"Revised","colour":8,"id":W,"start":0,"end":5},{"text":"Second","colour":6,"id":C}]}])
                    );
                } else {
                    assert_eq!(
                        edit["changes"],
                        json!([{"id":L,"speaker":"B","actor":null,"tag":"rules","text":"Revised"}])
                    );
                }
            }
            let data = data.to_string();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            )
            .expect("response");
        }
    });
    let earlier = revision_on(account(base.clone()), 3, false);
    let account = account(base);
    server.reader.ui.workspace = Some(account.workspace.clone());
    server.reader.ui.account_id = account.scope();
    server.reader.ui.paired = true;
    server.reader.ui.session = Some(format!("{C}/{S}"));
    server.account = Some(account);
    server.tick().expect("catalog and transcript");
    let (actions, rx) = mpsc::channel();
    let client = Client::new(actions, Arc::clone(&server.reader.output));
    server
        .reader
        .action(Action::Colour(W.into(), 7))
        .expect("local");
    server
        .reader
        .action(Action::Colour(C.into(), 9))
        .expect("other local");
    server.reader.publish();
    let state = client.state();
    assert_eq!(state.lines[0].notes[0].colour, 7);
    let added = state.new_highlight(0).expect("whole line");
    assert!(added.changed(&state) && added.valid());
    assert!(state.new_highlight(1).is_none());
    assert_eq!(added.colour(), Some(0));
    assert!(state.correction(1).is_none() && state.correction(2).is_none());
    let mut draft = if highlight {
        let mut draft = state.highlight_correction(W).expect("note");
        assert_eq!(draft.colour(), Some(3));
        assert!(!draft.changed(&state));
        draft.set_colour(8);
        draft
    } else {
        state.correction(0).expect("speech")
    };
    assert_eq!(draft.changed(&state), highlight);
    draft.text = "Revised".into();
    draft.speaker = "B".into();
    draft.actor.clear();
    draft.tag = "rules".into();
    assert!(draft.changed(&state));
    assert!(!format!("{draft:?}").contains("Revised"));
    assert_eq!(client.state().lines[0].text, "First");
    if highlight && expected == CorrectionOutcome::Saved {
        // An earlier version had no sibling highlight. Force a manual comparison
        // and make the HTTPS fixture verify that revision 4's sibling survives.
        let mut stale = earlier.highlight_correction(W).expect("previous note");
        stale.text.clone_from(&draft.text);
        stale.set_colour(8);
        let latest = stale
            .latest_for_review(&state)
            .expect("available comparison");
        draft = stale
            .stage_fields(
                &state,
                &latest,
                &[CorrectionField::Text, CorrectionField::Colour],
            )
            .expect("staged choices");
        assert!(rx.try_recv().is_err());
    }
    if !highlight {
        let reply = client.store_draft(draft.clone(), false);
        server.action(rx.try_recv().expect("queue")).expect("store");
        assert_eq!(reply.try_recv(), Ok(CorrectionOutcome::Saved));
        let ui = &server.reader.ui;
        let (index, pending) = ui.next_speech_draft().expect("pending speech");
        assert_eq!(index, 0);
        assert!(pending.saved_locally(ui));
        let latest = pending.latest_for_review(ui).expect("fresh");
        draft = pending
            .stage_fields(
                ui,
                &latest,
                &[
                    CorrectionField::Speaker,
                    CorrectionField::Text,
                    CorrectionField::Actor,
                    CorrectionField::Tag,
                ],
            )
            .expect("confirmed fields");
    }
    let retained = !highlight && expected != CorrectionOutcome::Saved;
    for expected in [expected, CorrectionOutcome::Conflict] {
        let result = client.save_correction(draft.clone());
        server.action(rx.try_recv().expect("edit")).expect("send");
        assert_eq!(result.try_recv(), Ok(expected));
        assert_eq!(server.reader.ui.has_draft(L), retained);
        assert!(!draft.current(&server.reader.ui));
        assert_eq!(server.reader.saved.lines[0].text, "First");
        assert_eq!(server.reader.saved.revision, "4");
    }
    fixture.join().expect("fixture");
}

fn revision(number: u64, foundry: bool) -> ClientState {
    revision_on(account("https://demo.invalid".into()), number, foundry)
}

fn revision_on(account: Account, number: u64, foundry: bool) -> ClientState {
    let mut index = catalog();
    let session = format!("{C}/{S}");
    index["sessions"][0]["revision"] = json!(number.to_string());
    let mut ui = ClientState {
        account_id: account.scope(),
        workspace: Some(account.workspace),
        status: Status::Connected,
        paired: true,
        session: Some(session.clone()),
        catalog: Some(
            serde_json::from_value::<ServerCatalog>(index)
                .expect("catalog")
                .into_catalog(),
        ),
        ..Default::default()
    };
    let transcript: Transcript = serde_json::from_value(json!({
    "campaign_id":C,"id":S,"version":number,"lines":[
        {"id":L,"time":"10:31","speaker":"Robin","text":format!("Draft {number}"),
         "actor":"Merchant","tag":"ic","foundry":foundry,
         "notes":[{"text":format!("Note {number}"),"colour":3,"id":W,"start":0,"end":5}]},
        {"id":C,"time":"10:32","speaker":"Robin","text":"Elsewhere","tag":"ic","notes":[]}
    ]}))
    .expect("transcript");
    ui.edits = Some(Arc::new(TranscriptEdits::new(&ui, &session, &transcript)));
    ui.lines = Arc::new(transcript.lines.into_iter().map(|r| r.line).collect());
    ui
}

#[test]
fn compare_reordered_rows_and_stage_only_chosen_fields_on_the_reviewed_version() {
    let mut draft = revision(4, false).correction(0).expect("draft");
    draft.actor.clear();
    draft.speaker = "Other".into();
    draft.text = "New text".into();
    draft.tag = "rules".into();
    let mut ui = revision(5, false);
    Arc::make_mut(&mut ui.lines).reverse();
    let latest = draft
        .latest_for_review(&ui)
        .expect("current authorised row");
    assert_eq!(latest.text, "Draft 5");
    let choices = [
        CorrectionField::Speaker,
        CorrectionField::Actor,
        CorrectionField::Tag,
    ];
    let staged = draft
        .stage_fields(&ui, &latest, &choices)
        .expect("select fields");
    assert_eq!(staged.text, "Draft 5");
    assert_eq!(staged.actor, "");
    assert_eq!(staged.speaker, "Other");
    assert_eq!(staged.tag, "rules");
    assert!(staged.current(&ui) && staged.changed(&ui));
    assert!(!draft.current(&ui));
    assert_eq!(ui.lines[1].speaker, "Robin");
    assert!(draft.stage_fields(&ui, &latest, &[]).is_none());
    assert!(
        draft
            .stage_fields(&ui, &latest, &[CorrectionField::Colour])
            .is_none()
    );
    assert!(
        draft
            .stage_fields(&ui, &ui.correction(0).expect("other"), &choices)
            .is_none()
    );
    assert!(
        draft
            .stage_fields(&revision(6, false), &latest, &choices)
            .is_none()
    );
    assert!(
        draft
            .stage_fields(&revision(5, false), &latest, &choices)
            .is_none()
    );
}

#[test]
fn comparing_highlights_never_retries_an_insert_or_uses_the_phone_swatch() {
    let original = revision(4, false);
    let mut ui = revision(5, false);
    Arc::make_mut(&mut ui.lines)[0].notes[0].colour = 10;
    assert!(
        original
            .new_highlight(0)
            .expect("new")
            .latest_for_review(&ui)
            .is_none()
    );
    let mut edit = original.highlight_correction(W).expect("note");
    edit.text = "Correction".into();
    edit.set_colour(8);
    let latest = edit.latest_for_review(&ui).expect("current note");
    assert_eq!(latest.colour(), Some(3));
    let revised = edit
        .stage_fields(&ui, &latest, &[CorrectionField::Text])
        .expect("text");
    assert_eq!(revised.text, "Correction");
    assert_eq!(revised.colour(), Some(3));
    let coloured = edit
        .stage_fields(&ui, &latest, &[CorrectionField::Colour])
        .expect("colour");
    assert_eq!(coloured.text, "Note 5");
    assert_eq!(coloured.colour(), Some(8));
    assert!(
        edit.stage_fields(&ui, &latest, &[CorrectionField::Tag])
            .is_none()
    );
    let rows = Arc::make_mut(&mut ui.lines);
    rows[1].notes = rows[0].notes.clone();
    assert!(edit.latest_for_review(&ui).is_none());
    Arc::make_mut(&mut ui.lines)[0].notes.clear();
    assert!(edit.latest_for_review(&ui).is_none());
}

#[test]
fn lost_access_changed_identity_and_absent_or_ambiguous_rows_cannot_be_reconciled() {
    let draft = revision(4, false).correction(0).expect("draft");
    let current = revision(5, false);
    let reviewed = draft.latest_for_review(&current).expect("reviewed");
    let refuse = |ui: &ClientState| {
        assert!(draft.latest_for_review(ui).is_none());
        assert!(
            draft
                .stage_fields(ui, &reviewed, &[CorrectionField::Text])
                .is_none()
        );
    };
    refuse(&revision(5, true));
    refuse(&revision(3, false));
    let mut next = current.clone();
    next.account_id = "another account".into();
    refuse(&next);
    let mut next = current.clone();
    next.status = Status::Offline;
    refuse(&next);
    let mut next = current.clone();
    next.access = Some(
        serde_json::from_value(json!({
            "revision":S, "copy":true, "transcript":true, "audio":true, "edit":false, "tracks":null
        }))
        .expect("read-only"),
    );
    refuse(&next);
    let mut next = current.clone();
    next.edits = None;
    refuse(&next);
    let mut next = current.clone();
    next.session = None;
    refuse(&next);
    let mut next = current.clone();
    Arc::make_mut(&mut next.lines)[1].id = L.into();
    refuse(&next);
    let mut next = current;
    Arc::make_mut(&mut next.lines).clear();
    refuse(&next);
}

#[test]
fn encrypted_drafts_require_comparison_after_restart_and_are_pruned_on_revocation() -> io::Result<()>
{
    let home = tempfile::tempdir()?;
    let key = [12; 32];
    let mut app = Remote::restore(home.path(), &key)?;
    let user = account("https://demo.invalid".into());
    let scope = user.scope();
    app.reader.cache.write("account", &user)?;
    app.account = Some(user);
    app.reader.ui = revision(4, false);
    app.reader.index.catalog = app.reader.ui.catalog.clone();
    app.reader.save_index()?;
    let session = format!("{C}/{S}");
    app.reader.saved = Saved {
        revision: "4".into(),
        lines: app.reader.ui.lines.as_ref().clone(),
    };
    app.reader
        .cache
        .write(&digest(session.as_bytes()), &app.reader.saved)?;
    let permit = app.reader.ui.edits.take().expect("live access");
    app.cache_hints(&permit)?;
    app.choose_campaign(&scope, C, None)?;
    app.choose_campaign(&scope, C, Some(true))?;
    app.action(Action::Open(Some(session.clone())))?;
    let (actions, rx) = mpsc::channel();
    let client = Client::new(actions, Arc::clone(&app.reader.output));
    let mut draft = app.reader.ui.speech_draft(0).expect("offline draft");
    draft.text = "Synthetic unpublished correction".to_owned();
    assert!(!draft.current(&app.reader.ui));
    let reply = client.store_draft(draft.clone(), false);
    app.action(rx.try_recv().expect("store"))?;
    assert_eq!(reply.try_recv(), Ok(CorrectionOutcome::Saved));
    assert_eq!(app.reader.ui.lines[0].text, "Draft 4");
    assert!(!format!("{:?}", app.reader.ui.offline).contains(&draft.text));
    let disk = std::fs::read(home.path().join("server/pwq-reader-v1/offline"))?;
    assert!(
        !disk
            .windows(draft.text.len())
            .any(|s| s == draft.text.as_bytes())
    );
    drop(app);

    let mut app = Remote::restore(home.path(), &key)?;
    app.action(Action::Active(true))?;
    app.action(Action::Open(Some(session.clone())))?;
    assert_eq!(app.reader.ui.draft_count(&session), 1);
    let pending = app.reader.ui.speech_draft(0).expect("restore draft");
    assert_eq!(pending.text, draft.text);
    assert!(app.reader.ui.correction(0).is_none());
    let mut fresh = revision(5, false);
    fresh.offline = app.reader.ui.offline.clone();
    app.reader.ui = fresh;
    app.cache_hints(&Arc::clone(app.reader.ui.edits.as_ref().expect("fresh")))?;
    let fresh = &app.reader.ui;
    let reopened = fresh.speech_draft(0).expect("online draft");
    assert!(!reopened.current(fresh));
    let latest = reopened.latest_for_review(fresh).expect("compare");
    assert_eq!(latest.text, "Draft 5");
    let staged = reopened
        .stage_fields(fresh, &latest, &[CorrectionField::Text])
        .expect("selected");
    assert_eq!(staged.text, draft.text);
    assert!(staged.current(fresh));
    assert!(reopened.latest_for_review(&revision(5, true)).is_none());
    let mut other = fresh.clone();
    other.account_id = "other".into();
    assert!(!other.has_draft(L));
    assert_eq!(other.draft_count(&session), 0);
    let mut revoked = catalog();
    revoked["campaign_roles"][C] = json!("player");
    app.prune_drafts(&serde_json::from_value(revoked)?)?;
    assert_eq!(app.reader.ui.draft_count(&session), 0);
    assert_eq!(
        Remote::restore(home.path(), &key)?
            .reader
            .ui
            .draft_count(&session),
        0
    );
    Ok(())
}
