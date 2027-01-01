use super::*;
fn workspace() -> App {
    App {
        logged_in: true,
        workspace: json!({"id":"w","user_id":"me","role":"owner"}),
        catalog: json!({"sessions":[{"campaign_id":"c","campaign":"Coast"}]}),
        ..App::default()
    }
}
fn request(app: &App) -> &Value {
    app.effects
        .iter()
        .rev()
        .find(|e| e["kind"] == "request")
        .expect("outbound request")
}
#[test]
fn demo_login_errors_never_request_credentials_from_the_server() {
    let mut app = App {
        demo: true,
        ..App::default()
    };
    app.accounts_start(json!({"signin":"abc","authenticated":true,"secure":true}));
    app.set("username", "demo");
    app.set("password", "wrong");
    app.accounts_action("a:login", "");
    assert!(!app.logged_in);
    assert!(app.get("password").is_empty());
    assert!(app.effects.is_empty());
    app.logged_in = true;
    app.accounts_action("a:security", "");
    assert_eq!(app.modal, "a:security");
    assert!(app.effects.is_empty());
}
#[test]
fn invitation_does_not_autojoin_after_registration() {
    let mut app = App::default();
    let code = "e".repeat(64);
    app.accounts_start(json!({"origin":"https://synthetic.example","invite":code}));
    app.accounts_action("a:signup", "");
    app.set("username", "piper");
    app.set("password", "synthetic fixture");
    app.accounts_action("a:register", "");
    assert_eq!(request(&app)["path"], "/register");
    assert_eq!(request(&app)["body"]["defer_join"], true);
    app.accounts_reply("a:login", json!({"token":"test"}));
    app.accounts_reply("a:spaces", json!([]));
    assert_eq!(request(&app)["path"], "/join/preview");
    app.accounts_reply("a:preview", json!({"workspace":"Coast"}));
    assert_eq!(app.modal, "a:review");
    app.accounts_action("a:decline", "");
    assert_eq!(request(&app)["path"], "/join/decline");
    assert_eq!(request(&app)["body"]["invitation"], code);
}
#[test]
fn stale_qr_login_is_ignored() {
    let mut app = App::default();
    app.accounts_action("a:provider:qr", "");
    app.accounts_action("a:provider:qr", "");
    app.accounts_reply("a:exchange:1", json!({"token":"expired"}));
    assert!(!app.logged_in);
    app.close();
    app.accounts_reply("a:exchange:2", json!({"token":"closed"}));
    assert!(!app.logged_in);
}
#[test]
fn notebook_only_catalogue_never_creates_a_real_session() {
    let mut app = workspace();
    app.accounts_refresh();
    app.accounts_refresh();
    app.accounts_reply(
        "a:catalog:2",
        json!({"notebooks":[{"campaign_id":"c","campaign":"Coast"}],"sessions":[]}),
    );
    app.accounts_reply("a:catalog:1", json!({"sessions":[]}));
    assert_eq!(app.selected["access"]["transcript"], false);
    assert_eq!(app.selected["id"], "notebook/c");
    app.accounts_action("a:session:notebook/c", "");
    assert_eq!(app.tab, "Notebook");
    assert!(
        !app.effects
            .iter()
            .any(|e| s(e, "path").contains("/sessions/notebook/"))
    );
}
#[test]
fn restrictive_policy_round_trips_without_broadening_and_publication_requires_confirmation() {
    let mut app = workspace();
    app.accounts_action("a:access:c", "");
    app.accounts_reply(
        "a:access",
        json!({"sessions":[{"id":"s","name":"Fog","tracks":["east"]}],"members":[{"user_id":"u","name":"A","role":"editor","policy":{"tracks":["west"],"sessions":[],"revision":"r","copy":true,"edit":true,"transcript":true,"audio":false,"publish":false}}]}),
    );
    app.set("publish", true);
    app.accounts_action("a:save-grant", "");
    assert_eq!(request(&app)["method"], "GET");
    app.set("confirm-publish", true);
    app.accounts_action("a:save-grant", "");
    assert_eq!(request(&app)["path"], "/workspaces/w/campaigns/c/access/u");
    assert_eq!(
        request(&app)["body"],
        json!({"role":"editor","tracks":["west"],"sessions":[],"revision":"r","copy":true,"edit":true,"transcript":true,"audio":false,"publish":true})
    );
}
#[test]
fn deleting_a_campaign_needs_owner_and_explicit_confirmation() {
    let mut app = workspace();
    app.accounts_action("a:leave:c", "");
    app.accounts_reply("a:leave", json!([{"user_id":"me","campaign_owner":true}]));
    app.set("owner", "delete");
    app.accounts_action("a:leave-confirm", "");
    assert_eq!(request(&app)["method"], "GET");
    app.set("confirmation", "DELETE");
    app.accounts_action("a:leave-confirm", "");
    assert_eq!(
        request(&app)["body"],
        json!({"action":"delete","confirmation":"DELETE"})
    );
}

#[test]
fn account_effects_require_current_context_but_latest_catalogue_survives_modal_open() {
    let mut app = workspace();
    app.accounts_refresh();
    let (generation, epoch) = (app.generation, app.form_epoch);
    app.accounts_action("a:access:c", "");
    assert!(!app.accounts_current("a:access", generation, epoch));
    assert!(app.accounts_current("a:catalog:1", generation, epoch));
    app.accounts_refresh();
    assert!(!app.accounts_current("a:catalog:1", generation, epoch));
}

#[test]
fn socket_changes_preserve_drafts_until_access_changes() {
    let mut app = workspace();
    let row = json!({"id":"c/s","campaign_id":"c","campaign":"Coast","access":{"edit":true}});
    app.selected = row.clone();
    app.open("n:edit");
    app.set("title", "Unfinished");
    app.apply_catalog(json!({"sessions":[row]}));
    assert_eq!(app.get("title"), "Unfinished");
    let mut restricted = row;
    restricted["access"]["edit"] = Value::Bool(false);
    app.apply_catalog(json!({"sessions":[restricted]}));
    assert!(app.modal.is_empty());
    assert!(app.fields.is_empty());
}

