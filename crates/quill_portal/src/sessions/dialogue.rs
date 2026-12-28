//! Session rules are independent of GPUI, browser storage and request transport.
use serde_json::{Value, json};

pub(super) const TAGS: [(&str, &str); 6] = [
    ("ic", "In Character"),
    ("ooc", "Out of Character"),
    ("narration", "Narration"),
    ("rules", "Rules"),
    ("table", "Table Talk"),
    ("unclassified", "Unclassified"),
];

pub(super) fn foundry(row: &Value) -> bool {
    row["foundry"] == true || row["source"] == "Foundry"
}

pub(super) fn field<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or_default()
}

pub(super) fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn turn(lines: &[Value], anchor: usize, whole: bool) -> &[Value] {
    let Some(line) = lines.get(anchor).filter(|v| !foundry(v)) else {
        return &[];
    };
    let matches = |other: &Value| {
        !foundry(other)
            && line["speaker"] == other["speaker"]
            && field(line, "actor") == field(other, "actor")
    };
    let mut start = anchor;
    if whole {
        while start > 0 && matches(&lines[start - 1]) {
            start -= 1;
        }
    }
    let mut end = anchor + 1;
    while lines.get(end).is_some_and(matches) {
        end += 1;
    }
    &lines[start..end]
}

/// Compute just the changed labels. The inverse is only valid on the revision returned by this edit.
pub(super) fn changes(turn: &[Value], key: &str, after: &str) -> (Vec<Value>, Vec<Value>) {
    let after = after.trim();
    let mut forward = vec![];
    let mut inverse = vec![];
    if !matches!(key, "speaker" | "actor" | "tag")
        || (key == "speaker" && after.is_empty())
        || (key == "tag" && !TAGS.iter().any(|(v, _)| *v == after))
    {
        return (forward, inverse);
    }
    for line in turn
        .iter()
        .filter(|r| !foundry(r) && field(r, key) != after)
    {
        let next = (!after.is_empty()).then_some(after);
        forward.push(json!({"id":line["id"],(key):next}));
        inverse.push(json!({"id":line["id"],(key):line[key]}));
    }
    (forward, inverse)
}

pub(super) fn result(details: &Value) -> String {
    let Some(total) = details["total"].as_i64() else {
        return String::new();
    };
    let faces = rows(&details["dice"]["faces"]);
    let valid = |face: &Value| {
        matches!(field(face, "state"), "kept" | "dropped" | "rerolled")
            && (2..=20).contains(&face["sides"].as_u64().unwrap_or_default())
            && (1..=face["sides"].as_u64().unwrap_or_default())
                .contains(&face["value"].as_u64().unwrap_or_default())
    };
    let kept: Vec<_> = if (2..=16).contains(&faces.len()) && faces.iter().all(valid) {
        faces
            .iter()
            .filter(|f| f["state"] == "kept")
            .filter_map(|f| f["value"].as_i64())
            .collect()
    } else {
        details["d20"]
            .as_i64()
            .filter(|n| (1..=20).contains(n))
            .into_iter()
            .collect()
    };
    if kept.is_empty() {
        return total.to_string();
    }
    let modifier = i128::from(total) - i128::from(kept.iter().sum::<i64>());
    let bonus = match modifier.signum() {
        1 => format!(" + {modifier}"),
        -1 => format!(" − {}", modifier.abs()),
        _ => String::new(),
    };
    let dice = kept
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" + ");
    format!("{dice}{bonus} = {total}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascade_stops_at_foundry_and_ignores_unchanged_rows() {
        let lines = json!([
            {"id":"a","speaker":"A","actor":null,"tag":"ic"},
            {"id":"b","speaker":"A","actor":"","tag":"ic"},
            {"id":"c","speaker":"A","tag":"table"},
            {"id":"d","speaker":"A","source":"Foundry"},
            {"id":"e","speaker":"A"}
        ]);
        let lines = rows(&lines);
        assert_eq!(turn(lines, 1, true).len(), 3);
        let (edits, undo) = changes(turn(lines, 1, false), "tag", "table");
        assert_eq!(edits, vec![json!({"id":"b","tag":"table"})]);
        assert_eq!(undo, vec![json!({"id":"b","tag":"ic"})]);
        assert!(turn(lines, 3, true).is_empty());
        assert!(changes(lines, "speaker", " ").0.is_empty());
    }

    #[test]
    fn dice_distinguish_total_and_kept_faces() {
        assert_eq!(result(&json!({"total":43,"d20":13})), "13 + 30 = 43");
        assert_eq!(result(&json!({"total":43,"d20":43})), "43");
        assert_eq!(
            result(&json!({"total":4,"dice":{"faces":[
            {"sides":8,"value":6,"state":"kept"},{"sides":8,"value":8,"state":"dropped"}]}})),
            "6 − 2 = 4"
        );
    }
}
