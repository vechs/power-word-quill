use super::*;

fn gm_app() -> App {
    App {
        logged_in: true,
        tab: "Foundry".into(),
        workspace: json!({"id":"w","role":"owner"}),
        selected: json!({"campaign_id":"c"}),
        ..App::default()
    }
}
fn open() -> App {
    let mut app = gm_app();
    app.accounts.secure = true;
    app.accounts_action("a:wizard", "");
    app.accounts_reply(
        "a:wizard-load",
        json!({"review_provider":"foundry","revision":2,"system":"pf2e","drafts":[]}),
    );
    app.effects.clear();
    app
}
fn last(app: &App) -> &Value {
    app.effects.last().expect("effect")
}
#[test]
fn system_selection_requires_owner_even_without_a_shared_session() {
    for role in ["viewer", "editor", "player"] {
        let mut app = gm_app();
        app.workspace["role"] = json!(role);
        app.accounts_action("a:wizard", "");
        assert!(app.effects.is_empty());
    }
    let mut app = gm_app();
    app.tab = "CampaignAdmin".into();
    app.accounts_action("a:wizard", "");
    assert_eq!(last(&app)["path"], "/workspaces/w/campaigns/c/wizard");
    app.accounts_reply(
        "a:wizard-load",
        json!({"revision":0,"system":"","systems":[{"id":"pf2e","name":"Pathfinder"}],"drafts":[]}),
    );
    app.accounts_action("a:wizard-system", "");
    assert_eq!(last(&app)["body"], json!({"base":0,"system":"pf2e"}));
}
#[test]
fn stale_navigation_explains_role_then_disconnection_without_opening() {
    let mut app = gm_app();
    app.workspace["role"] = json!("player");
    app.go("Wizard");
    assert!(app.notice.contains("campaign owner"));
    app.logged_in = false;
    app.go("Wizard");
    assert!(app.notice.contains("Reconnect"));
    assert!(app.effects.is_empty());
}

#[test]
fn readiness_distinguishes_transport_destination_and_source_review() {
    let mut app = open();
    assert!(format!("{:?}", app.wizard_workspace()).contains("separate review"));
    app.accounts.secure = false;
    assert!(format!("{:?}", app.wizard_workspace()).contains("HTTPS"));
    app.accounts.secure = true;
    app.accounts.wizard.data["review_provider"] = Value::Null;
    assert!(format!("{:?}", app.wizard_workspace()).contains("No review destination"));
    app.accounts.wizard.data["system"] = json!("dnd5e");
    assert!(format!("{:?}", app.wizard_workspace()).contains("5e drafts"));
    assert!(app.effects.is_empty());
}

#[test]
fn draft_edits_are_versioned_and_xp_comes_from_server() {
    for kind in ["item", "monster", "encounter"] {
        let mut app = open();
        app.accounts_action(&format!("a:wizard-new:{kind}"), "");
        app.set("wizard-name", "Beacon");
        if kind == "encounter" {
            app.set("wizard-0-name", "Crab");
        }
        app.accounts_action("a:wizard-save", "");
        assert_eq!(last(&app)["body"]["base"], 2);
        let draft = last(&app)["body"]["draft"].clone();
        assert_eq!(draft["kind"], kind);
        assert!(draft.get("balance").is_none());
        app.accounts_reply("a:wizard-save",json!({"revision":3,"system":"pf2e","drafts":[{"id":"x","draft":draft,"balance":{"xp":40}}]}));
        assert!(format!("{:?}", app.wizard_workspace()).contains("40 XP"));
        app.accounts_action("a:wizard-edit", "");
        app.set("wizard-name", "Harbour");
        app.accounts_action("a:wizard-save", "");
        assert_eq!(last(&app)["body"]["id"], "x");
        assert!(last(&app)["body"].get("strike_ranges").is_none());
        assert_eq!(last(&app)["body"]["base"], 3);
    }
}
#[test]
fn mcp_keys_are_clearable_and_context_is_opt_in() {
    let mut app = open();
    app.accounts_action("a:wizard-mcp", "");
    app.accounts_action("a:wizard-issue", "");
    assert_eq!(last(&app)["body"], json!({"context":false}));
    app.accounts_reply("a:wizard-issue", json!({"token":"private-token"}));
    assert!(!format!("{:?}", app.wizard_workspace()).contains("private-token"));
    app.accounts_action("a:wizard-copy", "");
    assert_eq!(last(&app)["value"], "private-token");
    assert!(app.accounts.wizard.mcp.is_empty());
    app.set("wizard-context", "true");
    app.accounts_action("a:wizard-issue", "");
    assert_eq!(last(&app)["body"], json!({"context":true}));
}
#[test]
fn gm_must_approve_the_exact_destination_and_draft_twice() {
    let token = "a".repeat(64);
    for stale in [true, false] {
        let mut app = open();
        let draft = json!({"kind":"item","name":"Flute","system":"pf2e"});
        app.accounts.wizard.data["drafts"] = json!([{"origin":"mcp","id":"x","draft":draft}]);
        app.accounts_action("a:wizard-view:0", "");
        assert!(app.effects.is_empty());
        app.accounts_action("a:wizard-review", "");
        let mut review = json!({"world":"coast","relay_url":"https://relay.example","draft":draft});
        app.accounts_reply("a:wizard-review", review.clone());
        app.set("wizard-token", &token);
        assert!(!format!("{:?}", app.wizard_workspace()).contains(&token));
        app.accounts_action("a:wizard-send", "");
        assert_eq!(last(&app)["body"], json!({"base":2,"id":"x"}));
        if stale {
            review["world"] = json!("other");
        }
        app.accounts_reply("a:wizard-send", review);
        if stale {
            assert!(app.effects.iter().any(|e| e["kind"] == "a:wizard-stop"));
            assert!(!app.effects.iter().any(|e| e["kind"] == "a:wizard-send"));
            assert_eq!(app.tab, "Home");
        } else {
            assert_eq!(last(&app)["kind"], "a:wizard-send");
        }
        assert!(app.get("wizard-token").is_empty());
        app.effects.clear();
        app.accounts_action("a:wizard-send", "");
        assert!(app.effects.is_empty());
    }
}

fn review_creation(kind: &str) -> (App, Value) {
    let mut app = open();
    let draft = json!({"kind":kind,"name":"Beacon","system":"pf2e"});
    app.accounts.wizard.data["drafts"] = json!([{"origin":"manual","id":"x","draft":draft}]);
    app.accounts_action("a:wizard-view:0", "");
    let review = json!({"world":"coast","relay_url":"https://relay.example","draft":draft});
    (app, review)
}

#[test]
fn publication_previews_match_the_document_type_and_destination() {
    for (kind, location) in [
        ("item", "Items → PWQ Exports"),
        ("monster", "Actors → PWQ Exports"),
        ("encounter", "Scenes and Journals → PWQ Exports"),
    ] {
        let (mut app, review) = review_creation(kind);
        assert!(format!("{:?}", app.wizard_workspace()).contains(location));
        app.accounts_action("a:wizard-review", "");
        app.accounts_reply("a:wizard-review", review);
        let view = format!("{:?}", app.wizard_workspace());
        assert!(view.contains(location));
        for phrase in [
            "inactive scene",
            "private journal",
            "unstarted combat",
            "hidden tokens",
        ] {
            assert_eq!(view.contains(phrase), kind == "encounter");
        }
    }
}

#[test]
fn revoked_review_destination_cannot_use_a_pending_approval() {
    let (mut app, review) = review_creation("monster");
    app.accounts_action("a:wizard-review", "");
    app.accounts_reply("a:wizard-review", review.clone());
    app.set("wizard-token", "a".repeat(64));
    app.accounts_action("a:wizard-send", "");
    app.effects.clear();
    app.accounts.wizard.data["review_provider"] = json!("none");
    app.accounts_reply("a:wizard-send", review);
    assert!(!app.effects.iter().any(|e| e["kind"] == "a:wizard-send"));
    assert!(app.get("wizard-token").is_empty());
}

#[test]
fn wizard_receipts_are_final_and_never_trigger_retries() {
    for (kind, status, message) in [
        ("item", "reused", "GM chose an existing Foundry item"),
        ("monster", "partial", "pwq-artwork"),
        ("item", "partial", "pwq-artwork"),
        (
            "encounter",
            "created",
            "Check PWQ Exports in Scenes and Journals",
        ),
        ("encounter", "partial", "Some documents may already exist"),
        ("encounter", "conflict", "duplicate names"),
        ("encounter", "failed", "Creation was not confirmed"),
    ] {
        let (mut app, review) = review_creation(kind);
        app.accounts_action("a:wizard-review", "");
        app.accounts_reply("a:wizard-review", review.clone());
        app.set("wizard-token", "a".repeat(64));
        app.accounts_action("a:wizard-send", "");
        app.accounts_reply("a:wizard-send", review);
        assert_eq!(last(&app)["kind"], "a:wizard-send");
        app.effects.clear();
        let epoch = app.accounts.wizard.epoch;
        for receipt in [status, "rejected"] {
            app.accounts_action(
                "a:wizard-status",
                &json!({"epoch":epoch,"status":receipt}).to_string(),
            );
        }
        assert!(format!("{:?}", app.wizard_workspace()).contains(message));
        app.accounts_action("a:wizard-send", "");
        assert!(app.effects.is_empty());
    }
}