#[test]
fn peer_can_only_accept_its_own_preview_once() {
    let mut app = workspace();
    let code = "a".repeat(64);
    let event =
        |action: &str, key: &str| json!({"id":7,"action":action,"invitation":key}).to_string();
    app.accounts_action("a:channel", &event("accept", &code));
    assert!(app.effects.is_empty());
    app.accounts_action("a:channel", &event("preview", &code));
    assert_eq!(request(&app)["path"], "/join/preview");
    app.accounts_reply("a:peer:7:preview", json!({"workspace":"Coast"}));
    app.accounts_action("a:channel", &event("accept", &"b".repeat(64)));
    assert_eq!(request(&app)["path"], "/join/preview");
    app.accounts_action("a:channel", &event("accept", &code));
    assert_eq!(request(&app)["path"], "/join");
    let count = app.effects.len();
    app.accounts_action("a:channel", &event("accept", &code));
    assert_eq!(app.effects.len(), count);
}
#[test]
fn replacing_a_link_invalidates_the_old_preview_without_dropping_other_forms() {
    let mut app = workspace();
    app.accounts_action("a:fragment", &"a".repeat(64));
    let first = app.form_epoch;
    app.accounts_action("a:fragment", &"b".repeat(64));
    assert!(!app.accounts_current("a:preview", app.generation, first));
    app.open("a:new-workspace");
    app.set("name", "Coast");
    app.accounts_action("a:fragment", &"c".repeat(64));
    assert_eq!(app.get("name"), "Coast");
    assert_eq!(app.modal, "a:new-workspace");
}
#[test]
fn new_tab_requires_an_explicit_decision_and_never_receives_a_token() {
    let mut app = App::default();
    let key = "a".repeat(64);
    app.accounts_action("a:fragment", &key);
    app.accounts_action("a:found", "");
    app.accounts_action("a:result", r#"{"result":{"workspace":"Coast"}}"#);
    assert_eq!(app.modal, "a:review");
    assert!(!app.logged_in);
    assert!(
        app.effects
            .iter()
            .all(|e| e["kind"] != "request" && e["message"]["action"] != "accept")
    );
    app.accounts_action("a:accept", "");
    assert!(
        app.effects
            .iter()
            .any(|e| e["message"]["action"] == "accept" && e["message"]["invitation"] == key)
    );
    app.accounts_action("a:result", r#"{"result":{"id":"w"}}"#);
    assert!(app.modal.is_empty() && app.accounts.invite.is_empty() && !app.logged_in);
}

#[test]
fn signed_out_avatar_opens_login_without_submitting() {
    let mut app = App::default();
    let header = app.accounts_header();
    assert_eq!(header[0].children[0].text, "?");
    app.accounts_action("a:menu", "");
    let menu = app.accounts_header();
    assert_eq!(menu[0].children[1].children[0].action, "a:show-login");
    app.accounts_action("a:show-login", "");
    assert!(app.accounts.focus_login);
    assert!(app.effects.is_empty());
    assert!(!app.accounts.menu);
}

#[test]
fn account_draft_is_versioned_but_zoom_never_leaves_this_browser() {
    let mut app = workspace();
    app.tab = "Home".into();
    let profile = json!({"display_name":"Robin","default_visibility":"private","version":3,"preferences":{"theme":"Moonmint","vision":"protanopia"}});
    app.accounts_reply("a:preferences", profile.clone());
    assert!(app.modal.is_empty());
    assert_eq!(app.tab, "Preferences");
    assert_eq!(app.get("theme"), "Moonmint");
    app.set("interface_zoom", "120");
    app.set("transcript_zoom", "140");
    app.set("vision", "tritanopia");
    app.accounts_action("a:save-preferences", "");
    let body = &request(&app)["body"];
    assert_eq!(body["base"], 3);
    assert_eq!(body["preferences"]["vision"], "tritanopia");
    assert!(!body.to_string().contains("zoom"));
    app.accounts_error("a:saved-preferences", 409, "Conflict");
    assert!(app.accounts.saving.is_none());
    assert_eq!(app.profile, profile);
    assert_eq!(app.zoom.0, [100, 100]);
    app.accounts_action("a:save-preferences", "");
    app.accounts_reply("a:saved-preferences", json!({"version":4}));
    assert_eq!(app.tab, "Home");
    assert_eq!(app.profile["preferences"]["theme"], "Moonmint");
    assert_eq!(app.zoom.0, [120, 140]);
    app.logout();
    assert!(app.profile.is_null());
    assert_eq!(app.zoom.0, [120, 140]);
}

#[test]
fn registration_uses_the_pending_url_and_login_lists_only_enabled_providers() {
    let mut app = App::default();
    app.accounts_start(json!({"secure":true}));
    app.accounts_reply("a:providers", json!({"enabled":["discord", "unexpected"]}));
    let login = app.accounts_login();
    let form = login.children.last().expect("sign in");
    let actions = form
        .children
        .iter()
        .filter(|n| !n.action.is_empty())
        .map(|n| n.action.as_str())
        .collect::<Vec<_>>();
    assert_eq!(actions, ["a:login", "a:provider:discord", "a:provider:qr"]);
    app.set("username", "robin");
    app.set("password", "synthetic fixture");
    app.set("invitation", "a".repeat(64));
    app.effects.clear();
    app.accounts_action("a:register", "");
    assert!(app.effects.is_empty());
    app.accounts_reply("a:policy", json!({"require_invitation":false}));
    app.accounts_action("a:signup", "");
    app.set("password", "synthetic fixture");
    app.accounts_action("a:register", "");
    assert_eq!(request(&app)["path"], "/register");
    assert!(request(&app)["body"].get("invitation").is_none());
}

#[test]
fn first_catalogue_preserves_account_requests_and_drafts() {
    for pending in [true, false] {
        let mut app = workspace();
        app.catalog = Value::Null;
        app.tab = "Home".into();
        if !pending {
            app.accounts_reply("a:preferences", json!({"version":2}));
            app.set("vision", "protanopia");
        }
        let stamp = (app.generation, app.form_epoch);
        app.apply_catalog(json!({"sessions":[{"campaign_id":"c","id":"s"}]}));
        assert!(app.accounts_current("a:preferences", stamp.0, stamp.1));
        if !pending {
            assert_eq!(app.get("vision"), "protanopia");
        }
    }
}

#[test]
fn invitations_only_request_email_on_explicit_send_and_keep_a_manual_fallback() {
    let mut app = workspace();
    app.accounts_action("a:invite:c", "");
    app.set("invite-email", "guest@example.org");
    app.accounts_action("a:send-invitation", "");
    assert!(app.effects.is_empty());
    app.workspace["smtp_enabled"] = true.into();
    app.accounts_action("a:create-invitation", "");
    assert!(request(&app)["body"].get("email").is_none());
    app.accounts_action("a:send-invitation", "");
    assert!(request(&app)["body"].get("email").is_none());
    app.accounts_error("a:invited", 400, "Invalid invitation");
    app.accounts_action("a:send-invitation", "");
    assert_eq!(request(&app)["body"]["email"], "guest@example.org");
    app.accounts_reply(
        "a:invited",
        json!({"email_sent":false,"invitation":"abc","id":"xyz"}),
    );
    assert_eq!(app.get("delivery"), "false");
    assert!(app.get("key").ends_with("/#invite=abc"));
}

#[test]
fn signup_is_a_separate_validated_form_and_never_submits_login_values() {
    let mut app = App::default();
    app.accounts_reply("a:policy", json!({"require_invitation":false}));
    app.set("username", "invalid name");
    app.set("password", "synthetic login password");
    app.accounts_action("a:signup", "");
    assert!(app.accounts.registering && app.get("password").is_empty());
    assert!(app.effects.is_empty());
    app.accounts_action("a:register", "");
    assert!(app.accounts.invalid_username && app.accounts.invalid_password);
    assert!(app.effects.is_empty());
    app.accounts_action("a:signin", "");
    assert!(!app.accounts.registering && !app.accounts.invalid_username);
    app.accounts_action("a:register", "");
    assert!(app.effects.is_empty());
}

fn contains(root: &Node, phrase: &str) -> bool {
    root.text.contains(phrase) || root.children.iter().any(|child| contains(child, phrase))
}

#[test]
fn security_admin_and_campaign_have_disjoint_authorised_surfaces() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts_action("a:security", "");
    assert!(contains(&app.accounts_view(), "Devices"));
    assert!(!contains(&app.accounts_view(), "Invite member"));
    assert!(
        app.effects
            .iter()
            .all(|e| !s(e, "path").contains("/workspaces"))
    );
    app.accounts_action("a:password", "");
    assert_eq!(
        app.accounts_modal().children[0].children[0].text,
        "Change password"
    );
    app.close();
    app.accounts_action("a:workspace-admin", "");
    assert!(contains(&app.accounts_view(), "Invite member"));
    assert!(!contains(&app.accounts_view(), "Change password"));
    app.accounts_action("a:campaign-admin", "");
    assert!(contains(&app.accounts_view(), "Session access"));
    assert!(!contains(&app.accounts_view(), "Register worker"));
    app.workspace["role"] = json!("viewer");
    assert!(!contains(&app.accounts_view(), "Session access"));
    assert!(!contains(&app.accounts_view(), "Leave campaign"));
    app.accounts_action("a:section:membership", "");
    assert!(contains(&app.accounts_view(), "Leave campaign"));
    assert!(!contains(
        &app.accounts_view(),
        "Transfer or delete campaign"
    ));
    app.accounts.qr = true;
    app.accounts_action("a:security", "");
    app.restore_route("workspace-admin");
    app.accounts_action("a:campaign-admin", "");
    assert_eq!(app.tab, "Settings");
}

#[test]
fn invitation_filter_preserves_scope_and_bulk_expiry_requires_live_preview() {
    let mut app = workspace();
    app.accounts_action(&format!("a:pending:{WORKSPACE_ONLY}"), "");
    app.accounts_reply("a:pending", json!([]));
    assert!(contains(&app.accounts_modal(), "Invitation scope"));
    app.set("pending-scope", "unknown");
    app.accounts_action("a:filter-pending", "");
    assert_eq!(app.modal, "a:pending");
    app.set("pending-scope", "c");
    app.accounts_action("a:filter-pending", "");
    assert_eq!(
        request(&app)["path"],
        "/workspaces/w/invitations?campaign_id=c"
    );
    app.accounts_reply(
        "a:pending",
        json!([{"id":"i","hold_sessions":true,"expires":"2026-01-04T08:00:00Z"}]),
    );
    assert!(contains(&app.accounts_modal(), "No session access"));
    app.accounts_action("a:expire", "");
    app.accounts_action("a:expire-confirm", "");
    assert_eq!(request(&app)["method"], "GET");
    let revision = "a".repeat(64);
    app.accounts_reply("a:expire", json!({"count":7,"revision":revision}));
    assert!(contains(&app.accounts_modal(), "7 pending"));
    app.accounts_action("a:expire-confirm", "");
    assert_eq!(
        request(&app)["path"],
        format!("/workspaces/w/invitations?revision={revision}")
    );
    assert_eq!(request(&app)["method"], "DELETE");
}

#[test]
fn device_revocation_identifies_affected_sessions_and_hides_technical_details_until_requested() {
    let mut app = workspace();
    app.now = "2026-05-07T11:45:01Z".into();
    app.accounts_action("a:security", "");
    app.accounts_reply(
        "a:devices",
        json!([
            {"label":"Harbour tablet","id":"abc12345","created":"2026-05-07T09:45:00Z"},
            {"label":"Pier browser","id":"child","approved_by":"abc12345","kind":"qr"},
            {"label":"Personal phone","id":"other"}
        ]),
    );
    assert!(contains(&app.accounts_view(), "2 hours ago"));
    assert!(!contains(&app.accounts_view(), "#abc12345"));
    app.accounts_action("a:device-details:abc12345", "");
    assert!(contains(&app.accounts_modal(), "#abc12345"));
    app.close();
    app.accounts_action("a:device:abc12345", "");
    assert!(contains(&app.accounts_modal(), "Pier browser"));
    assert!(!contains(&app.accounts_modal(), "Personal phone"));
}

#[test]
fn relay_provisioning_never_exposes_a_registration_key_in_views_or_server_writes() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts_action("a:relay", "");
    assert_eq!(request(&app)["path"], "/workspaces/w/campaigns/c/vtt");
    app.accounts_reply(
        "a:relay",
        json!({"managed_available":true,"editable":true,"revision":4}),
    );
    assert!(contains(&app.accounts_modal(), "Virtual tabletop"));
    assert!(!contains(&app.accounts_modal(), "Save relay"));
    app.set("relay-provider", "foundry");
    assert!(contains(&app.accounts_modal(), "Save relay"));
    app.set("relay-mode", "managed");
    app.set("relay-origin", "https://foundry.example/");
    app.set("relay-world", "coast");
    app.accounts_action("a:relay-save", "");
    assert_eq!(
        request(&app)["body"],
        json!({"provider":"foundry","base":4,"world":"coast","shared":false,"foundry_origin":"https://foundry.example"})
    );
    let secret = "a".repeat(64);
    let preset = json!({"revision":5,"configured":true,"managed":true,"editable":true,"gm_secret":secret,"managed_available":true,"world":"coast","relay_url":"https://relay.example","foundry_origin":"https://foundry.example"});
    app.accounts_reply("a:relay-saved", preset);
    let modal = app.accounts_modal();
    assert!(contains(&modal, "Copy GM"));
    assert!(!contains(&modal, &secret));
    app.accounts_action("a:relay-key", "");
    assert_eq!(app.effects.last().expect("clipboard")["value"], secret);
    app.accounts_action("a:relay-delete", "");
    assert_eq!(request(&app)["body"]["base"], 4);
    app.accounts_action("a:relay-remove", "");
    app.accounts_action("a:relay-delete", "");
    assert_eq!(request(&app)["body"], json!({"base":5,"provider":"none"}));
    app.close();
    app.effects.clear();
    app.accounts_action("a:relay-key", "");
    assert!(app.effects.is_empty());
    app.demo = true;
    app.accounts_action("a:relay", "");
    assert!(app.effects.is_empty());
}
#[test]
fn live_events_need_a_current_shared_relay_and_acknowledgement() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts.secure = true;
    let mut preset = json!({"revision":2,"editable":false,"configured":true,"world":"coast","shared":true,"browser":false,"relay_url":"https://relay.example"});
    app.accounts_reply("a:relay", preset.clone());
    app.accounts_action("a:relay-copy", "");
    assert!(app.effects.is_empty());
    preset["browser"] = json!(true);
    app.accounts_reply("a:relay", preset);
    assert!(!contains(&app.accounts_modal(), "Edit relay"));
    app.accounts_action("a:relay-copy", "");
    let epoch = app.form_epoch;
    let notify = |app: &mut App, state: &str, n: u64| {
        app.accounts_action(
            "a:relay-notify",
            &json!({"epoch":n,"state":state,"user":"Robin","text":"Roll 7","offset_ms":73003})
                .to_string(),
        )
    };
    notify(&mut app, "paired", epoch);
    app.accounts_action("a:relay-start", "");
    notify(&mut app, "connected", epoch - 1);
    notify(&mut app, "event", epoch);
    assert!(!contains(&app.accounts_modal(), "Roll 7"));
    notify(&mut app, "connected", epoch);
    for _ in 0..35 {
        notify(&mut app, "event", epoch);
    }
    let modal = app.accounts_modal();
    assert!(contains(&modal, "+1:13 · Robin · Roll 7"));
    app.accounts_reply("a:relay-recheck", json!({"configured":false}));
    assert_eq!(
        app.effects.last().expect("disconnect")["kind"],
        "a:relay-stop"
    );
    assert!(app.modal.is_empty());
    notify(&mut app, "event", epoch);
    assert!(app.get("relay-stream").is_empty());
}

