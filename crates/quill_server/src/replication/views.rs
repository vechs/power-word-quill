//! Allowlist the private desktop view projection. Do not accept document
//! contents, live UI state, or extra fields in nested filters and layouts.
use serde_json::Value;
use std::collections::HashSet;
use uuid::Uuid;

const LIMIT: usize = 512;

fn fields(value: &Value, names: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|o| o.len() == names.len() && names.iter().all(|k| o.contains_key(*k)))
}

fn id(s: &str) -> bool {
    Uuid::parse_str(s).is_ok_and(|u| !u.is_nil() && u.to_string() == s)
}

fn colours(v: &Value) -> bool {
    let mut names = HashSet::new();
    fields(v, &["names", "identities"])
        && v["identities"].is_boolean()
        && v["names"].as_array().is_some_and(|swatches| {
            swatches.len() == 10
                && swatches.iter().all(|value| {
                    value.as_str().is_some_and(|s| {
                        if s.is_empty() {
                            return true;
                        }
                        let name = s.to_lowercase();
                        name.chars().next().is_some_and(char::is_alphabetic)
                            && name.chars().count() <= 32
                            && name
                                .chars()
                                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
                            && !matches!(
                                name.as_str(),
                                "and"
                                    | "or"
                                    | "not"
                                    | "theme"
                                    | "yellow"
                                    | "orange"
                                    | "red"
                                    | "pink"
                                    | "purple"
                                    | "indigo"
                                    | "blue"
                                    | "turquoise"
                                    | "green"
                                    | "lime"
                            )
                            && names.insert(name)
                    })
                })
        })
}

fn fantasy(v: &Value) -> bool {
    let label = |value: &Value| {
        value.as_str().is_some_and(|s| {
            !s.is_empty()
                && s.len() <= 48
                && s.trim() == s
                && !s.contains([',', '='])
                && !s.contains(char::is_control)
        })
    };
    let mut months = HashSet::new();
    let mut days = HashSet::new();
    fields(v, &["name", "months", "weekdays"])
        && label(&v["name"])
        && v["months"].as_array().is_some_and(|rows| {
            (1..=24).contains(&rows.len())
                && rows.iter().all(|row| {
                    let Some([name, count]) = row.as_array().map(Vec::as_slice) else {
                        return false;
                    };
                    label(name)
                        && name
                            .as_str()
                            .is_some_and(|s| months.insert(s.to_lowercase()))
                        && matches!(count.as_u64(), Some(1..=60))
                })
        })
        && v["weekdays"].as_array().is_some_and(|rows| {
            (1..=10).contains(&rows.len())
                && rows.iter().all(|name| {
                    label(name) && name.as_str().is_some_and(|s| days.insert(s.to_lowercase()))
                })
        })
}

fn board(v: &Value) -> bool {
    let lanes = match v["group"].as_str() {
        Some("Status") => 3,
        Some("Collection") => 10,
        Some("Editorial" | "Quests" | "Investigations") => 4,
        _ => return false,
    };
    fields(v, &["group", "compact", "focus", "skip_empty"])
        && v["compact"].is_boolean()
        && v["skip_empty"].is_boolean()
        && (v["focus"].is_null() || v["focus"].as_u64().is_some_and(|i| i < lanes))
}

fn valid_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7) || b.is_ascii_digit())
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        date[..4].parse::<u16>(),
        date[5..7].parse::<u8>(),
        date[8..].parse::<u8>(),
    ) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let end = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=end).contains(&day)
}

