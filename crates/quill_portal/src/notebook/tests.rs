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
