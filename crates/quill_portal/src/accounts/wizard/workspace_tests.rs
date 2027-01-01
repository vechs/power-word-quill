//! Workspace routes are permission-checked every time, including Back and reload.
use super::*;
use crate::shell::CampaignNav;

fn catalogue(role: &str) -> Value {
    json!({
        "role":"viewer",
        "campaign_roles":{"coast":role},
        "sessions":[],
        "notebooks":[{"campaign_id":"coast","campaign":"The Coast","revision":3}]
    })
}

fn start(role: &str, qr: bool) -> App {
    let mut app = App {
        logged_in: true,
        initial_route: "wizard".into(),
        tab: "Home".into(),
        workspace: json!({"id":"world","role":"viewer","user_id":"user"}),
        ..App::default()
    };
    app.accounts.qr = qr;
    app.apply_catalog(catalogue(role));
    app
}

fn open() -> App {
    let mut app = start("owner", false);
    assert_eq!(app.current_route(), "wizard");
    assert_eq!(
        app.effects
            .iter()
            .filter(|e| e["tag"] == "a:wizard-load")
            .count(),
        1
    );
    app.accounts_reply(
        "a:wizard-load",
        json!({"system":"pf2e","drafts":[],"revision":1}),
    );
    app.effects.clear();
    app
}

fn find<'a>(n: &'a Node, class: &str) -> Option<&'a Node> {
    if n.has(class) {
        return Some(n);
    }
    n.children.iter().find_map(|child| find(child, class))
}

#[test]
fn restore_wizard_requires_current_draft_access_even_without_a_session() {
    for (role, qr) in [("owner", true), ("viewer", false), ("editor", false)] {
        let mut app = start(role, qr);
        assert!(!app.tabs().contains(&"Wizard"));
        app.action("tab:Wizard", "");
        app.action("a:wizard", "");
        app.restore_route("wizard");
        assert_ne!(app.current_route(), "wizard");
        assert!(!app.effects.iter().any(|e| e["tag"] == "a:wizard-load"));
    }
    let mut app = open();
    for compact in [false, true] {
        app.compact = compact;
        assert!(app.modal.is_empty());
        let root = app.view();
        let workspace = find(&root, "wizard-workspace").expect("workspace on main page");
        assert_eq!(workspace.kind, "div");
        assert_eq!(
            find(workspace, "wizard-context").expect("campaign").text,
            "The Coast"
        );
        assert_eq!(
            find(workspace, "wizard-system").expect("system").text,
            "PF2e"
        );
        assert!(
            find(workspace, "wizard-header")
                .expect("header")
                .children
                .iter()
                .any(|n| n.action == "a:wizard-exit" && n.text.contains("Home"))
        );
        assert!(find(workspace, "wizard-list").is_some());
        let links = app.campaign_links(if compact {
            CampaignNav::Menu
        } else {
            CampaignNav::Bar
        });
        assert!(links.iter().any(|n| n.action == "tab:Wizard" && n.checked));
    }
    app.action("a:wizard-exit", "");
    assert_eq!(app.current_route(), "home");
    assert!(app.effects.iter().any(|e| e["kind"] == "a:wizard-stop"));
}

#[test]
fn editing_survives_history_but_never_survives_revocation() {
    let mut app = open();
    app.action("a:wizard-new:monster", "");
    app.set("wizard-name", "Harbour watch");
    app.restore_route("home");
    app.action("a:wizard-exit", "");
    assert_eq!(app.current_route(), "wizard");
    assert!(app.protect_draft());
    assert_eq!(app.get("wizard-name"), "Harbour watch");
    app.apply_catalog(catalogue("owner"));
    assert_eq!(app.get("wizard-name"), "Harbour watch");
    app.apply_catalog(catalogue("viewer"));
    assert_ne!(app.current_route(), "wizard");
    assert!(app.get("wizard-name").is_empty());
    assert!(app.accounts.wizard.data.is_null());
    assert!(app.effects.iter().any(|e| e["kind"] == "a:wizard-stop"));
    app.restore_route("wizard");
    assert_ne!(app.current_route(), "wizard");
}

#[test]
fn menus_cannot_orphan_the_lease_or_restore_a_stale_callback() {
    let mut app = open();
    let status = json!({"epoch":app.form_epoch,"status":"suspended"}).to_string();
    app.action("x:jump", "");
    app.action("escape", "");
    assert_eq!(app.current_route(), "wizard");
    app.action("a:wizard-status", &status);
    assert_eq!(app.current_route(), "home");
    app.action("a:wizard", "");
    app.action("a:wizard-status", &status);
    assert!(app.wizard_active());
    assert!(app.modal.is_empty());
}

