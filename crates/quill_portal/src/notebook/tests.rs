use super::*;

fn app() -> App {
    let mut app = App {
        tab: "Notebook".into(),
        workspace: json!({"id":"w","user_id":"author","role":"gm"}),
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
            "owner" => a.workspace["role"] = json!("owner"),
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
    a.workspace["role"] = json!("gm");
    a.notebook_action("n:secret:item:hidden", "");
    a.notebook_action("n:yes", "");
    assert_eq!(a.effects.len(), 1);
    assert_eq!(a.effects[0]["body"], json!({"base":8,"revealed":true}));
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
    assert!(contains_text(&a.notebook_view(), "View image · Bay"));
    assert!(!has_class(&a.notebook_view(), "atlas-window"));
    a.notebook
        .images
        .insert(image_key(&a.items[1], "cover"), "synthetic".into());
    assert!(has_class(&a.notebook_view(), "zoom-1"));
    a.notebook_action(&link_action(&a, "3×"), "");
    assert!(has_class(&a.notebook_view(), "zoom-3"));
    a.notebook_action("n:journal:zoom:99", "");
    assert!(has_class(&a.notebook_view(), "zoom-3"));
    a.items[1]["version"] = json!(5);
    assert!(!has_class(&a.notebook_view(), "atlas-window"));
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
        ("gm", "pick:open", "Add reaction"),
        ("gm", "reply:open", "Replying to #2"),
        ("gm", "pick:missing", ""),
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
    a.workspace["role"] = json!("gm");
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
        json!({"user_id":"two","name":"Fern","role":"gm"}),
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
    assert_eq!(change["base"], 3);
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
