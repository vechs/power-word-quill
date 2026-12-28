//! Local CPU benchmark for the preparation and validation work alone.
//! Run with `cargo bench --locked -p quill_intelligence --bench review`.
//! No file access, recorded content, network requests, or model execution.
use quill_intelligence::{deduplicate, parse, plan, synthesis, Batch};
use serde_json::{json, Value};
use std::time::Instant;

const LIMIT: usize = 16 * 1024;
fn payload(batch: &Batch) -> Vec<Value> {
    assert!(batch.prompt.len() <= LIMIT && batch.sources.len() <= 128 && !batch.sources.is_empty());
    let (_, body) = batch.prompt.split_once('\n').expect("evidence payload");
    let mut doc: Value = serde_json::from_str(body).expect("well-formed evidence");
    serde_json::from_value(doc["evidence"].take()).expect("array")
}

fn reply(n: usize, title: &str) -> Value {
    json!({"category":"Session","title":title,"text":"The ferry arrived.","status":"unverified","sources":[n]})
}

fn run(n: usize) {
    let rows: Vec<_> = (0..n)
        .map(|i| {
            json!({
                "id":format!("line-{i}"),"speaker":format!("Speaker {}",(i/11)%4),
                "actor":"Sailor","tag":"ic","text":format!("The ferry arrived on day {i}.")
            })
        })
        .collect();
    let start = Instant::now();
    let ranges = plan(&rows, "", LIMIT).expect("plan");
    let planning = start.elapsed();
    let mut prompts = 0;
    let mut reviewed = 0;
    let mut claims = Vec::new();
    let mut rejected = 0;
    let mut splits = 0;
    for batch in &ranges {
        if reviewed > 0 && reviewed % 11 != 0 {
            splits += 1;
        }
        let input = payload(batch);
        prompts += batch.prompt.len();
        assert_eq!(batch.sources.len(), input.len());
        for (i, line) in input.iter().enumerate() {
            assert_eq!(line[0], i + 1);
            assert_eq!(batch.sources[i], rows[reviewed]["id"]);
            assert_eq!(line[4], rows[reviewed]["text"]);
            reviewed += 1;
        }
        // Simulate one finding for each 18 lines of dialogue.
        let generated: Vec<_> = (0..input.len())
            .step_by(18)
            .map(|i| reply(i + 1, &batch.sources[i]))
            .collect();
        claims.extend(
            parse(&json!({"claims":generated}).to_string(), &batch.sources)
                .expect("valid citations"),
        );
    }
    assert_eq!(reviewed, n);
    let findings = deduplicate(claims);
    let recaps = synthesis(&findings, "", LIMIT).expect("synthesis");
    assert!(
        recaps.len() > 1,
        "exercise synthesis across batch boundaries"
    );
    let mut reconciled = 0;
    for batch in &recaps {
        prompts += batch.prompt.len();
        for row in payload(batch) {
            let i = row[0][0].as_u64().expect("source number") as usize;
            // Different recap groups restart numbering at one. Every
            // reference must resolve to the same original evidence row.
            assert_eq!(batch.sources[i - 1], findings[reconciled].sources[0]);
            reconciled += 1;
        }
        let response = json!({"claims":[reply(1,"Overall")]});
        let answer = parse(&response.to_string(), &batch.sources).expect("summary");
        assert_eq!(answer[0].sources[0], batch.sources[0]);
    }
    assert_eq!(reconciled, findings.len());
    let workflow = start.elapsed();
    for batch in ranges.iter().chain(&recaps) {
        for invalid in [0, batch.sources.len() + 1, usize::MAX] {
            let mixed = json!({"claims":[reply(1,"Valid"),reply(invalid,"Invalid")]});
            assert!(parse(&mixed.to_string(), &batch.sources).is_err());
            rejected += 1;
        }
    }
    println!("Coverage {reviewed}/{n} · {} extraction batches · {splits} mid-turn splits · {reconciled} cited findings · {} synthesis batches · {prompts} prompt bytes · {rejected} invalid replies rejected · planning {planning:?} · synthetic round trip {workflow:?}",ranges.len(),recaps.len());
}

fn main() {
    run(2564);
    run(32768);
}
