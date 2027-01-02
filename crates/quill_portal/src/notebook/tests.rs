use super::*;

fn app() -> App {
    let mut app = App {
        tab: "Notebook".into(),
        workspace: json!({"id":"w","user_id":"author","role":"owner"}),
        selected: json!({"campaign_id":"coast","id":"coast/session"}),
        transcript: json!({"campaign_id":"coast","id":"session","version":3,"lines":[{"id":"line","speaker":"Noor","text":"The pier."}]}),
        items: vec![
            json!({"author":"author","id":"item","version":7,"visibility":"campaign","kind":"note","title":"Harbour","text":"On the pier","secrets":[{"id":"hidden","text":"Bell","revealed":false}],"recipients":[]}),
        ],
        ..App::default()
    };
    app.notebook_load();
    app.effects.clear();
    app
}

#[test]
fn notebook_tools_expose_fixed_names_and_respect_authority() {
    fn tool<'a>(n: &'a Node, action: &str) -> Option<&'a Node> {
        if n.action == action {
            return Some(n);
        }
        n.children.iter().find_map(|c| tool(c, action))
    }
    let mut a = app();
    for shown in [false, true] {
        a.items[0]["secrets"][0]["revealed"] = json!(shown);
        let view = a.notebook_view();
        for (id, kind) in [
            ("n:secret:item:hidden", Tool::Visibility(shown)),
            ("n:edit:item", Tool::Edit),
        ] {
            let button = tool(&view, id).expect("GM author action");
            let (name, glyph) = kind.presentation();
            assert_eq!(button.message, Some(name));
            assert_eq!(button.text, name);
            assert_eq!(button.glyph, glyph.path());
            assert!(button.has("tool-icon"));
        }
    }
    a.workspace["role"] = json!("viewer");
    assert!(tool(&a.notebook_view(), "n:secret:item:hidden").is_none());
}

fn link_app() -> App {
    let mut a = app();
    a.logged_in = true;
    a.items[0]["kind"] = json!("handout");
    a
}

fn link_action(a: &App, label: &str) -> String {
    fn find(n: &Node, label: &str) -> Option<String> {
        if n.kind == "button" && n.text == label {
            return Some(n.action.clone());
        }
        n.children.iter().find_map(|child| find(child, label))
    }
    find(&a.notebook_view(), label).expect("visible action")
}

fn link_check(a: &mut App) -> String {
    a.notebook_action(&link_action(a, "Public link"), "");
    let check = a.effects.pop().expect("status");
    assert_eq!(check["method"], "GET");
    assert_eq!(
        check["path"],
        "/workspaces/w/campaigns/coast/materials/item/public-link"
    );
    s(&check, "tag").to_owned()
}

fn prepare_link(a: &mut App) -> String {
    let tag = link_check(a);
    a.notebook_reply(
        &tag,
        json!({"enabled":true,"eligible":true,"version":7,"id":null}),
    );
    assert!(a.effects.is_empty());
    assert!(contains_text(
        &a.notebook_view(),
        quill_design::handout::WARNING
    ));
    link_action(a, "Create and copy 1-hour link")
}

#[test]
fn public_handout_confirmation_pins_scope_role_revision_and_request() {
    for change in [
        "demo",
        "user",
        "campaign",
        "workspace",
        "version",
        "owner",
        "visibility",
        "local",
        "kind",
        "epoch",
        "signed out",
        "selection",
    ] {
        let mut a = link_app();
        let issue = prepare_link(&mut a);
        match change {
            "demo" => a.demo = true,
            "user" => a.workspace["user_id"] = json!("other"),
            "campaign" => a.selected["campaign_id"] = json!("other"),
            "workspace" => a.workspace["id"] = json!("other"),
            "version" => a.items[0]["version"] = json!(8),
            "owner" => a.workspace["role"] = json!("editor"),
            "visibility" => a.items[0]["visibility"] = json!("private"),
            "local" => a.items[0]["local"] = json!(true),
            "kind" => a.items[0]["kind"] = json!("note"),
            "epoch" => a.form_epoch += 1,
            "signed out" => a.logged_in = false,
            _ => a.notebook_action("n:read:other", ""),
        }
        a.notebook_action(&issue, "");
        assert!(a.effects.is_empty(), "{change}");
    }
    for data in [
        json!({"enabled":false,"eligible":true,"version":7}),
        json!({"enabled":true,"eligible":false,"version":7}),
        json!({"enabled":true,"eligible":true,"version":8}),
    ] {
        let mut a = link_app();
        let tag = link_check(&mut a);
        a.notebook_reply(&tag, data);
        assert!(!contains_text(&a.notebook_view(), "Create and copy"));
    }
}

#[test]
fn public_handout_host_receipt_and_confirmed_revocation_are_single_use() {
    let mut a = link_app();
    let issue = prepare_link(&mut a);
    a.notebook_action(&issue, "");
    a.notebook_action(&issue, "");
    assert_eq!(a.effects.len(), 1);
    let post = a.effects.pop().expect("issue");
    assert_eq!(post["method"], "POST");
    assert_eq!(
        post["body"],
        json!({"base":7,"minutes":60,"confirm_public":true})
    );
    let id = uuid::Uuid::new_v4();
    let receipt = json!({"version":7,"id":id,"expires":"2027-01-01T14:00:00+00:00"});
    a.notebook_reply(s(&post, "tag"), receipt.clone());
    a.notebook_reply(s(&post, "tag"), receipt.clone());
    assert_eq!(a.effects.len(), 1);
    let copy = a.effects.pop().expect("copy once");
    assert_eq!(copy["kind"], "n:copy-handout");
    assert_eq!(copy["link"], json!(id));
    assert!(copy.get("code").is_none());
    assert!(!format!("{:?}", a.notebook_view()).contains(&id.to_string()));
    a.notebook_action(s(&copy, "tag"), "failed");
    assert!(contains_text(&a.notebook_view(), "copying failed"));
    a.notebook_action(&link_action(&a, "Revoke link"), "");
    assert!(a.effects.is_empty());
    let revoke = link_action(&a, "Confirm revocation");
    a.notebook_action(&revoke, "");
    let delete = a.effects.pop().expect("revoke");
    assert_eq!(delete["method"], "DELETE");
    assert!(s(&delete, "path").ends_with(&format!("/public-link/{id}")));
    a.notebook_reply(s(&delete, "tag"), Value::Bool(false));
    assert!(contains_text(&a.notebook_view(), "status unknown"));
    a.notebook_action(&link_action(&a, "Close"), "");
    let tag = link_check(&mut a);
    a.notebook_reply(&tag, receipt);
    a.notebook_action(&revoke, "");
    assert!(a.effects.is_empty());
}

#[test]
fn public_link_abandoned_receipts_never_copy() {
    let mut a = link_app();
    let issue = prepare_link(&mut a);
    a.notebook_action(&issue, "");
    let post = a.effects.pop().expect("issue");
    a.notebook_action(&link_action(&a, "Close"), "");
    a.notebook_reply(
        s(&post, "tag"),
        json!({"version":7,"id":uuid::Uuid::new_v4(),"expires":"2027-01-01T14:00:00Z"}),
    );
    assert!(a.effects.is_empty());
}

#[test]
fn device_drafts_never_post_to_server() {
    let mut a = app();
    a.new_note("line", "The pier.");
    a.set("n:title", "Dock");
    a.notebook_action("n:home", "");
    a.effects.clear();
    a.notebook_action("n:save", "");
    assert_eq!(a.effects.len(), 1);
    assert_eq!(a.effects[0]["kind"], "n:local");
    assert_eq!(
        a.effects[0]["scope"],
        json!(["author", "w", "coast"]).to_string()
    );
    let item = &a.effects[0]["change"]["item"];
    assert_eq!(item["source_version"], 3);
    assert_eq!(item["visibility"], "private");
    assert_eq!(item["author"], "author");
    a.selected["access"] = json!({"copy":false});
    a.effects.clear();
    a.notebook_action("n:save", "");
    assert!(a.effects.is_empty());
}