#[test]
fn browser_library_pages_searches_and_discards_documents_on_revocation() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts.secure = true;
    app.tab = "Foundry".into();
    assert!(contains(&app.sessions_view(), "Library"));
    assert!(contains(&app.sessions_view(), "Live events"));
    app.accounts_action("a:relay-browse", "");
    assert_eq!(request(&app)["tag"], "a:relay-browse");
    app.accounts_reply("a:relay-browse",json!({"revision":3,"configured":true,"world":"coast","shared":true,"browser":true,"relay_url":"https://relay.example"}));
    let epoch = app.form_epoch;
    let notify = |app: &mut App, state: &str, data: Value| {
        app.accounts_action(
            "a:relay-notify",
            &json!({"epoch":epoch,"state":state,"data":data}).to_string(),
        )
    };
    app.accounts_action("a:relay-copy", "");
    notify(&mut app, "paired", Value::Null);
    assert!(contains(&app.accounts_modal(), "Connect after approval"));
    assert!(
        !app.effects
            .iter()
            .any(|effect| effect["kind"] == "a:relay-library")
    );
    app.accounts_action("a:relay-library", "");
    assert_eq!(
        app.effects.last().expect("connect")["kind"],
        "a:relay-library"
    );
    notify(&mut app, "library-ready", Value::Null);
    assert!(app.accounts_modal().has("foundry-workspace"));
    assert_eq!(app.effects.last().expect("list")["request"]["op"], "list");
    let documents=(0..16).map(|i|json!({"uuid":format!("Actor.{i}"),"name":format!("Sailor {i}"),"kind":"actor","parent":""})).collect::<Vec<_>>();
    let mut documents = documents;
    for (book, name) in [("one", "Last"), ("two", "Other"), ("one", "First")] {
        documents.push(json!({"kind":"journal","parent":"Guide","name":name,
            "uuid":format!("JournalEntry.{book}.JournalEntryPage.{name}")}));
    }
    notify(&mut app, "library", json!({"op":"list","docs":documents}));
    app.accounts_action("a:relay-library-read:16", "");
    notify(
        &mut app,
        "library",
        json!({"op":"read","doc":documents[16]}),
    );
    assert!(contains(&app.accounts_modal(), "Page 1 of 2"));
    assert!(contains(&app.accounts_modal(), "Next page"));
    app.accounts_action("a:relay-library-toc", "");
    assert!(contains(&app.accounts_modal(), "1 · Last"));
    assert!(contains(&app.accounts_modal(), "2 · First"));
    assert!(!contains(&app.accounts_modal(), "Other"));
    app.set("relay-toc-query", "first");
    app.accounts_action("a:relay-library-toc-filter", "");
    assert!(!contains(&app.accounts_modal(), "1 · Last"));
    app.accounts_action("a:relay-library-toc-page:2", "");
    assert_eq!(
        app.effects.last().expect("read")["request"]["uuid"],
        documents[18]["uuid"]
    );
    notify(
        &mut app,
        "library",
        json!({"op":"read","doc":documents[18]}),
    );
    assert!(contains(&app.accounts_modal(), "Previous page"));
    assert!(!contains(&app.accounts_modal(), "Next page"));
    app.accounts_action("a:relay-library-back", "");
    assert!(contains(&app.accounts_modal(), "1 / 2"));
    assert!(!contains(&app.accounts_modal(), "Sailor 15"));
    app.accounts_action("a:relay-library-next", "");
    assert!(contains(&app.accounts_modal(), "Sailor 15"));
    assert!(contains(&app.accounts_modal(), "Expand all journals"));
    assert!(!contains(&app.accounts_modal(), "1  Last"));
    app.accounts_action("a:relay-library-book:16", "");
    assert!(contains(&app.accounts_modal(), "1  Last"));
    assert!(!contains(&app.accounts_modal(), "1  Other"));
    app.accounts_action("a:relay-library-books", "");
    assert!(!contains(&app.accounts_modal(), "1  Last"));
    app.set("relay-filter", "SAILOR 14");
    app.accounts_action("a:relay-library-filter", "");
    assert!(!contains(&app.accounts_modal(), "Sailor 15"));
    app.accounts_action("a:relay-library-read:14", "");
    assert_eq!(
        app.effects.last().expect("read")["request"],
        json!({"op":"read","uuid":"Actor.14"})
    );
    notify(
        &mut app,
        "library",
        json!({"op":"read","doc":{"uuid":"Actor.14","name":"Sailor 14","text":"Navigator","details":[{"label":"AC","value":"17"}],"secret":"unavailable"}}),
    );
    let modal = app.accounts_modal();
    assert!(contains(&modal, "Navigator"));
    assert!(contains(&modal, "AC"));
    assert!(!contains(&modal, "unavailable"));
    notify(&mut app, "library", json!({"op":"invalidate"}));
    assert!(!contains(&app.accounts_modal(), "Navigator"));
    assert_eq!(
        app.effects.last().expect("refresh timer")["kind"],
        "a:relay-refresh"
    );
    app.effects.clear();
    notify(&mut app, "library", json!({"op":"invalidate"}));
    app.accounts_action("a:relay-library-read:14", "");
    assert!(app.effects.is_empty());
    notify(
        &mut app,
        "library",
        json!({"op":"read","doc":{"uuid":"Actor.14","name":"Sailor 14","text":"Navigator"}}),
    );
    assert!(!contains(&app.accounts_modal(), "Navigator"));
    notify(&mut app, "library-refresh", Value::Null);
    assert_eq!(app.effects.len(), 1);
    assert_eq!(app.effects[0]["request"], json!({"op":"list"}));
    notify(&mut app, "library", json!({"op":"list","docs":documents}));
    app.accounts_action("a:relay-library-hide", "");
    app.effects.clear();
    notify(&mut app, "library", json!({"op":"invalidate"}));
    assert!(app.effects.is_empty());
    app.accounts_action("a:relay-library", "");
    assert_eq!(
        app.effects.last().expect("reopen")["request"],
        json!({"op":"list"})
    );
    notify(&mut app, "library-closed", Value::Null);
    assert!(contains(&app.accounts_modal(), "Reconnect library"));
    notify(&mut app, "suspended", Value::Null);
    assert!(app.modal.is_empty());
}

