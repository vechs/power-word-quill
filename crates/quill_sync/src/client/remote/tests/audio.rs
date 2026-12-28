//! Exercise the same HTTPS reader and scoped access as the Android decoder.
use super::*;
use serde_json::json;

const W: &str = "00000000-0000-4000-8000-000000000001";
const C: &str = "00000000-0000-4000-8000-000000000002";
const S: &str = "00000000-0000-4000-8000-000000000003";
const U: &str = "00000000-0000-4000-8000-000000000004";

fn selected() -> ClientState {
    let session = format!("{C}/{S}");
    ClientState {
        paired: true,
        status: Status::Connected,
        account_id: "server-account".into(),
        workspace: Some(Workspace {
            id: W.into(),
            name: "Test".into(),
            role: "player".into(),
            user_id: U.into(),
            display_name: None,
            username: String::new(),
        }),
        catalog: Some(Catalog {
            id: W.into(),
            sessions: vec![Session {
                campaign_id: C.into(),
                id: session.clone(),
                ..Session::default()
            }],
            ..Catalog::default()
        }),
        session: Some(session),
        ..ClientState::default()
    }
}

#[test]
fn only_online_completed_server_sessions_offer_playback() {
    let mut state = selected();
    assert!(state.recorded_session().is_some());
    state.status = Status::Offline;
    assert!(state.recorded_session().is_none());
    state.status = Status::Connected;
    state.workspace = None;
    assert!(state.recorded_session().is_none());
    let mut state = selected();
    let session = &mut state.catalog.as_mut().expect("catalog").sessions[0];
    session.live = true;
    assert!(state.recorded_session().is_none());
    let mut state = selected();
    state.session = Some(format!("{W}/{S}"));
    assert!(state.recorded_session().is_none());
}

#[test]
fn seek_checks_authentication_upload_identity_byte_range_and_foreground_scope() {
    let dir = tempfile::tempdir().expect("cache");
    let mut server = Remote::restore(dir.path(), &[3; 32]).expect("server");
    let (base, listener, config) = test_https(&mut server);
    let fixture = thread::spawn(move || {
        let config = Arc::new(config);
        let path = format!("/api/v1/workspaces/{W}/sessions/{C}/{S}/audio");
        let tracks = json!([{"track":"microphone","size":100,"upload_id":S},{"track":"speaker","size":123,"upload_id":U}]).to_string();
        for (status, id, range, data) in [
            ("200 OK", U, "", tracks.as_str()),
            ("206 Partial Content", U, "bytes 120-122/123", "abc"),
            ("206 Partial Content", C, "bytes 120-122/123", "abc"),
            ("206 Partial Content", U, "bytes 110-112/123", "abc"),
            ("206 Partial Content", U, "bytes 120-122/123", "a"),
            ("200 OK", U, "bytes 120-122/123", "abc"),
            ("403 Forbidden", U, "bytes 120-122/123", "abc"),
        ] {
            let (tcp, _) = listener.accept().expect("GET");
            configure(&tcp).expect("timeouts");
            let tls = rustls::ServerConnection::new(Arc::clone(&config)).expect("handshake");
            let mut stream = StreamOwned::new(tls, tcp);
            let mut reader = BufReader::new(&mut stream);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut head).expect("GET") > 0);
            }
            let head = head.to_lowercase();
            assert!(head.contains("authorization: bearer fixture-token\r\n"));
            if range.is_empty() {
                assert!(head.starts_with(&format!("get {path} ")));
            } else {
                assert!(head.starts_with(&format!("get {path}/speaker ")));
                assert!(head.contains("range: bytes=120-122\r\n"));
                assert!(head.contains(&format!("if-match: \"{U}\"\r\n")));
            }
            write!(stream,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\nETag: \"{id}\"\r\nContent-Range: {range}\r\n\r\n{data}", data.len())
                .expect("reply");
        }
    });
    server.reader.ui = selected();
    server.reader.ui.access = Some(serde_json::from_value(json!({
        "revision":S,"transcript":true,"audio":true,"copy":true,"edit":false,"tracks":["speaker"]
    })).expect("access"));
    let account = Account {
        origin: base,
        token: "fixture-token".into(),
        workspace: server.reader.ui.workspace.clone().expect("workspace"),
    };
    let scope = account.scope();
    server.reader.ui.account_id = scope.clone();
    server.account = Some(account);
    server.refresh = Instant::now() + Duration::from_secs(60);
    let (actions, rx) = mpsc::channel();
    let client = Client {
        actions,
        state: Arc::clone(&server.reader.output),
    };
    let reader = thread::spawn(move || server.run(&rx));
    let session = format!("{C}/{S}");
    assert!(client.recordings("other".into(), session.clone()).is_err());
    assert!(
        client
            .recordings(scope.clone(), format!("{W}/{S}"))
            .is_err()
    );
    let media = client
        .recordings(scope.clone(), session.clone())
        .expect("tracks");
    assert!(!format!("{media:?}").contains("fixture-token"));
    assert_eq!(media.tracks().collect::<Vec<_>>(), [("speaker", 123)]);
    assert_eq!(
        media.review_tracks().collect::<Vec<_>>(),
        [("speaker", 123, 0)]
    );
    assert!(media.read_at(1, 120).is_err());
    assert!(media.read_at(0, 123).is_err());
    assert_eq!(media.read_at(0, 120).expect("valid offset"), b"abc");
    for _ in 0..5 {
        assert!(media.read_at(0, 120).is_err());
    }
    client.set_active(false);
    assert!(client.recordings(scope, session).is_err());
    assert!(!media.active());
    assert!(media.read_at(0, 120).is_err());
    drop(client);
    reader.join().expect("reader");
    fixture.join().expect("fixture");
}
