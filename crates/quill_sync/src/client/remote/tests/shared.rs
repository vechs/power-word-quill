//! Exercise the public client through the same worker and HTTPS requests as Android.
use super::*;
use serde_json::{Value, json};
use std::io::Read;

const W: &str = "00000000-0000-4000-8000-000000000001";
const C: &str = "00000000-0000-4000-8000-000000000002";
const USER: &str = "00000000-0000-4000-8000-000000000003";
const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==";
const DOC: &str = "00000000-0000-4000-8000-000000000004";
const PARENT: &str = "00000000-0000-4000-8000-000000000005";

#[test]
fn account_scope_ignores_token_rotation_but_separates_accounts_origins_and_workspaces() {
    let mut account = Account {
        origin: "https://demo.invalid".into(),
        token: "token-1".into(),
        workspace: Workspace {
            id: W.into(),
            name: "Example".into(),
            role: "player".into(),
            user_id: USER.into(),
            display_name: None,
            username: String::new(),
        },
    };
    let expected = account.scope();
    assert!(!expected.is_empty());
    account.token = "token-2".into();
    assert_eq!(account.scope(), expected);
    account.workspace.user_id = PARENT.into();
    assert_ne!(account.scope(), expected);
    account.workspace.user_id = USER.into();
    account.workspace.id = C.into();
    assert_ne!(account.scope(), expected);
    account.workspace.id = W.into();
    account.origin = "https://other.invalid".into();
    assert_ne!(account.scope(), expected);
}

#[test]
fn publication_is_a_reviewed_text_snapshot_with_checked_role_and_audience() {
    let mut shared = SharedMaterials {
        role: "player".into(),
        writable: true,
        members: serde_json::from_value(json!([{"user_id":USER,"name":"Example","role":"player"}]))
            .expect("member"),
        ..Default::default()
    };
    let mut item = SharedMaterial {
        title: "Beacon".into(),
        text: "Dark".into(),
        kind: "knowledge".into(),
        status: "theory".into(),
        category: "Location".into(),
        author: USER.into(),
        id: DOC.into(),
        version: 3,
        session: Some(W.into()),
        line: Some(C.into()),
        visibility: "selected".into(),
        recipients: vec![USER.into()],
        ..Default::default()
    };
    assert_eq!(
        shared.publication(&item).expect("payload"),
        json!({"base":0,"title":"Beacon","text":"Dark","kind":"knowledge","status":"theory","category":"Location","visibility":"selected","recipients":[USER]})
    );
    item.recipients.clear();
    assert!(shared.publication(&item).is_err());
    item.recipients.push(PARENT.into());
    assert!(shared.publication(&item).is_err());
    item.recipients.clear();
    item.visibility = "gm".into();
    assert!(shared.publication(&item).is_err());
    item.visibility = "campaign".into();
    item.status = "confirmed".into();
    assert!(shared.publication(&item).is_err());
    shared.role = "editor".into();
    assert!(shared.publication(&item).is_ok());
    shared.writable = false;
    assert!(shared.publication(&item).is_err());
}

