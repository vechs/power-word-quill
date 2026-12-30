use serde_json::Value;
use uuid::Uuid;

fn id(key: &str) -> bool {
    Uuid::parse_str(key).is_ok_and(|id| !id.is_nil() && id.to_string() == key)
}

fn label(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= max
        && !s.chars().any(char::is_control)
        && !s.to_lowercase().starts_with("discord:")
}

pub(super) fn valid(kind: &str, body: &Value) -> bool {
    let Some(fields) = body.as_object() else {
        return false;
    };
    fields.len() <= 10000
        && fields.iter().all(|(k, v)| match kind {
            "vocabulary" => {
                v.is_boolean()
                    && k.len() <= 512
                    && serde_json::from_str::<(String, String)>(k).is_ok_and(|(a, b)| {
                        let word = |s: &str| {
                            label(s, 96)
                                && s.len() <= 96
                                && s.split(' ').count() <= 3
                                && s.split(' ').all(|w| w.chars().any(char::is_alphabetic))
                        };
                        word(&a)
                            && word(&b)
                            && a.to_lowercase() == a
                            && b.to_lowercase() != a
                            && serde_json::to_string(&(a, b)).is_ok_and(|canonical| canonical == *k)
                    })
            }
            "attribution" => {
                let mut seen = std::collections::HashSet::new();
                id(k)
                    && v.as_object().is_some_and(|row| row.len() == 2)
                    && v["guests"].as_array().is_some_and(|rows| {
                        rows.len() <= 1024
                            && rows.iter().all(|g| {
                                g.as_str().is_some_and(|s| {
                                    label(s, 80)
                                        && !matches!(
                                            s.to_lowercase().as_str(),
                                            "you" | "microphone" | "discord speaker"
                                        )
                                        && seen.insert(s.to_lowercase())
                                })
                            })
                    })
                    && v["tracks"].as_object().is_some_and(|rows| {
                        rows.len() <= 1024
                            && rows.iter().all(|(track, v)| {
                                id(track) && v.as_str().is_some_and(|s| label(s, 160))
                            })
                    })
            }
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rejects_private_evidence_and_track_paths() {
        let sid = Uuid::new_v4().to_string();
        assert!(valid("vocabulary", &json!({r#"["nettle","Nedl"]"#:true})));
        assert!(!valid("vocabulary", &json!({"examples":[]})));
        let mut entry =
            json!({&sid:{"guests":["Robin"],"tracks":{Uuid::new_v4().to_string():"Sam"}}});
        assert!(valid("attribution", &entry));
        entry[&sid]["path"] = json!("input.wav");
        assert!(!valid("attribution", &entry));
    }
}