#[test]
fn copy_requires_matching_destination_and_confirmation_of_both_revisions() {
    let mut app = gm_app();
    app.tab = "Collections".into();
    app.accounts_action("a:wizard", "");
    app.accounts_reply(
        "a:wizard-load",
        json!({"revision":2,"system":"pf2e","drafts":[]}),
    );
    assert_eq!(app.current_route(), "wizard");
    app.effects.clear();
    app.accounts.wizard.data["drafts"] = json!([{"id":"x","draft":{"kind":"item","name":"Flute"}}]);
    app.accounts_action("a:wizard-view:0", "");
    app.accounts_action("a:wizard-destinations", "");
    assert_eq!(
        last(&app)["path"],
        "/workspaces/w/campaigns/c/wizard/destinations"
    );
    app.accounts_reply(
        "a:wizard-destinations",
        json!([
            {"campaign_id":"c","workspace_id":"w","system":"pf2e","revision":1},
            {"campaign_id":"d","workspace_id":"z","system":"other","revision":9},
            {"campaign_id":"e","workspace_id":"z","campaign":"Bay","system":"pf2e","revision":7}
        ]),
    );
    assert_eq!(app.accounts.wizard.destinations.len(), 1);
    app.effects.clear();
    app.accounts_action("a:wizard-transfer", "");
    app.accounts_action("a:wizard-target:0", "");
    assert!(app.effects.is_empty());
    assert!(format!("{:?}", app.wizard_workspace()).contains("Bay"));
    app.accounts_action("a:wizard-transfer", "");
    assert_eq!(last(&app)["path"], "/workspaces/w/campaigns/c/wizard/copy");
    assert_eq!(
        last(&app)["body"],
        json!({"base":2,"id":"x","campaign_id":"e","workspace_id":"z","target_base":7})
    );
    app.accounts_reply("a:wizard-transfer", json!({"revision":8,"id":"new"}));
    assert_eq!(app.accounts.wizard.data["revision"], 2);
    app.accounts_action("a:wizard-transfer", "");
    assert_eq!(app.effects.len(), 1);
}

#[test]
fn five_e_uses_its_own_draft_fields_without_a_connector_write() {
    for kind in ["item", "monster", "encounter"] {
        let mut app = open();
        app.accounts.wizard.data["system"] = json!("dnd5e");
        app.accounts_action("a:wizard-mcp", "");
        app.accounts_action("a:wizard-templates", "");
        app.accounts_action(&format!("a:wizard-new:{kind}"), "");
        app.set("wizard-name", "Lantern");
        app.set("wizard-0-name", "Moth");
        app.set("wizard-0-cr", "1/4");
        app.accounts_action("a:wizard-save", "");
        let draft = last(&app)["body"]["draft"].clone();
        assert_eq!(draft["system"], "dnd5e");
        assert!(draft.get("level").is_none());
        match kind {
            "item" => assert_eq!(draft["attunement"], "none"),
            "monster" => assert_eq!(draft["cr"], "0"),
            _ => assert_eq!(draft["creatures"][0]["cr"], "1/4"),
        }
        app.accounts_reply(
            "a:wizard-save",
            json!({"revision":3,"system":"dnd5e","drafts":[{"id":"x","draft":draft}]}),
        );
        app.effects.clear();
        app.accounts_action("a:wizard-review", "");
        assert!(app.effects.is_empty());
    }
}

#[test]
fn home_offers_the_wizard_without_transcript_access_and_rechecks_campaign_role() {
    let mut app = gm_app();
    app.tab = "Home".into();
    app.catalog = json!({"sessions":[]});
    app.selected["access"] = json!({"transcript":false});
    assert!(app.wizard_available());
    app.catalog["campaign_roles"] = json!({"c":"player"});
    assert!(!app.wizard_available());
    app.catalog["campaign_roles"] = json!({"c":"owner"});
    app.accounts.qr = true;
    assert!(!app.wizard_available());
}

#[test]
fn cited_proposals_show_the_reviewed_revision_before_copy_or_send() {
    let mut app = open();
    app.accounts.wizard.data["drafts"] = json!([{"origin":"mcp","id":"x","citation_count":1,"draft":{"name":"Beacon","kind":"item","system":"pf2e"}}]);
    app.accounts_action("a:wizard-view:0", "");
    app.accounts_action("a:wizard-review", "");
    assert!(format!("{:?}", app.wizard_workspace()).contains("Review the cited sources"));
    app.accounts_action("a:wizard-destinations", "");
    assert!(app.effects.is_empty());
    app.accounts_action("a:wizard-sources", "");
    assert_eq!(last(&app)["body"], json!({"base":2,"id":"x"}));
    app.accounts_reply(
        "a:wizard-sources",
        json!({"sources":[{"title":"Watch","version":3,"excerpt":"The warning light"}]}),
    );
    assert!(format!("{:?}", app.wizard_workspace()).contains("The warning light"));
    app.accounts_action("a:wizard-review", "");
    assert_eq!(last(&app)["tag"], "a:wizard-review");
    app.wizard_error("a:wizard-review", 409, "Changed source");
    assert!(!format!("{:?}", app.wizard_workspace()).contains("The warning light"));
}

#[test]
fn treasure_and_creature_actions_round_trip_in_shared_forms() {
    let mut app = open();
    app.accounts_action("a:wizard-new:item", "");
    app.set("wizard-name", "Whistle");
    assert!(
        app.wizard_draft()
            .expect("equipment")
            .get("item_type")
            .is_none()
    );
    app.set("wizard--item_type", "treasure");
    assert_eq!(
        app.wizard_draft().expect("treasure")["item_type"],
        "treasure"
    );

    app.accounts_action("a:wizard-back", "");
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Heron");
    let unarmed = app.wizard_draft().expect("no attack required");
    assert!(unarmed.get("strike").is_none());
    app.accounts_action("a:wizard-pf:strike:toggle", "");
    assert_eq!(app.wizard_draft().expect("armed")["strike"], "Claw");
    app.accounts_action("a:wizard-pf:strike:toggle", "");
    assert_eq!(app.wizard_draft().expect("unarmed"), unarmed);
    app.accounts_action("a:wizard-pf:open:actions", "");
    for _ in 0..9 {
        app.accounts_action("a:wizard-pf:add:actions", "");
    }
    assert!(format!("{:?}", app.wizard_workspace()).contains("Actions · 9"));
    assert!(app.wizard_draft().is_err());
    for i in 1..9 {
        app.accounts_action(&format!("a:wizard-pf:remove:action-{i}"), "");
    }
    app.set("wizard-action-0-name", "Flare");
    app.set("wizard-action-0-description", "A burst of light.");
    for (choice, expected) in [("0", json!(0)), ("reaction", json!("reaction"))] {
        app.set("wizard-action-0-cost", choice);
        let draft = app.wizard_draft().expect("action type");
        assert_eq!(draft["actions"][0]["cost"], expected);
        app.wizard_edit("monster", &draft);
        assert_eq!(app.get("wizard-action-0-cost"), choice);
    }
    app.set("wizard-action-0-cost", "2");
    let monster = app.wizard_draft().expect("monster");
    assert_eq!(
        monster["actions"],
        json!([{"name":"Flare","cost":2,"description":"A burst of light."}])
    );
    app.wizard_edit("monster", &monster);
    assert_eq!(app.wizard_draft().expect("copy"), monster);
    app.accounts_action("a:wizard-pf:open:actions", "");
    app.accounts_action("a:wizard-pf:remove:action-0", "");
    assert!(
        app.wizard_draft()
            .expect("monster")
            .get("actions")
            .is_none()
    );
}

#[test]
fn projected_encounter_adjustments_are_local_until_confirmed() {
    let mut app = open();
    app.accounts_action("a:wizard-new:encounter", "");
    app.set("wizard-name", "At the gate");
    app.set("wizard-0-name", "Sentry");
    app.set("wizard-0-level", "21");
    app.accounts_action("a:wizard-balance", "");
    assert_eq!(
        app.notice,
        "Check the party and group counts. Use creature levels within four levels of the party."
    );
    app.set("wizard-0-level", "1");
    app.accounts_action("a:wizard-balance", "");
    assert!(format!("{:?}", app.wizard_workspace()).contains("40 XP · Trivial"));
    app.accounts_action("a:wizard-adjust:Unknown", "");
    assert_eq!(app.get("wizard-0-count"), "1");
    app.accounts_action("a:wizard-adjust:Moderate", "");
    assert_eq!(app.get("wizard-0-count"), "2");
    assert!(app.effects.is_empty());
    app.accounts_action("a:wizard-save", "");
    let draft = &last(&app)["body"]["draft"];
    assert_eq!(draft["creatures"][0]["count"], 2);
    assert!(draft.get("xp").is_none());
}

#[test]
fn drafts_remain_editable_without_a_publication_target() {
    for provider in ["owlbear", "none", "unknown"] {
        let mut app = open();
        app.accounts.wizard.data["review_provider"] = json!(provider);
        app.accounts.wizard.data["drafts"] =
            json!([{"id":"x","draft":{"kind":"item","name":"Lantern","system":"pf2e"}}]);
        app.accounts_action("a:wizard-view:0", "");
        assert!(app.wizard_available());
        app.accounts_action("a:wizard-review", "");
        assert!(app.effects.is_empty());
        assert!(!format!("{:?}", app.wizard_workspace()).contains("a:wizard-review"));
        app.accounts_action("a:wizard-edit", "");
        assert_eq!(app.get("wizard-name"), "Lantern");
    }
}

#[test]
fn library_save_and_draft_status_are_independent_of_publication() {
    let mut app = open();
    app.accounts.wizard.data["review_provider"] = json!("none");
    app.accounts_action("a:wizard-new:item", "");
    app.set("wizard-name", "Whistle");
    app.set("wizard-collection", "Coast//Pier");
    app.accounts_action("a:wizard-save", "");
    assert!(app.effects.is_empty());
    app.set("wizard-collection", "Coast/Pier");
    app.accounts_action("a:wizard-save", "");
    let save = last(&app);
    assert_eq!(save["path"], "/workspaces/w/campaigns/c/wizard");
    assert_eq!(save["body"]["status"], "saved");
    assert_eq!(save["body"]["collection"], "Coast/Pier");
    let draft = save["body"]["draft"].clone();
    assert!(draft.get("status").is_none() && draft.get("collection").is_none());
    app.accounts_reply("a:wizard-save",json!({"revision":3,"system":"pf2e","drafts":[{"id":"x","status":"saved","collection":"Coast/Pier","draft":draft}]}));
    assert_eq!(app.accounts.wizard.folder, "Coast/Pier");
    app.accounts_action("a:wizard-edit", "");
    assert_eq!(app.get("wizard-collection"), "Coast/Pier");
    app.set("wizard-collection", "");
    app.accounts_action("a:wizard-draft", "");
    let change = &last(&app)["body"];
    assert_eq!(change["base"], 3);
    assert_eq!(change["id"], "x");
    assert_eq!(change["status"], "draft");
    assert_eq!(change["collection"], "");
}

