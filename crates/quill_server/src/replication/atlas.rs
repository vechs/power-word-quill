//! Opaque IDs for annotations on private desktop documents. These records
//! confer no authority to read a document or to create a relationship.
use serde_json::Value;
use uuid::Uuid;

fn id(key: &str) -> bool {
    Uuid::parse_str(key).is_ok_and(|v| !v.is_nil() && v.to_string() == key)
}

fn edge(row: &Value) -> bool {
    row.as_object()
        .is_some_and(|o| o.len() == 3 && o.contains_key("cover") && o.contains_key("pin"))
        && matches!(
            row["relation"].as_str(),
            Some(
                "link" | "memberOf" | "leads" | "owns" | "appearsIn" | "investigates" | "dependsOn"
            )
        )
        && if row["pin"].is_null() {
            row["cover"].is_null() && row["relation"] != "link"
        } else {
            row["pin"].as_object().is_some_and(|v| v.len() == 2)
                && ["x", "y"]
                    .iter()
                    .all(|key| matches!(row["pin"][*key].as_u64(), Some(0..=65535)))
                && row["cover"].as_str().is_some_and(|s| {
                    s.len() == 64
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                })
        }
}

pub(super) fn valid(value: &Value, campaign: Uuid) -> bool {
    let mut origins = std::collections::HashSet::new();
    value.as_object().is_some_and(|rows| {
        rows.len() <= 1024
            && rows.iter().all(|(key, row)| {
                if let Some((source, target)) = key.split_once('/') {
                    id(source) && id(target) && source != target && edge(row)
                } else {
                    let (Some(world), Some(entry)) = (row["world"].as_str(), row["entry"].as_str())
                    else {
                        return false;
                    };
                    id(key)
                        && row.as_object().is_some_and(|o| o.len() == 2)
                        && id(world)
                        && id(entry)
                        && key != entry
                        && campaign.to_string() != world
                        && origins.insert((world, entry))
                }
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn atlas_never_accepts_titles_invalid_coordinates_or_self_references() {
        let [campaign, world, source, target, entry] = std::array::from_fn(|_| Uuid::new_v4());
        let key = format!("{source}/{target}");
        let pin = json!({"relation":"appearsIn","cover":"a".repeat(64),"pin":{"x":0,"y":65535}});
        let origin = json!({"world":world,"entry":entry});
        let body = json!({&key:pin,(source.to_string()):origin});
        assert!(valid(&body, campaign));
        assert!(!valid(&body, world));
        for mut bad in [
            json!({(format!("{source}/{source}")):pin}),
            json!({(target.to_string()):origin,(source.to_string()):origin}),
        ] {
            assert!(!valid(&bad, campaign));
            bad[&key] = json!({"relation":"owns","cover":null,"pin":null});
            assert!(!valid(&bad, campaign));
        }
        for (field, value) in [
            ("title", json!("hidden")),
            ("pin", json!({"x":65536,"y":1})),
            ("cover", Value::Null),
            ("relation", json!("custom")),
        ] {
            let mut bad = body.clone();
            bad[&key][field] = value;
            assert!(!valid(&bad, campaign));
        }
    }
}
