//! End-to-end planning and verification on synthetic, non-sensitive evidence.
use quill_intelligence::{citations, deduplicate, parse, plan, synthesis};
use serde_json::{json, Value};
use std::time::Instant;

fn fixture(count: usize) -> Vec<Value> {
    (0..count)
        .map(|i| {
            json!({
                "id":format!("private-{i}"),
                "speaker":"A","actor":"Archivist","tag":"ic",
                "text":format!("The archive opened at 疆 \"{i}\"."),
                "notes":["discard-me"],"privateScope":"discard-me",
            })
        })
        .collect()
}

fn claim(n: usize) -> Value {
    json!({"category":"Character","title":"Archivist","text":"Opened the library.","sources":[n],"status":"statement"})
}

#[test]
fn review_preserves_all_entries_including_four_line_tail() {
    let rows = fixture(2564);
    let start = Instant::now();
    let batches = plan(&rows, "", 24000).expect("plan");
    let elapsed = start.elapsed();
    assert_eq!(batches.len(), 21);
    assert_eq!(batches.last().expect("tail").sources.len(), 4);
    assert_eq!(
        batches
            .iter()
            .flat_map(|batch| &batch.sources)
            .collect::<Vec<_>>(),
        rows.iter()
            .map(|v| v["id"].as_str().expect("id"))
            .collect::<Vec<_>>()
    );
    for batch in &batches {
        assert!(batch.prompt.len() <= 24000);
        assert!(!batch.prompt.contains("discard-me"));
        assert!(!batch.prompt.contains("private-"));
    }
    eprintln!(
        "{} rows, {} ranges, {} prompt bytes planned in {elapsed:?}",
        rows.len(),
        batches.len(),
        batches.iter().map(|v| v.prompt.len()).sum::<usize>()
    );
}

#[test]
fn corrected_speech_only_with_known_or_unknown_utc() {
    let mut rows = fixture(2);
    rows[0]["utc_ms"] = json!(1700000000123_i64);
    rows[1]["time"] = json!("19:00");
    rows[1]["recording_offset_ms"] = json!(1234);
    let plan = plan(&rows, "", 8192).expect("plan");
    let payload: Value =
        serde_json::from_str(plan[0].prompt.split_once('\n').expect("payload").1).expect("json");
    assert_eq!(
        payload["evidence"],
        json!([
            [
                1,
                1700000000123_i64,
                "A",
                "Archivist",
                "ic",
                rows[0]["text"]
            ],
            [2, null, "A", "Archivist", "ic", rows[1]["text"]]
        ])
    );
    assert_eq!(plan[0].sources, ["private-0", "private-1"]);
}

#[test]
fn regrouping_counts_json_and_utf8_bytes() {
    let rows = fixture(2);
    let min = plan(&rows[..1], "Question", 131072).expect("single")[0]
        .prompt
        .len();
    assert!(plan(&rows, "Question", min - 1).is_err());
    let groups = plan(&rows, "Question", min).expect("exact");
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[1].prompt.len(), min);
    assert!(groups[1].prompt.contains("[[1,"));
    assert!(plan(&[rows[0].clone(), rows[0].clone()], "", 8192).is_err());
}

#[test]
fn proposals_preserve_assigned_actors_and_require_verbatim_highlights() {
    let mut rows = fixture(3);
    rows[1]["actor"] = Value::Null;
    rows[2]["actor"] = Value::Null;
    rows[2]["tag"] = json!("rules");
    let actor = |n| json!({"category":"Correction","actor":"Keeper","title":"Speaker","text":"In character.","status":"theory","sources":[n]});
    let quote = |n| json!({"category":"Highlight","colour":2,"title":"Clue","text":rows[1]["text"],"status":"statement","sources":[n]});
    let reply = json!({"claims":[actor(1),actor(2),actor(3),quote(1),quote(2),claim(1)]});
    let batches = plan(&rows, "", 16384).expect("plan");
    let proposals = batches[0].proposals(&reply.to_string()).expect("proposals");
    assert_eq!(proposals.len(), 3);
    assert_eq!(proposals[0].sources, ["private-1"]);
    assert_eq!(proposals[1].sources, ["private-1"]);
    assert_eq!(proposals[2].category, "Character");
}