fn relay_listener() -> App {
    let mut app = workspace();
    app.selected = json!({"id":"c/s","campaign_id":"c","campaign":"Coast","access":{"edit":true,"audio":true,"copy":true}});
    app.accounts.secure = true;
    app.tab = "Foundry".into();
    app.accounts_reply("a:relay",json!({"revision":2,"editable":false,"configured":true,"world":"coast","shared":true,"browser":true,"relay_url":"https://relay.example"}));
    app.set("relay-stream", "connecting");
    app.accounts_action(
        "a:relay-notify",
        &json!({"epoch":app.form_epoch,"state":"connected"}).to_string(),
    );
    app
}

#[test]
fn live_clock_aligns_to_an_existing_room_and_exports_only_explicit_roll_facts() {
    let mut app = relay_listener();
    assert_eq!(
        request(&app)["path"],
        "/workspaces/w/sessions/c/s/microphone"
    );
    assert_eq!(request(&app)["method"], "GET");
    let epoch = app.form_epoch;
    app.accounts_reply(
        "a:relay-clock",
        json!({"room":"private","opened":1_000,"now":61_100,"participants":[{"track":"secret"}]}),
    );
    app.accounts_action(
        "a:relay-notify",
        &json!({"epoch":epoch,"state":"align","roundtrip_ms":200}).to_string(),
    );
    app.effects.clear();
    for (kind, time, face) in [("check", 3000, 18), ("chat", 3050, 1), ("roll", 2000, 31)] {
        app.accounts_action("a:relay-notify",&json!({"epoch":epoch,"state":"event","offset_ms":time,"user":"Robin","text":"Roll 31","event_kind":kind,"total":31,"d20":face,"token":"private"}).to_string());
    }
    assert!(app.effects.is_empty());
    assert!(contains(&app.accounts_modal(), "Room clock"));
    assert!(contains(&app.accounts_modal(), "+1:03"));
    app.accounts_action("a:relay-export", "");
    assert_eq!(
        app.effects.pop(),
        Some(
            json!({"kind":"a:relay-download","data":{"version":1,"clock":"room","rolls":[
                {"kind":"check","offset_ms":63000,"total":31,"d20":18},
                {"kind":"roll","offset_ms":63050,"total":31}
            ]}})
        )
    );
    app.selected["access"]["copy"] = json!(false);
    app.accounts_action("a:relay-export", "");
    assert!(app.effects.is_empty());
    assert!(!contains(&app.accounts_modal(), "Download public rolls"));
}

#[test]
fn missing_or_unreliable_clocks_do_not_interrupt_the_relay_or_attach_another_session() {
    for mode in [
        "denied",
        "unavailable",
        "slow",
        "session changed",
        "wrong order",
    ] {
        let mut app = relay_listener();
        match mode {
            "denied" => app.accounts_error("a:relay-clock", 403, "denied"),
            "unavailable" => app.accounts_reply("a:relay-clock", json!({"room":null})),
            "wrong order" => app.accounts_reply(
                "a:relay-clock",
                json!({"room":"private","opened":2,"now":1}),
            ),
            _ => {
                app.accounts_reply(
                    "a:relay-clock",
                    json!({"room":"private","opened":1_000,"now":61_100}),
                );
                if mode == "session changed" {
                    app.selected["id"] = json!("c/t");
                }
                let rtt = if mode == "slow" { 2001 } else { 5 };
                app.accounts_action(
                    "a:relay-notify",
                    &json!({"epoch":app.form_epoch,"state":"align","roundtrip_ms":rtt}).to_string(),
                );
            }
        }
        assert_eq!(app.modal, "a:relay");
        assert!(contains(&app.accounts_modal(), "Listener clock"));
        assert_eq!(app.get("relay-stream"), "connected");
    }
}

#[test]
fn only_single_campaign_viewers_can_receive_a_guest_duration() {
    for (role, scope, eligible) in [
        ("viewer", "c", true),
        ("editor", "c", false),
        ("viewer", "", false),
        ("viewer", WORKSPACE_ONLY, false),
    ] {
        let mut app = workspace();
        app.accounts_action("a:invite:c", "");
        app.set("guest-hours", "24");
        app.set("role", role);
        app.set("scope", scope);
        app.accounts_action("a:create-invitation", "");
        let body = &request(&app)["body"];
        assert_eq!(body["guest_hours"].as_u64(), eligible.then_some(24));
        assert_eq!(
            request(&app)["path"] == "/workspaces/w/guest-invitations",
            eligible
        );
    }
}

#[test]
fn preview_reflects_the_draft_policy_and_each_members_current_audience() {
    let mut app = workspace();
    app.accounts_action("a:access:c", "");
    app.accounts_reply("a:access", json!({
        "sessions":[{"id":"a","name":"Rain","tracks":["east","west"]},{"id":"b","name":"Solstice","tracks":["east"]}],
        "members":[{"user_id":"u","role":"viewer","name":"River","role_source":"workspace"},{"user_id":"v","role":"owner","name":"Light","role_source":"campaign"}],
        "writing":{"total":8,"campaign":2,"gm":3,"selected":{"u":1}}}));
    assert!(contains(&app.grants_modal(), "Workspace role"));
    assert!(contains(&app.grants_modal(), "3 of 8 visible"));
    app.set("sessions", false);
    app.set("sessions-0", true);
    app.set("tracks", false);
    app.set("tracks-0", true);
    let panel = app.grants_modal();
    assert!(contains(
        &panel,
        "Transcripts · 1 of 2    Recording tracks · 1"
    ));
    assert!(contains(&panel, "Rain · Transcript and audio"));
    assert!(contains(&panel, "+0 / −1"));
    assert!(contains(&panel, "+0 / −2"));
    assert!(!contains(&panel, "Solstice · Transcript and audio"));
    app.set("grant", "v");
    app.accounts_action("a:grant-user", "");
    assert!(contains(&app.grants_modal(), "Campaign role"));
    assert!(contains(&app.grants_modal(), "5 of 8 visible"));
    assert_eq!(request(&app)["method"], "GET");
}

#[test]
fn exchanged_sessions_are_not_a_noop_even_when_totals_match() {
    let mut app = workspace();
    app.accounts_action("a:access:c", "");
    app.accounts_reply("a:access", json!({
        "sessions":[{"id":"a","name":"Rain","tracks":["east","west"]},{"id":"b","name":"Solstice","tracks":["east"]}],
        "members":[{"user_id":"u","role":"viewer","name":"River","policy":{"sessions":["a"],"tracks":["east"],"transcript":true,"audio":true}}]}));
    assert!(!contains(&app.grants_modal(), "added / removed"));
    app.set("sessions-0", false);
    app.set("sessions-1", true);
    let preview = app.grants_modal();
    assert!(contains(&preview, "Transcripts added / removed"));
    assert!(contains(&preview, "Recording tracks added / removed"));
    assert!(contains(&preview, "+1 / −1"));
    assert!(!contains(&preview, "+1 / −2"));
    assert_eq!(request(&app)["method"], "GET");
}

#[test]
fn recovery_requires_discovery_and_never_retains_signin_or_reset_credentials() {
    let mut app = App::default();
    assert!(!contains(&app.accounts_login(), "Forgot password?"));
    app.accounts_reply(
        "a:policy",
        json!({"recovery":true,"require_invitation":true}),
    );
    assert!(contains(&app.accounts_login(), "Forgot password?"));
    app.set("username", "fern");
    app.set("password", "private password");
    app.accounts_action("a:forgot", "");
    assert!(app.get("password").is_empty());
    app.accounts_action("a:request-reset", "");
    assert_eq!(request(&app)["path"], "/recovery");
    assert_eq!(request(&app)["body"], json!({"username":"fern"}));
    app.accounts_reply("a:enter-reset", Value::Null);
    assert!(contains(&app.accounts_login(), "Reset code"));
    app.set("reset-code", "synthetic code");
    app.set("next", "synthetic password");
    app.set("again", "synthetic password");
    app.accounts_action("a:reset", "");
    assert_eq!(request(&app)["path"], "/recovery/reset");
    assert_eq!(
        request(&app)["body"],
        json!({"code":"synthetic code","replacement":"synthetic password"})
    );
    assert!(app.fields.is_empty());
    app.accounts_reply("a:reset", Value::Null);
    assert!(contains(&app.accounts_login(), "Forgot password?"));
    assert!(!app.logged_in);
}

