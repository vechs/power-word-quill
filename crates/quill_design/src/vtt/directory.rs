//! Traverse only the current authorised directory. Replacing the directory
//! invalidates every returned position. No caller should resolve by name.
use serde_json::Value;

/// Match all query words against visible labels. Callers normalise the
/// query once before filtering a batch, keeping UUIDs and bodies out of search.
#[must_use]
pub fn matches_labels(row: &Value, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let labels = ["kind", "parent", "category", "name"]
        .map(|field| row[field].as_str().unwrap_or_default().to_lowercase());
    query
        .split_whitespace()
        .all(|term| labels.iter().any(|label| label.contains(term)))
}

/// An actor's visible inventory or an embedded item's visible carrier.
#[derive(Debug, PartialEq, Eq)]
pub struct Inventory {
    /// Group heading.
    pub heading: &'static str,
    /// Directory positions on the current inventory page.
    pub rows: Vec<usize>,
    /// One-based current page.
    pub number: usize,
    /// Number of inventory pages.
    pub count: usize,
}

fn owner(row: &Value) -> Option<&str> {
    if row["kind"] != "item" {
        return None;
    }
    let (actor, item) = row["uuid"].as_str()?.split_once(".Item.")?;
    let id = actor.strip_prefix("Actor.")?;
    (!id.is_empty() && !id.contains('.') && !item.is_empty() && !item.contains('.'))
        .then_some(actor)
}

/// Collect one page of authorised links. The host must fetch the selected
/// document afresh and discard positions after a directory change.
#[must_use]
pub fn inventory(directory: &[Value], doc: &Value, page: usize) -> Option<Inventory> {
    const PER_PAGE: usize = 12;
    let mut rows = Vec::with_capacity(PER_PAGE);
    let mut found = 0;
    let heading = if doc["kind"] == "actor" {
        let id = doc["uuid"].as_str()?;
        for (i, row) in directory.iter().enumerate() {
            if owner(row) == Some(id) {
                if found / PER_PAGE == page {
                    rows.push(i);
                }
                found += 1;
            }
        }
        "Inventory"
    } else {
        let id = owner(doc)?;
        rows.push(
            directory
                .iter()
                .position(|row| row["kind"] == "actor" && row["uuid"] == id)?,
        );
        found = 1;
        "Carried by"
    };
    if rows.is_empty() || page >= found.div_ceil(PER_PAGE) {
        return None;
    }
    Some(Inventory {
        heading,
        rows,
        number: page + 1,
        count: found.div_ceil(PER_PAGE),
    })
}

/// World links and backlinks intersected with this live directory batch.
/// Never resolve by title, emit a hidden target or read links from a page body.
#[must_use]
pub fn related(directory: &[Value], selected: usize, page: usize) -> Option<Inventory> {
    let current = directory.get(selected)?;
    let id = current["uuid"].as_str().filter(|id| !id.is_empty())?;
    fn links(v: &Value) -> impl Iterator<Item = &str> {
        v["links"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }
    let outgoing = links(current).collect::<std::collections::HashSet<_>>();
    let mut rows = Vec::new();
    let mut found = 0;
    const PER_PAGE: usize = 12;
    for (index, entry) in directory.iter().enumerate() {
        let Some(other) = entry["uuid"].as_str() else {
            continue;
        };
        if other != id
            && !other.is_empty()
            && (outgoing.contains(other) || links(entry).any(|target| target == id))
        {
            if found / PER_PAGE == page {
                rows.push(index);
            }
            found += 1;
        }
    }
    (!rows.is_empty()).then(|| Inventory {
        heading: "Related documents",
        rows,
        number: page + 1,
        count: found.div_ceil(PER_PAGE),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scene_links_and_backlinks_follow_current_directory_only() {
        let entries = [
            json!({"kind":"scene","uuid":"Scene.A","links":["Scene.A","Page.B","Page.Missing"]}),
            json!({"kind":"journal","uuid":"Page.B","name":"Harbour","links":["Scene.A"]}),
            json!({"kind":"journal","uuid":"Page.C","name":"Harbour"}),
            json!({"kind":"item","uuid":"Item.D","links":["Scene.A"]}),
        ];
        assert_eq!(related(&entries, 0, 0).expect("related").rows, [1, 3]);
        assert_eq!(related(&entries, 3, 0).expect("reverse").rows, [0]);
        assert!(related(&entries, 2, 0).is_none());
        assert!(related(&entries[..1], 0, 0).is_none());
        assert!(related(&entries, 0, 1).is_none());
    }

    #[test]
    fn visible_inventory_uses_exact_owner_and_never_truncates_the_last_page() {
        let actor = json!({"kind":"actor","uuid":"Actor.a","name":"Mira"});
        let mut docs = vec![
            actor.clone(),
            json!({"kind":"actor","uuid":"Actor.b","name":"Mira"}),
            json!({"kind":"item","uuid":"Actor.b.Item.x","parent":"Mira","name":"Tide key"}),
        ];
        docs.extend((0..101).map(|i|json!({"kind":"item","uuid":format!("Actor.a.Item.{i}"),"name":"Tide key","parent":"Mira"})));
        let tail = inventory(&docs, &actor, 8).expect("Last inventory page");
        assert_eq!(tail.rows, [99, 100, 101, 102, 103]);
        assert_eq!(tail.count, 9);
        assert!(inventory(&docs, &actor, 9).is_none());
        assert_eq!(inventory(&docs, &docs[2], 0).expect("carrier").rows, [1]);
        assert!(inventory(&docs[2..], &docs[2], 0).is_none());
        assert!(matches_labels(&docs[2], "item mira tide"));
        assert!(!matches_labels(&docs[2], "actor.b"));
    }
}
