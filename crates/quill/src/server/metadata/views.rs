//! A reviewed merge can retain both named views. Unnamed Graph positions
//! share one slot per diagram and still require an explicit version choice.
use super::*;

fn named(value: &Value) -> Option<BTreeMap<Uuid, &Value>> {
    let mut out = BTreeMap::new();
    for row in value["saved"].as_array()? {
        let id = Uuid::parse_str(row["id"].as_str()?).ok()?;
        if out.insert(id, row).is_some() {
            return None;
        }
    }
    Some(out)
}

pub(super) fn combine(mut base: Value, local: &Value, remote: &Value) -> Option<Value> {
    let mut left = local.clone();
    let mut right = remote.clone();
    let original = named(&base)?;
    let a = named(local)?;
    let b = named(remote)?;
    let mut saved = vec![];
    let mut names = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for item in local["saved"]
        .as_array()?
        .iter()
        .chain(remote["saved"].as_array()?)
    {
        let id = Uuid::parse_str(item["id"].as_str()?).ok()?;
        if !seen.insert(id) {
            continue;
        }
        let (old, l, r) = (original.get(&id), a.get(&id), b.get(&id));
        let choices = if l == r || old == r {
            [l, None]
        } else if old == l {
            [r, None]
        } else {
            // Never revive an explicitly deleted view during an edit conflict.
            [Some(l?), Some(r?)]
        };
        for (i, view) in choices.into_iter().enumerate() {
            let Some(view) = view else { continue };
            let mut copy = (**view).clone();
            if i == 1 {
                copy["id"] = json!(Uuid::new_v4());
            }
            let mut title = view["name"].as_str()?.to_owned();
            if !names.insert(title.to_lowercase()) {
                let prefix = title.chars().take(56).collect::<String>();
                title = (2..=514)
                    .map(|n| format!("{} ({n})", prefix.trim_end()))
                    .find(|s| names.insert(s.to_lowercase()))?;
                copy["name"] = json!(title);
            }
            if saved.len() >= 512 {
                return None;
            }
            saved.push(copy);
        }
    }
    for doc in [&mut base, &mut left, &mut right] {
        doc.as_object_mut()?.remove("saved")?;
    }
    let mut combined = merge(&base, &left, &right)?;
    combined["saved"] = Value::Array(saved);
    Some(combined)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_competing_edits_and_block_delete_conflicts() {
        let id = Uuid::new_v4();
        let view = |q| json!({"saved":[{"id":id,"name":"Clues","query":q}]});
        let base = view("old");
        let local = view("west");
        let remote = view("east");
        let result = combine(base.clone(), &local, &remote).expect("merge");
        assert_eq!(result["saved"][0], local["saved"][0]);
        assert_eq!(result["saved"][1]["name"], "Clues (2)");
        assert_ne!(result["saved"][1]["id"], local["saved"][0]["id"]);
        assert_eq!(result["saved"][1]["query"], "east");
        let none = json!({"saved":[]});
        assert!(combine(base.clone(), &none, &remote).is_none());
        assert_eq!(combine(base.clone(), &none, &base), Some(none));
    }
}