#[test]
fn publication_requires_the_audience_that_was_confirmed() {
    let mut a = app();
    a.new_note("", "At high tide");
    a.set("n:title", "Tide chart");
    a.set("n:visibility", "campaign");
    a.effects.clear();
    a.notebook_action("n:save", "");
    assert!(a.effects.is_empty());
    assert!(a.notebook.confirmation.is_some());
    a.set("n:visibility", "gm");
    a.notebook_action("n:yes", "");
    assert!(a.effects.is_empty());
    a.notebook_action("n:save", "");
    a.notebook_action("n:yes", "");
    let write = a.effects.last().expect("confirmed write");
    assert_eq!(write["method"], "PUT");
    assert_eq!(write["body"]["visibility"], "gm");
    assert_eq!(write["body"]["base"], 0);
    let tag = s(write, "tag").to_string();
    a.new_note("", "A separate draft");
    a.notebook_reply(&tag, json!({"version":1}));
    assert_eq!(a.get("n:text"), "A separate draft");
}

#[test]
fn permission_impact_shows_current_reader_deltas_and_rejects_changed_membership() {
    let mut a = app();
    a.items[0]["visibility"] = json!("selected");
    a.items[0]["recipients"] = json!(["one", "two"]);
    a.items[0]["secrets"][0]["revealed"] = json!(true);
    a.notebook_action("n:edit:item", "");
    a.notebook.members = vec![
        json!({"user_id":"one","name":"Robin","role":"player"}),
        json!({"user_id":"two","name":"Mira","role":"owner"}),
        json!({"user_id":"three","name":"Sam","role":"owner"}),
        json!({"user_id":"other","name":"Keeper","role":"owner","campaign_id":"hills"}),
    ];
    a.set("n:visibility", "gm");
    a.effects.clear();
    a.notebook_action("n:save", "");
    let view = a.notebook_modal();
    for part in [
        "Gain access",
        "Sam",
        "Lose access",
        "Robin",
        "Keep access",
        "Mira",
        "Previously revealed",
        "clears all comments",
    ] {
        assert!(contains_text(&view, part), "{part}");
    }
    for part in ["Bell", "Keeper", "attached images"] {
        assert!(!contains_text(&view, part), "{part}");
    }
    a.notebook.members[2]["role"] = json!("player");
    let stale = a.notebook_modal();
    assert!(!contains_text(&stale, "Sam"));
    assert!(contains_text(&stale, "permissions changed"));
    a.notebook_action("n:yes", "");
    assert!(a.effects.is_empty());
    a.set("n:block:hidden", "Hidden until explicitly revealed again");
    a.notebook_action("n:save", "");
    assert!(!contains_text(&a.notebook_modal(), "Previously revealed"));
    a.notebook_action("n:publish", "");
    assert!(a.effects.is_empty());
    a.notebook_action("n:yes", "");
    a.notebook_action("n:yes", "");
    assert_eq!(a.effects.len(), 1);
    let body = &a.effects[0]["body"];
    assert_eq!(body["visibility"], "gm");
    assert_eq!(body["recipients"], json!([]));
    assert!(!body.to_string().contains("Mira"));
}

#[test]
fn cancelled_permission_review_cannot_publish_or_retain_recipient_names() {
    let mut a = app();
    a.new_note("", "Storm at the pier");
    a.set("n:title", "Tides");
    a.set("n:visibility", "selected");
    a.notebook.members = vec![json!({"user_id":"one","name":"Fern","role":"player"})];
    a.set("n:recipients:one", true);
    a.effects.clear();
    a.notebook_action("n:save", "");
    assert!(contains_text(&a.notebook_modal(), "Fern"));
    a.notebook_action("n:cancel", "");
    assert!(a.publication_impact().is_none());
    a.notebook_action("n:publish", "");
    a.notebook_action("n:yes", "");
    assert!(a.effects.is_empty());
}

#[test]
fn changed_version_or_role_blocks_secret_reveal() {
    let mut a = app();
    a.notebook_action("n:secret:item:hidden", "");
    a.items[0]["version"] = json!(8);
    a.notebook_action("n:yes", "");
    assert!(a.effects.is_empty());
    a.close();
    a.notebook_action("n:secret:item:hidden", "");
    a.workspace["role"] = json!("viewer");
    a.notebook_action("n:yes", "");
    assert!(a.effects.is_empty());
    a.close();
    a.workspace["role"] = json!("owner");
    a.notebook_action("n:secret:item:hidden", "");
    a.notebook_action("n:yes", "");
    assert_eq!(a.effects.len(), 1);
    assert_eq!(a.effects[0]["body"], json!({"base":8,"revealed":true}));
}

#[test]
fn year_zero_never_queues_a_knowledge_write() {
    for (start, end) in [("0000-02-29", ""), ("2027-01-01", "0000-12-31")] {
        let mut a = app();
        a.tab = "Knowledge".into();
        a.new_note("", "Find the lookout");
        a.set("n:title", "The missing keeper");
        a.set("n:category", "Event");
        a.set("n:event_date", start);
        a.set("n:event_end", end);
        a.effects.clear();
        a.notebook_action("n:save", "");
        assert!(a.effects.is_empty());
        assert_eq!(a.get("n:event_date"), start);
        a.set("n:event_date", "2027-01-01");
        a.set("n:event_end", "");
        a.notebook_action("n:save", "");
        assert_eq!(a.effects.len(), 1);
    }
}

#[test]
fn knowledge_sets_story_fields_but_never_secret_payloads() {
    let mut a = app();
    a.tab = "Knowledge".into();
    a.new_note("", "Find the lookout");
    a.set("n:title", "The missing keeper");
    a.set("n:category", "Quest");
    a.set("n:progress", "blocked");
    a.set("n:event_date", "2026-09-20");
    a.effects.clear();
    a.notebook_action("n:save", "");
    let body = &a.effects[0]["body"];
    assert_eq!(body["kind"], "knowledge");
    assert_eq!(body["event_date"], "2026-09-20");
    assert_eq!(body["progress"], "blocked");
    assert!(body.get("secrets").is_none());
}

#[test]
fn duplicate_comment_retries_and_stale_thread_writes() {
    let mut a = app();
    a.notebook_action("n:discussion:item", "");
    a.set("n:comment", "Where does the ferry go?");
    a.effects.clear();
    a.notebook_action("n:comment", "");
    a.notebook_action("n:comment", "");
    assert_eq!(a.effects[0]["path"], a.effects[1]["path"]);
    assert_eq!(a.effects[0]["body"]["base"], 7);
    a.set("n:comment", "Correction");
    a.notebook_action("n:comment", "");
    assert_ne!(a.effects[1]["path"], a.effects[2]["path"]);
    a.items[0]["version"] = json!(8);
    a.notebook_action("n:comment", "");
    assert_eq!(a.effects.len(), 3);
}

#[test]
fn no_presence_until_opt_in_and_no_stale_renewal() {
    let mut a = app();
    a.notebook_action("n:review:item", "");
    assert!(
        a.effects
            .iter()
            .all(|e| !s(e, "path").ends_with("/presence"))
    );
    a.notebook_action("n:review:presence", "");
    let lease = s(&a.effects.last().expect("lease request")["body"], "lease").to_string();
    assert!(!lease.is_empty());
    a.notebook_close();
    assert_eq!(
        a.effects.last().expect("leave request")["body"]["active"],
        false
    );
    a.effects.clear();
    a.notebook_action(&format!("n:review:renew:{lease}"), "");
    assert!(a.effects.is_empty());
}

#[test]
fn pending_pair_must_match_the_preview() {
    let mut a = app();
    a.notebook_action("n:review:item", "");
    let tag = s(a.effects.last().expect("review"), "tag").to_owned();
    a.notebook_reply(&tag, json!({"proposals":[{"id":"A"},{"id":"B"}]}));
    a.set("n:pair:A", true);
    a.set("n:pair:B", true);
    a.notebook_action("n:review:pair", "");
    let tag = s(a.effects.last().expect("pair"), "tag").to_owned();
    a.notebook_reply(&tag, json!({"text":"Another text","pair":["B","C"]}));
    a.effects.clear();
    a.notebook_action("n:review:decide", "");
    a.notebook_action("n:yes", "");
    assert!(a.effects.is_empty());
}

