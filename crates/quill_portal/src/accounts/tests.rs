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