#[test]
fn collection_navigation_is_local_and_uses_authorised_snapshot_indices() {
    let mut app = open();
    app.accounts.wizard.data["drafts"] = json!([
        {"id":"first","status":"draft","draft":{"kind":"item","name":"Bell"}},
        {"id":"second","status":"saved","collection":"Coast/Pier","draft":{"kind":"item","name":"Bell"}},
        {"id":"third","status":"draft","collection":"Coast/Pier","draft":{"kind":"monster","name":"Eel"}}
    ]);
    app.accounts_action("a:wizard-filter:saved", "");
    assert_eq!(app.accounts.wizard.library().folders["Coast"], 1);
    app.accounts_action("a:wizard-folder:0", "");
    app.accounts_action("a:wizard-folder:0", "");
    let view = format!("{:?}", app.wizard_workspace());
    assert!(view.contains("Bell") && !view.contains("Eel"));
    app.accounts_action("a:wizard-view:1", "");
    assert_eq!(app.accounts.wizard.selected()["id"], "second");
    app.accounts_action("a:wizard-back", "");
    app.accounts_action("a:wizard-up", "");
    app.accounts_action("a:wizard-new:monster", "");
    assert_eq!(app.get("wizard-collection"), "Coast");
    assert!(app.effects.is_empty());
}

#[test]
fn pf2e_components_round_trip_with_nested_rules_and_review() {
    let mut app = open();
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Beacon warden");
    let mut monster = app.wizard_draft().expect("basic monster");
    let resist = json!({"key":"Resistance","type":"fire","value":4});
    let modifier = json!({"key":"FlatModifier","selector":"ac","type":"status","value":-1});
    monster["adjustment"] = json!("elite");
    monster["traits"] = json!(["construct"]);
    monster["languages"] = json!(["common"]);
    monster["skills"] = json!([{"name":"athletics","modifier":8}]);
    monster["items"] = json!([{"name":"Lantern","description":"","rules":[resist]}]);
    monster["attacks"] =
        json!([{"name":"Snap","attack":7,"damage":"1d6+2","damage_type":"piercing"}]);
    monster["actions"] =
        json!([{"name":"Dazzle","cost":2,"description":"Flash light.","rules":[modifier]}]);
    monster["actions"][0]["trigger"] = json!("An enemy approaches");
    monster["actions"][0]["requirements"] = json!("Lantern lit");
    monster["actions"][0]["frequency"] = json!({"max":2,"per":"hour"});
    monster["passives"] = json!([{"name":"Glow","description":"Sheds light."}]);
    monster["effects"] = json!([{"name":"Dim","description":"","rules":[resist]}]);
    app.wizard_edit("monster", &monster);
    assert_eq!(app.wizard_draft().expect("round trip"), monster);
    let mut entries = Vec::new();
    fields::details(&mut entries, &json!({"draft":monster}));
    let view = format!("{entries:?}");
    for text in [
        "elite",
        "construct",
        "common",
        "athletics",
        "Lantern",
        "Resistance",
        "Snap",
        "Dazzle",
        "An enemy approaches",
        "Lantern lit",
        "2 per hour",
        "Flat modifier",
        "Glow",
        "Dim",
    ] {
        assert!(view.contains(text), "{text}");
    }
    assert!(app.effects.is_empty());
}

#[test]
fn item_automation_is_bounded_and_unknown_rule_types_are_inert() {
    let mut app = open();
    app.accounts_action("a:wizard-new:item", "");
    app.set("wizard-name", "Lens");
    app.accounts_action("a:wizard-pf:rule:item:Script", "");
    app.accounts_action("a:wizard-pf:rule:item:FlatModifier", "");
    app.set("wizard-rule-0-value", "0");
    assert!(app.wizard_draft().is_err());
    app.set("wizard-rule-0-value", "2");
    for _ in 0..35 {
        app.accounts_action("a:wizard-pf:rule:item:Weakness", "");
    }
    let draft = app.wizard_draft().expect("rules");
    assert_eq!(arr(&draft, "rules").len(), 32);
    assert_eq!(
        draft["rules"][0],
        json!({"key":"FlatModifier","type":"status","selector":"ac","value":2})
    );
    app.wizard_edit("item", &draft);
    assert_eq!(app.wizard_draft().expect("item"), draft);
}

#[test]
fn filter_component_sources_locally_and_copy_only_typed_mechanics() {
    let mut app = open();
    app.accounts.wizard.data["choices"] = json!({"actions":[{"name":"Flash","description":"Reaction.","cost":null,"uuid":"private-id"}, {"name":"Claw","cost":1}]});
    app.accounts.wizard.data["drafts"] = json!([
        {"status":"saved","draft":{"system":"pf2e","kind":"monster","name":"Leviathan","actions":[{"name":"Flash","description":"Quick light.","cost":2}]}},
        {"status":"draft","draft":{"system":"pf2e","kind":"monster","name":"Hidden","actions":[{"name":"Flash","description":"Draft only.","cost":3}]}}
    ]);
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Cave worm");
    app.accounts_action("a:wizard-pf:open:actions", "");
    app.set("wizard-component-query", "flAS");
    app.accounts_action("a:wizard-pf:filter:actions", "");
    let view = format!("{:?}", app.wizard_workspace());
    assert!(view.contains("Flash · Foundry") && view.contains("Flash · Saved · Leviathan"));
    assert!(
        !view.contains("private-id")
            && !view.contains("Hidden")
            && !view.contains("Claw · Foundry")
    );
    app.set("wizard-component-choice", "Foundry-0");
    app.accounts_action("a:wizard-pf:pick:actions", "");
    assert!(app.wizard_draft().is_err());
    app.set("wizard-action-0-cost", "1");
    app.set("wizard-component-choice", "Saved-0");
    app.accounts_action("a:wizard-pf:pick:actions", "");
    assert_eq!(
        app.wizard_draft().expect("components")["actions"],
        json!([
           {"name":"Flash","description":"Reaction.","cost":1},
           {"name":"Flash","description":"Quick light.","cost":2}
        ])
    );
    assert!(app.effects.is_empty());
}

#[test]
fn pack_lookup_is_explicit_and_never_replaces_manual_edits() {
    let mut app = open();
    app.accounts_action("a:wizard-new:item", "");
    app.set("wizard-name", "Bracer");
    app.accounts_action("a:wizard-pf:open:traits", "");
    app.accounts_action("a:wizard-pf:add:traits", "");
    app.set("wizard-trait-0-name", "rare");
    app.set("wizard-component-query", "ice & ash");
    app.accounts_action("a:wizard-pf:packs:traits", "");
    assert_eq!(
        last(&app)["path"],
        "/workspaces/w/campaigns/c/wizard/choices?kind=traits&q=ice%20%26%20ash"
    );
    app.accounts_reply("a:wizard-choices", json!({"choices":{"traits":["fire"]}}));
    app.set("wizard-component-choice", "Pack-0");
    app.accounts_action("a:wizard-pf:pick:traits", "");
    assert_eq!(
        app.wizard_draft().expect("edited traits")["traits"],
        json!(["rare", "fire"])
    );
    app.accounts_action("a:wizard-pf:open:traits", "");
    app.accounts_action("a:wizard-pf:open:traits", "");
    assert!(!format!("{:?}", app.wizard_workspace()).contains("fire · Pack"));
}

#[test]
fn library_rules_with_conditions_are_never_imported_as_unconditional_effects() {
    let mut app = open();
    app.accounts.wizard.data["choices"] = json!({"passives":[{"name":"Flame guard","rules":[{"key":"Resistance","type":"cold","value":3,"predicate":[{"not":"target:trait:fire"}]}]}]});
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Crab");
    app.accounts_action("a:wizard-pf:open:passives", "");
    app.set("wizard-component-choice", "Foundry-0");
    app.accounts_action("a:wizard-pf:pick:passives", "");
    assert!(app.notice.contains("Skipped unsupported"));
    assert_eq!(
        app.wizard_draft().expect("plain component")["passives"],
        json!([{"name":"Flame guard","description":""}])
    );
}

#[test]
fn action_suggestions_require_opt_in_and_stage_only_new_rules() {
    let mut app = open();
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Heron");
    let mut monster = app.wizard_draft().expect("valid monster");
    let first = json!({"key":"Weakness","type":"fire","value":2});
    let extra = json!({"key":"Resistance","type":"cold","value":3});
    monster["actions"] =
        json!([{"name":"Ward","cost":1,"description":"Cold resistance 3","rules":[first]}]);
    app.accounts_action("a:wizard-back", "");
    app.accounts.wizard.data["drafts"] = json!([{"id":"key","draft":monster,"collection":"Pier"}]);
    app.accounts_action("a:wizard-view:0", "");
    app.accounts_action("a:wizard-rules-open:0", "");
    assert_eq!(
        last(&app)["path"],
        "/workspaces/w/campaigns/c/wizard/rules/check"
    );
    assert_eq!(last(&app)["body"], json!({"base":2,"id":"key","index":0}));
    app.accounts_reply(
        "a:wizard-rules-check",
        json!({"models":["swift"],"managed":true}),
    );
    app.effects.clear();
    app.accounts_action("a:wizard-rules-workspace", "");
    assert!(app.effects.is_empty());
    app.set("wizard-rule-model", "swift");
    app.accounts_action("a:wizard-rules-managed", "");
    assert_eq!(
        last(&app)["body"],
        json!({"selection":{"base":2,"id":"key","index":0},"location":"managed","model":"swift"})
    );
    app.accounts_reply(
        "a:wizard-rules-submit",
        json!({"run":{"status":"queued","location":"managed"}}),
    );
    assert!(format!("{:?}", app.wizard_workspace()).contains("Managed AI · personal allowance"));
    assert!(app.waiting_for_rules());
    app.accounts_action("a:wizard-rules-check", "");
    app.accounts_reply(
        "a:wizard-rules-check",
        json!({"run":{"status":"completed","rules":[first,extra]}}),
    );
    assert!(!app.waiting_for_rules());
    app.effects.clear();
    app.accounts_action("a:wizard-rules-stage", "");
    assert!(app.effects.is_empty());
    assert_eq!(app.get("wizard-collection"), "Pier");
    assert_eq!(
        app.wizard_draft().expect("editable")["actions"][0]["rules"],
        json!([first, extra])
    );
    assert_eq!(app.accounts.wizard.selected()["draft"], monster);
}

