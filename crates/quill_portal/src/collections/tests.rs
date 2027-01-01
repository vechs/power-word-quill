use super::*;
fn app() -> App {
    App {
        logged_in: true,
        workspace: json!({"id":"w","user_id":"me","name":"Workspace","role":"owner"}),
        selected: json!({"campaign":"Coast","campaign_id":"c","access":{"copy":true}}),
        ..App::default()
    }
}
fn docs() -> Value {
    json!({"pages":[{"id":"a","title":"Harbour","category":"Location","text":"Water","own":true,"access":"private","clone":true,"version":8},
        {"id":"b","title":"Market","category":"Location","text":"Bread","access":"members","version":3}],
        "defaults":{"version":6,"clone":true,"access":"private"}})
}
#[test]
fn scope_changes_forget_queries_and_private_text() {
    let mut app = app();
    app.collections_action("collection:personal", "");
    app.collections_reply("c:load:1", docs());
    app.collections_action("c:filter", "breaD");
    assert_eq!(app.collections.current, "b");
    app.collections_action("collection:workspace", "");
    assert!(app.collections.data.is_null());
    assert!(app.collections.filter.is_empty());
    app.collections_refresh();
    app.collections_reply("c:load:1", docs());
    assert!(app.collections.data.is_null());
    app.collections_reply("c:load:2", docs());
    app.collections_error("c:load:2", "Unavailable");
    assert!(app.collections.data.is_null());
}
#[test]
fn campaign_only_viewers_cannot_open_the_workspace_library() {
    let mut app = app();
    app.workspace["library_access"] = json!(false);
    app.collections_action("collection:workspace", "");
    assert!(app.effects.is_empty());
    app.collections_action("collection:campaign", "");
    assert!(
        app.effects
            .iter()
            .any(|e| e["path"] == "/collections?workspace=w&campaign=c")
    );
}

fn loaded(scope: Scope) -> App {
    let mut a = app();
    a.collection(scope, String::new());
    a.collections_reply("c:load:1", docs());
    a.effects.clear();
    a
}

#[test]
fn promotion_requires_destination_policy_and_keeps_links_on_the_server() {
    let mut a = loaded(Workspace);
    a.collections_action("c:promote", "");
    a.collections_action("c:submit", "");
    assert_eq!(a.effects.len(), 1);
    assert_eq!(
        a.effects[0]["path"],
        "/collections/defaults?workspace=w&campaign=c&origin=a"
    );
    a.collections_reply(
        "c:destination",
        json!({"visibility":"campaign","version":24,"clone":false,"inherited":false,"promotions":2}),
    );
    assert!(a.get("c:destination").contains("Members"));
    assert_eq!(a.get("c:duplicates"), "2");
    a.collections_action("c:submit", "");
    assert_eq!(
        a.effects[1]["body"],
        json!({"action":"promote","workspace":"w","target":"c","id":"a","base":8,"policy_epoch":24})
    );
    a.collections_reply("c:saved:promote", json!({"id":"new"}));
    assert!(a.collections.scope == Campaign);
    assert_eq!(a.collections.current, "new");
}

#[test]
fn permission_changes_require_confirmation_and_keep_restricted_audience() {
    let mut a = loaded(Campaign);
    a.collections.data["pages"][0]["access"] = json!("selected");
    a.collections_action("c:permissions", "");
    a.set("c:clone", false);
    a.collections_action("c:submit", "");
    assert!(a.effects.is_empty());
    assert_eq!(a.modal, "c:confirm");
    a.collections_action("c:submit", "");
    assert_eq!(
        a.effects[0]["body"],
        json!({"action":"permissions","workspace":"w","campaign":"c","base":8,"id":"a","policy_epoch":6,"clone":false,"access":"selected","inherited":false})
    );
}

#[test]
fn live_versions_never_rebase_edits_and_access_loss_closes_the_draft() {
    let mut a = loaded(Personal);
    a.collections_action("c:edit", "");
    a.set("c:text", "Draft");
    let mut pages = docs();
    pages["pages"][0]["version"] = json!(9);
    a.collections_reply("c:load:1", pages.clone());
    assert_eq!(a.get("c:text"), "Draft");
    a.collections_action("c:submit", "");
    assert!(a.effects.is_empty());
    pages["pages"] = json!([]);
    a.collections_reply("c:load:1", pages);
    assert!(a.modal.is_empty());
    assert!(a.get("c:text").is_empty());
}