#[test]
fn preview_uses_unsaved_images_without_publishing() {
    fn collect<'a>(node: &'a Node, images: &mut Vec<&'a str>) {
        if node.kind == "img" {
            images.push(&node.value);
        }
        for child in &node.children {
            collect(child, images);
        }
    }
    let mut a = app();
    a.items[0]["images"] = json!([{"id":"map","alt":"The coastline"}]);
    a.notebook_action("n:edit:item", "");
    a.set("n:cover", "cover-bytes");
    a.set("n:png:map", "map-bytes");
    a.effects.clear();
    a.notebook_action("n:preview", "");
    let editor = a.note_editor();
    let mut images = vec![];
    collect(&editor, &mut images);
    assert_eq!(
        images,
        [
            "data:image/png;base64,cover-bytes",
            "data:image/png;base64,map-bytes"
        ]
    );
    assert!(a.effects.is_empty());
}

#[test]
fn demo_private_notes_stay_out_of_the_real_browser_store_and_shared_items() {
    let mut a = app();
    a.demo = true;
    a.tour.data = json!({"items":a.items});
    a.notebook_load();
    assert!(a.effects.is_empty());
    a.new_note("", "The tide is turning.");
    a.set("n:title", "My observations");
    a.notebook_action("n:home", "");
    a.effects.clear();
    a.notebook_action("n:save", "");
    assert_eq!(a.effects.len(), 1);
    assert_eq!(a.effects[0]["kind"], "save");
    assert_eq!(a.effects[0]["confirm"], true);
    assert!(a.tour.data["localNotes"].is_null());
    let (data, tag, reply) = a.tour.pending.take().expect("staged demo change");
    assert_eq!(data["items"], a.tour.data["items"]);
    assert_eq!(data["localNotes"][0]["visibility"], "private");
    a.tour.data = data;
    a.notebook_reply(&tag, reply);
    assert_eq!(a.notebook.private[0]["title"], "My observations");
    assert!(a.effects.iter().all(|e| e["kind"] != "n:local"));
}

#[test]
fn alert_must_still_identify_the_same_comment() {
    let mut a = app();
    a.items[0]["alerts"] = json!([{"id":"original","seq":75}]);
    a.notebook_action("n:discussion:item:75", "");
    let effect = a.effects.last().expect("read thread");
    assert!(s(effect, "path").ends_with("after=50"));
    let tag = s(effect, "tag").to_owned();
    a.notebook_reply(&tag, json!({"comments":[{"id":"replacement","seq":75}]}));
    assert!(a.notice.contains("unavailable"));
}

#[test]
fn server_limits_reject_without_clearing_the_draft() {
    let mut a = app();
    a.new_note("", "At dusk");
    a.set("n:title", "The tide");
    a.set("n:tags", "x".repeat(65));
    a.effects.clear();
    a.notebook_action("n:save", "");
    assert!(a.notice.contains("tags"));
    assert!(a.effects.is_empty());
    assert_eq!(a.get("n:text"), "At dusk");
}

#[test]
fn undo_attachment_changes_preserves_existing_bytes_and_drops_the_citation() {
    let mut a = app();
    let m = &mut a.items[0];
    m["has_image"] = json!(true);
    m["images"] = json!([{"id":"map","alt":"The coastline"}]);
    m["line"] = json!("line");
    m["session"] = json!("session");
    m["source_version"] = json!(3);
    a.notebook_action("n:edit:item", "");
    a.set("n:remove-cover", true);
    a.set("n:cover", "new");
    a.notebook_action("n:picked-cover", "");
    a.notebook_action("n:clear-cover", "");
    a.set("n:png:map", "updated");
    a.notebook_action("n:clear-image:map", "");
    a.set("n:line", "");
    a.effects.clear();
    a.notebook_action("n:save", "");
    let write = &a.effects[0];
    assert!(s(write, "path").ends_with("/item/illustrated"));
    let body = &write["body"];
    assert!(body.get("png").is_none());
    assert!(body["images"][0].get("png").is_none());
    for field in ["line", "session", "source_version"] {
        assert_eq!(body.get(field), Some(&Value::Null));
    }
}

#[test]
fn demo_file_effect_is_bound_to_the_original_draft_and_survives_tab_reload() {
    fn find(view: &Node, k: &str) -> Option<u32> {
        if view.action == k || view.key == k {
            return Some(view.id);
        }
        view.children.iter().find_map(|child| find(child, k))
    }
    fn click(c: &mut Controller, k: &str) {
        let id = find(&c.view(), k).expect("visible action");
        assert!(c.input(id, "click", ""));
    }
    let mut c = Controller::start(json!({"demo":true,"auto":true,"slot":8}));
    c.effects();
    click(&mut c, "tab:Notebook");
    click(&mut c, "n:new");
    click(&mut c, "n:advanced");
    let stale = find(&c.view(), "n:cover").expect("cover");
    c.input(stale, "click", "");
    assert!(
        c.effects()
            .iter()
            .any(|e| e["kind"] == "file" && e["id"] == stale)
    );
    click(&mut c, "close");
    click(&mut c, "n:new");
    click(&mut c, "n:home");
    click(&mut c, "n:advanced");
    assert!(!c.input(stale, "change", "ignored"));
    for (key, val) in [
        ("n:title", "The chart"),
        ("n:text", "At low tide"),
        ("n:cover", "synthetic-png"),
    ] {
        let id = find(&c.view(), key).expect("draft input");
        c.input(id, "change", val);
    }
    click(&mut c, "n:save");
    let effects = c.effects();
    assert!(
        effects
            .iter()
            .all(|e| e["kind"] != "request" && e["kind"] != "n:local")
    );
    let saved = effects
        .iter()
        .find(|e| e["kind"] == "save" && e["confirm"] == true)
        .expect("durable tab update");
    assert_eq!(saved["data"]["localNotes"][0]["png"], "synthetic-png");
    let mut fresh = Controller::start(json!({"demo":true,"saved":saved,"slot":8}));
    click(&mut fresh, "tab:Notebook");
    assert!(
        find(
            &fresh.view(),
            &format!("n:edit:{}", s(&saved["data"]["localNotes"][0], "id"))
        )
        .is_some()
    );
}

#[test]
fn composer_names_the_document_and_separates_storage_from_audience() {
    fn find<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
        if node.action == key || node.key == key {
            return Some(node);
        }
        node.children.iter().find_map(|child| find(child, key))
    }
    let mut a = app();
    a.new_note("", "The bay");
    let server = a.note_editor();
    assert_eq!(find(&server, "n:home").expect("storage").text, "PWQ Server");
    assert_eq!(
        find(&server, "n:visibility").expect("visibility").value,
        "private"
    );
    assert_eq!(find(&server, "n:save").expect("save").text, "Save note");
    assert_eq!(
        find(&server, "n:bold").expect("Bold").glyph,
        "type-bold.svg"
    );
    a.set("n:kind", "handout");
    let handout = a.note_editor();
    assert_eq!(find(&handout, "n:save").expect("save").text, "Save handout");
    a.demo = true;
    let demo = a.note_editor();
    assert_eq!(
        find(&demo, "n:home").expect("storage").text,
        "Demo · Campaign"
    );
    a.notebook_action("n:home", "");
    let private = a.note_editor();
    assert_eq!(
        find(&private, "n:home").expect("storage").text,
        "Demo · Private"
    );
    assert!(find(&private, "n:visibility").is_none());
}

#[test]
fn member_falls_back_to_private_and_cannot_publish_gm_or_handout_drafts() {
    let mut a = app();
    a.workspace["role"] = json!("player");
    a.profile["default_visibility"] = json!("gm");
    a.new_note("", "The pier.");
    assert_eq!(a.get("n:visibility"), "private");
    a.set("n:title", "Gate");
    a.effects.clear();
    for (scope, kind) in [
        ("gm", "note"),
        ("private", "handout"),
        ("unknown", "note"),
        ("campaign", "unsupported"),
    ] {
        a.set("n:visibility", scope);
        a.set("n:kind", kind);
        a.notebook_action("n:save", "");
        assert!(a.effects.is_empty());
        assert!(a.notebook.confirmation.is_none());
        assert_eq!(a.modal, "n:edit");
        assert_eq!(a.get("n:text"), "The pier.");
    }
}

fn contains_text(node: &Node, label: &str) -> bool {
    node.text.contains(label) || node.children.iter().any(|n| contains_text(n, label))
}