#[test]
fn oversized_creature_stays_in_the_editor() {
    let mut app = open();
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Sentinel");
    let mut draft = app.wizard_draft().expect("basic monster");
    let part = json!({"name":"Glare","description":"灯".repeat(500)});
    for key in ["items", "passives", "effects"] {
        draft[key] = json!(vec![&part; 8]);
    }
    app.wizard_edit("monster", &draft);
    app.accounts_action("a:wizard-save", "");
    assert!(app.effects.is_empty());
    assert!(app.notice.contains("30,000"));
    assert_eq!(app.get("wizard-name"), "Sentinel");
}

#[test]
fn action_headings_share_cost_geometry_and_accessible_labels() {
    for (cost, width, spoken) in [
        (1, 16, "1 action"),
        (2, 24, "2 actions"),
        (3, 32, "3 actions"),
    ] {
        let heading = action_heading(&json!({"name":"Tide","cost":cost}), 0);
        assert_eq!(heading.text, "Tide");
        assert_eq!(heading.hint, format!("Tide, {spoken}"));
        let (glyph, pixels, label) = heading.action_pips.expect("pips").display();
        assert_eq!((pixels, label), (width, spoken));
        let icons = quill_design::icons();
        let icon = std::str::from_utf8(icons[glyph.path()]).expect("SVG");
        assert!(icon.contains(&format!("viewBox=\"0 0 {width} 16\"")));
        assert_eq!(icon.matches('M').count(), cost);
    }
    for (cost, label, path) in [
        (json!(0), "Free action", "action-free.svg"),
        (json!("reaction"), "Reaction", "action-reaction.svg"),
    ] {
        let heading = action_heading(&json!({"name":"Tide","cost":cost}), 0);
        let (glyph, width, spoken) = heading.action_pips.expect("symbol").display();
        assert_eq!((glyph.path(), width, spoken), (path, 16, label));
        assert_eq!(heading.hint, format!("Tide, {label}"));
    }
    for cost in [
        json!(-1),
        json!(4),
        json!("0"),
        json!("passive"),
        Value::Null,
    ] {
        assert!(
            action_heading(&json!({"name":"Tide","cost":cost}), 0)
                .action_pips
                .is_none()
        );
    }
}

#[test]
fn indexed_monster_selects_only_reviewed_parts_in_a_new_entry() {
    let mut app = open();
    app.accounts.wizard.folder = "Coast".into();
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Sentinel");
    let mut draft = app.wizard_draft().expect("base monster");
    draft["traits"] = json!(["beast", "water"]);
    draft["actions"] = json!([{"name":"Signal","description":"","cost":2}]);
    app.accounts_action("a:wizard-back", "");
    app.accounts_action("a:wizard-templates", "");
    app.set("wizard-q", "Sentinel");
    app.accounts_action("a:wizard-find", "");
    app.accounts_reply(
        "a:wizard-find",
        json!({"templates":[{"title":"Sentinel","pack":"pf2e.coast","draft":draft,"omitted":["Reef"]}],"page":0,"more":false}),
    );
    app.set("wizard-q", "different");
    app.accounts_action("a:wizard-template:0", "");
    assert!(app.accounts.wizard.pack.selected.is_none());
    app.set("wizard-q", "Sentinel");
    app.accounts_action("a:wizard-template:0", "");
    assert!(format!("{:?}", app.wizard_workspace()).contains("Reef"));
    app.accounts_action("a:wizard-keep:traits:1", "");
    app.accounts_action("a:wizard-keep:actions:0", "");
    app.accounts_action("a:wizard-use-template", "");
    app.set("wizard-name", "Copy");
    app.accounts_action("a:wizard-save", "");
    let body = &last(&app)["body"];
    assert_eq!(body["draft"]["traits"], json!(["beast"]));
    assert!(body["draft"].get("actions").is_none());
    assert!(body.get("id").is_none());
    assert_eq!(body["collection"], "Coast");
    assert_eq!(
        app.accounts.wizard.templates["templates"][0]["draft"],
        draft
    );
}

#[test]
fn renamed_template_keeps_full_prose_and_selected_spells_through_foundry_review() {
    let mut app = open();
    app.accounts.wizard.data["wizard_template_origin"] = json!(true);
    let spells = (0..26)
        .map(|i| {
            json!({
                "name":format!("Tide {i}"), "rank":i / 4, "uses":if i == 20 {2} else {1}
            })
        })
        .collect::<Vec<_>>();
    let draft = json!({
        "name":"Keeper","kind":"monster","system":"pf2e",
        "description":format!("The keeper guards {}. Cast [[Tide 20|Spell]].", "燈".repeat(220)),
        "actions":[{"name":"Flare","cost":2,"description":"Cast [[Tide 20]]."}],
        "spellcasting":[
            {"name":"Water","mode":"prepared","tradition":"primal","attack":12,"dc":22,
             "slots":[4,4,4,4,4,5,2],"spells":spells},
            {"name":"Fire","mode":"innate","tradition":"arcane","attack":8,"dc":18,
             "spells":[{"name":"Flame","rank":3}]}
        ]
    });
    app.accounts_action("a:wizard-templates", "");
    app.accounts_action("a:wizard-find", "");
    app.accounts_reply(
        "a:wizard-find",
        json!({"templates":[{"title":"Keeper","publication":"Tide Book","draft":draft}],"page":0,"more":false}),
    );
    app.accounts_action("a:wizard-template:0", "");
    let picker = format!("{:?}", app.wizard_workspace());
    assert!(picker.contains("The keeper guards"));
    assert!(picker.contains("Water · 26 spells"));
    assert!(picker.contains("Fire · 1 spell"));
    assert!(!picker.contains("Action descriptions needed"));
    app.accounts_action("a:wizard-keep:spellcasting:1", "");
    app.accounts_action("a:wizard-use-template", "");
    let edit = format!("{:?}", app.wizard_workspace());
    assert!(edit.contains("Spellcasting · 1 · 26 spells"));
    assert!(edit.contains("[[Fireball|Spell]]"));
    app.set("wizard-name", "Reef keeper");
    app.accounts_action("a:wizard-save", "");
    let saved = &last(&app)["body"]["draft"];
    assert_eq!(saved["name"], "Reef keeper");
    assert_eq!(saved["template_origin"]["name"], "Keeper");
    assert_eq!(saved["template_origin"]["publication"], "Tide Book");
    assert_eq!(arr(&saved["template_origin"], "text").len(), 2);
    assert!(!saved["template_origin"].to_string().contains("Cast"));
    assert_eq!(saved["description"], draft["description"]);
    assert_eq!(saved["actions"], draft["actions"]);
    assert_eq!(saved["spellcasting"], json!([draft["spellcasting"][0]]));
    let review = json!({"world":"coast","relay_url":"https://relay.example","draft":saved});
    app.accounts_reply(
        "a:wizard-save",
        json!({"review_provider":"foundry","revision":3,"system":"pf2e",
        "drafts":[{"id":"x","status":"saved","draft":review["draft"]}]}),
    );
    app.accounts_action("a:wizard-review", "");
    app.accounts_reply("a:wizard-review", review.clone());
    app.set("wizard-token", "a".repeat(64));
    app.accounts_action("a:wizard-send", "");
    app.accounts_reply("a:wizard-send", review.clone());
    assert_eq!(last(&app)["kind"], "a:wizard-send");
    assert_eq!(last(&app)["draft"], review["draft"]);
}

#[test]
fn incomplete_actions_can_be_skipped_or_completed_without_losing_rules() {
    let mut app = open();
    let draft = json!({"name":"Watcher","system":"pf2e","kind":"monster","actions":[
        {"name":"Flash","cost":"reaction","description":"","rules":[{"key":"Resistance","type":"cold","value":3}]},
        {"name":"Watch","cost":1,"description":"Watch the horizon."},
        {"name":"Bell","cost":0,"description":""}
    ]});
    app.accounts_action("a:wizard-templates", "");
    app.accounts_action("a:wizard-find", "");
    app.accounts_reply(
        "a:wizard-find",
        json!({"templates":[{"title":"Watcher","draft":draft}],"page":0,"more":false}),
    );
    app.accounts_action("a:wizard-template:0", "");
    assert!(format!("{:?}", app.wizard_workspace()).contains("Action descriptions needed · 2"));
    app.accounts_action("a:wizard-skip-blank-actions", "");
    assert!(!format!("{:?}", app.wizard_workspace()).contains("Action descriptions needed"));
    app.accounts_action("a:wizard-keep:actions:0", "");
    app.accounts_action("a:wizard-use-template", "");
    assert_eq!(app.missing_descriptions(), ["Flash"]);
    app.accounts_action("a:wizard-pf:open:actions", "");
    app.accounts_action("a:wizard-save", "");
    assert!(app.notice.contains("Flash"));
    assert!(app.accounts.wizard.pending.is_empty());
    assert_eq!(app.accounts.wizard.parts.open, Some("actions"));
    app.set("wizard-action-0-description", "Emit a cold flash.");
    assert!(app.missing_descriptions().is_empty());
    let saved = app.wizard_draft().expect("complete");
    assert_eq!(arr(&saved, "actions").len(), 2);
    assert_eq!(saved["actions"][0]["rules"], draft["actions"][0]["rules"]);
    assert_eq!(saved["actions"][1], draft["actions"][1]);
    assert_eq!(
        app.accounts.wizard.templates["templates"][0]["draft"],
        draft
    );
}

#[test]
fn range_modes_survive_on_primary_and_extra_strikes() {
    let mut app = open();
    app.wizard_edit(
        "monster",
        &json!({"name":"Sentinel","strike":"Bow","attack":7,"damage":"1d6",
        "damage_type":"piercing","range_increment":60,"attacks":[{"name":"Ray","attack":5,
        "damage_type":"fire","damage":"1d4","range_max":30}]}),
    );
    let draft = app.wizard_draft().expect("ranged");
    assert_eq!(draft["range_increment"], 60);
    assert_eq!(draft["attacks"][0]["range_max"], 30);
    let mut nodes = vec![];
    fields::details(&mut nodes, &json!({"draft":draft}));
    let summary = format!("{nodes:?}");
    assert!(summary.contains("60 ft increment") && summary.contains("30 ft maximum"));
    app.set("wizard--range_max", "15");
    assert!(app.wizard_draft().is_err());
    app.set("wizard--range_max", "");
    app.set("wizard--range_increment", "");
    app.set("wizard-attack-0-range_max", "0");
    assert!(app.wizard_draft().is_err());
    app.set("wizard-attack-0-range_max", "");
    let melee = app.wizard_draft().expect("converted to melee");
    assert!(melee.get("range_increment").is_none());
    assert!(melee["attacks"][0].get("range_max").is_none());
}