#[test]
fn authenticator_requires_confirmation_and_never_projects_setup_secrets() {
    let mut app = workspace();
    app.accounts_reply(
        "a:email",
        json!({"email":"fern@example.org","recovery":true,"verified":false}),
    );
    assert!(contains(&app.accounts_modal(), "Verify email"));
    app.set("verify-code", "synthetic");
    app.accounts_action("a:verify-email", "");
    assert_eq!(request(&app)["path"], "/account/email/verify");
    assert!(app.fields.is_empty());
    app.accounts_reply("a:factor", json!({"available":true,"active":false}));
    assert!(contains(&app.accounts_modal(), "Download setup file"));
    app.set("current", "synthetic password");
    app.accounts_action("a:setup-factor", "");
    assert_eq!(request(&app)["path"], "/account/factor");
    assert!(app.fields.is_empty());
    app.accounts_reply(
        "a:setup-factor",
        json!({"setup":"fixture key","recovery":["fixture secret"]}),
    );
    assert_eq!(app.modal, "a:confirm-factor");
    assert!(!contains(&app.accounts_modal(), "fixture"));
    assert!(
        app.effects
            .iter()
            .any(|e| e["kind"] == "download" && s(e, "text").contains("fixture secret"))
    );
    app.set("factor", "123456");
    app.set("current", "synthetic password");
    app.accounts_action("a:enable-factor", "");
    assert_eq!(request(&app)["path"], "/account/factor/confirm");
    assert!(app.fields.is_empty());
}

#[test]
fn sign_in_forwards_factor_once_even_if_server_key_went_missing() {
    let mut app = App::default();
    app.accounts_error("a:login", 403, "Use a recovery code.");
    assert!(contains(
        &app.accounts_login(),
        "Authenticator or recovery code"
    ));
    app.set("username", "fern");
    app.set("password", "synthetic password");
    app.set("factor", " 123456 ");
    app.accounts_action("a:login", "");
    assert_eq!(request(&app)["body"]["factor"], "123456");
    assert!(app.get("factor").is_empty());
}

#[test]
fn only_future_public_rolls_reach_an_explicitly_enabled_room() {
    let mut app = relay_listener();
    let epoch = app.form_epoch;
    app.accounts_reply(
        "a:relay-clock",
        json!({"room":"room1","opened":1_000,"now":61_100,"participants":[{"state":"recording"}]}),
    );
    app.accounts_action(
        "a:relay-notify",
        &json!({"epoch":epoch,"state":"align","roundtrip_ms":200}).to_string(),
    );
    let roll = |app: &mut App, kind: &str, id: &str| {
        app.accounts_action("a:relay-notify",&json!({"epoch":epoch,"state":"event","event_id":id,"offset_ms":2500,
            "event_kind":kind,"total":43,"d20":13,"user":"Private","text":"Private","token":"Private"}).to_string())
    };
    app.effects.clear();
    roll(&mut app, "roll", "before");
    assert!(app.effects.is_empty());
    app.accounts_action("a:relay-record", "");
    app.effects.clear();
    roll(&mut app, "chat", "omit");
    roll(&mut app, "check", "bad/name");
    assert!(app.effects.is_empty());
    roll(&mut app, "check", "secretid");
    let post = request(&app);
    assert_eq!(post["path"], "/workspaces/w/sessions/c/s/foundry-rolls");
    let body = &post["body"];
    assert_eq!(body["offset_ms"], 62500);
    assert_eq!(body["room"], "room1");
    assert_eq!(body["total"], 43);
    assert_eq!(body["d20"], 13);
    assert_eq!(arr(body, "fingerprint").len(), 32);
    assert!(!body.to_string().contains("Private"));
    assert!(!body.to_string().contains("secretid"));
    app.accounts_reply("a:relay-recorded", json!({"saved":true}));
    assert!(contains(&app.accounts_modal(), "1 saved"));
    app.accounts_action("a:relay-record", "");
    app.effects.clear();
    roll(&mut app, "roll", "after");
    assert!(app.effects.is_empty());
    app.accounts_action("a:relay-record", "");
    app.effects.clear();
    app.selected["id"] = json!("c/other");
    roll(&mut app, "roll", "stale");
    assert!(app.effects.is_empty());
    app.accounts_error("a:relay-recorded", 403, "untrusted");
    assert!(app.modal.is_empty());
    assert!(!app.notice.contains("untrusted"));
}

#[test]
fn licenses_use_only_public_build_data_and_preserve_the_underlying_draft() {
    for mut app in [
        App::default(),
        workspace(),
        App {
            demo: true,
            ..workspace()
        },
    ] {
        app.set("draft", "not published");
        app.accounts_action("a:menu", "");
        assert!(contains(&app.accounts_header()[0], "Licenses"));
        app.accounts_action("a:licenses", "");
        assert_eq!(app.effects, [json!({"kind":"licenses"})]);
        assert!(contains(&app.accounts_modal(), "Loading"));
        let data = include_str!("../../../quill_server/web/licenses.json");
        app.accounts_action("a:license-data", data);
        assert!(contains(&app.accounts_modal(), "Power Word Quill"));
        app.set("license-search", "hAnDy");
        assert!(!contains(&app.accounts_modal(), "Power Word Quill"));
        let view = app.accounts_modal();
        let handy = view.children[1]
            .children
            .iter()
            .find(|row| row.text == "Handy · MIT")
            .expect("Handy");
        app.accounts_action(&handy.action, "");
        assert!(contains(&app.accounts_modal(), "2025 CJ Pais"));
        app.accounts_action(&handy.action, "");
        assert!(!contains(&app.accounts_modal(), "2025 CJ Pais"));
        app.set("license-search", "absent");
        assert!(contains(&app.accounts_modal(), "No matching licenses"));
        app.accounts_action("a:escape", "");
        app.accounts_action("a:license-data", data);
        assert!(app.modal.is_empty() && app.accounts.licenses.is_none());
        assert!(app.get("license-search").is_empty());
        assert_eq!(app.get("draft"), "not published");
    }
}

#[test]
fn campaign_ownership_grants_gm_tools_without_a_separate_appointment() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts_action("a:campaign-admin", "");
    assert!(app.wizard_available());
    assert!(contains(&app.accounts_view(), "Session access"));
    assert!(!contains(&app.accounts_view(), "Become a GM"));
    assert!(!contains(&app.accounts_view(), "Step down as GM"));
    app.catalog["campaign_roles"] = json!({"c":"player"});
    assert!(!app.wizard_available());
    assert!(!app.owned("c"));
    app.workspace["role"] = json!("viewer");
    app.catalog["owned_campaigns"] = json!(["c"]);
    assert!(app.wizard_available());
    assert!(app.owned("c"));
    assert_eq!(app.role(), "owner");
    app.accounts_action("a:invite:c", "");
    app.effects.clear();
    app.set("role", "gm");
    app.accounts_action("a:create-invitation", "");
    assert!(app.effects.is_empty());
}

#[test]
fn tabletop_selection_never_enters_foundry_or_sends_pasted_labels() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts_action("a:relay", "");
    app.accounts_reply(
        "a:relay",
        json!({"editable":true,"revision":4,"provider":"none"}),
    );
    app.set("relay-provider", "owlbear");
    app.accounts_action("a:relay-save", "");
    assert_eq!(
        request(&app)["body"],
        json!({"provider":"owlbear","base":4})
    );
    app.accounts_reply(
        "a:relay-saved",
        json!({"editable":true,"revision":5,"provider":"owlbear","configured":false}),
    );
    app.effects.clear();
    app.set(
        "relay-selection",
        r#"{"provider":"owlbear","version":1,"labels":["Lantern Warden"]}"#,
    );
    let campaign = app.selected["campaign_id"]
        .as_str()
        .expect("campaign")
        .to_owned();
    app.catalog["campaign_roles"][&campaign] = json!("editor");
    assert!(!contains(&app.accounts_modal(), "Lantern Warden"));
    app.catalog["campaign_roles"][campaign] = json!("owner");
    assert!(contains(&app.accounts_modal(), "Lantern Warden"));
    app.accounts_action("a:relay-copy", "");
    assert!(app.effects.is_empty());
    app.close();
    assert!(app.get("relay-selection").is_empty());
}

