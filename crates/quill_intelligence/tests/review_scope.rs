use quill_intelligence::{plan, selected_dialogue, ReviewSize};
use serde_json::json;

#[test]
fn preview_charge_and_citations_follow_the_same_filtered_order() {
    let lines = [
        json!({"source":"Foundry","tag":"ic","text":"rolled"}),
        json!({"foundry":true,"text":"rolled"}),
        json!({"id":"never-send-one","speaker":"A","actor":"Mara","tag":"ic","text":"Café","notes":["secret"]}),
        json!({"id":"skip","text":"  "}),
        json!({"id":"skip-too","tag":"table","text":"excluded"}),
        json!({"id":"never-send-two","speaker":"B","text":"潮"}),
    ];
    let rows: Vec<_> = selected_dialogue(&lines, &["ic", "unclassified"])
        .cloned()
        .collect();
    let size = ReviewSize::measure(&rows, " why? ");
    assert_eq!((size.lines, size.bytes), (2, "Café潮why?".len()));
    let batches = plan(&rows, "why?", 16384).expect("bounded");
    let first = &batches[0];
    assert!(!first.prompt.contains("never-send"));
    assert!(!first.prompt.contains("secret"));
    assert!(first.prompt.contains(r#"[1,null,"A","Mara","ic","Café"]"#));
    let response = r#"{"claims":[{"category":"Session","title":"First","text":"Café","status":"statement","sources":[2,1]}]}"#;
    let claims = first.proposals(response).expect("valid evidence");
    assert_eq!(claims[0].sources, ["never-send-two", "never-send-one"]);
    assert!(first.proposals(&response.replace("[2,1]", "[3]")).is_err());
}
