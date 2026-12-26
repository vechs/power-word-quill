//! Explicit per-revision disclosure. Never serialize the private document itself.
use super::*;
use serde::Deserialize;
use std::io;

#[derive(Deserialize, Default)]
struct Notebook {
    #[serde(default)]
    items: Vec<Entry>,
    #[serde(default)]
    tool_access: BTreeMap<Uuid, Grants>,
}

#[derive(Deserialize)]
struct Grants {
    assistant: Option<String>,
    mcp: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    id: Uuid,
    title: String,
    text: String,
    kind: String,
    category: Option<String>,
    status: Option<String>,
    author: Option<Uuid>,
    visibility: String,
}

pub(super) fn search(registry: &Registry<'_>, args: &Value) -> StorageResult<Value> {
    let query = args["query"]
        .as_str()
        .filter(|s| s.len() <= 1024)
        .ok_or_else(|| invalid("Provide a search string."))?
        .trim()
        .to_lowercase();
    let offset =
        serde_json::from_value::<Option<usize>>(args["offset"].clone())?.unwrap_or_default();
    let file = match std::fs::File::open(registry.folder.join("Notebook.json")) {
        Ok(f) => Some(f),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let data: Notebook = file
        .map(|f| serde_json::from_reader(io::BufReader::new(f)))
        .transpose()?
        .unwrap_or_default();
    let limit = if registry.local { 3 } else { 15 };
    let mut entries = Vec::new();
    let mut remaining = offset;
    for item in data.items {
        if item.author.is_some() || item.visibility != "private" {
            continue;
        }
        let Some(grants) = data.tool_access.get(&item.id) else {
            continue;
        };
        let grant = if registry.external {
            &grants.mcp
        } else {
            &grants.assistant
        };
        let Some(grant) = grant else { continue };
        let (category, status) = match item.kind.as_str() {
            "knowledge" => (
                item.category.as_deref().unwrap_or("Lore"),
                item.status.as_deref().unwrap_or("unverified"),
            ),
            "note" | "handout" => ("", ""),
            _ => continue,
        };
        if *grant
            != crate::assistant::material_revision(
                item.id,
                &item.kind,
                &item.title,
                &item.text,
                category,
                status,
            )
        {
            continue;
        }
        if ![&item.title[..], &item.text, category, status]
            .iter()
            .any(|s| s.to_lowercase().contains(&query))
        {
            continue;
        }
        if remaining > 0 {
            remaining -= 1;
            continue;
        }
        if entries.len() == limit {
            return Ok(json!({"entries":entries,"nextOffset":offset+limit}));
        }
        let mut excerpt = &item.text[..];
        let cap = if registry.local { 800 } else { 4000 };
        if excerpt.len() > cap {
            let idx = excerpt
                .to_lowercase()
                .find(&query)
                .unwrap_or(0)
                .min(excerpt.len());
            let start = excerpt.floor_char_boundary(idx.saturating_sub(cap / 4));
            excerpt =
                &excerpt[start..excerpt.floor_char_boundary((start + cap).min(excerpt.len()))];
        }
        entries.push(json!({"id":item.id,"kind":item.kind,"title":item.title,"category":category,"status":status,
            "excerpt":excerpt,"truncated":excerpt.len()!=item.text.len()}));
    }
    Ok(json!({"entries":entries,"nextOffset":null}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disclosures_are_opt_in_per_revision_and_client() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("Notebook.json");
        let id = Uuid::new_v4();
        let grant = crate::assistant::material_revision(
            id,
            "knowledge",
            "Dawn",
            "Visible",
            "Event",
            "theory",
        );
        let mut book = json!({"items":[{"id":id,"kind":"knowledge","title":"Dawn","text":"Visible","category":"Event","status":"theory","visibility":"private","secrets":[{"text":"REDACTED"}],"tags":["REDACTED"],"png":"REDACTED"}],"drafts":[{"text":"REDACTED"}],"discussions":{"other":"REDACTED"}});
        let input = json!({"query":"dawn"});
        let ask = Registry::assistant(tmp.path(), &json!({}))?;
        let ext = Registry::campaign(tmp.path());
        let search = |r: &Registry<'_>| r.call("search_materials", &input);
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ask)?["entries"], json!([]));
        book["tool_access"] = json!({id.to_string():{"assistant":grant}});
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ext)?["entries"], json!([]));
        let result = search(&ask)?;
        assert_eq!(result["entries"][0]["excerpt"], "Visible");
        assert!(!result.to_string().contains("REDACTED"));
        let limited = Registry::assistant(tmp.path(), &json!({"session":Uuid::new_v4()}))?;
        assert!(search(&limited).is_err());
        assert!(!limited
            .definitions()
            .iter()
            .any(|d| d["name"] == "search_materials"));
        book["tool_access"] = json!({id.to_string():{"mcp":grant}});
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ask)?["entries"], json!([]));
        assert_eq!(search(&ext)?["entries"][0]["status"], "theory");
        book["items"][0]["text"] = json!("Changed");
        archive::write_json(&path, &book)?;
        assert_eq!(search(&ext)?["entries"], json!([]));
        Ok(())
    }
}