#[test]
fn compendium_pages_recheck_the_selected_book_and_drop_revoked_data() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts.secure = true;
    app.tab = "Foundry".into();
    app.accounts_reply("a:relay",json!({"revision":1,"configured":true,"world":"coast","browser":true,"relay_url":"https://relay.example"}));
    let epoch = app.form_epoch;
    let notify = |app: &mut App, state: &str, data: Value| {
        app.accounts_action(
            "a:relay-notify",
            &json!({"epoch":epoch,"state":state,"data":data}).to_string(),
        )
    };
    app.accounts_action("a:relay-copy", "");
    notify(&mut app, "paired", Value::Null);
    app.accounts_action("a:relay-library", "");
    notify(&mut app, "library-ready", Value::Null);
    notify(
        &mut app,
        "library",
        json!({"op":"list","docs":[],"packs":[{"name":"Harbour records","id":"world.logs","kind":"journal"}]}),
    );
    app.accounts_action("a:relay-library-packs", "");
    assert!(contains(&app.accounts_modal(), "Harbour records"));
    app.accounts_action("a:relay-library-pack:0", "");
    assert_eq!(
        app.effects.last().expect("pack")["request"],
        json!({"op":"pack","pack":"world.logs"})
    );
    let id = "Compendium.world.logs.JournalEntry.test";
    notify(
        &mut app,
        "library",
        json!({"op":"pack","pack":"world.logs","docs":[{"uuid":id,"kind":"journal","name":"Guide"}]}),
    );
    app.accounts_action("a:relay-library-read:0", "");
    notify(
        &mut app,
        "library",
        json!({"op":"read","doc":{"uuid":id,"page":1,"pageCount":300,"pageName":"Weather"}}),
    );
    assert!(contains(&app.accounts_modal(), "Page 1 of 300"));
    let before = app.effects.len();
    app.accounts_action("a:relay-library-toc", "");
    assert!(contains(&app.accounts_modal(), "1 · Weather"));
    assert!(contains(&app.accounts_modal(), "1 / 30"));
    app.accounts_action("a:relay-library-toc-next", "");
    assert!(contains(&app.accounts_modal(), "2 / 30"));
    app.accounts_action("a:relay-library-toc-page:77", "");
    assert_eq!(app.effects.len(), before, "off-screen choices stay inert");
    app.set("relay-page", "301");
    app.accounts_action("a:relay-library-jump", "");
    assert_eq!(app.effects.len(), before);
    app.set("relay-page", "77");
    app.accounts_action("a:relay-library-jump", "");
    assert_eq!(
        app.effects.last().expect("jump")["request"],
        json!({"op":"read","uuid":id,"page":77})
    );
    notify(
        &mut app,
        "library",
        json!({"op":"read","doc":{"uuid":id,"page":77,"pageCount":300,"pageName":"High tide"}}),
    );
    assert!(app.get("relay-page").is_empty());
    assert!(contains(&app.accounts_modal(), "Page 77 of 300"));
    app.accounts_action("a:relay-library-after", "");
    assert_eq!(
        app.effects.last().expect("next")["request"],
        json!({"op":"read","uuid":id,"page":78})
    );
    notify(
        &mut app,
        "library",
        json!({"op":"read","doc":{"uuid":id,"page":3,"pageCount":300,"pageName":"Wrong page"}}),
    );
    assert!(!contains(&app.accounts_modal(), "Wrong page"));
    assert!(!contains(&app.accounts_modal(), "Weather"));
}

#[test]
fn grant_draft_never_follows_a_member_account_or_workspace_change() {
    let mut app = workspace();
    app.accounts_action("a:access:c", "");
    app.accounts_reply("a:access", json!({
        "sessions":[{"id":"a","name":"Rain","tracks":["east","west"]}],
        "members":[{"user_id":"u","role":"editor","name":"River"},
                   {"user_id":"v","role":"viewer","name":"Guest","guest_until":"2030-01-01T12:00:00Z"}],
        "writing":{"total":4,"campaign":1,"gm":1,"selected":{"v":1}}}));
    app.set("grant", "v");
    app.accounts_action("a:save-grant", "");
    assert_eq!(request(&app)["method"], "GET");
    app.accounts_action("a:grant-user", "");
    for key in ["audio", "copy", "edit", "publish"] {
        app.set(key, true);
    }
    let panel = app.grants_modal();
    assert!(contains(&panel, "Recording tracks · 0"));
    assert!(!contains(&panel, "Recording tracks added / removed"));
    assert!(contains(&panel, "Browser only · device copies disabled"));
    assert!(contains(&panel, "Campaign · 1    Selected directly · 1"));
    assert!(!contains(&panel, "GM only"));
    app.accounts_action("a:save-grant", "");
    let body = &request(&app)["body"];
    for key in ["audio", "copy", "edit", "publish"] {
        assert_eq!(body[key], false);
    }
    assert_eq!(body["transcript"], true);
    let count = app.effects.len();
    app.workspace["id"] = json!("different");
    app.accounts_action("a:grant-user", "");
    app.accounts_action("a:save-grant", "");
    app.workspace["id"] = json!("w");
    app.workspace["user_id"] = json!("another");
    app.accounts_action("a:save-grant", "");
    assert_eq!(app.effects.len(), count);
}

#[test]
fn workspace_usage_respects_server_pressure_and_requires_explicit_authorised_copy() {
    let mut app = workspace();
    app.workspace["id"] = json!("synthetic-workspace");
    app.accounts_action("a:workspace-admin", "");
    app.accounts_action("a:refresh-usage", "");
    assert!(s(request(&app), "path").ends_with("/synthetic-workspace/usage"));
    app.accounts.usage =
        json!({"pressure":"high","available":512,"effective_limit":4096,"retired_bytes":150});
    let view = app.accounts_view();
    assert!(contains(&view, "80%"));
    assert!(contains(&view, "512 bytes available"));
    assert!(contains(&view, "150 bytes in retired recordings"));
    assert!(!contains(&view, "synthetic-workspace"));
    assert!(!contains(&view, "Copy workspace ID"));
    app.effects.clear();
    app.accounts_action("a:copy-workspace", "");
    assert!(app.effects.is_empty());
    app.accounts_action("a:usage-advanced", "");
    let view = app.accounts_view();
    assert!(contains(&view, "Copy workspace ID"));
    assert!(!contains(&view, "synthetic-workspace"));
    app.accounts_action("a:copy-workspace", "");
    assert_eq!(
        app.effects.pop(),
        Some(json!({"kind":"a:copy","value":"synthetic-workspace"}))
    );
    app.accounts.usage["pressure"] = json!("full");
    assert!(contains(&app.accounts_view(), "Recording limit reached"));
    app.workspace["role"] = json!("viewer");
    app.accounts_action("a:copy-workspace", "");
    app.accounts_action("a:refresh-usage", "");
    assert!(app.effects.is_empty());
}

#[test]
fn session_access_review_pages_every_result_and_isolates_changes_without_saving() {
    let mut app = workspace();
    app.accounts_action("a:access:c", "");
    let sessions = (0..8)
        .map(|i| json!({"id":format!("s{i}"),"name":format!("Day {i}"),"tracks":["east","west"]}))
        .collect::<Vec<_>>();
    app.accounts_reply(
        "a:access",
        json!({"sessions":sessions,
        "members":[{"user_id":"u","role":"viewer","name":"River","policy":{"tracks":["east"]}},
        {"user_id":"v","role":"viewer","name":"Finch"}]}),
    );
    let first = app.grants_modal();
    assert!(contains(&first, "Day 4 · Transcript and audio"));
    assert!(!contains(&first, "Day 5 · Transcript and audio"));
    app.accounts_action("a:grant-page:1", "");
    assert!(contains(
        &app.grants_modal(),
        "Day 7 · Transcript and audio"
    ));
    app.set("tracks-0", false);
    app.set("tracks-1", true);
    app.set("grant-review", "changed");
    app.accounts_action("a:grant-review", "");
    let changed = app.grants_modal();
    assert!(contains(&changed, "Day 0 · Transcript and audio"));
    assert!(contains(&changed, "Tracks · 1 of 2 (+1 / −1)"));
    app.set("sessions", false);
    app.set("sessions-0", true);
    app.set("grant-review", "hidden");
    app.accounts_action("a:grant-review", "");
    let hidden = app.grants_modal();
    assert!(!contains(&hidden, "Day 0 · Transcript and audio"));
    assert!(contains(&hidden, "Day 1 · No transcript or audio"));
    assert!(contains(&hidden, "Transcript removed"));
    assert!(contains(&hidden, "New sessions require an explicit grant."));
    app.set("grant", "v");
    app.accounts_action("a:grant-user", "");
    assert!(app.get("grant-review").is_empty());
    assert!(app.get("grant-page").is_empty());
    assert!(contains(
        &app.grants_modal(),
        "Day 0 · Transcript and audio"
    ));
    app.workspace["id"] = json!("other");
    app.accounts_action("a:grant-page:1", "");
    assert!(app.get("grant-page").is_empty());
    assert!(!contains(&app.grants_modal(), "Day 0"));
    assert_eq!(request(&app)["method"], "GET");
}