#[test]
fn importing_is_local_until_confirm_and_drops_identity_permissions_and_extras() {
    let mut a = loaded(Personal);
    a.collections_action("c:choose", "");
    let input = json!({"title":" Map ","category":"Location","id":"foreign","secrets":["hidden"],"access":"members","text":"Shore"});
    let file = json!({"name":"map.json","text":input.to_string()});
    a.collections_action("c:import", &file.to_string());
    assert_eq!(a.modal, "c:import");
    assert!(a.effects.is_empty());
    a.set("c:text", "Revised");
    a.collections_action("c:submit", "");
    assert_eq!(
        a.effects[0]["body"],
        json!({"action":"write","base":0,"policy_epoch":6,"title":"Map","category":"Location","text":"Revised"})
    );
}

#[test]
fn markdown_front_matter_and_json_round_trip_without_interpreting_untrusted_headers() {
    let doc = json!({"title":"The \"Harbour\"","category":"Event","text":"A bell\n[[Harbour]]"});
    for (format, ext) in [("obsidian", "md"), ("json", "json")] {
        let file = json!({"name":format!("test.{ext}"),"text":transfer::output(&doc,format)});
        assert_eq!(transfer::read(&file.to_string()), Some(doc.clone()));
    }
    let file = |text: &str| transfer::read(&json!({"name":"map.markdown","text":text}).to_string());
    assert_eq!(
        file("---\r\ntitle: Coast\r\nsecret: omitted\r\n---\r\nSea"),
        Some(json!({"title":"Coast","text":"Sea","category":"Lore"}))
    );
    assert!(file("---\ntitle: broken").is_none());
    assert!(file("# Bad\n\0").is_none());
    assert!(file(&"x".repeat(1_048_577)).is_none());
}

#[test]
fn download_needs_a_second_matching_authorised_copy() {
    let preview = json!({"title":"A/B","category":"Location","text":"Sea"});
    for changed in [true, false] {
        let mut a = loaded(Campaign);
        a.collections_action("c:export", "");
        a.collections_reply("c:export:preview", preview.clone());
        a.set("c:format", "obsidian");
        a.collections_action("c:submit", "");
        assert_eq!(a.effects.len(), 2);
        assert_eq!(a.effects[0]["body"], a.effects[1]["body"]);
        assert_eq!(
            a.effects[0]["body"],
            json!({"workspace":"w","campaign":"c","id":"a","base":8,"action":"export"})
        );
        let mut latest = preview.clone();
        if changed {
            latest["text"] = json!("A different value");
        }
        a.collections_reply("c:export:download", latest);
        if changed {
            assert_eq!(a.effects.len(), 2);
        } else {
            assert_eq!(
                a.effects[2],
                json!({"kind":"download","name":"PWQ-A_B.md","text":transfer::output(&preview,"obsidian")})
            );
        }
    }
}

#[test]
fn copy_grants_are_distinct_from_edit_grants() {
    let mut a = loaded(Campaign);
    a.workspace["role"] = json!("viewer");
    a.collections.data["pages"][0]["own"] = json!(false);
    a.selected["access"]["copy"] = json!(false);
    a.collections_action("c:clone", "");
    a.collections_action("c:export", "");
    assert!(a.modal.is_empty() && a.effects.is_empty());
    a.selected["access"]["copy"] = json!(true);
    a.collections_action("c:clone", "");
    assert!(a.effects.is_empty());
    a.collections_action("c:submit", "");
    assert_eq!(
        a.effects[0]["body"],
        json!({"workspace":"w","campaign":"c","id":"a","base":8,"action":"clone"})
    );
}

#[test]
fn a_partial_destination_preview_never_means_only_me() {
    for missing in ["visibility", "version", "clone", "inherited"] {
        let mut a = loaded(Workspace);
        a.collections_action("c:promote", "");
        let mut preview =
            json!({"visibility":"campaign","version":24,"clone":false,"inherited":true});
        a.collections_reply("c:destination", preview.clone());
        assert!(a.get("c:destination").contains("Members"));
        preview[missing] = Value::Null;
        a.collections_reply("c:destination", preview);
        a.collections_action("c:submit", "");
        assert!(a.get("c:destination").is_empty() && a.get("c:policy").is_empty());
        assert!(a.notice.contains("Cannot verify"));
        assert!(a.effects.iter().all(|effect| effect["method"] == "GET"));
    }
}

#[test]
fn endpoint_picker_uses_the_selected_pages_current_grants() {
    let mut app = loaded(Workspace);
    let choices = format!("{:?}", app.transfer_destinations());
    for expected in ["Harbour", "c:promote", "c:clone", "c:export"] {
        assert!(choices.contains(expected), "{expected}");
    }
    app.collections_action("c:page:b", "");
    let restricted = format!("{:?}", app.transfer_destinations());
    assert!(restricted.contains("Market"));
    assert!(
        !restricted.contains("c:promote")
            && !restricted.contains("c:clone")
            && !restricted.contains("c:export")
    );
}
