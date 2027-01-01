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
    let mut app = start("gm", false);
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
fn restore_wizard_requires_a_current_campaign_gm_even_without_a_session() {
    for (role, qr) in [("owner", false), ("viewer", false), ("gm", true)] {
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
    app.apply_catalog(catalogue("gm"));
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
    let mut app = start("gm", false);
    let generation = app.generation;
    let epoch = app.form_epoch;
    app.go("Notebook");
    assert!(!app.accounts_current("a:wizard-load", generation, epoch));
    app.accounts_reply("a:wizard-load", json!({"system":"pf2e","drafts":[]}));
    assert!(app.accounts.wizard.data.is_null());
}