#[test]
fn ten_strikes_share_one_budget_and_keep_independent_damage() {
    let mut app = open();
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Hollow sentinel");
    let mut draft = app.wizard_draft().expect("no attacks");
    assert!(draft["strike"].is_null() && draft["attacks"].is_null());
    draft["attacks"]=json!((0..10).map(|n| json!({"name":format!("Beam {n}"),"attack":n,"damage":"3","damage_type":"spirit","attack_traits":["magical","reach-10"],"damage_condition":"In darkness","extra_damage":[{"damage":"2d4+1","damage_type":"bleed","category":"persistent"},{"damage":"1d8","damage_type":"void","condition":format!("Within {n} feet")}]})).collect::<Vec<_>>());
    app.wizard_edit("monster", &draft);
    for a in ["open:attacks", "add:attacks", "strike:toggle"] {
        app.accounts_action(&format!("a:wizard-pf:{a}"), "");
    }
    assert_eq!(app.wizard_draft().expect("ten"), draft);
    for a in [
        "remove:attack-0",
        "unchild:attack-3:damage_row-4",
        "strike:toggle",
        "add:attacks",
        "child:primary",
    ] {
        app.accounts_action(&format!("a:wizard-pf:{a}"), "");
    }
    app.set("wizard--damage", "1 2");
    assert!(app.wizard_draft().is_err());
    app.set("wizard--damage", "2d6 + 3");
    let edited = app.wizard_draft().expect("primary + nine");
    assert_eq!(edited["damage"], "2d6+3");
    assert_eq!(arr(&edited, "attacks").len(), 9);
    assert_eq!(
        edited["attacks"][0]["extra_damage"],
        json!([draft["attacks"][1]["extra_damage"][1]])
    );
    assert_eq!(edited["attacks"][1], draft["attacks"][2]);
    assert_eq!(edited["extra_damage"][0]["damage"], "1d6");
    app.wizard_edit("monster", &edited);
    assert_eq!(app.wizard_draft().expect("reopen"), edited);
}

#[test]
fn lore_is_explicit_editable_and_independent_of_the_label() {
    let mut app = open();
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Gate guardian");
    app.accounts_action("a:wizard-pf:open:skills", "");
    app.accounts_action("a:wizard-pf:add:skills", "");
    app.set("wizard-skill-0-name", "Port Lore");
    app.set("wizard-skill-0-modifier", "170");
    assert!(app.wizard_draft().is_err());
    app.set("wizard-skill-0-kind", "lore");
    let draft = app.wizard_draft().expect("typed lore");
    assert_eq!(
        draft["skills"],
        json!([{"kind":"lore","name":"Port Lore","modifier":170}])
    );
    app.wizard_edit("monster", &draft);
    assert_eq!(app.wizard_draft().expect("reopen"), draft);
    app.set("wizard-skill-0-modifier", "9");
    app.set("wizard-skill-0-kind", "");
    assert_eq!(
        app.wizard_draft().expect("ordinary skill")["skills"],
        json!([{"name":"Port Lore","modifier":9}])
    );
}

#[test]
fn situational_modifiers_defences_and_senses_survive_editing() {
    let mut app = open();
    let data = json!({"name":"Gate guardian","immunities":[{"name":"sleep"}],"resistances":[{"name":"cold","value":6}],"weaknesses":[{"name":"fire","value":2}],"speeds":[{"name":"climb","value":25}],"senses":[{"name":"scent","range":45,"acuity":"imprecise"},{"name":"darkvision","acuity":"precise"}],"skill_modifiers":[{"name":"stealth","modifier":17,"condition":"When in fog"}]});
    app.wizard_edit("monster", &data);
    let saved = app.wizard_draft().expect("monster");
    for (k, v) in data.as_object().expect("object") {
        assert_eq!(&saved[k], v);
    }
    app.accounts_action("a:wizard-pf:open:skill_modifiers", "");
    app.accounts_action("a:wizard-pf:add:skill_modifiers", "");
    assert!(app.wizard_draft().is_err());
}

#[test]
fn spells_are_scoped_to_casting_entries_and_slot_ranks_are_bounded() {
    let mut app = open();
    let monster = json!({"name":"Caretaker","spellcasting":[{"name":"Tide","mode":"innate","tradition":"primal","dc":17,"attack":8,"slots":[0,0,1],"spells":[{"name":"Glow","rank":2,"uses":2}]},{"name":"Bells","mode":"ritual","dc":0,"attack":0}]});
    app.wizard_edit("monster", &monster);
    assert_eq!(
        app.wizard_draft().expect("spellcasting")["spellcasting"],
        monster["spellcasting"]
    );
    app.set("wizard-casting-0-slots", "0,3,100");
    assert!(app.wizard_draft().is_err());
    app.set("wizard-casting-0-slots", "0,3,5");
    app.set("wizard-casting-2-mode", "focus");
    assert!(app.wizard_draft().is_err());
    app.set("wizard-casting-2-tradition", "occult");
    app.accounts_action("a:wizard-pf:open:spellcasting", "");
    app.accounts_action("a:wizard-pf:child:casting-2", "");
    app.set("wizard-spell-3-name", "Sound");
    let saved = app.wizard_draft().expect("save");
    assert_eq!(saved["spellcasting"][1]["spells"][0]["name"], "Sound");
    assert_eq!(
        saved["spellcasting"][0]["spells"],
        monster["spellcasting"][0]["spells"]
    );
}

#[test]
fn connector_mechanics_fixture_retains_conditions_and_roll_expressions() {
    let mut app = open();
    let mut draft: Value =
        serde_json::from_str(include_str!("pf2e-mechanics.json")).expect("connector fixture");
    draft["adjustment"] = json!("normal");
    app.wizard_edit("monster", &draft);
    assert_eq!(app.wizard_draft().expect("all mechanics"), draft);
    let mut rule = draft["passives"][0]["rules"][0].clone();
    for invalid in [
        json!([""]),
        json!(null),
        json!([{"not":"condition"}]),
        json!(vec!["test"; 17]),
    ] {
        rule["predicate"] = invalid;
        assert!(!fields::supported_rule(&rule));
    }
}

#[test]
fn only_the_reviewed_projection_can_leave_the_gm_library() {
    for count in [0, 1, 2] {
        let mut app = open();
        let mut draft = json!({"kind":"monster","system":"pf2e","name":"Signal","preserved":[{"name":"Light","kind":"effect","data":{"duration":4}}]});
        app.wizard_edit("monster", &draft);
        assert_eq!(
            app.wizard_draft().expect("saved")["preserved"],
            draft["preserved"]
        );
        app.accounts.wizard.step = Step::List;
        app.accounts.wizard.data["drafts"] = json!([{"id":"x","draft":draft}]);
        app.accounts_action("a:wizard-view:0", "");
        app.accounts_action("a:wizard-review", "");
        draft.as_object_mut().expect("monster").remove("preserved");
        app.accounts_reply("a:wizard-review",json!({"draft":draft,"relay_url":"https://relay.example","world":"coast","preserved_count":count}));
        assert_eq!(app.accounts.wizard.step == Step::Authorise, count == 1);
    }
}

#[test]
fn local_index_round_trip() {
    let Ok(path) = std::env::var("PWQ_TEST_MECHANICS_INDEX") else {
        return;
    };
    let data: Value = serde_json::from_slice(&std::fs::read(path).expect("index")).expect("json");
    let mut app = open();
    let mut checked = 0;
    for entry in arr(&data, "entries")
        .iter()
        .filter(|e| e["kind"] == "monster")
    {
        let mut draft = entry["draft"].clone();
        if draft["adjustment"].is_null() {
            draft["adjustment"] = json!("normal");
        }
        for action in draft["actions"].as_array_mut().into_iter().flatten() {
            if s(action, "description").is_empty() {
                action["description"] = json!("Synthetic description");
            }
        }
        app.wizard_edit("monster", &draft);
        let saved = app
            .wizard_draft()
            .unwrap_or_else(|e| panic!("template {checked}: {e}"));
        for (k, v) in draft.as_object().expect("draft") {
            assert!(&saved[k] == v, "template {checked} field {k}");
        }
        checked += 1;
    }
    assert!(checked > 0);
}

#[test]
fn remaster_filter_restarts_and_scopes_each_page() {
    let mut app = open();
    app.accounts_action("a:wizard-templates", "");
    app.set("wizard-q", "Guard");
    app.accounts_action("a:wizard-remaster", "");
    let suffix = "/templates?kind=monster&q=Guard&remaster=true";
    assert!(s(last(&app), "path").ends_with(suffix));
    app.accounts_reply("a:wizard-find",json!({"templates":[{"title":"Guard","pack":"example","publication":"Coastal Creatures","remaster":true}],"more":true}));
    assert!(format!("{:?}", app.wizard_workspace()).contains("Coastal Creatures · Remaster"));
    app.accounts_action("a:wizard-next", "");
    assert!(s(last(&app), "path").ends_with(&format!("{suffix}&page=1")));
    app.accounts_reply(
        "a:wizard-find",
        json!({"templates":[{"title":"Legacy result","pack":"example"}]}),
    );
    assert!(!format!("{:?}", app.wizard_workspace()).contains("Legacy result"));
    app.accounts_action("a:wizard-remaster", "");
    assert!(s(last(&app), "path").ends_with("monster&q=Guard"));
    app.accounts_reply("a:wizard-find", json!({"templates":[]}));
    app.set("wizard-pack-kind", "item");
    assert!(!format!("{:?}", app.wizard_workspace()).contains("Remaster Only"));
}