#[test]
fn atlas_routes_follow_visible_links_and_stop_after_revocation() {
    let mut a = app();
    a.tab = "Knowledge".into();
    a.items = vec![
        json!({"kind":"knowledge","id":"town","title":"Town","category":"Location","has_image":true,"version":1,"related":["pier"]}),
        json!({"kind":"handout","id":"pier","title":"Pier","has_image":true,"version":1}),
        json!({"kind":"handout","id":"cellar","title":"Cellar","has_image":true,"version":1}),
    ];
    a.notebook_action(&link_action(&a, "Atlas"), "");
    a.notebook_action("n:journal:map:cellar", "");
    assert_eq!(a.current_journal_id(), "town");
    a.notebook_action("n:journal:map:pier", "");
    assert_eq!(a.current_journal_id(), "pier");
    a.notebook_action("n:journal:map:town", "");
    assert_eq!(a.current_journal_id(), "town");
    a.items[0]["related"] = json!([]);
    a.notebook_action("n:journal:map:pier", "");
    assert_eq!(a.current_journal_id(), "town");
    a.items.remove(1);
    assert!(!contains_text(&a.notebook_view(), "Pier"));
}

#[test]
fn journal_atlas_limits_zoom_and_drops_images_when_grants_or_revisions_change() {
    fn has_class(node: &Node, name: &str) -> bool {
        node.has(name) || node.children.iter().any(|n| has_class(n, name))
    }
    let mut a = app();
    a.tab = "Knowledge".into();
    a.items[0]["has_image"] = json!(true);
    a.items[0]["category"] = json!("Location");
    assert!(!contains_text(&a.notebook_view(), "Atlas"));
    a.items.push(json!({"kind":"knowledge","id":"bay","title":"Bay","category":"Location","has_image":true,"version":4}));
    a.items
        .push(json!({"kind":"handout","id":"pier","title":"Pier","has_image":true,"version":8}));
    a.notebook_action(&link_action(&a, "Atlas"), "");
    assert_eq!(a.current_journal_id(), "bay");
    a.items[1]["text"] = json!("@map(24,70) Lighthouse");
    a.items[1]["secrets"] = json!([{"text":"@map(44,60) Hidden", "revealed":true}]);
    assert!(contains_text(&a.notebook_view(), "View image · Bay"));
    assert!(!has_class(&a.notebook_view(), "atlas-note"));
    assert!(!has_class(&a.notebook_view(), "atlas-window"));
    a.notebook
        .images
        .insert(image_key(&a.items[1], "cover"), "synthetic".into());
    assert!(has_class(&a.notebook_view(), "zoom-1"));
    assert!(has_class(&a.notebook_view(), "atlas-note"));
    assert!(contains_text(&a.notebook_view(), "M1 · Lighthouse"));
    assert!(!contains_text(&a.notebook_view(), "M2 · Hidden"));
    a.notebook_action(&link_action(&a, "3×"), "");
    assert!(has_class(&a.notebook_view(), "zoom-3"));
    a.notebook_action("n:journal:zoom:99", "");
    assert!(has_class(&a.notebook_view(), "zoom-3"));
    a.items[1]["version"] = json!(5);
    assert!(!has_class(&a.notebook_view(), "atlas-window"));
    assert!(!has_class(&a.notebook_view(), "atlas-note"));
    a.items.remove(1);
    assert_eq!(a.current_journal_id(), "pier");
    a.items.pop();
    assert!(a.current_journal_id().is_empty());
    assert!(!contains_text(&a.notebook_view(), "Bay"));
}

#[test]
fn journal_filters_and_links_do_not_change_notebook_selection() {
    let mut a = App {
        demo: true,
        ..Default::default()
    };
    a.enter_demo();
    a.go("Notebook");
    a.notebook.current = "previous".into();
    a.go("Knowledge");
    assert!(contains_text(&a.notebook_view(), "The Hollow Beacon"));
    assert!(contains_text(
        &a.notebook_view(),
        "Was the light already out"
    ));
    a.notebook_action("n:journal:collection:1", "");
    assert!(contains_text(&a.notebook_view(), "Mira Vale"));
    a.notebook_action("n:journal:select", "confirmed");
    assert!(contains_text(&a.notebook_view(), "No matching materials."));
    a.notebook_action("n:journal:select", "");
    a.notebook_action("n:journal:sources", "");
    assert!(contains_text(&a.notebook_view(), "Evidence"));
    a.notebook_action("n:link:dc27250b-fd94-42dd-bce0-ef8b46d9b3b2", "");
    assert!(contains_text(&a.notebook_view(), "The Hollow Beacon"));
    a.set("k:query", "missing ferry");
    assert!(contains_text(&a.notebook_view(), "The missing ferry"));
    assert_eq!(a.notebook.current, "previous");
    a.go("Graph");
    a.open_note("dc27250b-fd94-42dd-bce0-ef8b46d9b3b2");
    assert_eq!(a.tab, "Knowledge");
    assert!(contains_text(&a.notebook_view(), "The Hollow Beacon"));
}

#[test]
fn journal_draft_inherits_active_collection_and_respects_viewer_role() {
    let mut a = app();
    a.tab = "Knowledge".into();
    a.notebook_action("n:journal:collection:4", "");
    a.notebook_action("n:new", "");
    assert_eq!(a.get("n:category"), "Location");
    a.close();
    for tab in ["Graph", "Board", "Timeline"] {
        a.tab = tab.into();
        a.notebook_action("n:new", "");
        assert_eq!(a.get("n:kind"), "knowledge");
        assert_eq!(a.get("n:category"), "Lore");
        a.close();
    }
    a.workspace["role"] = json!("viewer");
    assert!(a.journal_new_entry().is_none());
    a.notebook_action("n:new", "");
    assert!(a.modal.is_empty());
}

#[test]
fn discussion_preview_pins_the_visible_version_and_ignores_stale_replies() {
    let mut a = app();
    a.logged_in = true;
    a.tab = "Knowledge".into();
    a.prepare_journal_discussion();
    a.prepare_journal_discussion();
    assert_eq!(a.effects.len(), 1);
    let tag = s(&a.effects[0], "tag").to_owned();
    let data = json!({"total":1,"comments":[{"seq":1,"text":"Old reply"}]});
    a.notebook_reply(&tag, data.clone());
    assert!(contains_text(&a.notebook_view(), "Old reply"));
    a.items[0]["version"] = json!(8);
    assert!(!contains_text(&a.notebook_view(), "Old reply"));
    a.prepare_journal_discussion();
    a.notebook_reply(&tag, data);
    assert!(!contains_text(&a.notebook_view(), "Old reply"));
    assert_eq!(a.effects.len(), 2);
    a.items.clear();
    a.prepare_journal_discussion();
    assert!(!contains_text(&a.notebook_view(), "Old reply"));
}

#[test]
fn journal_comment_shortcuts_recheck_targets_and_never_post_immediately() {
    for (role, action, expected) in [
        ("owner", "pick:open", "Add reaction"),
        ("owner", "reply:open", "Replying to #2"),
        ("owner", "pick:missing", ""),
        ("viewer", "pick:open", ""),
    ] {
        let mut a = app();
        a.tab = "Knowledge".into();
        a.workspace["role"] = json!(role);
        a.notebook_action(&format!("n:discussion:item:{action}"), "");
        let tag = a
            .effects
            .iter()
            .find_map(|e| {
                s(e, "tag")
                    .ends_with(":load")
                    .then(|| s(e, "tag").to_owned())
            })
            .expect("thread");
        a.notebook_reply(
            &tag,
            json!({"comments":[{"id":"open","seq":2,"text":"At the pier."}]}),
        );
        let modal = a.thread_view();
        if expected.is_empty() {
            assert!(contains_text(&modal, "At the pier."));
        } else {
            assert!(contains_text(&modal, expected), "{action}");
        }
        assert!(
            a.effects
                .iter()
                .all(|e| e["kind"] != "request" || e["method"] == "GET")
        );
    }
}

#[test]
fn a_reader_preview_has_no_edit_fields_and_hides_unpublished_blocks() {
    let mut a = app();
    a.notebook_action("n:edit:item", "");
    a.notebook.members = vec![json!({"user_id":"sam","name":"Sam","role":"member"})];
    a.notebook_action("n:preview", "");
    a.set("n:reader", "sam");
    let preview = a.note_editor();
    assert!(contains_text(&preview, "On the pier"));
    assert!(!contains_text(&preview, "Bell"));
    assert!(!format!("{preview:?}").contains("n:title"));
    a.set("n:visibility", "private");
    assert!(!contains_text(&a.note_editor(), "On the pier"));
}