#[test]
fn leaving_or_pausing_sync_releases_access_and_rejects_late_loads() {
    let mut app = open();
    app.action("x:status", "");
    app.action("x:pause", "");
    assert!(app.campaign_paused());
    assert!(app.accounts.wizard.data.is_null());
    assert!(app.effects.iter().any(|e| e["kind"] == "a:wizard-stop"));
    app.restore_route("wizard");
    assert!(!app.wizard_active());
    let mut app = start("owner", false);
    let generation = app.generation;
    let epoch = app.form_epoch;
    app.go("Notebook");
    assert!(!app.accounts_current("a:wizard-load", generation, epoch));
    app.accounts_reply("a:wizard-load", json!({"system":"pf2e","drafts":[]}));
    assert!(app.accounts.wizard.data.is_null());
}

#[test]
fn owner_can_use_the_wizard_and_mcp_until_the_campaign_role_changes() {
    let mut app = start("owner", false);
    assert_eq!(app.current_route(), "wizard");
    app.accounts.secure = true;
    app.accounts_reply(
        "a:wizard-load",
        json!({
            "system":"pf2e","revision":1,"review_provider":"foundry",
            "drafts":[{"id":"sample","draft":{"kind":"item","system":"pf2e","name":"Charm"}}]
        }),
    );
    app.effects.clear();
    assert!(format!("{:?}", app.wizard_panel()).contains("a:wizard-mcp"));
    app.accounts_action("a:wizard-view:0", "");
    let review = format!("{:?}", app.wizard_panel());
    assert!(review.contains("a:wizard-edit"));
    assert!(review.contains("a:wizard-destinations"));
    app.accounts_action("a:wizard-edit", "");
    assert!(app.accounts.wizard.step == Step::Edit);
    app.workspace["role"] = json!("owner");
    app.apply_catalog(catalogue("viewer"));
    assert!(
        !app.wizard_available(),
        "A narrower campaign role overrides workspace ownership"
    );
}

#[test]
fn catalogue_drops_late_replies_when_campaign_ownership_changes() {
    let mut app = start("owner", false);
    let mut grants = catalogue("viewer");
    grants["owned_campaigns"] = json!(["coast"]);
    app.apply_catalog(grants.clone());
    app.accounts_action("a:wizard", "");
    let mut reply = json!({
        "system":"pf2e","revision":1,"drafts":[],
        "catalogue":{"available":true,"preferred":"foundry","source":"foundry:scope:"},
        "review_target":{"revision":3,"world":"test","relay_url":"https://relay.example"}
    });
    app.accounts_reply("a:wizard-load", reply.clone());
    app.accounts_action("a:wizard-templates", "");
    assert_eq!(
        app.effects.last().expect("catalogue request")["body"]["request"]["op"],
        "open"
    );
    grants["owned_campaigns"] = json!([]);
    app.apply_catalog(grants);
    app.accounts_reply(
        "a:wizard-catalogue",
        json!({"lease":"00112233-4455-6677-8899-aabbccddeeff", "count":1}),
    );
    assert_ne!(app.current_route(), "wizard");
    assert_eq!(app.role(), "viewer");
    app.apply_catalog(catalogue("owner"));
    app.accounts_action("a:wizard", "");
    reply["catalogue"]["available"] = json!(false);
    app.accounts_reply("a:wizard-load", reply);
    app.effects.clear();
    assert!(!format!("{:?}", app.wizard_panel()).contains("a:wizard-cat-open"));
    app.accounts_action("a:wizard-cat-open", "");
    app.accounts_action("a:wizard-templates", "");
    assert!(app.effects.is_empty());
}

#[test]
fn transfer_library_opens_the_saved_collection_and_returns_to_transfer() {
    let mut app = open();
    app.action("a:wizard-new:monster", "");
    app.action("a:wizard-library", "");
    assert!(app.wizard_guard());
    assert!(!app.accounts.wizard.library_only);
    let mut app = start("owner", false);
    app.accounts_reply(
        "a:wizard-load",
        json!({"system":"pf2e","drafts":[],"revision":1}),
    );
    app.action("collection:campaign", "");
    assert_eq!(app.current_route(), "transfer");
    app.action("a:wizard-library", "");
    assert!(app.accounts.wizard.library_only);
    app.accounts_reply(
        "a:wizard-load",
        json!({"system":"pf2e","drafts":[],"revision":1}),
    );
    let view = app.wizard_workspace();
    assert!(find(&view, "wizard-creation").is_none());
    assert!(find(&view, "wizard-list").is_some());
    assert!(
        find(&view, "wizard-header")
            .expect("heading")
            .children
            .iter()
            .any(|n| n.action == "a:wizard-exit" && n.text.contains("Transfer"))
    );
    app.action("a:wizard-exit", "");
    assert_eq!(app.current_route(), "transfer");
    app.workspace["role"] = json!("viewer");
    app.catalog["campaign_roles"]["coast"] = json!("player");
    app.action("a:wizard-library", "");
    assert!(!app.wizard_active());
}