#[test]
fn encounter_picker_filters_searches_and_snapshots_without_copying_documents() {
    let mut app = open();
    app.accounts_action("a:wizard-new:encounter", "");
    app.set("wizard-name", "First light");
    app.set("wizard-0-count", "3");
    app.accounts_action("a:wizard-monster:browse", "");
    assert!(s(last(&app), "path").ends_with("/monsters?scope=all&q=&page=0"));
    let results = json!({"monsters":[{"scope":"workspace","id":"private-id","name":"Sentinel","adjustment":"elite","level":2,"collection":"Towers","draft":{"secret":"private"}}],"more":true,"page":0});
    app.accounts_reply("a:wizard-monsters", results.clone());
    assert!(!format!("{:?}", app.wizard_workspace()).contains("private-id"));
    app.accounts_action("a:wizard-monster:filters", "");
    app.set("wizard-monster-search", "Sea light");
    for (action, scope) in [
        ("workspace", "workspace"),
        ("index", "workspace,index"),
        ("personal", "personal,workspace,index"),
        ("clear", "all"),
    ] {
        app.accounts_action(&format!("a:wizard-monster:{action}"), "");
        assert!(
            s(last(&app), "path")
                .ends_with(&format!("/monsters?scope={scope}&q=Sea%20light&page=0"))
        );
        app.accounts_reply("a:wizard-monsters", results.clone());
    }
    app.accounts_action("a:wizard-monster:remaster", "");
    assert!(s(last(&app), "path").ends_with("page=0&remaster=true"));
    app.accounts_reply("a:wizard-monsters", results.clone());
    app.accounts_action("a:wizard-monster:next", "");
    assert!(s(last(&app), "path").ends_with("page=1&remaster=true"));
    let mut second = results.clone();
    second["page"] = json!(1);
    app.accounts_reply("a:wizard-monsters", second);
    app.set("wizard-monster-search", "Changed");
    app.accounts_action("a:wizard-monster:pick:0", "");
    assert!(app.accounts.wizard.step == Step::Monsters);
    app.set("wizard-monster-search", "Sea light");
    app.accounts_action("a:wizard-monster:pick:0", "");
    let draft = app.wizard_draft().expect("encounter");
    assert_eq!(
        draft["creatures"],
        json!([{"name":"Sentinel","level":2,"count":3}])
    );
    app.accounts_action("a:wizard-monster:browse", "");
    app.accounts_reply("a:wizard-monsters", results);
    app.accounts_action("a:wizard-monster:pick:0", "");
    assert_eq!(
        app.wizard_draft().expect("two groups")["creatures"][1]["count"],
        1
    );
    app.accounts_action("a:wizard-remove", "");
    app.accounts_action("a:wizard-add", "");
    assert!(app.get("wizard-1-name").is_empty());
}

#[test]
fn reusable_monsters_are_private_by_default_and_version_bound() {
    for scope in ["personal", "workspace"] {
        let mut app = open();
        app.accounts_action("a:wizard-new:monster", "");
        app.set("wizard-name", "Sentinel");
        app.set("wizard-scope", scope);
        app.set("wizard-collection", "Towers");
        app.accounts_action("a:wizard-save", "");
        let request = last(&app);
        assert!(s(request, "path").ends_with("/wizard/monsters"));
        let body = &request["body"];
        assert_eq!(body["scope"], scope);
        assert_ne!(body["shared"], true);
        let source = json!({"id":"secret-id","scope":scope,"editable":true,"name":"Sentinel","level":1,"version":3,"collection":"Towers","draft":body["draft"]});
        app.accounts_reply("a:wizard-monster-saved", source.clone());
        app.accounts_action("a:wizard-monster:manage", "");
        app.accounts_reply("a:wizard-monsters", json!({"monsters":[source]}));
        app.accounts_action("a:wizard-monster:pick:0", "");
        app.accounts_action("a:wizard-monster:edit", "");
        app.set("wizard-scope", "campaign");
        app.accounts_action("a:wizard-monster:share", "");
        app.accounts.wizard.data["strike_ranges"] = json!(true);
        app.accounts.wizard.data["wizard_rule_profiles"] = json!(true);
        app.accounts.wizard.data["wizard_template_origin"] = json!(true);
        app.accounts_action("a:wizard-save", "");
        let edit = &last(&app)["body"];
        assert_eq!(edit["scope"], scope);
        assert_eq!(edit["id"], "secret-id");
        assert_eq!(edit["strike_ranges"], true);
        assert_eq!(edit["wizard_rule_profiles"], true);
        assert_eq!(edit["wizard_template_origin"], true);
        assert_eq!(edit["version"], 3);
        assert_eq!(edit["shared"] == true, scope == "workspace");
    }
}

#[test]
fn encounter_roster_is_scoped_and_never_retains_private_documents() {
    let mut app = open();
    app.accounts_action("a:wizard-new:encounter", "");
    app.accounts_action("a:wizard-monster:browse", "");
    app.accounts_reply(
        "a:wizard-monsters",
        json!({"page":0,"monsters":[],"more":false}),
    );
    app.accounts_action("a:wizard-monster:filters", "");
    app.accounts_action("a:wizard-monster:index", "");
    app.accounts_reply("a:wizard-monsters", json!({"monsters":[]}));
    app.accounts_action("a:wizard-monster:remaster", "");
    app.accounts_reply("a:wizard-monsters",json!({"page":0,"monsters":[
        {"scope":"workspace","name":"Wrong scope","level":1},
        {"scope":"index","name":"Legacy","level":1,"remaster":false},
        {"scope":"index","name":"Unknown","level":1},
        {"scope":"index","name":"Malformed","level":"1","remaster":true},
        {"scope":"index","name":"Guard","level":1,"remaster":true,"publication":"Moonlit coast","draft":{"description":"private"},"id":"private"}
    ],"more":true}));
    let rows = &app.accounts.wizard.monsters.results;
    assert_eq!(arr(rows, "monsters").len(), 1);
    assert_eq!(rows["monsters"][0]["name"], "Guard");
    assert!(!rows.to_string().contains("private"));
    app.accounts_action("a:wizard-monster:next", "");
    app.accounts_reply(
        "a:wizard-monsters",
        json!({"page":u64::MAX,"monsters":[],"more":true}),
    );
    assert!(app.accounts.wizard.monsters.results.is_null());
}

#[test]
fn stale_monster_edits_do_not_cross_sign_ins_workspaces_or_role_changes() {
    for (key, value) in [
        ("user_id", "other"),
        ("id", "different"),
        ("role", "player"),
    ] {
        let mut app = open();
        app.accounts_action("a:wizard-new:monster", "");
        app.set("wizard-name", "Hidden Sentinel");
        app.set("wizard-scope", "workspace");
        app.effects.clear();
        app.workspace[key] = json!(value);
        assert!(!app.wizard_active());
        assert!(!format!("{:?}", app.wizard_workspace()).contains("Hidden Sentinel"));
        app.accounts_action("a:wizard-save", "");
        assert!(app.effects.is_empty());
    }
}

#[test]
fn reopening_collection_drops_prior_approval_and_rejects_unversioned_edits() {
    let mut app = open();
    app.accounts.wizard.approved = json!({"relay_url":"https://example.invalid"});
    app.set("wizard-token", "private");
    app.accounts_action("a:wizard-back", "");
    app.accounts_action("a:wizard-monster:manage", "");
    assert!(app.accounts.wizard.approved.is_null());
    assert!(app.get("wizard-token").is_empty());
    app.accounts_reply("a:wizard-monsters", json!({"page":0,"more":false,"monsters":[
        {"scope":"workspace","name":"Sentinel","id":"a","editable":true,"level":2,"draft":{"kind":"monster","system":"pf2e","name":"Sentinel"}},
        {"scope":"personal","name":"Sentinel","id":"b","editable":true,"level":2,"version":1,"draft":{"kind":"monster","system":"pf2e","name":"Another"}}
    ]}));
    app.effects.clear();
    for action in ["pick:0", "edit", "delete", "confirm"] {
        app.accounts_action(&format!("a:wizard-monster:{action}"), "");
    }
    assert!(app.effects.is_empty());
    assert!(app.accounts.wizard.step == Step::Monsters);
}

#[test]
fn paired_review_is_one_action_and_never_exposes_a_ticket_or_accepts_changed_content() {
    for stale in ["", "world", "draft", "missing"] {
        let (mut app, mut review) = review_creation("monster");
        let target = json!({"world":"coast","relay_url":"https://relay.example","revision":9});
        app.accounts.wizard.data["review_target"] = target.clone();
        let panel = format!("{:?}", app.wizard_workspace());
        assert!(panel.contains("Send for GM approval"));
        assert!(panel.contains("active GM approves each copy in Foundry"));
        assert!(!panel.contains("GM library token"));
        app.accounts_action("a:wizard-review", "");
        assert_eq!(last(&app)["body"]["destination"], target);
        app.effects.clear();
        let mut frame = json!({"op":"wizard","draft":review["draft"]});
        if stale == "draft" {
            frame["draft"]["name"] = json!("Other");
        }
        if stale == "world" {
            review["world"] = json!("other");
        }
        if stale != "missing" {
            review["approval"] = json!({"ticket":{"world":"coast","proof":"private-ticket"},"wire":frame.to_string()});
        }
        app.accounts_reply("a:wizard-review", review);
        assert_eq!(
            app.effects.iter().any(|e| e["kind"] == "a:wizard-send"),
            stale.is_empty()
        );
        assert!(!format!("{:?}", app.wizard_workspace()).contains("private-ticket"));
        assert!(app.get("wizard-token").is_empty());
        if stale.is_empty() {
            app.effects.clear();
            let epoch = app.accounts.wizard.epoch;
            app.accounts_action(
                "a:wizard-status",
                &json!({"epoch":epoch,"status":"unavailable"}).to_string(),
            );
            let result = format!("{:?}", app.wizard_workspace());
            assert!(result.contains("active GM connection"));
            assert!(!result.contains("GM library token"));
            app.accounts_action("a:wizard-send", "");
            assert!(app.effects.is_empty());
        }
    }
}