#[test]
fn drafts_resume_only_in_the_same_session_role_and_revision() {
    let mut a = app();
    a.notebook_action("n:edit:item", "");
    a.set("n:text", "My changes");
    a.close();
    assert!(a.resume_action().is_some());
    a.notebook_action("n:resume", "");
    assert_eq!(a.get("n:text"), "My changes");
    a.close();
    a.workspace["role"] = json!("member");
    assert!(a.resume_action().is_none());
    a.workspace["role"] = json!("owner");
    a.items[0]["version"] = json!(8);
    assert!(a.resume_action().is_none());
}

#[test]
fn private_offline_writing_uses_explicit_encrypted_copies_and_fresh_anchors() {
    for (tab, kind) in [("Notebook", "note"), ("Knowledge", "knowledge")] {
        let mut a = app();
        a.logged_in = true;
        a.tab = tab.into();
        a.items[0]["visibility"] = json!("private");
        a.items[0]["kind"] = json!(kind);
        let original = a.items.clone();
        a.action("x:status", "");
        a.action("x:pause", "");
        assert!(a.campaign_paused());
        assert!(a.items[0].get("secrets").is_none());
        assert_eq!(a.paused_writing().len(), 1);
        a.action("n:edit:item", "");
        let read = a.effects.last().expect("read draft");
        assert_eq!(
            read["scope"],
            json!(["author", "w", "coast", "writing", "item"])
        );
        a.offline_result(&json!({"ticket":read["ticket"],"ok":true,"data":null}).to_string());
        a.effects.clear();
        a.set("n:text", "Draft text");
        a.set("n:block:hidden", "Do not store");
        a.action("n:writing:save", "");
        let write = a.effects.last().expect("save draft");
        assert_eq!(write["op"], "write");
        assert!(!write.to_string().contains("Do not store"));
        let data = write["data"].clone();
        a.offline_result(&json!({"ticket":write["ticket"],"ok":true}).to_string());
        a.action("n:save", "");
        assert!(a.effects.iter().all(|e| e["kind"] != "request"));
        a.close();
        a.action("x:status", "");
        a.action("x:resume", "");
        a.items = original;
        for base in [7, 8] {
            a.items[0]["version"] = json!(base);
            a.action("n:edit:item", "");
            let req = a
                .effects
                .iter()
                .rev()
                .find(|e| e["op"] == "read")
                .expect("reopen");
            a.offline_result(&json!({"ticket":req["ticket"],"ok":true,"data":data}).to_string());
            a.effects.clear();
            assert_eq!(a.get("n:text"), "On the pier");
            a.action("n:writing:restore", "");
            a.action("n:yes", "");
            assert_eq!(
                a.get("n:text"),
                if base == 7 {
                    "Draft text"
                } else {
                    "On the pier"
                }
            );
            assert!(a.effects.is_empty());
            a.close();
        }
    }
}

#[test]
fn writing_drafts_exclude_other_authors_shared_items_and_denied_copies() {
    let mut a = app();
    a.logged_in = true;
    a.items[0]["visibility"] = json!("private");
    let mut other = a.items[0].clone();
    other["author"] = json!("another");
    a.items.push(other);
    let mut shared = a.items[0].clone();
    shared["visibility"] = json!("campaign");
    a.items.push(shared);
    a.retain_writing();
    assert_eq!(a.items.len(), 1);
    a.selected["access"]["copy"] = json!(false);
    a.retain_writing();
    assert!(a.items.is_empty());
}

#[test]
fn pausing_does_not_throw_away_an_ordinary_unsaved_draft() {
    let mut a = app();
    a.logged_in = true;
    a.new_note("", "An unsaved idea");
    a.close();
    assert!(a.resume_action().is_some());
    a.action("x:status", "");
    a.action("x:pause", "");
    assert!(!a.campaign_paused());
    assert!(a.resume_action().is_some());
}

#[test]
fn selected_knowledge_preview_uses_a_unique_current_account_not_character_labels() {
    let mut a = app();
    a.tab = "Knowledge".into();
    a.new_note("", "Buried beneath the lighthouse.");
    a.set("n:title", "Keeper's secret");
    a.set("n:visibility", "selected");
    a.set("n:recipients:one", true);
    let member = json!({"user_id":"one", "name":"Fern", "role":"player", "campaign_id":"coast"});
    a.notebook.members = vec![
        member.clone(),
        json!({"user_id":"two","name":"Fern","role":"owner"}),
        json!({"user_id":"other","name":"Fern","campaign_id":"hills"}),
    ];
    a.effects.clear();
    a.notebook_action("n:preview", "");
    for reader in ["two", "Fern", "other", "one"] {
        a.set("n:reader", reader);
        assert_eq!(
            contains_text(&a.note_editor(), "Keeper's secret"),
            reader == "one"
        );
    }
    a.notebook.members.push(member);
    assert!(!contains_text(&a.note_editor(), "Keeper's secret"));
    a.notebook.members.pop();
    a.selected["campaign_id"] = json!("hills");
    assert!(!contains_text(&a.note_editor(), "Keeper's secret"));
    assert!(a.effects.is_empty());
}

fn private_pair() -> App {
    let mut a = app();
    a.logged_in = true;
    let local = json!({"author":"author","id":a.uid(),"version":3,"kind":"note","local":true,
        "visibility":"private","title":"Harbour","text":"The pier.","tags":["private-tag"],
        "secrets":[{"id":"block","text":"secret text"}],"png":"local cover"});
    let remote = json!({"author":"author","id":a.uid(),"version":8,"kind":"note","visibility":"private",
        "title":"Harbour","text":"Another pier.","private_sync":true,"private_pull":true,
        "has_source":false,"has_image":false,"pending_edits":0,"recipients":[]});
    a.items = vec![remote];
    a.notebook.private = vec![local];
    a.notebook_action(&link_action(&a, "Link private copy"), "");
    assert!(
        a.notebook.binding.is_none(),
        "identical titles are not a binding"
    );
    a
}

fn verify_note(a: &mut App) -> String {
    a.notebook_action("n:bind:apply", "");
    let request = a.effects.pop().expect("catalogue check");
    assert_eq!(request["method"], "GET");
    a.notebook_reply(s(&request, "tag"), json!(a.items));
    let read = a.effects.pop().expect("IndexedDB recheck");
    assert!(read["change"].is_null());
    s(&read, "tag").into()
}

fn reserve_destination() -> (App, Value) {
    let mut a = private_pair();
    a.notebook_action("n:bind:target:new", "");
    a.notebook_action("n:bind:browser:0", "");
    a.notebook_action("n:bind:browser:1", "");
    let check = verify_note(&mut a);
    a.notebook_action(&check, &json!(a.notebook.private).to_string());
    let reservation = a.effects.pop().expect("reserve destination");
    assert_eq!(reservation["kind"], "n:local");
    assert_eq!(reservation["change"]["base"], 3);
    assert_eq!(reservation["change"]["item"]["version"], 4);
    assert!(a.effects.is_empty());
    (a, reservation)
}

#[test]
fn browser_link_private_copy_reuses_the_same_uuid_after_an_interruption() {
    for committed in [false, true] {
        let (mut a, reservation) = reserve_destination();
        let saved = &reservation["change"]["item"];
        let id = s(&saved["only_me"], "server");
        a.notebook_action(s(&reservation, "tag"), "[]");
        let first = a.effects.pop().expect("first publication");
        assert_eq!(
            first["path"],
            format!("{}/{id}/private-sync", a.materials_path())
        );
        // The browser closes without a response. Only IndexedDB survives.
        a.close();
        assert_eq!(a.notebook.private[0], *saved);
        if committed {
            let mut found = a.items[0].clone();
            found["id"] = json!(id);
            found["version"] = json!(1);
            found["text"] = saved["text"].clone();
            found["private_pull"] = json!(false);
            a.items.push(found);
        }
        a.notebook_action(&link_action(&a, "Review private copy"), "");
        assert!(contains_text(
            &a.notebook_modal(),
            "Previous save interrupted"
        ));
        assert!(!contains_text(&a.notebook_modal(), "New Only Me note"));
        assert!(a.effects.is_empty());
        a.notebook_action("n:bind:target:new", "");
        if !committed {
            a.notebook_action("n:bind:browser:0", "");
            a.notebook_action("n:bind:browser:1", "");
        }
        let check = verify_note(&mut a);
        a.notebook_action(&check, &json!(a.notebook.private).to_string());
        let result = a.effects.pop().expect("resume");
        if committed {
            assert_eq!(result["kind"], "n:local");
            let binding = &result["change"]["item"]["only_me"];
            assert_eq!(binding["server"], id);
            assert_eq!(binding["version"], 1);
            assert!(binding.get("pending").is_none());
        } else {
            assert_eq!(result["path"], first["path"]);
            assert_eq!(result["body"], first["body"]);
        }
        assert!(a.effects.is_empty());
    }
}