#[test]
fn grant_search_preserves_hidden_sessions_and_original_indices() {
    let mut app = workspace();
    app.accounts_action("a:access:c", "");
    let sessions = (0..8)
        .map(|i| json!({"id":format!("s{i}"),"name":format!("Day {i}"),"tracks":[]}))
        .collect::<Vec<_>>();
    app.accounts_reply("a:access", json!({"sessions":sessions, "members":[{"user_id":"u","role":"viewer","name":"River","policy":{"sessions":["s1"]}}]}));
    app.set("grant-search-sessions", "DAY 7");
    assert!(contains(&app.grants_modal(), "Showing 1 of 8"));
    app.set("sessions-7", true);
    app.accounts_action("a:save-grant", "");
    assert_eq!(request(&app)["body"]["sessions"], json!(["s1", "s7"]));
}

#[test]
fn admin_panels_follow_scope_role_and_open_forms_without_publishing_changes() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts_action("a:workspace-admin", "");
    app.accounts.members = json!([
        {"name":"Finch", "role":"owner","user_id":"finch-id"},
        {"name":"Rowan", "role":"player","user_id":"rowan-id"},
    ]);
    app.accounts.workers = json!([{"name":"Worker north","id":"north"}]);
    app.effects.clear();
    assert!(contains(&app.accounts_view(), "Workspace usage"));
    assert!(!contains(&app.accounts_view(), "Finch"));
    app.accounts_action("a:section:members", "");
    app.set("member-search", "fiNch");
    let page = app.accounts_view();
    assert!(contains(&page, "Finch"));
    assert!(!contains(&page, "Rowan"));
    app.set("member-search", "Player");
    assert!(contains(&app.accounts_view(), "Rowan"));
    app.set("member-search", "finch-id");
    assert!(contains(&app.accounts_view(), "No matches"));
    app.open("a:new-workspace");
    app.accounts_action("a:section:workers", "");
    app.close();
    assert!(contains(&app.accounts_view(), "Rowan"));
    app.accounts_action("a:section:workers", "");
    assert!(contains(&app.accounts_view(), "Worker north"));
    assert!(!contains(&app.accounts_view(), "Rowan"));
    app.workspace["role"] = json!("viewer");
    app.accounts_action("a:section:members", "");
    assert!(!contains(&app.accounts_view(), "Worker north"));
    assert!(!contains(&app.accounts_view(), "Rowan"));
    assert!(app.effects.is_empty());
    app.workspace["role"] = json!("owner");
    app.accounts_action("a:campaign-admin", "");
    assert!(contains(&app.accounts_view(), "Session access"));
    app.accounts_action("a:section:membership", "");
    assert!(contains(
        &app.accounts_view(),
        "Transfer or delete campaign"
    ));
    app.accounts_action("a:workspace-admin", "");
    assert!(contains(&app.accounts_view(), "Workspace usage"));
    assert!(!contains(&app.accounts_view(), "Worker north"));
}

#[test]
fn campaign_controls_have_distinct_destinations_for_each_role() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    for (role, glyph) in [
        ("owner", quill_design::Glyph::Edit),
        ("viewer", quill_design::Glyph::Book),
    ] {
        app.workspace["role"] = json!(role);
        let picker = app.campaign_picker();
        assert_eq!(picker.children.len(), 3);
        assert_eq!(picker.children[1].action, "x:status");
        let edit = &picker.children[2];
        assert_eq!(edit.glyph, glyph.path());
        assert_eq!(edit.action, "a:campaign-admin");
        app.action(&edit.action, "");
        assert_eq!(app.tab, "CampaignAdmin");
        app.go("Transcript");
    }
    app.accounts.qr = true;
    let picker = app.campaign_picker();
    assert_eq!(picker.children.len(), 2);
    assert_eq!(picker.children[1].action, "x:status");
}

#[test]
fn campaign_picker_groups_by_grant_and_reveals_one_set_of_sessions_at_a_time() {
    let mut app = workspace();
    app.accounts.spaces = vec![app.workspace.clone()];
    app.catalog = json!({"sessions":[
        {"id":"one","campaign_id":"c","campaign":"Coast","name":"Beacon"},
        {"id":"two","campaign_id":"c","campaign":"Coast","name":"Wharf"},
        {"id":"three","campaign_id":"d","campaign":"Coast","name":"Lantern"},
        {"id":"notebook/e","campaign_id":"e","campaign":"Highlands","name":"Notebook","notebook":true}
    ]});
    app.selected = app.catalog["sessions"][1].clone();
    app.action("drawer", "");
    let choices = app.accounts_nav();
    assert!(contains(&choices, "Personal") && contains(&choices, "Highlands"));
    assert!(!contains(&choices, "Notebook") && !contains(&choices, "Beacon"));
    app.action("a:expand:c", "");
    let expanded = app.accounts_nav();
    assert!(contains(&expanded, "Wharf") && contains(&expanded, "Beacon"));
    assert!(!contains(&expanded, "Lantern"));
    app.action("a:expand:d", "");
    assert!(!contains(&app.accounts_nav(), "Beacon"));
    assert!(contains(&app.accounts_nav(), "Lantern"));
    app.action("a:filter", "BEAC");
    let searched = app.accounts_nav();
    assert!(contains(&searched, "Beacon"));
    assert!(!contains(&searched, "Wharf") && !contains(&searched, "Highlands"));
    app.action("drawer", "");
    app.action("drawer", "");
    assert!(app.accounts.filter.is_empty());
    assert!(!contains(&app.accounts_nav(), "Lantern"));
    app.action("a:home:two", "");
    assert_eq!(app.selected["id"], "two");
    assert!(!app.drawer);
}

#[test]
fn workspace_picker_respects_campaign_only_grants_and_drops_the_previous_scope() {
    fn has_action(node: &Node, action: &str) -> bool {
        node.action == action || node.children.iter().any(|child| has_action(child, action))
    }
    let mut app = workspace();
    app.accounts.spaces = vec![
        app.workspace.clone(),
        json!({"id":"other","campaign_id":"d","role":"viewer","library_access":false}),
    ];
    app.action("drawer", "");
    assert!(has_action(&app.accounts_nav(), "collection:workspace"));
    app.action("a:pick-space", "expired");
    assert_eq!(app.workspace["id"], "w");
    app.action("a:pick-space", "other");
    assert!(app.drawer && app.catalog.is_null());
    let picker = app.accounts_nav();
    assert!(has_action(&picker, "collection:personal"));
    assert!(!has_action(&picker, "collection:workspace"));
    assert!(!has_action(&picker, "a:new-campaign"));
    assert!(!contains(&picker, "Coast"));
    assert_eq!(request(&app)["path"], "/workspaces/other/catalog?view=true");
    app.apply_catalog(
        json!({"sessions":[{"id":"two","campaign_id":"d","campaign":"Hills","name":"Lookout"}]}),
    );
    assert!(app.drawer && contains(&app.accounts_nav(), "Hills"));
}

#[test]
fn setup_check_is_local_and_stale_reports_cannot_confirm_other_worlds() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts.secure = true;
    app.accounts_reply("a:relay",json!({"revision":2,"editable":false,"provider":"foundry","configured":true,"world":"coast","shared":true,"browser":true,"relay_url":"https://relay.example"}));
    app.accounts_action("a:relay-guide", "");
    assert!(contains(&app.accounts_modal(), "Register player"));
    assert!(!contains(&app.accounts_modal(), "GM registration key"));
    app.accounts_action("a:relay-copy", "");
    let epoch = app.form_epoch;
    app.accounts_action(
        "a:relay-notify",
        &json!({"epoch":epoch,"state":"paired"}).to_string(),
    );
    assert!(contains(&app.accounts_modal(), "Verify connection"));
    app.accounts_action("a:relay-guide-check", "");
    app.accounts_action("a:relay-guide-read", "");
    assert_eq!(
        app.effects.last().expect("local check")["kind"],
        "a:relay-check"
    );
    let mut snapshot = json!({"state":"setup-check","epoch":epoch,"request":1,"valid":true,
        "version":"0.2.11","generation":14,"protocol":1,"world":true,"relay":true,"gm":false,"library":true});
    app.accounts_action("a:relay-guide-done", "");
    app.accounts_action("a:relay-guide-check", "");
    app.accounts_action("a:relay-guide-read", "");
    app.accounts_action("a:relay-notify", &snapshot.to_string());
    assert!(!contains(
        &app.accounts_modal(),
        "Player registration connected"
    ));
    snapshot["request"] = json!(2);
    snapshot["world"] = json!(false);
    app.accounts_action("a:relay-notify", &snapshot.to_string());
    assert!(contains(&app.accounts_modal(), "correct its ID"));
    assert!(!contains(
        &app.accounts_modal(),
        "Player registration connected"
    ));
    app.accounts_action("a:relay-guide-read", "");
    snapshot["request"] = json!(3);
    snapshot["world"] = json!(true);
    app.accounts_action("a:relay-notify", &snapshot.to_string());
    assert!(contains(
        &app.accounts_modal(),
        "Player registration connected"
    ));
    app.accounts_action("a:relay-guide-done", "");
    assert!(contains(&app.accounts_modal(), "Connect after approval"));
    app.accounts_reply("a:relay-recheck", json!({"configured":false}));
    assert!(app.modal.is_empty());
}