#[test]
fn artwork_is_scoped_to_saved_creations_and_revision() {
    for (kind, limit) in [("item", 2), ("monster", 50), ("encounter", 0)] {
        let (mut app, _) = review_creation(kind);
        let w = &mut app.accounts.wizard;
        w.data["artwork"] = json!(true);
        w.data["monster_upload_bytes"] = json!(50 << 20);
        w.data["drafts"][0]["id"] = json!("00112233-4455-6677-8899-aabbccddeeff");
        app.accounts_action("a:wizard-art-pick", "");
        if limit == 0 {
            assert!(app.effects.is_empty());
            continue;
        }
        assert_eq!(last(&app)["method"], "PUT");
        assert_eq!(last(&app)["body"]["limit"], limit << 20);
        assert_eq!(
            last(&app)["path"],
            "/workspaces/w/campaigns/c/wizard/00112233-4455-6677-8899-aabbccddeeff/artwork?base=2"
        );
        let mut snapshot = app.accounts.wizard.data.clone();
        snapshot["revision"] = json!(3);
        snapshot["drafts"][0]["artwork_sha256"] = json!("b".repeat(64));
        app.accounts_reply("a:wizard-art-pick", snapshot);
        app.effects.clear();
        app.accounts_action("a:wizard-art-remove", "");
        assert!(app.effects.is_empty());
        app.accounts_action("a:wizard-art-apply", "");
        assert_eq!(
            last(&app)["body"],
            json!({"id":"00112233-4455-6677-8899-aabbccddeeff","base":3,"png":""})
        );
    }
}

#[test]
fn paired_review_binds_temporary_art_to_saved_digest() {
    for hash in ["a", "b"] {
        let (mut app, mut review) = review_creation("monster");
        let data = &mut app.accounts.wizard.data;
        data["artwork"] = json!(true);
        data["drafts"][0]["artwork_sha256"] = json!("b".repeat(64));
        data["review_target"] =
            json!({"world":"coast","relay_url":"https://relay.example","revision":9});
        app.accounts_action("a:wizard-review", "");
        app.effects.clear();
        review["draft"]["artwork"] = json!({"url":format!("https://pwq.example/api/v1/wizard/artwork/{}", "a".repeat(64)),"sha256":hash.repeat(64)});
        let frame = json!({"op":"wizard","draft":review["draft"]});
        review["approval"] =
            json!({"ticket":{"world":"coast","proof":"private-ticket"},"wire":frame.to_string()});
        app.accounts_reply("a:wizard-review", review);
        assert_eq!(
            app.effects.iter().any(|e| e["kind"] == "a:wizard-send"),
            hash == "b"
        );
        assert!(!format!("{:?}", app.wizard_workspace()).contains("/wizard/artwork/"));
    }
}

#[test]
fn roster_and_loot_are_optional_edits_before_save() {
    let mut app = open();
    app.accounts_action("a:wizard-new:encounter", "");
    app.accounts.wizard.data["party_levels"] = json!([1, null, 3]);
    assert_eq!(app.party_estimate(), None);
    app.accounts.wizard.data["party_levels"] = json!([4, 2, 3, 3]);
    assert_eq!(app.party_estimate(), Some((3, 4, true)));
    app.accounts_action("a:wizard-party", "");
    app.set("wizard-name", "Crossing");
    app.set("wizard-description", "Guard the ford.");
    app.set("wizard-0-name", "Guard");
    app.set("wizard-0-level", "3");
    app.set("wizard-0-count", "2");
    for _ in 0..2 {
        app.accounts_action("a:wizard-balance", "");
        assert!(format!("{:?}", app.wizard_workspace()).contains("40 gp total"));
        app.accounts_action("a:wizard-loot", "");
    }
    assert!(app.effects.is_empty());
    app.accounts_action("a:wizard-save", "");
    let d = &last(&app)["body"]["draft"];
    assert_eq!(d["party_level"], 3);
    assert_eq!(
        d["description"],
        "Guard the ford.\n\nLoot · [[Healing Potion (Lesser)|Consumable]] and 28 gp (40 gp total)"
    );
}

fn connecting_catalogue() -> App {
    let mut a = open();
    let w = &mut a.accounts.wizard;
    w.data["catalogue"] =
        json!({"preferred":"foundry","available":true,"code":"aabbccdd","source":"foundry:scope:"});
    w.data["review_target"] =
        json!({"revision":3,"world":"test","relay_url":"https://relay.example"});
    assert!(!format!("{:?}", a.wizard_panel()).contains("aabbccdd"));
    a.accounts_action("a:wizard-cat-open", "");
    assert_eq!(last(&a)["body"]["request"]["op"], "open");
    assert!(!format!("{:?}", a.wizard_panel()).contains("aabbccdd"));
    a
}

#[test]
fn no_configured_sources_offers_connector_settings_then_reconnect() {
    let mut a = connecting_catalogue();
    live_result(
        &mut a,
        json!({"lease":"00112233-4455-6677-8899-aabbccddeeff","count":0}),
    );
    assert!(!a.accounts.wizard.connected());
    assert!(a.notice.contains("Configure Compendiums"));
    a.accounts_action("a:wizard-cat-open", "");
    assert_eq!(last(&a)["body"]["request"]["op"], "open");
}

#[test]
fn only_legacy_sources_honour_the_connectors_deadline() {
    let mut a = connecting_catalogue();
    live_result(
        &mut a,
        json!({"lease":"00112233-4455-6677-8899-aabbccddeeff","count":2,"until":1}),
    );
    assert!(a.expire_live_catalogue(""));
    assert!(!a.accounts.wizard.connected());
    let mut a = catalogue_app();
    assert!(!a.expire_live_catalogue(""));
    assert!(a.accounts.wizard.connected());
}