#[test]
fn browser_link_private_copy_reservation_is_single_use_and_scoped() {
    for changed in [
        "account", "role", "copy", "campaign", "closed", "failed", "ok",
    ] {
        let (mut a, reservation) = reserve_destination();
        let tag = s(&reservation, "tag");
        match changed {
            "account" => a.workspace["user_id"] = json!("other"),
            "role" => a.workspace["role"] = json!("viewer"),
            "copy" => a.selected["access"]["copy"] = json!(false),
            "campaign" => a.selected["campaign_id"] = json!("other"),
            "closed" => a.close(),
            "failed" => a.notebook_action("n:error", "Unavailable"),
            _ => {}
        }
        if changed != "failed" {
            a.notebook_action(tag, "[]");
            a.notebook_action(tag, "[]");
        }
        assert_eq!(a.effects.len(), usize::from(changed == "ok"), "{changed}");
    }
}

#[test]
fn browser_link_private_copy_is_explicit_and_preserves_local_exclusions() {
    let mut a = private_pair();
    a.notebook_action("n:bind:target:new", "");
    a.notebook_action("n:bind:apply", "");
    assert!(a.effects.is_empty());
    a.notebook_action("n:bind:browser:0", "");
    a.notebook_action("n:bind:browser:1", "");
    let check = verify_note(&mut a);
    a.notebook_action(&check, &json!(a.notebook.private).to_string());
    let reserved = a.effects.pop().expect("destination");
    assert_eq!(reserved["kind"], "n:local");
    a.notebook_action(s(&reserved, "tag"), "[]");
    let write = a.effects.pop().expect("publish");
    let body = &write["body"];
    assert_eq!(body["create_only"], true);
    assert_eq!(body["visibility"], "private");
    assert_eq!(body["base"], 0);
    assert_eq!(body["text"], "The pier.");
    for excluded in [
        "private-tag",
        "secret text",
        "local cover",
        s(&a.notebook.private[0], "id"),
    ] {
        assert!(!write.to_string().contains(excluded));
    }
    a.notebook_reply(s(&write, "tag"), json!({"version":1}));
    let change = a.effects.pop().expect("bind")["change"].clone();
    assert_eq!(change["base"], 4);
    let item = &change["item"];
    assert_eq!(item["secrets"], a.notebook.private[0]["secrets"]);
    let link = &item["only_me"];
    assert_eq!(link["author"], "author");
    assert_eq!(link["scope"], a.note_scope());
    assert_eq!(link["local"], item["id"]);
    assert_eq!(link["version"], 1);
    assert_ne!(link["server"], a.items[0]["id"]);
    assert_eq!(
        write["path"],
        format!("{}/{}/private-sync", a.materials_path(), s(link, "server"))
    );
    a.notebook_reply(s(&write, "tag"), json!({"version":1}));
    assert!(a.effects.is_empty());
}

#[test]
fn browser_link_private_copy_rechecks_identity_and_both_revisions() {
    for change in [
        "account",
        "campaign",
        "copy",
        "role",
        "remote",
        "local",
        "private_pull",
        "closed",
    ] {
        let mut a = private_pair();
        a.notebook_action(&format!("n:bind:target:{}", s(&a.items[0], "id")), "");
        a.notebook_action("n:bind:server:1", "");
        let check = verify_note(&mut a);
        let mut rows = a.notebook.private.clone();
        match change {
            "account" => a.workspace["user_id"] = json!("other"),
            "campaign" => a.selected["campaign_id"] = json!("other"),
            "copy" => a.selected["access"]["copy"] = json!(false),
            "role" => a.workspace["role"] = json!("viewer"),
            "remote" => a.items[0]["version"] = json!(9),
            "local" => rows[0]["version"] = json!(4),
            "private_pull" => a.items[0]["private_pull"] = json!(false),
            _ => a.close(),
        }
        a.notebook_action(&check, &json!(rows).to_string());
        assert!(a.effects.is_empty(), "{change}");
    }
}

#[test]
fn browser_link_private_copy_compares_both_sides_to_the_linked_revision() {
    let mut a = private_pair();
    let id = s(&a.items[0], "id").to_owned();
    a.notebook_action(&format!("n:bind:target:{id}"), "");
    a.notebook_action("n:bind:server:1", "");
    let check = verify_note(&mut a);
    a.notebook_action(&check, &json!(a.notebook.private).to_string());
    let local = a.effects.pop().expect("pull");
    assert_eq!(local["kind"], "n:local");
    assert_eq!(local["change"]["item"]["text"], "Another pier.");
    a.close();
    a.notebook.private[0] = local["change"]["item"].clone();
    a.notebook.private[0]["text"] = json!("New browser text");
    a.items[0]["text"] = json!("New server text");
    a.items[0]["title"] = json!("New title");
    a.items[0]["version"] = json!(9);
    a.notebook_action(&link_action(&a, "Review private copy"), "");
    assert!(contains_text(&a.notebook_modal(), "Both changed"));
    assert!(contains_text(&a.notebook_modal(), "Changed on the server"));
    a.notebook_action("n:bind:server:0", "");
    a.notebook_action("n:bind:apply", "");
    assert!(a.effects.is_empty());
    a.notebook_action("n:bind:browser:1", "");
    let check = verify_note(&mut a);
    a.notebook_action(&check, &json!(a.notebook.private).to_string());
    let write = a.effects.pop().expect("reviewed write");
    assert_eq!(write["body"]["base"], 9);
    assert_eq!(write["body"]["title"], "New title");
    assert_eq!(write["body"]["text"], "New browser text");
    assert_eq!(
        write["path"],
        format!("{}/{id}/private-sync", a.materials_path())
    );
}

#[test]
fn empty_knowledge_distinguishes_loading_restrictions_and_filter_results() {
    for tab in ["Knowledge", "Graph"] {
        let mut app = App {
            logged_in: true,
            workspace: json!({"role":"owner","id":"w"}),
            selected: json!({"campaign_id":"c"}),
            ..Default::default()
        };
        app.go(tab);
        let page = |app: &App| {
            if tab == "Knowledge" {
                app.notebook_view()
            } else {
                app.knowledge_view()
            }
        };
        assert!(contains_text(&page(&app), "Loading campaign entries…"));
        app.reply("items", Value::Null);
        assert!(contains_text(
            &page(&app),
            "Campaign entries are unavailable. Check your connection and access."
        ));
        assert!(app.journal_new_entry().is_none());
        app.reply("items", json!([]));
        assert!(contains_text(&page(&app), "No visible entries yet."));
        assert!(app.journal_new_entry().is_some());
        app.workspace["role"] = json!("viewer");
        assert!(contains_text(
            &page(&app),
            "No entries are visible to you in this campaign."
        ));
        assert!(app.journal_new_entry().is_none());
        assert!(!contains_text(&page(&app), "Clear filters"));
        app.reply(
            "items",
            json!([{"id":"a","title":"A lighthouse","kind":"knowledge","category":"Location"}]),
        );
        if tab == "Knowledge" {
            app.notebook_action("n:journal:collection:1", "");
            app.notebook_action("n:journal:select", "confirmed");
        }
        app.set("k:query", "nonexistent");
        assert!(contains_text(&page(&app), "Clear filters"));
        app.action("k:clear-filters", "");
        assert!(app.get("k:query").is_empty());
        assert!(contains_text(&page(&app), "A lighthouse"));
    }
}