#[test]
fn private_managed_guide_never_issues_a_player_setup() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    app.accounts.secure = true;
    app.accounts_reply("a:relay", json!({"revision":2,"editable":true,"provider":"foundry","managed":true,"configured":true,"world":"coast","shared":false,"browser":true,"relay_url":"https://relay.example"}));
    assert!(!contains(&app.accounts_modal(), "Copy player setup"));
    app.effects.clear();
    app.accounts_action("a:relay-copy", "");
    assert!(app.effects.is_empty());
    app.accounts_action("a:relay-guide", "");
    assert!(contains(&app.accounts_modal(), "Install the connector"));
}

#[test]
fn level_changes_target_the_campaign_assignment_and_include_the_seen_value() {
    let mut app = workspace();
    app.accounts_action("a:players:c", "");
    app.accounts_reply("a:characters", json!([]));
    assert_eq!(request(&app)["path"], "/workspaces/w/campaigns/c/players");
    app.accounts_reply(
        "a:roster",
        json!([{"id":"a","name":"Fern","level":5,"can_set_level":true}]),
    );
    assert!(contains(&app.accounts_modal(), "Level 5"));
    app.accounts_action("a:level:a", "");
    assert_eq!(app.get("level"), "5");
    app.set("level", "21");
    app.accounts_action("a:level-save", "");
    assert_eq!(request(&app)["method"], "GET");
    app.set("level", "");
    app.accounts_action("a:level-save", "");
    assert_eq!(request(&app)["path"], "/workspaces/w/campaigns/c/players/a");
    assert_eq!(request(&app)["method"], "PUT");
    assert_eq!(request(&app)["body"], json!({"level":null,"expected":5}));
    app.accounts_reply(
        "a:roster",
        json!([{"id":"a","name":"Fern","level":null,"can_set_level":false}]),
    );
    app.accounts_action("a:level:a", "");
    assert_eq!(app.modal, "a:players");
}

fn open_offer(app: &mut App, direction: &str) {
    app.accounts_action("a:handoffs", "");
    assert_eq!(request(app)["path"], "/campaign-transfers");
    app.accounts_reply("a:handoffs",json!([{"id":"offer","campaign_id":"c","name":"Coast","workspace_id":"source","workspace_name":"Harbour","direction":direction,"allowed_workspaces":["w","source","borrowed"]}]));
    assert!(contains(&app.accounts_modal(), "Review transfer"));
    app.accounts_action("a:handoff-review:offer", "");
}

#[test]
fn account_transfer_needs_no_workspace_and_creates_only_on_explicit_acceptance() {
    let mut app = App::default();
    app.accounts_reply("a:spaces", json!([]));
    assert_eq!(request(&app)["path"], "/campaign-transfers");
    app.accounts_reply(
        "a:handoff-count",
        json!([{"direction":"incoming"},{"direction":"outgoing"}]),
    );
    assert!(
        app.account_destinations()
            .iter()
            .any(|n| n.text == "Campaign transfers · 1")
    );
    open_offer(&mut app, "incoming");
    assert!(contains(&app.accounts_modal(), "Workspace name"));
    app.accounts_action("a:handoff-accept", "");
    assert_eq!(request(&app)["method"], "GET");
    app.set("workspace-name", " North ");
    app.accounts_action("a:handoff-accept", "");
    assert_eq!(
        request(&app)["body"],
        json!({"action":"accept","name":"North"})
    );
    assert_eq!(request(&app)["path"], "/campaign-transfers/offer");
    let count = app.effects.len();
    app.accounts_action("a:handoff-decline", "");
    assert_eq!(app.effects.len(), count);
    app.accounts_reply("a:handoff-saved", json!({"id":"new-id"}));
    assert_eq!(request(&app)["path"], "/workspaces");
    assert_eq!(app.accounts.preferred, "new-id");
    assert_eq!(app.accounts.new_campaign, "c");
}

#[test]
fn campaign_transfer_rechecks_owned_destinations_and_pending_direction() {
    let mut app = workspace();
    app.accounts.spaces = vec![
        json!({"id":"w","role":"owner","name":"Destination"}),
        json!({"id":"source","role":"owner"}),
        json!({"id":"borrowed","role":"player"}),
        json!({"id":"ineligible","role":"owner"}),
    ];
    open_offer(&mut app, "incoming");
    app.accounts_action("a:handoff-cancel", "");
    for invalid in ["source", "borrowed", "ineligible", "missing"] {
        app.set("destination", invalid);
        app.accounts_action("a:handoff-accept", "");
        assert_eq!(request(&app)["method"], "GET");
    }
    app.set("destination", "w");
    app.accounts_action("a:handoff-accept", "");
    assert_eq!(
        request(&app)["body"],
        json!({"action":"accept","workspace_id":"w"})
    );
    app.accounts_error("a:handoff-saved", 0, "unknown");
    assert!(!contains(&app.accounts_modal(), "Accept transfer"));
    open_offer(&mut app, "outgoing");
    app.accounts_action("a:handoff-decline", "");
    assert_eq!(request(&app)["method"], "GET");
    app.accounts_action("a:handoff-cancel", "");
    assert_eq!(request(&app)["body"], json!({"action":"cancel"}));
    app.accounts_reply("a:handoff-saved", Value::Null);
    open_offer(&mut app, "incoming");
    app.accounts_action("a:handoff-decline", "");
    assert_eq!(request(&app)["body"], json!({"action":"decline"}));
}

#[test]
fn transfers_are_hidden_on_demo_and_restricted_qr_logins() {
    for mut app in [
        App {
            demo: true,
            ..workspace()
        },
        workspace(),
    ] {
        app.accounts.qr = !app.demo;
        assert!(
            !app.account_destinations()
                .iter()
                .any(|n| n.action == "a:handoffs")
        );
        app.accounts_action("a:handoffs", "");
        assert!(app.effects.is_empty());
    }
}

#[test]
fn workspace_transfer_reviews_the_full_owned_snapshot_and_keeps_only_checked_campaigns() {
    for target in ["", "new", "other"] {
        let mut app = workspace();
        app.catalog["campaign_roles"] = json!({"elsewhere":"editor"});
        app.accounts.members = json!([{"user_id":"river","name":"River","role":"player"}]);
        app.accounts.spaces = vec![
            json!({"id":"w","role":"owner"}),
            json!({"id":"other","role":"owner","name":"Archive"}),
        ];
        app.accounts_action("a:transfer:river", "");
        assert_eq!(request(&app)["path"], "/workspaces/w/campaigns");
        app.accounts_reply(
            "a:transfer-campaigns",
            json!([
                {"id":"c","name":"Coast"},{"id":"empty","name":"No sessions"},
                {"id":"elsewhere","name":"Already delegated"}
            ]),
        );
        assert!(contains(&app.accounts_modal(), "No sessions"));
        assert!(!contains(&app.accounts_modal(), "Already delegated"));
        app.effects.clear();
        app.accounts_action("a:role-save", "");
        assert!(app.effects.is_empty());
        app.set("confirmation", "TRANSFER");
        let mut patch = json!({"role":"owner","expected_role":"player","campaign_id":null,
            "confirmation":"TRANSFER","campaigns":["c","empty"]});
        if !target.is_empty() {
            app.set("keep-1", true);
            app.set("destination", "w");
            app.accounts_action("a:role-save", "");
            assert!(app.effects.is_empty());
            app.set("destination", target);
            patch["keep"] = json!(["empty"]);
            if target == "new" {
                app.set("workspace-name", "  Retained  ");
                patch["name"] = json!("Retained");
            } else {
                patch["workspace_id"] = json!("other");
            }
        }
        app.accounts_action("a:role-save", "");
        assert_eq!(request(&app)["body"], patch);
        app.effects.clear();
        app.accounts_action("a:role-save", "");
        assert!(app.effects.is_empty());
    }
}

#[test]
fn campaign_body_shortcuts_only_supplement_the_visible_navigation() {
    let mut app = workspace();
    app.selected = app.catalog["sessions"][0].clone();
    for compact in [true, false] {
        app.compact = compact;
        app.accounts_action("a:workspace-admin", "");
        assert!(!contains(&app.accounts_view(), "Campaign settings"));
        assert!(contains(&app.campaign_picker(), "Campaign settings"));
        app.accounts_action("a:campaign-admin", "");
        assert_eq!(contains(&app.accounts_view(), "Campaign wizard"), compact);
        assert!(contains(&app.accounts_view(), "Characters"));
        app.tab = "Foundry".into();
        assert_eq!(contains(&app.sessions_view(), "Campaign wizard"), compact);
    }
    app.workspace["role"] = json!("viewer");
    app.accounts_action("a:campaign-admin", "");
    assert!(contains(&app.accounts_view(), "Campaign details"));
    assert!(!contains(&app.accounts_view(), "Campaign wizard"));
}
