//! The disposable tour implements the same intents without contacting a server.
//! Stage mutations until the host acknowledges durable tab storage.
use super::*;

#[derive(Default)]
pub(super) struct Tour {
    pub data: Value,
    pub slot: i64,
    pub clock: String,
    pub pending: Option<(Value, String, Value)>,
}
pub const SAMPLE: &str = include_str!("../../quill_server/web/demo/lantern-coast.json");
fn rejected() -> String {
    "This action is unavailable in the demo.".into()
}
fn conflict() -> String {
    "This entry changed. Reopen it before saving.".into()
}
fn discussion(
    d: &mut Value,
    action: &str,
    body: &Value,
    after: u64,
    now: &str,
) -> Result<Value, String> {
    if d.is_null() {
        *d = json!({"comments":[],"reactions":[],"total":0});
    }
    match action {
        "" => {
            let mut result = d.clone();
            let comments = arr(d, "comments");
            let start = usize::try_from(after)
                .unwrap_or(usize::MAX)
                .min(comments.len());
            result["comments"] = json!(comments[start..].iter().take(50).collect::<Vec<_>>());
            result["more"] = json!(comments.len() - start > 50);
            return Ok(result);
        }
        "preferences" => d["following"] = body["following"].clone(),
        "reactions" => {
            let target = if body["comment_id"].is_string() {
                d["comments"]
                    .as_array_mut()
                    .and_then(|a| a.iter_mut().find(|c| c["id"] == body["comment_id"]))
                    .ok_or_else(rejected)?
            } else {
                d
            };
            let mut list = arr(target, "reactions").to_vec();
            let active = body["active"] == true;
            if let Some(entry) = list.iter_mut().find(|r| r["emoji"] == body["emoji"]) {
                if active != (entry["mine"] == true) {
                    entry["mine"] = json!(active);
                    entry["count"] = json!(
                        entry["count"].as_i64().unwrap_or_default() + if active { 1 } else { -1 }
                    );
                }
            } else if active {
                list.push(json!({"emoji":body["emoji"],"mine":true,"count":1}));
            }
            list.retain(|r| r["count"].as_i64().unwrap_or_default() > 0);
            target["reactions"] = Value::Array(list);
        }
        route if route.starts_with("comments/") => {
            let parent = arr(d, "comments")
                .iter()
                .find(|c| c["id"] == body["reply_to"])
                .map(|c| c["seq"].clone());
            let seq = d["total"].as_u64().unwrap_or(0) + 1;
            let list = d["comments"].as_array_mut().ok_or_else(rejected)?;
            let id = &route[9..];
            if !list.iter().any(|c| c["id"] == id) {
                list.push(json!({"id":id,"author":"demo","text":body["text"],"created_at":now,"seq":seq,"reply_to_seq":parent}));
                d["total"] = json!(seq);
            }
        }
        _ => return Err(rejected()),
    }
    Ok(Value::Null)
}
fn update_item(
    data: &mut Value,
    id: &str,
    action: &str,
    method: &str,
    body: &Value,
) -> Result<Value, String> {
    let mut items = arr(data, "items").to_vec();
    let index = items.iter().position(|i| i["id"] == id);
    let old = index.map(|i| &items[i]).unwrap_or(&Value::Null);
    if method == "GET" {
        return match action {
            "image" => Ok(old.get("png").unwrap_or_else(|| &old["cover"]).clone()),
            path if path.starts_with("images/") => arr(old, "images")
                .iter()
                .find(|i| i["id"] == path[7..])
                .map(|i| i["png"].clone())
                .ok_or_else(rejected),
            _ => Err(rejected()),
        };
    }
    if method == "DELETE" {
        items.remove(index.ok_or_else(conflict)?);
        for item in &mut items {
            if let Some(links) = item["related"].as_array_mut() {
                links.retain(|link| link != id);
            }
        }
        if let Some(threads) = data["discussions"].as_object_mut() {
            threads.remove(id);
        }
    } else {
        let version = old["version"].as_u64().unwrap_or(0);
        if body["base"].as_u64().unwrap_or(0) != version {
            return Err(conflict());
        }
        let mut item = old.clone();
        if action == "unshare" {
            if let Some(threads) = data["discussions"].as_object_mut() {
                threads.remove(id);
            }
            item["visibility"] = json!("private");
            item["recipients"] = json!([]);
        } else if let Some(key) = action.strip_prefix("secrets/") {
            let secret = item["secrets"]
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|i| i["id"] == key))
                .ok_or_else(rejected)?;
            secret["revealed"] = body["revealed"].clone();
        } else if matches!(action, "" | "illustrated") {
            if (old["visibility"] != body["visibility"] || old["recipients"] != body["recipients"])
                && let Some(threads) = data["discussions"].as_object_mut()
            {
                threads.remove(id);
            }
            if item.is_null() {
                item = json!({"related":[]});
            }
            for (key, v) in body.as_object().ok_or_else(rejected)? {
                item[key] = v.clone();
            }
            item["id"] = json!(id);
            item["author"] = json!("demo");
            if body.get("png").is_some() {
                item["cover"] = Value::Null;
            }
            item["has_image"] = json!(!s(&item, "png").is_empty() || item["cover"].is_string());
            if let Some(images) = item["images"].as_array_mut() {
                for image in images {
                    if image["png"].is_null()
                        && let Some(prev) =
                            arr(old, "images").iter().find(|i| i["id"] == image["id"])
                    {
                        image["png"] = prev["png"].clone();
                    }
                }
            }
            if let Some(secrets) = item["secrets"].as_array_mut() {
                for secret in secrets {
                    secret["revealed"] =
                        json!(arr(old, "secrets").iter().any(|i| i["id"] == secret["id"]
                            && i["text"] == secret["text"]
                            && i["revealed"] == true));
                }
            }
            item["time"] = arr(data, "lines")
                .iter()
                .find(|l| l["id"] == item["line"])
                .map_or(Value::Null, |l| l["time"].clone());
        } else {
            return Err(rejected());
        }
        item["version"] = json!(version + 1);
        if let Some(i) = index {
            items[i] = item;
        } else {
            items.insert(0, item);
        }
    }
    data["items"] = Value::Array(items);
    Ok(Value::Null)
}
pub(super) fn route(
    data: &mut Value,
    method: &str,
    path: &str,
    body: &Value,
    now: &str,
) -> Result<Value, String> {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    if path == "/account/settings" {
        if method != "GET" {
            if body["base"] != data["profile"]["version"] {
                return Err("Reopen account settings to review the latest changes.".into());
            }
            let saved = data["profile"]["preferences"].take();
            data["profile"] = body.clone();
            if body["preferences"].is_null() {
                data["profile"]["preferences"] = saved;
            }
            data["profile"]["username"] = json!("demo");
            data["profile"]["version"] = json!(body["base"].as_u64().unwrap_or_default() + 1);
        }
        return Ok(data["profile"].clone());
    }
    let route = path
        .strip_prefix("/workspaces/sample/")
        .ok_or_else(rejected)?;
    if route == "members" {
        let mut members = vec![json!({"user_id":"demo","name":"Demo"})];
        let mut authors = vec![];
        for thread in data["discussions"]
            .as_object()
            .into_iter()
            .flat_map(|a| a.values())
        {
            for c in arr(thread, "comments") {
                let a = s(c, "author");
                if !authors.contains(&a) {
                    authors.push(a);
                }
            }
        }
        for l in arr(data, "lines") {
            let name = s(l, "speaker");
            if !members.iter().any(|m| m["name"] == name) {
                members.push(json!({"name":name,"user_id":authors.get(members.len()-1).copied().unwrap_or(name)}));
            }
        }
        return Ok(Value::Array(members));
    }
    if let Some(rest) = route.strip_prefix("sessions/coast/") {
        if rest == s(data, "id") && method == "GET" {
            return Ok(data.clone());
        }
        if rest != format!("{}/edit", s(data, "id")) || method != "POST" {
            return Err(rejected());
        }
        if body["base"] != data["version"] {
            return Err(conflict());
        }
        for change in arr(body, "changes") {
            let line = data["lines"]
                .as_array_mut()
                .and_then(|a| {
                    a.iter_mut()
                        .find(|l| l["id"] == change["id"] && l["source"] != "Foundry")
                })
                .ok_or_else(rejected)?;
            for key in ["speaker", "actor", "tag", "text", "notes"] {
                if let Some(v) = change.get(key) {
                    line[key] = v.clone();
                }
            }
        }
        data["version"] = json!(data["version"].as_u64().unwrap_or(0) + 1);
        return Ok(Value::Null);
    }
    let path = route
        .strip_prefix("campaigns/coast/")
        .ok_or_else(rejected)?;
    if path == "emojis" {
        return Ok(json!(arr(data, "emojis")));
    }
    if let Some(name) = path.strip_prefix("emojis/") {
        let mut emojis = arr(data, "emojis").to_vec();
        if method == "PUT" {
            if emojis.len() >= 32 || emojis.iter().any(|v| v["name"] == name) {
                return Err("Name already used or emoji limit reached.".into());
            }
            emojis.push(json!({"name":name,"png":body["png"]}));
        } else if method == "DELETE" {
            emojis.retain(|e| e["name"] != name);
            let emoji = format!(":{name}:");
            for thread in data["discussions"]
                .as_object_mut()
                .into_iter()
                .flat_map(|a| a.values_mut())
            {
                let remove = |v: &mut Value| {
                    if let Some(list) = v["reactions"].as_array_mut() {
                        list.retain(|e| e["emoji"] != emoji);
                    }
                };
                remove(thread);
                if let Some(list) = thread["comments"].as_array_mut() {
                    list.iter_mut().for_each(remove);
                }
            }
        } else {
            return Err(rejected());
        }
        data["emojis"] = Value::Array(emojis);
        return Ok(Value::Null);
    }
    if path == "materials" && method == "GET" {
        return Ok(data["items"].clone());
    }
    let rest = path.strip_prefix("materials/").ok_or_else(rejected)?;
    let (id, action) = rest.split_once('/').unwrap_or((rest, ""));
    if let Some(thread) = action.strip_prefix("discussion") {
        let after = query
            .split('&')
            .find_map(|q| q.strip_prefix("after=")?.parse().ok())
            .unwrap_or(0);
        return discussion(
            &mut data["discussions"][id],
            thread.trim_start_matches('/'),
            body,
            after,
            now,
        );
    }
    update_item(data, id, action, method, body)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_is_scoped_to_its_fixture_and_checks_versions() {
        let mut data: Value = serde_json::from_str(SAMPLE).expect("fixture");
        let path = format!("/workspaces/sample/sessions/coast/{}/edit", s(&data, "id"));
        let patch = json!({"base":data["version"],"changes":[{"id":data["lines"][0]["id"],"text":"Synthetic"}]});
        assert!(route(&mut data, "POST", "/login", &patch, "").is_err());
        route(&mut data, "POST", &path, &patch, "").expect("editable");
        assert_eq!(data["lines"][0]["text"], "Synthetic");
        assert!(route(&mut data, "POST", &path, &patch, "").is_err());
    }
    #[test]
    fn reactions_are_idempotent_and_can_be_removed() {
        let mut d = Value::Null;
        for active in [true, true, false] {
            discussion(
                &mut d,
                "reactions",
                &json!({"emoji":"🌊","active":active}),
                0,
                "",
            )
            .expect("reaction");
            assert_eq!(arr(&d, "reactions").len(), usize::from(active));
        }
    }
}