#[test]
fn empty_notebook_keeps_status_in_the_phone_index() {
    let mut a = app();
    a.set("n:filter", "not here");
    a.notebook.detail = true;
    a.notebook.unread = true;
    let view = a.notebook_view();
    assert!(!view.has("reading-note"));
    let side = &view.children[0];
    assert!(side.has("note-index"));
    assert!(side.children.iter().any(|v| v.action == "n:clear-filters"));
    a.notebook_action("n:clear-filters", "");
    assert!(!a.notebook.unread && !a.notebook.detail);
    assert_eq!(a.get("n:filter"), "");
    assert!(
        a.notebook_view().children[0]
            .children
            .iter()
            .any(|v| v.has("note-result"))
    );
    a.items.clear();
    use knowledge::LibraryStatus::*;
    for (status, expected) in [
        (Loading, "Loading campaign entries…"),
        (
            Unavailable,
            "Campaign entries are unavailable. Check your connection and access.",
        ),
        (Ready, "No visible entries yet."),
    ] {
        a.knowledge.status = status;
        let view = a.notebook_view();
        let notice = view.children[0].children.last().expect("status");
        assert_eq!(notice.message, Some(expected));
        assert!(notice.has("library-notice"));
        assert!(!notice.glyph.is_empty());
    }
}

#[test]
fn browser_outlines_use_the_current_category_without_overwriting_drafts() {
    let mut a = app();
    a.new_note("", "");
    a.set("n:kind", "knowledge");
    a.set("n:category", "Quest");
    a.labels = json!({"Objectives": "Ziele"});
    a.notebook_action("n:outline", "");
    assert_eq!(a.get("n:text"), "## Ziele\n\n## Progress\n\n## Rewards\n\n");
    a.set("n:text", "A private paragraph");
    a.set("n:category", "Location");
    a.notebook_action("n:outline", "");
    assert_eq!(a.get("n:text"), "A private paragraph");
    a.set("n:text", "");
    a.set("n:category", "Unknown");
    a.notebook_action("n:outline", "");
    assert_eq!(a.get("n:text"), "");
    a.set("n:category", "Quest");
    a.notebook.anchor.base = 1;
    a.notebook_action("n:outline", "");
    assert_eq!(a.get("n:text"), "");
}

#[test]
fn outlines_for_notes_and_handouts_preserve_the_existing_audience_and_draft() {
    for (kind, key) in [("note", "Summary"), ("handout", "Description")] {
        let mut a = app();
        a.new_note("", "");
        a.set("n:kind", kind);
        a.set("n:visibility", "private");
        a.notebook_action("n:outline", "");
        assert!(a.get("n:text").starts_with(&format!("## {key}")));
        assert_eq!(a.get("n:visibility"), "private");
        a.set("n:text", "Work in progress");
        a.notebook_action("n:outline", "");
        assert_eq!(a.get("n:text"), "Work in progress");
    }
}

#[test]
fn notebook_kinds_intersect_search_and_unread_and_never_trap_a_link_target() {
    let mut a = app();
    a.items
        .push(json!({"kind":"handout","title":"The harbour chart","id":"chart","unread":1}));
    a.items
        .push(json!({"kind":"knowledge","title":"The harbour master","id":"master","unread":1}));
    a.workspace["role"] = json!("viewer");
    a.notebook_action("n:kind:handout", "");
    let view = a.notebook_view();
    assert!(contains_text(&view, "The harbour chart"));
    assert!(!contains_text(&view, "The harbour master"));
    assert!(!contains_text(&view, "On the pier"));
    a.notebook_action("n:unread", "");
    a.set("n:filter", "pier");
    assert!(contains_text(&a.notebook_view(), "No matching materials."));
    a.notebook_action("n:clear-filters", "");
    assert!(contains_text(&a.notebook_view(), "The harbour master"));
    a.notebook_action("n:kind:note", "");
    assert!(!contains_text(&a.notebook_view(), "The harbour chart"));
    a.notebook_action("n:link:chart", "");
    assert!(a.notebook.detail);
    assert_eq!(a.notebook.kind, None);
    assert_eq!(a.notebook.current, "chart");
    a.notebook_action("n:kind:handout", "");
    let items = a.items.clone();
    a.open_note("item");
    a.reply("items", json!(items));
    assert!(contains_text(&a.notebook_view(), "On the pier"));
}

#[test]
fn notebook_citation_excerpts_require_the_current_authorised_recording_revision() {
    let mut a = app();
    let note = &mut a.items[0];
    note["session"] = json!("session");
    note["source_version"] = json!(3);
    note["citations"] = json!([{"line":"line","time":"19:10"}]);
    assert!(contains_text(&a.notebook_view(), "The pier."));
    assert!(contains_text(&a.notebook_view(), "Noor"));
    for permission in ["copy", "transcript"] {
        a.selected["access"][permission] = json!(false);
        assert!(!contains_text(&a.notebook_view(), "The pier."));
        a.selected["access"][permission] = json!(true);
    }
    for version in [json!(4), Value::Null] {
        a.transcript["version"] = version;
        assert!(!contains_text(&a.notebook_view(), "The pier."));
    }
    a.transcript["version"] = json!(3);
    a.transcript["id"] = json!("different");
    assert!(!contains_text(&a.notebook_view(), "The pier."));
}

#[test]
fn writing_index_lists_only_authorised_drafts_without_reading_bodies() {
    let mut a = app();
    a.logged_in = true;
    a.items = (0..8)
        .map(|i| {
            json!({
                "author":"author","id":format!("entry{i}"),"version":7,
                "visibility":"private","kind":if i == 7 { "knowledge" } else { "note" },
                "title":format!("Post {i}"),"text":"Hidden body"
            })
        })
        .collect();
    a.prune_writing();
    let purge = a.effects.pop().expect("Reconcile current document keys");
    assert!(!purge.to_string().contains("Hidden body"));
    let ids = purge["keep"].clone();
    a.offline_result(&json!({"ticket":purge["ticket"],"ok":true,"data":ids}).to_string());
    a.tab = "Home".into();
    a.action("home:inbox:drafts", "");
    let inbox = format!("{:?}", a.campaign_inbox(false));
    assert!(inbox.contains("Browser drafts · 8"));
    assert!(inbox.contains("home:draft:entry7"));
    assert!(!inbox.contains("Hidden body"));
    a.items[7]["author"] = json!("other");
    a.action("home:draft:entry7", "");
    assert!(a.modal.is_empty());
    a.items[7]["author"] = json!("author");
    a.action("home:draft:entry7", "");
    assert_eq!(a.modal, "n:edit");
    assert!(
        a.effects
            .iter()
            .any(|e| e["op"] == "read" && e["scope"][4] == "entry7")
    );
    a.effects.clear();
    a.close();
    a.tab = "Notebook".into();
    a.action("x:status", "");
    let page = a.writing_overview();
    assert_eq!(page[0].children[1].text, "Post 0");
    assert_eq!(page[0].children[6].text, "Post 5");
    a.action("n:writing:next", "");
    let page = a.writing_overview();
    assert_eq!(page[0].children[1].text, "Post 6");
    assert_eq!(page[0].children.len(), 3);
    a.tab = "Knowledge".into();
    assert_eq!(a.writing_overview()[0].children[1].text, "Post 7");
    a.items[7]["author"] = json!("someone else");
    assert!(a.writing_overview().is_empty());
    a.tab = "Notebook".into();
    a.selected["campaign_id"] = json!("other");
    assert!(a.writing_overview().is_empty());
    a.selected["campaign_id"] = json!("coast");
    a.selected["access"]["copy"] = json!(false);
    assert!(a.writing_overview().is_empty());
    assert!(a.effects.is_empty());
}

#[test]
fn same_revision_draft_cannot_replace_unreviewed_typing() {
    for timing in ["read", "confirmation"] {
        let mut a = app();
        a.logged_in = true;
        a.items[0]["visibility"] = json!("private");
        a.action("n:edit:item", "");
        let ticket = a
            .effects
            .iter()
            .find(|e| e["op"] == "read")
            .expect("draft request")["ticket"]
            .clone();
        a.effects.clear();
        let data = json!({"stamp":"saved","base":7,
            "original":{"title":"Harbour","text":"On the pier"},
            "title":"Harbour","text":"Secure the pier"});
        if timing == "read" {
            a.set("n:title", "New title");
        }
        a.offline_result(&json!({"ticket":ticket,"ok":true,"data":data}).to_string());
        a.action("n:writing:restore", "");
        if timing == "confirmation" {
            assert!(a.notebook.confirmation.is_some());
            a.set("n:title", "New title");
        } else {
            assert!(a.notebook.confirmation.is_none());
        }
        a.action("n:yes", "");
        assert_eq!(a.get("n:title"), "New title");
        assert_eq!(a.get("n:text"), "On the pier");
        assert!(contains_text(&a.notebook_modal(), "Use draft"));
        a.action("n:writing:text", "");
        a.action("n:writing:stage", "");
        assert!(a.notebook.confirmation.is_some());
        a.set("n:text", "Later edit");
        a.action("n:yes", "");
        assert_eq!(a.get("n:text"), "Later edit");
        a.action("n:writing:text", "");
        a.action("n:writing:stage", "");
        a.action("n:yes", "");
        assert_eq!(a.get("n:text"), "Secure the pier");
        assert_eq!(a.get("n:title"), "New title");
        assert!(a.effects.is_empty());
    }
}