#[test]
fn server_materials_check_access_versions_replies_and_clear_on_revocation() {
    let dir = tempfile::tempdir().expect("private directory");
    let mut server = Remote::restore(dir.path(), &[32; 32]).expect("server");
    let (base, listener, config) = test_https(&mut server);
    let fixture = thread::spawn(move || {
        let config = Arc::new(config);
        let members = json!([
            {"user_id":USER,"name":"Example","role":"player","campaign_id":C},
            {"user_id":PARENT,"name":"Other","role":"player","campaign_id":W}
        ]);
        let mut with_peer = members.clone();
        with_peer[1]["campaign_id"] = json!(C);
        let mut gm = members.clone();
        gm[0]["role"] = json!("owner");
        let materials = json!([{"id":DOC,"title":"Beacon","text":"Dark","alerts":[{"seq":1,"id":PARENT,"mention":true}],"unread":1,"has_image":true,"images":[{"id":C,"alt":"Map","png":"untrusted"}],"related":[DOC,PARENT],"tags":["coast"],"kind":"note","visibility":"campaign","author":USER,"version":3,
            "secrets":[{"id":PARENT,"text":"GM only","revealed":false},{"id":C,"text":"Shown","revealed":true}]}]);
        let private = |can_copy| {
            json!([materials[0],{
                "id":PARENT,"private_sync":true,"private_pull":can_copy,"author":USER,"version":1,
                "title":"Harbour","text":"Dusk","kind":"note","visibility":"private"
            }])
        };
        let mut revealed = materials.clone();
        revealed[0]["version"] = json!(4);
        revealed[0]["secrets"][0]["revealed"] = json!(true);
        let mut hidden = materials.clone();
        hidden[0]["version"] = json!(5);
        let comments = json!({"following":false,"total":1,"comments":[{"seq":1,"unread":true,"mentioned":true,"id":PARENT,"author":USER,"text":"Where?","created_at":"Today"}],
            "reactions":[{"emoji":"👍","count":1,"mine":false}],"more":false});
        let list = format!("campaigns/{C}/materials");
        let thread = format!("{list}/{DOC}/discussion");
        let page = format!("{thread}?base=3&after=0");
        let review = format!("{list}/{DOC}/review");
        let member = format!("members?campaign_id={C}");
        let ok = json!({"ok":true,"version":3});
        let mut lease_id = None;
        let count = format!("{review}/presence");
        let join = json!({"base":3,"active":true});
        let leave = json!({"base":3,"active":false});
        for (path, body, response) in [
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (
                format!("{list}/{PARENT}/private-sync"),
                Some(json!({
                    "base":0,"create_only":true,"kind":"note","title":"Harbour","text":"Dusk",
                    "visibility":"private","recipients":[],"tags":[],"related":[],
                    "private_relations":{},"expected_related":[],"png":"","images":[]
                })),
                json!({"version":1}),
            ),
            (member.clone(), None, members.clone()),
            (list.clone(), None, private(true)),
            (member.clone(), None, members.clone()),
            (list.clone(), None, private(true)),
            (member.clone(), None, members.clone()),
            (list.clone(), None, private(false)),
            (
                format!("{list}/{PARENT}/private-sync"),
                Some(json!({
                    "base":1,"create_only":false,"kind":"note","title":"Harbour","text":"Dawn",
                    "visibility":"private","recipients":[],"tags":[],"related":[],
                    "private_relations":{},"expected_related":[],"png":"","images":[]
                })),
                json!({"version":2}),
            ),
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (
                format!("{list}/"),
                Some(json!({
                    "base":0,"kind":"note","title":"Buoy","text":"Sunrise","visibility":"private","recipients":[],
                    "session":DOC,"line":PARENT,"source_version":8
                })),
                json!({"version":1}),
            ),
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (count.clone(), Some(join.clone()), json!({"others":1})),
            (count.clone(), Some(join.clone()), json!({"others":2})),
            (count.clone(), Some(leave.clone()), json!({})),
            (count.clone(), Some(join), json!({"others":0})),
            (count, Some(leave), json!({})),
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (
                format!("{review}?base=3&before=3"),
                None,
                json!({
                    "proposals":[{"id":PARENT,"name":"Robin","at":"Today"},{"id":W,"name":"Ash","at":"Now"}],
                    "history":[{"revision":2,"name":"Robin","also":"Ash","at":"Yesterday"}]
                }),
            ),
            (
                format!("{review}?base=3&proposal={PARENT}"),
                None,
                json!({"title":null,"text":"Light"}),
            ),
            (
                format!("{review}?base=3&proposal={PARENT}&alongside={W}"),
                None,
                json!({"pair":[PARENT,W],"title":"Harbour","text":"Light"}),
            ),
            (
                format!("{review}?base=3&revision=2"),
                None,
                json!({"title":"Harbour","text":"Low tide"}),
            ),
            (
                review,
                Some(
                    json!({"action":"decide","base":3,"proposal":PARENT,"title":false,"text":false}),
                ),
                ok.clone(),
            ),
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (format!("{list}/{DOC}/image?base=3"), None, json!(PIXEL)),
            (
                format!("{list}/{DOC}/images/{C}?base=3"),
                None,
                json!(PIXEL),
            ),
            (page.clone(), None, comments.clone()),
            (
                format!("{thread}/preferences"),
                Some(json!({"base":3,"following":true})),
                ok.clone(),
            ),
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (page.clone(), None, comments.clone()),
            (
                format!("{thread}/preferences"),
                Some(json!({"base":3,"through":PARENT})),
                ok.clone(),
            ),
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (page.clone(), None, comments.clone()),
            (
                format!("{thread}/comments/"),
                Some(json!({"text":"Here","base":3,"reply_to":PARENT})),
                ok.clone(),
            ),
            (member.clone(), None, with_peer),
            (list.clone(), None, materials.clone()),
            (page.clone(), None, comments.clone()),
            (
                format!("{thread}/comments/"),
                Some(json!({"text":"At dawn","base":3,"reply_to":PARENT,"mention":PARENT})),
                ok.clone(),
            ),
            (member.clone(), None, members.clone()),
            (list.clone(), None, materials.clone()),
            (page.clone(), None, comments.clone()),
            (
                format!("{thread}/reactions"),
                Some(json!({"emoji":"👍","active":true,"base":3})),
                ok,
            ),
            (member.clone(), None, gm.clone()),
            (list.clone(), None, materials),
            (page, None, comments),
            (
                format!("{list}/{DOC}/secrets/{PARENT}"),
                Some(json!({"base":3, "revealed":true})),
                json!({"version":4}),
            ),
            (member.clone(), None, gm.clone()),
            (list.clone(), None, revealed),
            (
                format!("{list}/{DOC}/secrets/{PARENT}"),
                Some(json!({"base":4, "revealed":false})),
                json!({"version":5}),
            ),
            (member.clone(), None, gm.clone()),
            (list.clone(), None, hidden.clone()),
            (
                format!("{list}/{DOC}/illustrated"),
                Some(
                    json!({"base":5,"title":"Daybreak","text":"Dawn","kind":"note","visibility":"private","recipients":[],"images":[{"id":C,"alt":"Map"}]}),
                ),
                json!({"version":6}),
            ),
            (member.clone(), None, gm),
            (list.clone(), None, {
                hidden[0]["title"] = json!("Daybreak");
                hidden[0]["text"] = json!("Dawn");
                hidden[0]["visibility"] = json!("private");
                hidden[0]["version"] = json!(6);
                hidden
            }),
            // Stale write must only reload the current materials.
            (member, None, members),
            (list, None, json!([])),
        ] {
            let (tcp, _) = listener.accept().expect("request");
            configure(&tcp).expect("timeouts");
            let tls = rustls::ServerConnection::new(Arc::clone(&config)).expect("TLS");
            let mut stream = StreamOwned::new(tls, tcp);
            let mut req = BufReader::new(&mut stream);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(req.read_line(&mut head).expect("request") > 0);
            }
            let method = if body.is_some() { "PUT" } else { "GET" };
            let suffix = head
                .strip_prefix(&format!("{method} /api/v1/workspaces/{W}/{path}"))
                .expect("scoped route")
                .split(' ')
                .next()
                .expect("suffix");
            assert!(if path.ends_with('/') {
                uuid(suffix)
            } else {
                suffix.is_empty()
            });
            assert!(
                head.to_lowercase()
                    .contains("authorization: bearer demo-token\r\n")
            );
            if let Some(expected) = body {
                let size = head
                    .to_lowercase()
                    .lines()
                    .find_map(|s| {
                        s.strip_prefix("content-length: ")
                            .map(|n| n.parse::<usize>().expect("length"))
                    })
                    .expect("body size");
                let mut data = vec![0; size];
                req.read_exact(&mut data).expect("payload");
                let mut received = serde_json::from_slice::<Value>(&data).expect("JSON body");
                if path.ends_with("/review/presence") {
                    let id = received
                        .as_object_mut()
                        .expect("body")
                        .remove("lease")
                        .expect("lease");
                    assert!(uuid(id.as_str().expect("uuid")));
                    if received["active"] == true {
                        assert_eq!(lease_id.get_or_insert_with(|| id.clone()), &id);
                    } else {
                        assert_eq!(lease_id.take(), Some(id));
                    }
                }
                assert_eq!(received, expected);
            }
            let data = response.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            )
            .expect("response");
        }
    });
    let account = Account {
        origin: base,
        token: "demo-token".into(),
        workspace: Workspace {
            id: W.into(),
            name: "Demo".into(),
            role: "player".into(),
            user_id: USER.into(),
            display_name: None,
            username: String::new(),
        },
    };
    server.reader.ui.account_id = account.scope();
    server.reader.ui.status = Status::Connected;
    let selected = format!("{C}/{DOC}");
    server.reader.ui.session = Some(selected.clone());
    server.reader.ui.paired = true;
    server.reader.ui.workspace = Some(account.workspace.clone());
    server.reader.ui.lines = Arc::new(vec![Line {
        id: PARENT.into(),
        text: "Personal dialogue".into(),
        notes: vec![Note {
            id: W.into(),
            text: "Private annotation".into(),
            colour: 3,
        }],
        ..Default::default()
    }]);
    server.reader.ui.catalog = Some(Catalog {
        id: W.into(),
        sessions: vec![Session {
            campaign_id: C.into(),
            id: selected.clone(),
            revision: "8".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    server.account = Some(account);
    server.reader.publish();
    let (actions, rx) = mpsc::channel();
    let client = Client::new(actions, Arc::clone(&server.reader.output));
    let run = |worker: &mut Remote| {
        worker
            .action(rx.try_recv().expect("queued"))
            .expect("action");
        worker.reader.publish();
    };
    client.watch_materials(Some(C));
    run(&mut server);
    assert_eq!(client.state().shared.items.len(), 1);
    assert_eq!(client.state().shared.members.len(), 1);
    let block = Uuid::parse_str(PARENT).expect("secret ID");
    assert_eq!(client.state().shared.items[0].secrets.len(), 1);
    assert!(client.state().shared.items[0].secrets[0].revealed);
    assert!(client.state().secret_change(DOC, 3, block, true).is_none());
    assert!(client.state().shared.items[0].related.is_empty());
    assert_eq!(client.state().shared.items[0].tags, ["coast"]);
    assert!(client.state().shared.items[0].image.is_none());
    let entry = SharedMaterial {
        title: "Buoy".into(),
        text: "Sunrise".into(),
        visibility: "private".into(),
        kind: "note".into(),
        ..Default::default()
    };
    let mut wrong = client.state().as_ref().clone();
    wrong.account_id = "other".into();
    assert!(!client.link_private_copy(&wrong, PARENT, 0, "Harbour", "Dusk"));
    assert!(!client.link_private_copy(&client.state(), DOC, 3, "Harbour", "Dusk"));
    assert!(rx.try_recv().is_err());
    assert!(client.link_private_copy(&client.state(), PARENT, 0, "Harbour", "Dusk"));
    run(&mut server);
    assert!(!client.link_private_copy(&client.state(), PARENT, 0, "Harbour", "Dusk"));
    let first = client.state();
    let grant = client
        .verify_private_copy(&first, PARENT, 1)
        .expect("check");
    run(&mut server);
    grant.try_recv().expect("fresh grant");
    let revoked = client
        .verify_private_copy(&first, PARENT, 1)
        .expect("recheck");
    run(&mut server);
    assert!(matches!(
        revoked.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    assert!(client.verify_private_copy(&first, PARENT, 1).is_none());
    assert!(client.link_private_copy(&client.state(), PARENT, 1, "Harbour", "Dawn"));
    run(&mut server);
    assert!(!client.link_private_copy(&client.state(), PARENT, 1, "Harbour", "Dawn"));
    let reviewed = client.state();
    let citation = reviewed
        .material_citation(&selected, PARENT)
        .expect("source");
    assert!(reviewed.material_citation(&selected, W).is_none());
    let mut stale = reviewed.as_ref().clone();
    stale.catalog.as_mut().expect("catalog").sessions[0].revision = "9".into();
    assert!(citation.current(&stale).is_none());
    assert!(!client.share_material(&stale, entry.clone(), Some(citation.clone())));
    let mut denied = reviewed.as_ref().clone();
    denied.access = Some(serde_json::from_value(json!({"transcript":true,"copy":false,"edit":true,"audio":true,"tracks":null,"revision":"8"})).expect("policy"));
    assert!(citation.current(&denied).is_none());
    let mut duplicate = reviewed.as_ref().clone();
    Arc::make_mut(&mut duplicate.lines).push(reviewed.lines[0].clone());
    assert!(citation.current(&duplicate).is_none());
    server.reader.saved.revision = "7".into();
    assert!(client.share_material(&reviewed, entry.clone(), Some(citation.clone())));
    run(&mut server);
    assert_eq!(
        client.state().shared.message.as_deref(),
        Some("The session changed. Review the latest edits.")
    );
    server.reader.saved.revision = "8".into();
    assert!(client.share_material(&reviewed, entry, Some(citation)));
    run(&mut server);
    use crate::peer::{ActionKind, Anchor, Answer, Target};
    let anchor = Anchor::new(&client.state(), DOC, 3).expect("available");
    use crate::peer::Count;
    // Cancel before the request reaches the worker, without a spurious pulse.
    drop(client.join_review(&anchor).expect("queue"));
    run(&mut server);
    run(&mut server);
    let mut count = client.join_review(&anchor).expect("join");
    assert_eq!(count.poll(), Count::Joining);
    run(&mut server);
    assert_eq!(count.poll(), Count::Others(1));
    assert!(!client.state().shared.busy);
    server.renew_review(Instant::now()).expect("not due");
    server
        .renew_review(Instant::now() + Duration::from_secs(16))
        .expect("pulse");
    assert_eq!(count.poll(), Count::Others(2));
    // A replacement releases the old lease. A delayed close must not
    // remove the replacement, even on the same device and document.
    let mut next = client.join_review(&anchor).expect("replacement");
    run(&mut server);
    assert_eq!(count.poll(), Count::Ended);
    drop(count);
    run(&mut server);
    assert_eq!(next.poll(), Count::Others(0));
    client.set_active(false);
    run(&mut server);
    assert_eq!(next.poll(), Count::Ended);
    assert!(client.join_review(&anchor).is_none());
    assert!(server.review.is_none());
    client.set_active(true);
    run(&mut server);
    server.reader.ui.status = Status::Connected;
    server.refresh_materials().expect("reconnected");
    server.reader.publish();
    assert_eq!(next.poll(), Count::Ended);
    drop(next);
    run(&mut server);
    assert!(server.review.is_none());
    let mut read = |action| {
        let reply = client.material_review(&anchor, action);
        run(&mut server);
        reply.try_recv().expect("reply")
    };
    let Answer::List(index) = read(ActionKind::List(None)) else {
        panic!("missing index")
    };
    assert_eq!(index.history[0].also.as_deref(), Some("Ash"));
    let target = Target::Proposal(index.proposals[0].id);
    let Answer::Inspect(_, proposal) = read(ActionKind::Inspect(target)) else {
        panic!("missing proposal")
    };
    assert_eq!(proposal.text.as_deref(), Some("Light"));
    let joint = Target::Joint([index.proposals[0].id, index.proposals[1].id]);
    let Answer::Inspect(returned, preview) = read(ActionKind::Inspect(joint)) else {
        panic!("missing joint preview")
    };
    assert_eq!(returned, joint);
    assert_eq!(preview.title.as_deref(), Some("Harbour"));
    assert_eq!(preview.text.as_deref(), Some("Light"));
    let Answer::Inspect(_, prior) = read(ActionKind::Inspect(Target::Revision(2))) else {
        panic!("missing history")
    };
    assert_eq!(prior.text.as_deref(), Some("Low tide"));
    assert!(matches!(
        read(ActionKind::Decide(target, [false, false])),
        Answer::Saved
    ));
    client.material_image(DOC, 3);
    run(&mut server);
    assert!(client.state().shared.items[0].image.is_some());
    assert!(client.state().shared.items[0].images[0].png.is_none());
    assert!(client.state().shared.items[0].images[0].data.is_none());
    client.material_illustration(DOC, 3, C);
    run(&mut server);
    assert!(client.state().shared.items[0].images[0].data.is_some());
    assert!(client.state().shared.items[0].image.is_some());
    client.discussion(DOC, 3, 0);
    run(&mut server);
    let active = client.state();
    let discussion = active.shared.discussion.as_ref().expect("thread");
    assert_eq!(discussion.comments[0].id, PARENT);
    let mut viewer = client.state().as_ref().clone();
    Arc::make_mut(&mut viewer.shared).writable = false;
    assert_eq!(viewer.shared.items[0].unread, 1);
    assert!(viewer.shared.items[0].alerts[0].mention);
    assert!(viewer.shared.discussion.as_ref().expect("thread").comments[0].mentioned);
    client.mark_discussion_read(&viewer, USER);
    assert!(rx.try_recv().is_err());
    client.follow_discussion(&viewer, true);
    run(&mut server);
    client.mark_discussion_read(&viewer, PARENT);
    run(&mut server);
    client.comment(DOC, 3, "Here".into(), Some(PARENT.into()));
    run(&mut server);
    let reviewed = client.state();
    assert!(!reviewed.shared.can_mention(USER));
    assert!(!viewer.shared.can_mention(PARENT));
    assert!(reviewed.shared.can_mention(PARENT));
    client.mention(&reviewed, PARENT, "At dawn".into(), Some(PARENT.into()));
    run(&mut server);
    assert!(!client.state().shared.can_mention(PARENT));
    client.react(DOC, 3, "👍", true);
    run(&mut server);
    assert_eq!(client.state().shared.items[0].secrets.len(), 2);
    let mut other = client.state().as_ref().clone();
    Arc::make_mut(&mut other.shared).user_id = PARENT.into();
    assert!(other.secret_change(DOC, 3, block, true).is_none());
    let reveal = client
        .state()
        .secret_change(DOC, 3, block, true)
        .expect("GM author");
    client.apply_secret_change(reveal);
    run(&mut server);
    assert!(client.state().shared.items[0].image.is_none());
    assert!(client.state().shared.items[0].secrets[0].revealed);
    assert!(client.state().secret_change(DOC, 3, block, false).is_none());
    let hide = client
        .state()
        .secret_change(DOC, 4, block, false)
        .expect("hide");
    client.apply_secret_change(hide);
    run(&mut server);
    assert!(!client.state().shared.items[0].secrets[0].revealed);
    let mut item = client.state().shared.items[0].clone();
    item.title = "Daybreak".into();
    item.text = "Dawn".into();
    assert!(item.images[0].data.is_none());
    item.replace_images = true;
    item.visibility = "private".into();
    assert!(other.shared.revision(&item).is_err());
    let mut stale = client.state().as_ref().clone();
    stale.account_id = "different".into();
    assert!(!client.update_material(&stale, item.clone()));
    stale.account_id = client.state().account_id.clone();
    Arc::make_mut(&mut stale.shared).campaign = W.into();
    assert!(!client.update_material(&stale, item.clone()));
    assert!(!client.share_material(&client.state(), item.clone(), None));
    assert!(rx.try_recv().is_err());
    assert!(client.update_material(&client.state(), item.clone()));
    run(&mut server);
    assert_eq!(client.state().shared.items[0].title, "Daybreak");
    assert!(client.state().shared.revision(&item).is_err());
    client.comment(DOC, 2, "Stale".into(), None);
    run(&mut server);
    assert!(client.state().shared.items.is_empty());
    assert!(client.state().shared.discussion.is_none());
    fixture.join().expect("requests");
    client.watch_materials(None);
    run(&mut server);
    assert!(client.state().shared.campaign.is_empty());
}

#[test]
fn notebook_edits_keep_original_citations_and_check_owner_role_and_source() {
    let mut original = SharedMaterial {
        id: DOC.into(),
        author: USER.into(),
        version: 2,
        session: Some(C.into()),
        line: Some(W.into()),
        source_version: Some(7),
        title: "Clue".into(),
        text: "Demo".into(),
        visibility: "private".into(),
        kind: "handout".into(),
        ..Default::default()
    };
    let mut shared = SharedMaterials {
        user_id: USER.into(),
        role: "owner".into(),
        writable: true,
        items: vec![original.clone()],
        ..Default::default()
    };
    original.line = None;
    original.source_version = Some(9);
    let body = shared.revision(&original).expect("same handout");
    assert_eq!(body["line"], W);
    assert_eq!(body["source_version"], 7);
    assert!(body.get("png").is_none());
    original.replace_png = Some(PIXEL.into());
    assert_eq!(shared.revision(&original).expect("replace")["png"], PIXEL);
    original.replace_png = Some(String::new());
    assert_eq!(shared.revision(&original).expect("clear")["png"], "");
    original.replace_png = Some("bad".into());
    assert!(shared.revision(&original).is_err());
    original.replace_png = None;
    shared.user_id = PARENT.into();
    assert!(shared.revision(&original).is_err());
    shared.user_id = USER.into();
    shared.role = "player".into();
    assert!(shared.revision(&original).is_err());
    shared.role = "editor".into();
    shared.items[0].source_version = None;
    assert!(shared.revision(&original).is_err());
}

#[test]
fn illustrated_publications_validate_names_count_and_explicit_uploads() {
    let shared = SharedMaterials {
        writable: true,
        role: "owner".into(),
        ..Default::default()
    };
    let mut item = SharedMaterial {
        kind: "handout".into(),
        title: "Plan".into(),
        text: "A trail".into(),
        visibility: "campaign".into(),
        images: vec![MaterialImage {
            id: DOC.into(),
            alt: "Coastal route".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(
        shared
            .publication(&item)
            .expect("regular")
            .get("images")
            .is_none()
    );
    item.replace_images = true;
    assert!(shared.publication(&item).is_err());
    item.images[0].png = Some(Arc::new(PIXEL.into()));
    assert_eq!(
        shared.publication(&item).expect("valid")["images"][0]["png"],
        PIXEL
    );
    item.images[0].alt = "海".repeat(81);
    assert!(shared.publication(&item).is_err());
    item.images[0].alt = " ".into();
    assert!(shared.publication(&item).is_err());
    item.images[0].alt = "Map".into();
    item.images.push(item.images[0].clone());
    assert!(shared.publication(&item).is_err());
    item.images.clear();
    assert_eq!(
        shared.publication(&item).expect("clear")["images"],
        json!([])
    );
    for id in [C, W, USER, DOC, PARENT] {
        item.images.push(MaterialImage {
            id: id.into(),
            alt: "Plan".into(),
            png: Some(Arc::new(PIXEL.into())),
            ..Default::default()
        });
    }
    assert!(shared.publication(&item).is_err());
}

#[test]
fn secret_sets_are_omitted_unless_the_gm_author_explicitly_changes_them() {
    let mut item = SharedMaterial {
        id: DOC.into(),
        version: 4,
        author: USER.into(),
        title: "Signal".into(),
        text: "Public".into(),
        kind: "handout".into(),
        visibility: "campaign".into(),
        secrets: vec![crate::material_protocol::SecretBlock {
            text: "Tower".into(),
            id: Uuid::new_v4(),
            revealed: true,
        }],
        ..Default::default()
    };
    let mut shared = SharedMaterials {
        user_id: USER.into(),
        role: "owner".into(),
        writable: true,
        items: vec![item.clone()],
        ..Default::default()
    };
    assert!(
        shared
            .revision(&item)
            .expect("untouched")
            .get("secrets")
            .is_none()
    );
    item.replace_secrets = true;
    item.secrets[0].text = "Beacon".into();
    let change = shared.revision(&item).expect("GM edit");
    assert_eq!(
        change["secrets"],
        json!([{"text":"Beacon","id":item.secrets[0].id}])
    );
    assert_eq!(change["base"], 4);
    assert_eq!(change["text"], "Public");
    shared.role = "editor".into();
    assert!(shared.revision(&item).is_err());
    shared.role = "owner".into();
    shared.items[0].version = 5;
    assert!(shared.revision(&item).is_err());
    shared.items[0].version = 4;
    shared.items[0].author = PARENT.into();
    assert!(shared.revision(&item).is_err());
    shared.items[0].author = USER.into();
    item.secrets.clear();
    assert_eq!(shared.revision(&item).expect("clear")["secrets"], json!([]));
    item.version = 0;
    item.secrets.push(crate::material_protocol::SecretBlock {
        id: Uuid::new_v4(),
        text: "Hidden".into(),
        revealed: true,
    });
    let new = shared.publication(&item).expect("new");
    assert!(new["secrets"][0].get("revealed").is_none());
    item.secrets.push(item.secrets[0].clone());
    assert!(shared.publication(&item).is_err());
    item.secrets.pop();
    item.secrets[0].text = " ".into();
    assert!(shared.publication(&item).is_err());
    item.secrets[0].text = "海".repeat(5500);
    assert!(shared.publication(&item).is_err());
}

#[test]
fn account_preferences_are_scoped_versioned_and_keep_identity_and_sharing() {
    let dir = tempfile::tempdir().expect("cache");
    let mut server = Remote::restore(dir.path(), &[48; 32]).expect("server");
    let (base, listener, config) = test_https(&mut server);
    let fixture = thread::spawn(move || {
        let config = Arc::new(config);
        for (method, response) in [
            (
                "GET",
                json!({"display_name":"Lark","default_visibility":"gm","preferences":{},"version":12,"managed_billing":true,"plan_url":"https://untrusted.invalid"}),
            ),
            ("PUT", json!({"version":13})),
            ("PUT", json!({"version":99})),
            ("POST", json!({"saved":true})),
            (
                "GET",
                json!({"display_name":"Lark","default_visibility":"gm","preferences":{},"version":13,"plugins":[{"id":"compass"}]}),
            ),
        ] {
            let (tcp, _) = listener.accept().expect("request");
            configure(&tcp).expect("timeouts");
            let tls = rustls::ServerConnection::new(Arc::clone(&config)).expect("TLS");
            let mut stream = StreamOwned::new(tls, tcp);
            let mut req = BufReader::new(&mut stream);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(req.read_line(&mut head).expect("request") > 0);
            }
            let path = if method == "POST" {
                "plugins/compass/pages/preferences"
            } else {
                "account/settings"
            };
            assert!(head.starts_with(&format!("{method} /api/v1/{path} ")));
            let head = head.to_lowercase();
            assert!(head.contains("authorization: bearer demo-token\r\n"));
            if method != "GET" {
                let size = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .expect("length")
                    .parse()
                    .expect("size");
                let mut data = vec![0; size];
                req.read_exact(&mut data).expect("read");
                assert_eq!(
                    serde_json::from_slice::<Value>(&data).expect("body"),
                    if method == "POST" {
                        json!({"revision":0,"version":"1.0","values":{"enabled":true}})
                    } else {
                        json!({"base":12,"display_name":"Lark","default_visibility":"gm","preferences":{"light":true}})
                    }
                );
            }
            let data = response.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            )
            .expect("reply");
        }
    });
    let expected = format!("{base}/preferences#plan");
    let account = Account {
        origin: base,
        token: "demo-token".into(),
        workspace: serde_json::from_value(
            json!({"id":W,"user_id":USER,"name":"Workspace","role":"owner"}),
        )
        .expect("workspace"),
    };
    let scope = account.scope();
    server.account = Some(account);
    server.reader.network.active = true;
    let (actions, rx) = mpsc::channel();
    let client = Client::new(actions, Arc::clone(&server.reader.output));
    let mut request = |scope: &str, save: Option<&AccountPreferences>| {
        let answer = client.account_preferences(scope, save.map(|s| (s, json!({"light":true}))));
        server
            .action(rx.try_recv().expect("queued"))
            .expect("action");
        answer.try_recv().expect("reply")
    };
    let snapshot = request(&scope, None).expect("settings");
    assert_eq!(snapshot.values(), &json!({}));
    assert_eq!(snapshot.plan_url(&scope), Some(expected.as_str()));
    assert_eq!(snapshot.plan_url("foreign"), None);
    assert!(request("another account", Some(&snapshot)).is_err());
    assert_eq!(
        request(&scope, Some(&snapshot)).expect("updated").values(),
        &json!({"light":true})
    );
    assert!(request(&scope, Some(&snapshot)).is_err());
    let mut plugin = |scope: &str, path: &str| {
        let answer = client.save_plugin_page(
            scope,
            path.into(),
            json!({"revision":0,"version":"1.0","values":{"enabled":true}}),
        );
        server
            .action(rx.try_recv().expect("queued"))
            .expect("action");
        answer.try_recv().expect("reply")
    };
    assert!(plugin("other", "plugins/compass/pages/preferences").is_err());
    assert!(plugin(&scope, "plugins/../pages/preferences").is_err());
    assert!(plugin(&scope, "plugins/compass/pages/%2Ffoo").is_err());
    assert!(plugin(&scope, "account/settings").is_err());
    assert_eq!(
        plugin(&scope, "plugins/compass/pages/preferences")
            .expect("refreshed")
            .plugins()[0]["id"],
        "compass"
    );
    fixture.join().expect("server");
}