fn timeline(v: &Value) -> bool {
    let c = &v["calendar"];
    let subjects = &v["subjects"];
    fields(v, &["calendar", "subjects", "newest_first"])
        && v["newest_first"].is_boolean()
        && fields(
            c,
            &["clock", "open", "bars", "month", "day", "from", "through"],
        )
        && matches!(c["clock"].as_str(), Some("Mixed" | "Story" | "Recording"))
        && c["open"].is_boolean()
        && c["bars"].is_boolean()
        && ["month", "day", "from", "through"]
            .iter()
            .all(|k| c[*k].is_null() || c[*k].as_str().is_some_and(valid_date))
        && c["from"].is_null() == c["through"].is_null()
        && c["from"].as_str() <= c["through"].as_str()
        && fields(subjects, &["first", "second", "both"])
        && subjects["both"].is_boolean()
        && (subjects["first"].is_null() || subjects["first"].as_str().is_some_and(id))
        && (subjects["second"].is_null()
            || (subjects["first"] != subjects["second"]
                && !subjects["first"].is_null()
                && subjects["second"].as_str().is_some_and(id)))
}

fn saved(v: &Value) -> bool {
    let mut names = HashSet::new();
    let mut ids = HashSet::new();
    v.as_array().is_some_and(|rows| {
        rows.len() <= LIMIT
            && rows.iter().all(|r| {
                let screen = &r["screen"];
                fields(r, &["id", "name", "query", "screen"])
                    && r["id"].as_str().is_some_and(|s| id(s) && ids.insert(s))
                    && r["name"].as_str().is_some_and(|s| {
                        !s.is_empty()
                            && s == s.trim()
                            && s.chars().count() <= 64
                            && !s.contains(char::is_control)
                            && names.insert(s.to_lowercase())
                    })
                    && r["query"]
                        .as_str()
                        .is_some_and(|s| s.chars().count() <= 1024 && !s.contains(char::is_control))
                    && ((fields(screen, &["Board"]) && board(&screen["Board"]))
                        || (fields(screen, &["Timeline"]) && timeline(&screen["Timeline"])))
            })
    })
}

fn filter(v: &Value) -> bool {
    fields(v, &["direction", "relation", "expanded", "layers"])
        && matches!(
            v["direction"].as_str(),
            Some("Both" | "Incoming" | "Outgoing")
        )
        && (v["relation"].is_null()
            || matches!(
                v["relation"].as_str(),
                Some(
                    "memberOf"
                        | "leads"
                        | "owns"
                        | "appearsIn"
                        | "investigates"
                        | "dependsOn"
                        | "link"
                )
            ))
        && v["expanded"].is_boolean()
        && matches!(v["layers"].as_u64(), Some(0..=8))
}

fn graph(root: &Value, view: &Value, page: &Value) -> bool {
    root.as_str().is_some_and(id) && filter(view) && matches!(page.as_u64(), Some(0..=1_000_000))
}

fn graphs(v: &Value) -> bool {
    let mut seen = HashSet::new();
    v.as_array().is_some_and(|rows| {
        rows.len() <= LIMIT
            && rows.iter().all(|r| {
                let Some([root, view, page]) = r.as_array().map(Vec::as_slice) else {
                    return false;
                };
                graph(root, view, page) && seen.insert(r)
            })
    })
}

fn arrangements(v: &Value) -> bool {
    let mut seen = HashSet::new();
    v.as_array().is_some_and(|rows| {
        rows.len() <= LIMIT
            && rows.iter().all(|r| {
                let diagram = &r["diagram"];
                fields(r, &["diagram", "positions"])
                    && fields(diagram, &["root", "filter", "page"])
                    && graph(&diagram["root"], &diagram["filter"], &diagram["page"])
                    && seen.insert(diagram)
                    && r["positions"].as_object().is_some_and(|coords| {
                        (1..=256).contains(&coords.len())
                            && coords.iter().all(|(key, xy)| {
                                id(key)
                                    && xy.as_array().is_some_and(|values| {
                                        values.len() == 2
                                            && values.iter().all(|n| {
                                                n.as_f64().is_some_and(|x| (0.0..=1.0).contains(&x))
                                            })
                                    })
                            })
                    })
            })
    })
}

