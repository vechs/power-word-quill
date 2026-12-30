//! Private display preferences match one imported edition by its immutable
//! document ID. An archived citation pin is historical evidence, never a preference.
use super::*;
use serde_json::{Value, json};
use std::io::{BufReader, ErrorKind};

const LIMIT: usize = 4096;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    id: Uuid,
    active: bool,
}

#[derive(Deserialize)]
struct EditionHeader {
    successor: Option<Uuid>,
}

// Skip section bodies, source paths and frozen transcript links in the JSON
// reader. Polling preferences does not need to materialise a library.
#[derive(Deserialize)]
struct Header {
    id: Uuid,
    #[serde(default = "enabled")]
    active: bool,
    edition: Option<EditionHeader>,
    vault: Option<serde::de::IgnoredAny>,
}

fn check_ids(ids: impl Iterator<Item = Uuid>) -> StorageResult<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if id.is_nil() || !seen.insert(id) {
            return Err(invalid("Invalid reference identifier."));
        }
    }
    Ok(())
}

impl Library {
    /// Project current imported edition identifiers, order and activity.
    ///
    /// # Errors
    /// Returns an error for an unreadable library or invalid identifiers.
    pub fn preferences(folder: &Path) -> StorageResult<Value> {
        let file = match File::open(folder.join("References.json")) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(json!({"order":[]})),
            Err(error) => return Err(error.into()),
        };
        let headers: Vec<Header> = serde_json::from_reader(BufReader::new(file))?;
        check_ids(headers.iter().map(|header| header.id))?;
        let order: Vec<_> = headers
            .into_iter()
            .filter(|h| {
                h.vault.is_none() && h.edition.as_ref().is_none_or(|e| e.successor.is_none())
            })
            .map(|h| Choice {
                id: h.id,
                active: h.active,
            })
            .collect();
        if order.len() > LIMIT {
            return Err(invalid("Too many reference preferences."));
        }
        Ok(json!({"order":order}))
    }

    /// Retain slots belonging to editions absent from this device. Losing
    /// access to a document must never erase another device's preferences.
    pub fn retain_unmatched_preferences(new: &mut Value, prior: &Value) {
        let (Some(local), Some(old)) = (new["order"].as_array(), prior["order"].as_array()) else {
            return;
        };
        let ids: BTreeSet<_> = local
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        let mut remaining = local.iter();
        let mut order = Vec::new();
        for item in old {
            if item["id"].as_str().is_some_and(|id| ids.contains(id)) {
                if let Some(next) = remaining.next() {
                    order.push(next.clone());
                }
            } else {
                order.push(item.clone());
            }
        }
        order.extend(remaining.cloned());
        new["order"] = Value::Array(order);
    }

    /// Apply reviewed preferences only to matching current editions. Keep
    /// all other documents and historical links in their exact local slots.
    ///
    /// # Errors
    /// Rejects malformed or duplicate choices and reports library I/O errors.
    pub fn apply_preferences(folder: &Path, body: &Value) -> StorageResult<()> {
        let choices: Vec<Choice> = serde_json::from_value(body["order"].clone())?;
        if choices.len() > LIMIT || json!({"order":choices}) != *body {
            return Err(invalid("Invalid reference preferences."));
        }
        check_ids(choices.iter().map(|choice| choice.id))?;
        let _guard = writer()?;
        let mut documents = Self::for_replication(folder)?;
        check_ids(documents.iter().map(|doc| doc.id))?;
        let mut positions: BTreeMap<_, _> = documents
            .iter()
            .enumerate()
            .filter(|(_, doc)| doc.replaceable())
            .map(|(index, doc)| (doc.id, index))
            .collect();
        let mut slots: Vec<_> = choices
            .iter()
            .filter_map(|c| positions.get(&c.id).copied())
            .collect();
        slots.sort_unstable();
        let mut destinations = slots.into_iter();
        let mut changed = false;
        for choice in choices {
            let Some(&source) = positions.get(&choice.id) else {
                continue;
            };
            let target = destinations
                .next()
                .ok_or_else(|| invalid("Missing reference slot."))?;
            changed |= source != target || documents[source].active != choice.active;
            documents[source].active = choice.active;
            positions.insert(documents[target].id, source);
            documents.swap(source, target);
        }
        if changed {
            Self::save(folder, &documents)?;
        }
        Ok(())
    }

    /// Pin a current imported edition ahead of the other imports.
    ///
    /// # Errors
    /// Rejects missing or ambiguous references and reports library I/O errors.
    pub fn pin_first(folder: &Path, id: Uuid) -> StorageResult<Self> {
        let _guard = writer()?;
        let mut documents = Self::for_replication(folder)?;
        check_ids(documents.iter().map(|doc| doc.id))?;
        let mut at = documents
            .iter()
            .position(|doc| doc.id == id && doc.replaceable())
            .ok_or_else(|| invalid("Select a current imported reference."))?;
        for previous in (0..at).rev() {
            if documents[previous].replaceable() {
                documents.swap(previous, at);
                at = previous;
            }
        }
        Self::save(folder, &documents)?;
        Ok(Self::new(documents))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_imports_change_order_and_activity() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("References.json");
        let [a, b, old, vault, local, absent] = std::array::from_fn(|_| Uuid::new_v4());
        let doc = |id| json!({"id":id,"title":"Private title","active":true,"sections":[]});
        let mut docs = json!([doc(a), doc(old), doc(vault), doc(local), doc(b)]);
        docs[1]["active"] = json!(false);
        docs[1]["edition"] = json!({"number":1,"successor":b,"pinned":{}});
        docs[2]["vault"] = json!({"key":"Private location","stamp":"secret"});
        docs[4]["edition"] = json!({"number":2,"successor":null,"pinned":{}});
        archive::write_json(&file, &docs)?;
        let item = |id, active| json!({"id":id,"active":active});
        assert_eq!(
            Library::preferences(dir.path())?,
            json!({"order":[item(a,true),item(local,true),item(b,true)]})
        );
        let remote = json!({"order":[item(b,false),item(vault,false),item(old,true),item(absent,true),item(a,true)]});
        Library::apply_preferences(dir.path(), &remote)?;
        let result = archive::read_json(&file)?;
        assert_eq!(result[0]["id"], json!(b));
        assert_eq!(result[0]["active"], false);
        assert_eq!(result[4]["id"], json!(a));
        for i in 1..=3usize {
            assert_eq!(result[i], docs[i]);
        }
        let mut merged = Library::preferences(dir.path())?;
        Library::retain_unmatched_preferences(&mut merged, &remote);
        assert_eq!(
            merged,
            json!({"order":[item(b,false),item(vault,false),item(old,true),item(absent,true),item(local,true),item(a,true)]})
        );
        let mut empty = json!({"order":[]});
        Library::retain_unmatched_preferences(&mut empty, &remote);
        assert_eq!(empty, remote);
        assert!(Library::pin_first(dir.path(), old).is_err());
        assert!(Library::pin_first(dir.path(), vault).is_err());
        let pinned = Library::pin_first(dir.path(), a)?;
        assert_eq!(
            pinned.documents.iter().map(|d| d.id).collect::<Vec<_>>(),
            [a, old, vault, b, local]
        );
        Ok(())
    }

    #[test]
    fn invalid_orders_never_rewrite_the_library() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let id = Uuid::new_v4();
        let choice = json!({"id":id,"active":true});
        for order in [
            json!([choice, choice]),
            json!([{"id":Uuid::nil(),"active":true}]),
            json!([{"id":id,"active":true,"title":"Unknown"}]),
            json!([{"id":id.simple().to_string(),"active":true}]),
            json!([{"id":id,"active":"true"}]),
        ] {
            assert!(Library::apply_preferences(dir.path(), &json!({"order":order})).is_err());
        }
        assert!(!dir.path().join("References.json").exists());
        Ok(())
    }
}