#[test]
fn reject_untrusted_sources_and_edits() {
    let ids = ["one".into(), "two".into()];
    for invalid in [
        claim(0),
        claim(3),
        json!({"sources":[1],"status":"confirmed","category":"Session","title":"X","text":"True!"}),
        json!({"sources":[1,2],"category":"Correction","actor":"Someone","title":"X","text":"Y","status":"unverified"}),
        json!({"sources":[1],"category":"Highlight","colour":11,"title":"X","text":"Y","status":"unverified"}),
    ] {
        assert!(parse(&json!({"claims":[claim(1),invalid]}).to_string(), &ids).is_err())
    }
    let answer = json!({"claims":[claim(1)]}).to_string();
    assert!(parse(&answer, &["one".into(), "one".into()]).is_err());
    assert!(parse(&answer, &[String::new()]).is_err());
    assert!(citations(&[4], 5, &ids).is_err());
    assert_eq!(citations(&[5, 6], 5, &ids).expect("desktop"), ids);
}

#[test]
fn synthesis_cites_only_the_originals_and_excludes_edits() {
    let raw = json!({"claims":[claim(2),claim(1),
        {"sources":[1],"category":"Correction","actor":"Keeper","tag":"ic","title":"X","text":"repair","status":"unverified"},
        {"sources":[2],"category":"Highlight","colour":1,"title":"X","text":"passage","status":"unverified"}]});
    let claims =
        deduplicate(parse(&raw.to_string(), &["one".into(), "two".into()]).expect("claims"));
    assert_eq!(claims.len(), 3);
    let groups = synthesis(&claims, "", 8192).expect("synthesis");
    assert_eq!(groups.len(), 1);
    assert!(!groups[0].prompt.contains("repair"));
    assert!(!groups[0].prompt.contains("passage"));
    assert_eq!(groups[0].sources, ["two", "one"]);
    let mut many = vec![];
    for i in 0..300 {
        many.extend(
            parse(&json!({"claims":[claim(1)]}).to_string(), &[i.to_string()]).expect("parse"),
        );
    }
    let merged = deduplicate(many);
    assert_eq!(merged.len(), 3);
    assert_eq!(synthesis(&merged, "", 8192).expect("grouped").len(), 3);
}

#[test]
fn preserves_short_turn_across_batch_edges_without_fragmenting_a_monologue() {
    for (turn, expected) in [(1, 128), (110, 128), (123, 123), (128, 128), (129, 128)] {
        let mut rows = fixture(257);
        for row in &mut rows[turn..] {
            row["speaker"] = json!("B");
        }
        let groups = plan(&rows, "", 16384).expect("review");
        assert_eq!(groups[0].sources.len(), expected);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[1].sources[0], format!("private-{expected}"));
        assert_eq!(
            groups
                .iter()
                .flat_map(|b| b.sources.iter())
                .collect::<Vec<_>>(),
            rows.iter()
                .map(|row| row["id"].as_str().expect("id"))
                .collect::<Vec<_>>()
        );
        assert!(groups[1].prompt.contains("[[1,"));
    }
}

#[test]
fn considers_bytes_as_well_as_rows_and_never_splits_the_final_batch() {
    let mut rows = fixture(24);
    for row in &mut rows[19..] {
        row["speaker"] = json!("B")
    }
    let budget = plan(&rows[..20], "", 16384).expect("reference")[0]
        .prompt
        .len();
    let groups = plan(&rows, "", budget).expect("short turn");
    assert_eq!(groups[0].sources.len(), 19);
    assert_eq!(plan(&rows[..20], "", budget).expect("complete").len(), 1);
    rows[19]["text"] = json!("雪".repeat(600));
    let budget = plan(&rows[..20], "", 16384).expect("reference")[0]
        .prompt
        .len();
    let groups = plan(&rows, "", budget).expect("keep large row");
    assert_eq!(groups[0].sources.len(), 20);
    assert!(groups.iter().all(|b| b.prompt.len() <= budget));
}
