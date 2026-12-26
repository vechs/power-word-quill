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
        },
    }
}

fn catalog() -> Value {
    json!({"id":W, "name":"Test", "references":[], "campaign_roles":{C:"editor"}, "sessions":[{
        "campaign":"Demo", "campaign_id": C, "id":format!("{C}/{S}"), "name":"Session", "revision":"4", "live":false
    }]})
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
        ("gm", true),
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
    let account = account(base);
    server.reader.ui.workspace = Some(account.workspace.clone());
    server.reader.ui.account_id = account.scope();
    server.reader.ui.paired = true;
    server.reader.ui.session = Some(format!("{C}/{S}"));
    server.account = Some(account);
    server.tick().expect("catalog and transcript");
    let (actions, rx) = mpsc::channel();
    let client = Client {
        actions,
        state: Arc::clone(&server.reader.output),
    };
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
    for expected in [expected, CorrectionOutcome::Conflict] {
        let result = client.save_correction(draft.clone());
        server.action(rx.try_recv().expect("edit")).expect("send");
        assert_eq!(result.try_recv(), Ok(expected));
        assert!(!draft.current(&server.reader.ui));
        assert_eq!(server.reader.saved.lines[0].text, "First");
        assert_eq!(server.reader.saved.revision, "4");
    }
    fixture.join().expect("fixture");
}