pub(super) fn valid(v: &Value) -> bool {
    fields(
        v,
        &["colours", "calendar", "saved", "graphs", "arrangements"],
    ) && colours(&v["colours"])
        && (v["calendar"].is_null() || fantasy(&v["calendar"]))
        && saved(&v["saved"])
        && graphs(&v["graphs"])
        && arrangements(&v["arrangements"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn example() -> Value {
        let root = Uuid::new_v4();
        let filter = json!({"direction":"Both","relation":"memberOf","layers":3,"expanded":true});
        json!({
            "colours":{"identities":false,"names":["Leads","","","","","","","","",""]},
            "calendar":{"name":"Orbit","months":[["Dawn",32]],"weekdays":["Moon","Sun"]},
            "saved":[
                {"id":Uuid::new_v4(),"name":"Lead board","query":"dawn","screen":{
                    "Board":{"group":"Status","focus":2,"compact":true,"skip_empty":false}
                }},
                {"id":Uuid::new_v4(),"name":"This month","query":"","screen":{
                    "Timeline":{"calendar":{"clock":"Story","open":true,"bars":false,"month":null,"day":null,"from":"2028-02-29","through":"2028-03-02"},
                        "subjects":{"first":root,"second":null,"both":false},"newest_first":true}
                }}
            ],
            "graphs":[[root,filter,1]],
            "arrangements":[{"diagram":{"root":root,"filter":filter,"page":1},"positions":{(root.to_string()):[0.25,0.5]}}]
        })
    }

    #[test]
    fn accepts_only_exact_view_definitions() {
        let mut body = example();
        assert!(valid(&body));
        body["calendar"] = Value::Null;
        body["graphs"] = json!([]);
        body["saved"] = json!([]);
        body["arrangements"] = json!([]);
        assert!(valid(&body));
        for pointer in [
            "",
            "/colours",
            "/calendar",
            "/saved/0",
            "/saved/0/screen/Board",
            "/saved/1/screen/Timeline/calendar",
            "/saved/1/screen/Timeline/subjects",
            "/graphs/0/1",
            "/arrangements/0/diagram/filter",
        ] {
            let mut bad = example();
            bad.pointer_mut(pointer).expect("fixture object")["zoom"] = json!(1);
            assert!(!valid(&bad), "{pointer}");
        }
    }

    #[test]
    fn rejects_out_of_range_and_ambiguous_definitions() {
        let body = example();
        for (pointer, bad) in [
            ("/colours/names/0", json!("Red")),
            ("/colours/names/1", json!("LEADS")),
            ("/calendar/months/0/1", json!(61)),
            ("/calendar/weekdays", json!(["Sun", "sun"])),
            ("/saved/0/name", json!("THIS MONTH")),
            ("/saved/0/query", json!("x".repeat(1025))),
            ("/saved/0/screen/Board/focus", json!(3)),
            (
                "/saved/1/screen/Timeline/calendar/from",
                json!("2027-02-29"),
            ),
            ("/saved/1/screen/Timeline/calendar/through", Value::Null),
            (
                "/saved/1/screen/Timeline/subjects/second",
                body["graphs"][0][0].clone(),
            ),
            ("/graphs/0/0", json!(Uuid::nil())),
            ("/graphs/0/1/layers", json!(9)),
            ("/graphs/0/1/relation", json!("unknown")),
            ("/graphs/0/2", json!(-1)),
            (
                "/arrangements/0/positions",
                json!({(Uuid::new_v4().to_string()):[1.01,0.2]}),
            ),
        ] {
            let mut changed = body.clone();
            *changed.pointer_mut(pointer).expect("fixture field") = bad;
            assert!(!valid(&changed), "{pointer}");
        }
        for key in ["graphs", "arrangements", "saved"] {
            let mut changed = body.clone();
            changed[key] = json!([body[key][0], body[key][0]]);
            assert!(!valid(&changed), "{key}");
        }
    }
}
