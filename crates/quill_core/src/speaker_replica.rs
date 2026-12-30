//! Narrow wire format shared by the desktop and PWQ Server. These identifiers
//! are private matching hints, never proof of an account or a grant.
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

/// Validate the complete set, including collisions across speaker labels and
/// aliases. Numeric aliases occupy the name namespace, separately from IDs.
pub fn valid(body: &Value) -> bool {
    let Some(speakers) = body.as_object() else {
        return false;
    };
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let label = |names: &mut BTreeSet<String>, value: &str| {
        let key = value.trim().to_lowercase();
        !key.is_empty()
            && !key.starts_with("discord:")
            && !value.chars().any(char::is_control)
            && names.insert(key)
    };
    speakers.len() <= 10_000
        && (speakers.is_empty()
            || speakers
                .values()
                .any(|s| s["bindings"].as_array().is_some_and(|v| !v.is_empty())))
        && speakers.iter().all(|(id, row)| {
            let (Some(fields), Some(name), Some(bindings)) = (
                row.as_object(),
                row["name"].as_str(),
                row["bindings"].as_array(),
            ) else {
                return false;
            };
            Uuid::parse_str(id).is_ok_and(|u| !u.is_nil() && u.to_string() == *id)
                && fields.len() == 2
                && name.len() <= 640
                && name.trim() == name
                && label(&mut names, name)
                && bindings.len() <= 16
                && bindings.iter().all(|v| {
                    let (Some(fields), Some(value)) = (v.as_object(), v["value"].as_str()) else {
                        return false;
                    };
                    fields.len() == 2
                        && match v["kind"].as_str() {
                            Some("alias") => {
                                value.chars().count() <= 100 && label(&mut names, value)
                            }
                            Some("discord_id") => {
                                (15..=20).contains(&value.len())
                                    && !value.starts_with('0')
                                    && value.bytes().all(|b| b.is_ascii_digit())
                                    && value.parse::<u64>().is_ok()
                                    && ids.insert(value)
                            }
                            _ => false,
                        }
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numeric_aliases_are_distinct_from_provider_ids() {
        let first = Uuid::new_v4().to_string();
        let other = Uuid::new_v4().to_string();
        let id = json!({"kind":"discord_id","value":"123456789012345678"});
        let mut body = json!({
            first.clone(): {"name":"Robin","bindings":[id]},
            other.clone(): {"name":"Sam","bindings":[{"kind":"alias","value":"123456789012345678"}]}
        });
        assert!(valid(&body));
        body[&other]["bindings"][0] = id.clone();
        assert!(!valid(&body));
        body[&other]["bindings"][0] = json!({"kind":"alias","value":"roBIN"});
        assert!(!valid(&body));
        body[&other]["bindings"] = Value::Array(
            (0..17)
                .map(|n| json!({"kind":"alias","value":format!("entry {n}")}))
                .collect(),
        );
        assert!(!valid(&body));
        body[&other]["bindings"] = json!([]);
        assert!(valid(&body));
        body[&first]["bindings"] = json!([]);
        assert!(!valid(&body));
        body[&first]["bindings"] = json!([id]);
        body[&first]["secret"] = json!(true);
        assert!(!valid(&body));
    }
}
