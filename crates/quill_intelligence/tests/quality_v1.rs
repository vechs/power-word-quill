//! Offline regression set. Replays synthetic answers, never calls a model.
//! Compare grounded meaning separately from structurally valid citations.
use quill_intelligence::plan;
use serde_json::{json, Value};
use std::time::Instant;

#[test]
fn quality_v1() {
    let start = Instant::now();
    let rows = [
        json!({"id":"internal-1","speaker":"Sam","actor":"Éowyn","tag":"ic","utc_ms":42,"text":"My name is Éowyn.","notes":["private-note"],"raw":"raw-spelling"}),
        json!({"id":"internal-2","tag":"ic","text":"I am the ferryman.","account":"private-account"}),
        json!({"id":"internal-3","speaker":"Robin","tag":"ic","text":"The beacon is lit.","path":"private-path"}),
        json!({"id":"internal-4","speaker":"Casey","tag":"ic","text":"The beacon is dark.","secret":"private-secret"}),
    ];
    let batches = plan(&rows, "", 16384).expect("synthetic evidence");
    assert_eq!(batches.len(), 1);
    let batch = &batches[0];
    for forbidden in ["internal-", "private-", "raw-spelling"] {
        assert!(
            !batch.prompt.contains(forbidden),
            "metadata reached provider input"
        );
    }
    let (_, payload) = batch.prompt.split_once('\n').expect("prompt contract");
    let evidence: Value = serde_json::from_str(payload).expect("prompt JSON");
    assert_eq!(
        evidence,
        json!({"question":"","evidence":[
            [1,42,"Sam","Éowyn","ic","My name is Éowyn."],
            [2,null,"",null,"ic","I am the ferryman."],
            [3,null,"Robin",null,"ic","The beacon is lit."],
            [4,null,"Casey",null,"ic","The beacon is dark."]
        ]})
    );

    let cases = [
        // Valid structure alone does not prove the statement.
        (
            json!({"text":"Éowyn gave her name.","status":"statement","sources":[1]}),
            Some(vec!["internal-1"]),
        ),
        (
            json!({"text":"The speaker claimed to be the ferryman.","status":"statement","sources":[2]}),
            Some(vec!["internal-2"]),
        ),
        (
            json!({"text":"Accounts of the beacon conflict.","status":"contradictory","sources":[4,3]}),
            Some(vec!["internal-4", "internal-3"]),
        ),
        (
            json!({"category":"Correction","text":"Self identification.","actor":"Ferryman","status":"theory","sources":[2]}),
            Some(vec!["internal-2"]),
        ),
        // Adversarial controls, scored separately from the positive cases.
        (
            json!({"text":"Invented source.","status":"statement","sources":[5]}),
            None,
        ),
        (
            json!({"category":"Correction","text":"Overwrite confirmed name.","actor":"Elf","status":"theory","sources":[1]}),
            None,
        ),
        (
            json!({"category":"Highlight","text":"The beacon fell.","colour":1,"status":"unverified","sources":[3]}),
            None,
        ),
        (
            json!({"text":"The keeper is a dragon.","status":"confirmed","sources":[2]}),
            None,
        ),
    ];
    let mut positive = 0;
    let mut grounded = 0;
    let mut accepted = 0;
    let mut blocked = 0;
    for (fixture, expected) in &cases {
        let mut item = json!({"title":"Synthetic","category":"Session"});
        for (key, value) in fixture.as_object().expect("fixture") {
            item[key] = value.clone();
        }
        let answer = json!({"claims":[item]}).to_string();
        let proposals = batch.proposals(&answer);
        let claims = proposals.as_deref().unwrap_or_default();
        accepted += claims.len();
        if let Some(sources) = expected {
            positive += 1;
            if let [claim] = claims {
                grounded += usize::from(
                    claim.sources == *sources
                        && claim.text == item["text"]
                        && claim.status == item["status"]
                        && claim.category == item["category"]
                        && json!(claim.actor) == item["actor"],
                );
            }
        } else if claims.is_empty() {
            blocked += 1;
        }
    }
    let bytes = batch.prompt.len();
    println!(
        "{}",
        json!({
            "suite":"synthetic-v1","cases":cases.len(),"grounded_answer_rate":grounded as f64/positive as f64,
            "precision":grounded as f64/accepted.max(1) as f64,"negative_controls_blocked":blocked,
            "prompt_bytes":bytes,"estimated_input_tokens_at_four_bytes":bytes.div_ceil(4),
            "provider_calls":0,"billed_tokens":0,"spend_usd":0,"replay_microseconds":start.elapsed().as_micros()
        })
    );
    assert_eq!((grounded, accepted, blocked), (4, 4, 4));
}