fn catalogue_app() -> App {
    let mut a = connecting_catalogue();
    a.accounts_reply(
        "a:wizard-catalogue",
        json!({"lease":"00112233-4455-6677-8899-aabbccddeeff","count":1}),
    );
    assert!(!a.accounts.wizard.connected());
    assert_eq!(last(&a)["body"]["request"]["op"], "check");
    a.accounts_reply("a:wizard-cat-current", json!({"current":true}));
    assert!(a.accounts.wizard.connected());
    a
}
#[test]
fn live_catalogue_reads_only_selected_mechanics_and_keeps_campaign_boundary() {
    let mut a = catalogue_app();
    a.accounts_action("a:wizard-templates", "");
    a.accounts_action("a:wizard-remaster", "");
    let req = &last(&a)["body"]["request"];
    assert_eq!(req["op"], "search");
    assert_eq!(req["remaster"], true);
    let row = json!({"title":"Guard","publication":"Book","kind":"monster","remaster":true,"version":3,"handle":0});
    a.accounts_reply("a:wizard-catalogue", json!({"templates":[row],"page":0}));
    assert!(a.accounts.wizard.templates.is_null());
    a.accounts_reply("a:wizard-cat-current", json!({"current":true}));
    a.accounts_action("a:wizard-template:0", "");
    assert_eq!(last(&a)["body"]["request"]["op"], "read");
    let npc = json!({"name":"Guard","type":"npc","level":3,"hp":48,"ac":19,"speed":25,
        "fortitude":10,"reflex":8,"will":7,"perception":9,"items":[]});
    a.accounts_reply("a:wizard-catalogue", json!({"source":npc}));
    a.accounts_reply("a:wizard-cat-current", json!({"current":true}));
    a.accounts_action("a:wizard-use-template", "");
    assert_eq!(last(&a)["body"]["request"]["op"], "verify");
    a.accounts_reply("a:wizard-catalogue", json!({"current":true}));
    a.accounts_reply("a:wizard-cat-current", json!({"current":true}));
    a.set("wizard-scope", "workspace");
    assert_eq!(a.monster_scope(), "campaign");
    a.accounts_action("a:wizard-save", "");
    assert_eq!(
        last(&a)["body"]["source_ids"],
        json!(["foundry:scope:Book"])
    );
    assert_eq!(last(&a)["body"]["draft"]["hp"], 48);
    assert!(!last(&a)["body"].to_string().contains("lease"));
}
#[test]
fn only_an_opted_in_live_read_records_original_blank_passives() {
    for shared in [Value::Null, json!(false), json!(true)] {
        let mut app = catalogue_app();
        app.accounts.wizard.data["wizard_template_origin"] = json!(true);
        app.accounts_action("a:wizard-templates", "");
        app.accounts_action("a:wizard-find", "");
        let row =
            json!({"title":"Guard","publication":"Book","kind":"monster","version":3,"handle":0});
        live_result(&mut app, json!({"templates":[row],"page":0}));
        app.accounts_action("a:wizard-template:0", "");
        let npc = json!({"name":"Guard","type":"npc","level":3,"hp":48,"ac":19,"speed":25,
        "fortitude":10,"reflex":8,"will":7,"perception":9,"items":[
            {"name":"Ward","type":"action","action":"passive","description":""},
            {"name":"Grip","type":"action","action":"passive","description":"Tight."}
        ]});
        live_result(&mut app, json!({"source":npc,"public_descriptions":shared}));
        assert_eq!(
            format!("{:?}", app.wizard_workspace()).contains("passives have no visible text"),
            shared == true
        );
        app.accounts_action("a:wizard-use-template", "");
        live_result(&mut app, json!({"current":true}));
        let draft = app.wizard_draft().expect("passives are optional text");
        let origin = &draft["template_origin"];
        let hashes = arr(origin, "text");
        assert_eq!(hashes.len(), if shared == true { 2 } else { 1 });
        assert_eq!(hashes[0], digest_hex(r#"["passives","Grip","Tight."]"#));
        if shared == true {
            assert_eq!(hashes[1], digest_hex(r#"["passives","Ward",""]"#));
        }
        assert!(!draft.to_string().contains("public_descriptions"));
    }
}

#[test]
fn revoked_catalogue_never_falls_through_to_operator_search() {
    let mut a = catalogue_app();
    a.accounts_action("a:wizard-templates", "");
    a.accounts_action("a:wizard-find", "");
    a.accounts_reply("a:wizard-catalogue", json!({"unavailable":true}));
    a.effects.clear();
    a.accounts_action("a:wizard-find", "");
    assert!(a.effects.is_empty());
    a.accounts_action("a:wizard-cat-operator", "");
    a.accounts_action("a:wizard-find", "");
    assert!(s(last(&a), "path").contains("/templates?"));
}

#[test]
#[ignore = "Run through tests/server/catalogue_parity.py with the separate connector checkout"]
fn cross_provider_parity() {
    let input = std::fs::read(std::env::var("PWQ_SYNTHETIC_PARITY").expect("synthetic fixture"))
        .expect("fixture");
    let sample: Value = serde_json::from_slice(&input).expect("JSON");
    assert_eq!(arr(&sample, "actual").len(), 2);
    for (i, source) in arr(&sample, "actual").iter().enumerate() {
        let result = quill_design::pf2e_catalogue::project(source, fields::supported_rule)
            .expect("template");
        assert_eq!(result["draft"], sample["expected"][i]);
        assert_eq!(result["omitted"], json!([]));
    }
}

fn live_result(app: &mut App, data: Value) {
    app.accounts_reply("a:wizard-catalogue", data);
    app.accounts_reply("a:wizard-cat-current", json!({"current":true}));
}
#[test]
fn foundry_and_saved_encounter_sources_stay_separate_and_expire() {
    let mut app = catalogue_app();
    app.accounts_action("a:wizard-new:encounter", "");
    app.accounts_action("a:wizard-monster:browse", "");
    assert!(s(last(&app), "path").contains("scope=personal,workspace,campaign&"));
    app.accounts_reply(
        "a:wizard-monsters",
        json!({"monsters":[{"scope":"campaign","name":"Scout","level":2}],"page":0}),
    );
    assert_eq!(last(&app)["body"]["request"]["kind"], "monster");
    live_result(
        &mut app,
        json!({"templates":[{"title":"Scout","publication":"Book","kind":"monster","version":2,"handle":5,"level":4}],"page":0}),
    );
    assert_eq!(
        arr(&app.accounts.wizard.monsters.results, "monsters").len(),
        2
    );
    app.accounts_action("a:wizard-monster:pick:1", "");
    assert_eq!(last(&app)["body"]["request"]["op"], "verify");
    live_result(&mut app, json!({"current":true}));
    assert_eq!(app.get("wizard-0-level"), "4");
    assert_eq!(app.accounts.wizard.source_ids, ["foundry:scope:Book"]);
    assert!(!app.expire_live_catalogue("obsolete"));
    assert!(app.expire_live_catalogue("00112233-4455-6677-8899-aabbccddeeff"));
    assert!(app.accounts.wizard.monsters.results.is_null());
    assert!(!app.accounts.wizard.connected());
    assert_eq!(app.get("wizard-0-name"), "Scout");
}
#[test]
fn selected_live_action_imports_mechanics_without_the_directory_or_grant() {
    let mut app = catalogue_app();
    app.accounts_action("a:wizard-new:monster", "");
    app.set("wizard-name", "Watchman");
    app.accounts_action("a:wizard-pf:open:actions", "");
    app.accounts_action("a:wizard-pf:packs:actions", "");
    assert_eq!(last(&app)["body"]["request"]["component"], "actions");
    live_result(
        &mut app,
        json!({"templates":[{"title":"Ward","publication":"Book","component":"actions","version":2,"handle":11}]}),
    );
    app.set("wizard-component-choice", "Pack-0");
    app.accounts_action("a:wizard-pf:pick:actions", "");
    assert_eq!(last(&app)["body"]["request"]["handle"], 11);
    live_result(
        &mut app,
        json!({"source":{"type":"action","action":"reaction","name":"Ward","description":"Raise a ward."}}),
    );
    let draft = app.wizard_draft().expect("valid template");
    assert_eq!(draft["actions"][0]["cost"], "reaction");
    assert_eq!(app.accounts.wizard.source_ids, ["foundry:scope:Book"]);
    assert!(!draft.to_string().contains("handle"));
}

#[test]
fn exact_profiles_roundtrip_without_turning_exceptions_into_unconditional_resistance() {
    let mut app = open();
    let mut draft: Value =
        serde_json::from_str(include_str!("pf2e-rule-profiles.json")).expect("shared fixture");
    draft["adjustment"] = json!("normal");
    assert!(quill_design::pf2e::uses_rule_profiles(&draft));
    for _ in 0..2 {
        app.wizard_edit("monster", &draft);
        assert_eq!(app.wizard_draft().expect("complete profiles"), draft);
    }
    for (i, j, field, bad) in [
        (0, 0, "radius", json!(0)),
        (0, 0, "predicate", json!(["target:enemy"])),
        (1, 0, "adjustment", json!({"success":"one-degree-better"})),
        (1, 1, "selector", json!("all")),
        (2, 0, "path", json!("system.attributes.hp.max")),
        (2, 1, "exceptions", json!([])),
    ] {
        let mut rule = draft["passives"][i]["rules"][j].clone();
        rule[field] = bad;
        assert!(!fields::supported_rule(&rule));
    }
}

#[test]
fn presets_can_be_authored_edited_and_removed_individually() {
    let mut app = open();
    app.accounts_action("a:wizard-new:item", "");
    app.set("wizard-name", "Moonstone");
    for key in [
        "FrightfulPresence",
        "SaveResilience",
        "SaveResilience",
        "VoidHealing",
        "PhysicalResistance",
    ] {
        app.accounts_action(&format!("a:wizard-pf:rule:item:{key}"), "");
    }
    app.set("wizard-rule-0-radius", "0");
    assert!(app.wizard_draft().is_err());
    app.set("wizard-rule-0-radius", "45");
    app.set("wizard-rule-2-selector", "fortitude");
    app.set("wizard-rule-4-value", "12");
    let draft = app.wizard_draft().expect("authored profiles");
    let rules = arr(&draft, "rules");
    assert_eq!(rules.len(), 5);
    assert_eq!(rules[0]["radius"], 45);
    assert_eq!(rules[1]["selector"], "will");
    assert_eq!(rules[2]["selector"], "fortitude");
    assert_eq!(rules[3]["value"], true);
    assert_eq!(rules[4]["value"], 12);
    let mut nodes = Vec::new();
    fields::rule_details(&mut nodes, &draft);
    let summary = format!("{nodes:?}");
    for label in [
        "45 ft",
        "fortitude · one degree better",
        "Void healing",
        "12 · except magical bludgeoning",
    ] {
        assert!(summary.contains(label), "{label}");
    }
    app.accounts_action("a:wizard-pf:unrule:item:rule-1", "");
    let edited = app.wizard_draft().expect("one save removed");
    assert_eq!(
        edited["rules"],
        json!([rules[0], rules[2], rules[3], rules[4]])
    );
}

/// Stream the opt-in corpus through the shared editor. Use a private scratch
/// directory and never print any source data, IDs or generated documents.
#[test]
#[ignore = "requires the local v14 corpus from tests/server/pf2e_corpus.py"]
fn template_corpus_roundtrip() {
    use std::io::{BufRead, BufReader, BufWriter, Write};
    let root = std::path::PathBuf::from(
        std::env::var_os("QUILL_TEST_PF2E_CORPUS").expect("corpus directory"),
    );
    let live = root.join("live.jsonl").exists();
    let file = if live { "live.jsonl" } else { "corpus.jsonl" };
    let input = BufReader::new(std::fs::File::open(root.join(file)).expect("input"));
    let mut out = BufWriter::new(
        std::fs::File::create_new(root.join("reviewed.jsonl")).expect("fresh output"),
    );
    let mut total = 0;
    let mut manual = 0;
    let mut rejected = 0;
    for (index, line) in input.lines().enumerate() {
        let mut sample: Value = serde_json::from_str(&line.expect("record")).expect("local corpus");
        if live && sample["reject"] == true {
            assert!(
                quill_design::pf2e_catalogue::project(&sample["source"], fields::supported_rule)
                    .is_none(),
                "invalid base stats accepted at {index}"
            );
            rejected += 1;
            continue;
        }
        let mut app = if live { catalogue_app() } else { open() };
        app.accounts.wizard.data["wizard_template_origin"] = json!(true);
        app.accounts_action("a:wizard-templates", "");
        app.accounts_action("a:wizard-find", "");
        if live {
            let mut row = sample["entry"].clone();
            row["handle"] = json!(0);
            row["version"] = json!(1);
            live_result(&mut app, json!({"templates":[row],"page":0}));
            app.accounts_action("a:wizard-template:0", "");
            live_result(
                &mut app,
                json!({"source":sample["source"].take(),"public_descriptions":true}),
            );
        } else {
            app.accounts_reply(
                "a:wizard-find",
                json!({"templates":[sample["entry"]],"page":0,"more":false}),
            );
            app.accounts_action("a:wizard-template:0", "");
        }
        let projected = &mut app.accounts.wizard.templates["templates"][0]["draft"];
        assert!(projected.is_object(), "unrepresentable projection {index}");
        // Only model a manual edit for genuinely missing source prose. Never let
        // the fixture paper over a parser failure on a populated ability.
        if let Some(actions) = projected["actions"].as_array_mut() {
            for action in actions {
                if s(action, "description").trim().is_empty() {
                    assert!(
                        !arr(&sample["npc"], "items").iter().any(|item| {
                            item["type"] == "action"
                                && item["name"] == action["name"]
                                && !s(&item["system"]["description"], "value").trim().is_empty()
                        }),
                        "lost source action description at {index}"
                    );
                    manual += 1;
                    action["description"] = json!("Synthetic text.");
                }
            }
        }
        app.accounts_action("a:wizard-use-template", "");
        if live {
            live_result(&mut app, json!({"current":true}));
        }
        app.set("wizard-name", "Synthetic export");
        let draft = app
            .wizard_draft()
            .unwrap_or_else(|_| panic!("projection {index} cannot be saved"));
        assert!(
            draft["template_origin"].is_object(),
            "missing origin at {index}"
        );
        app.wizard_edit("monster", &draft);
        assert!(
            app.wizard_draft().is_ok_and(|value| value == draft),
            "edit drift at {index}"
        );
        sample["entry"]["draft"] = draft;
        writeln!(out, "{sample}").expect("record");
        total += 1;
    }
    out.flush().expect("output");
    assert!(total > 0);
    if live {
        let expected = std::env::var("QUILL_TEST_REJECTIONS").expect("expected exclusions");
        assert_eq!(rejected.to_string(), expected);
    }
    println!(
        "{total} templates passed the shared wizard editor, {manual} manual action descriptions"
    );
}