#[test]
fn three_way_private_draft_stages_only_reviewed_fields_at_the_authorised_revision() {
    for invalidate in ["", "version", "copy", "account", "visibility"] {
        let mut a = app();
        a.logged_in = true;
        a.items[0]["title"] = json!("Updated title");
        a.items[0]["visibility"] = json!("private");
        a.action("n:edit:item", "");
        let read = a
            .effects
            .iter()
            .rev()
            .find(|e| e["op"] == "read")
            .expect("authorised draft read");
        let data = json!({
            "stamp":"saved","base":6,
            "original":{"title":"Harbour","text":"Keep watch"},
            "title":"Harbour","text":"Secure the pier"
        });
        a.offline_result(&json!({"ticket":read["ticket"],"ok":true,"data":data}).to_string());
        a.effects.clear();
        a.action("n:writing:title", "");
        a.action("n:writing:stage", "");
        assert!(a.notebook.confirmation.is_none());
        a.action("n:writing:text", "");
        a.action("n:writing:stage", "");
        assert!(a.notebook.confirmation.is_some());
        assert_eq!(a.get("n:text"), "On the pier");
        match invalidate {
            "version" => a.items[0]["version"] = json!(8),
            "copy" => a.selected["access"]["copy"] = json!(false),
            "account" => a.workspace["user_id"] = json!("another"),
            "visibility" => a.items[0]["visibility"] = json!("campaign"),
            _ => {}
        }
        a.action("n:yes", "");
        assert_eq!(
            a.get("n:text"),
            if invalidate.is_empty() {
                "Secure the pier"
            } else {
                "On the pier"
            }
        );
        assert_eq!(a.get("n:title"), "Updated title");
        assert!(a.effects.is_empty());
    }
}

#[test]
fn table_cells_remain_plain_text_and_do_not_swallow_images() {
    let note = json!({"text":"| Port | Toll |\n|---|---|\n| <b>Quay</b> | 3 |\nAfter"});
    let prose = app().note_prose(&note);
    let table = &prose[0].children[0];
    assert_eq!(table.kind, "table");
    assert_eq!(table.children[0].children[0].children[0].kind, "th");
    assert_eq!(
        table.children[1].children[0].children[0].text,
        "<b>Quay</b>"
    );
    assert_eq!(prose[1].text, "After");
}

#[test]
fn graph_links_stage_only_the_authors_visible_choices_across_search_and_pages() {
    fn count(n: &Node, prefix: &str) -> usize {
        usize::from(n.key.starts_with(prefix))
            + n.children.iter().map(|c| count(c, prefix)).sum::<usize>()
    }
    let mut a = app();
    a.tab = "Graph".into();
    for i in 0..40 {
        a.items
            .push(json!({"id":format!("k{i}"), "title":format!("Place {i}")}));
    }
    a.items[0]["related"] = json!(["k39"]);
    let action = a.link_editor(&a.items[0]).expect("own note").action;
    a.action(&action, "");
    assert_eq!(a.modal, "n:edit");
    assert_eq!(count(&a.notebook_modal(), "n:related:"), 24);
    a.action("n:more-links", "");
    assert_eq!(count(&a.notebook_modal(), "n:related:"), 40);
    a.set("n:find-link", "place 12");
    assert_eq!(count(&a.notebook_modal(), "n:related:"), 1);
    assert_eq!(a.get("n:related:k39"), "true");
    a.action("n:discard", "");
    assert_eq!(a.tab, "Graph");
    a.items[0]["author"] = json!("other");
    assert!(a.link_editor(&a.items[0]).is_none());
    a.action(&action, "");
    assert!(a.modal.is_empty());
}

#[test]
fn graph_saves_typed_relationships_only_on_reviewed_private_knowledge() {
    let mut a = app();
    a.tab = "Graph".into();
    a.items = vec![
        json!({"id":"item","author":"author","version":7,"visibility":"private","kind":"knowledge","title":"Harbour","text":"Protected","private_sync":true,"related":["bay"],"private_relations":{"bay":"appearsIn"}}),
        json!({"id":"bay","author":"author","title":"Bay","visibility":"private","kind":"knowledge","private_sync":true}),
    ];
    let action = a.link_editor(&a.items[0]).expect("link").action;
    a.action(&action, "");
    assert_eq!(a.get("n:related:bay"), "appearsIn");
    a.labels = json!({"None":"Keine", "Owns":"Besitzt"});
    fn has_option(node: &Node, expected: &str) -> bool {
        node.options.iter().any(|choice| choice.label == expected)
            || node
                .children
                .iter()
                .any(|child| has_option(child, expected))
    }
    let modal = a.notebook_modal();
    assert!(has_option(&modal, "Keine") && has_option(&modal, "Besitzt"));
    assert!(contains_text(&a.notebook_modal(), "Bay"));
    a.set("n:related:bay", "owns");
    a.set("n:visibility", "campaign");
    assert!(a.save_note(false).is_err());
    a.set("n:visibility", "private");
    a.items[1]["private_sync"] = json!(false);
    assert!(a.save_note(false).is_err());
    a.items[1]["private_sync"] = json!(true);
    a.save_note(false).expect("save reviewed type");
    let effect = a.effects.pop().expect("request");
    assert!(s(&effect, "path").ends_with("/item/private-sync"));
    assert_eq!(effect["body"]["base"], 7);
    assert_eq!(effect["body"]["expected_related"], json!(["bay"]));
    assert_eq!(effect["body"]["private_relations"], json!({"bay":"owns"}));
}

#[test]
fn markers_stage_body_only_and_recheck_the_cover_revision() {
    let mut a = app();
    a.items[0]["kind"] = json!("handout");
    a.items[0]["has_image"] = json!(true);
    a.notebook_action("n:edit:item", "");
    a.notebook_action("n:advanced", "");
    a.notebook_action("n:markers", "");
    a.set("n:map-label", "Wharf");
    a.set("n:point", "21,63");
    a.notebook_action("n:pin", "");
    assert_eq!(a.get("n:text"), "On the pier");
    a.notebook
        .images
        .insert(image_key(&a.items[0], "cover"), "aA==".into());
    a.notebook_action("n:pin", "");
    assert_eq!(a.get("n:text"), "On the pier\n@map(21,63) Wharf");
    assert!(contains_text(&a.notebook_modal(), "M1 · Wharf"));
    a.items[0]["version"] = json!(8);
    a.notebook_action("n:unpin:0", "");
    assert_eq!(a.get("n:text"), "On the pier\n@map(21,63) Wharf");
    a.items[0]["version"] = json!(7);
    a.notebook_action("n:unpin:0", "");
    assert_eq!(a.get("n:text"), "On the pier\n");
}

#[test]
fn empty_reader_has_one_scoped_creation_action_per_allowed_kind() {
    let mut a = app();
    a.items.clear();
    a.knowledge.status = knowledge::LibraryStatus::Ready;
    for role in ["viewer", "player", "editor", "owner"] {
        a.workspace["role"] = json!(role);
        let view = a.notebook_view();
        assert!(view.has("notebook-empty"));
        assert_eq!(contains_text(&view, "New note"), role != "viewer");
        assert!(!a.notebook_actions().iter().any(|n| n.action == "n:new"));
        assert_eq!(contains_text(&view, "New handout"), a.editor());
        a.notebook_action("n:new:handout", "");
        if a.editor() {
            assert_eq!(a.get("n:kind"), "handout");
            a.close();
        } else {
            assert!(a.modal.is_empty());
        }
    }
    a.knowledge.status = knowledge::LibraryStatus::Unavailable;
    assert!(!a.notebook_view().has("notebook-empty"));
}
