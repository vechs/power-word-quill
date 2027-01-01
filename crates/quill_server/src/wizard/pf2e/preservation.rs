//! Archival component metadata. Never hand raw data to a model, Foundry or
//! an evaluator. Unknown rule sets remain inert in GM library copies.
use super::{mechanics::*, *};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preserved {
    name: String,
    kind: String,
    data: Value,
}

impl Preserved {
    pub(super) fn valid(&self) -> bool {
        plain(&self.name, false)
            && slug(&self.kind, b"_-")
            && self.data.is_object()
            && inert(&self.data, 0)
    }
}

fn key(s: &str) -> bool {
    s.len() <= 64
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            "script"
                | "macro"
                | "command"
                | "code"
                | "flags"
                | "uuid"
                | "id"
                | "sourceid"
                | "constructor"
                | "prototype"
                | "description"
                | "text"
                | "html"
                | "img"
                | "url"
                | "token"
                | "password"
        )
}

fn literal(s: &str) -> bool {
    if !plain(s, false)
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" :_.-".contains(&b))
    {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    ![
        "compendium.",
        "actor.",
        "item.",
        "journalentry.",
        "scene.",
        "macro.",
        "javascript:",
        "data:",
        "www.",
    ]
    .iter()
    .any(|p| lower.contains(p))
        && !s.split([' ', ':', '.']).any(|part| {
            Uuid::try_parse(part).is_ok()
                || part.len() >= 32 && part.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

fn inert(value: &Value, depth: u8) -> bool {
    if depth > 8 {
        return false;
    }
    match value {
        Value::Null | Value::Bool(_) => true,
        Value::Number(n) => n
            .as_i64()
            .is_some_and(|v| (-1_000_000..=1_000_000).contains(&v)),
        Value::String(s) => literal(s),
        Value::Array(rows) => {
            rows.len() <= MAX_COMPONENTS && rows.iter().all(|v| inert(v, depth + 1))
        }
        Value::Object(map) => {
            map.len() <= MAX_COMPONENTS && map.iter().all(|(k, v)| key(k) && inert(v, depth + 1))
        }
    }
}

#[test]
fn archive_is_inert_bounded_and_excluded_from_reviews() {
    let draft = json!({"system":"pf2e","kind":"monster","name":"Tomorrow","description":"",
        "level":1,"hp":10,"ac":17,"fortitude":7,"reflex":4,"will":3,
        "perception":4,"speed":10,
        "preserved":[{"name":"Ward","kind":"effect","data":{"mechanics":[{"traits":["magical"],"value":1,"active":true,"other":null}]}}]});
    assert!(validate(&draft).is_ok());
    for bad in [
        json!({"nested":[{"SCRipt":"x"}]}),
        json!({"constructor":null}),
        json!({"__proto__":{}}),
        json!({"text":"words"}),
        json!({"prose":"<html>"}),
        json!({"x":"https://example.invalid"}),
        json!({"x":"Compendium.pf2e.Actions"}),
        json!({"x":"00000000-0000-0000-0000-000000000001"}),
        json!({"x":1.5}),
        json!({"x":1000001}),
        json!({"x":vec![true;257]}),
        json!([]),
        json!(null),
    ] {
        let mut invalid = draft.clone();
        invalid["preserved"][0]["data"] = bad;
        assert!(validate(&invalid).is_err());
    }
    let mut nested = json!(true);
    for _ in 0..8 {
        nested = json!({"child":nested});
    }
    assert!(inert(&nested, 0));
    assert!(!inert(&json!({"oneMore":nested}), 0));
    let mut export = json!({"draft":draft});
    exclude_archive(&mut export);
    assert_eq!(export["preserved_count"], 1);
    assert!(export["draft"].get("preserved").is_none());
    assert!(validate(&export["draft"]).is_ok());
    assert!(draft.get("preserved").is_some());
}
