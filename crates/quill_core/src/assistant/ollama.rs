//! Native Ollama adapter. A desktop's selected model must already be
//! installed locally. Never send secrets, follow redirects or use proxies.
use crate::{invalid, StorageResult};
use serde_json::{json, Value};
use std::{sync::Mutex, time::Duration};

static BUSY: Mutex<()> = Mutex::new(());

pub(super) fn check_name(model: &str) -> StorageResult<()> {
    if model.is_empty()
        || model.len() > 160
        || model.to_ascii_lowercase().contains("cloud")
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_./:".contains(&c))
        || model.contains("..")
        || model.contains("//")
    {
        return Err(invalid(
            "Choose an installed local Ollama model, such as qwen3:1.7b.",
        ));
    }
    Ok(())
}

fn installed(info: &Value) -> bool {
    info["details"]["format"] == "gguf"
        && info["remote_model"].is_null()
        && info["remote_host"].is_null()
}

pub(super) fn payload(model: &str, system: &str, body: &Value, json_mode: bool) -> Value {
    let mut payload = json!({
        "model":model, "stream":false, "think":false, "keep_alive":0,
        "options":{"num_ctx":4096,"num_thread":2,"num_predict":768,"temperature":0.1},
        "messages":[{"role":"system","content":system},{"role":"user","content":body.to_string()}]
    });
    if json_mode {
        payload["format"] = json!("json");
    }
    payload
}

pub(super) fn send(payload: &Value) -> StorageResult<Value> {
    let _busy = BUSY.try_lock().map_err(|_| {
        invalid("Ollama is already in use. Wait for the current request to finish.")
    })?;
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .new_agent();
    let post = |url: &str, data: &Value| -> StorageResult<Value> {
        let mut response = agent
            .post(url)
            .header("Content-Type", "application/json")
            .send(data.to_string().as_bytes())
            .map_err(|error| match error {
                ureq::Error::StatusCode(404) => {
                    invalid("Install the selected model in Ollama first.")
                }
                ureq::Error::StatusCode(_) => {
                    invalid("Ollama rejected the request. Check the model and its tool support.")
                }
                _ => {
                    invalid("Could not reach local Ollama. Check that it is running on port 11434.")
                }
            })?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(2_000_000)
            .read_to_vec()?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    checked_chat(payload, post)
}

fn checked_chat(
    payload: &Value,
    mut post: impl FnMut(&str, &Value) -> StorageResult<Value>,
) -> StorageResult<Value> {
    let model = payload["model"].as_str().unwrap_or_default();
    check_name(model)?;
    if payload.to_string().len() > 11_000 {
        return Err(invalid("This request exceeds the local model context. Try a narrower question or fewer tool calls."));
    }
    // Ollama also offers remote inference through the local API. Verify the
    // model metadata without sending any dialogue first, including for aliases.
    let metadata = post("http://127.0.0.1:11434/api/show", &json!({"model": model}))?;
    if !installed(&metadata) {
        return Err(invalid(
            "Choose a local GGUF model in Ollama. Remote models are disabled.",
        ));
    }
    let response = post("http://127.0.0.1:11434/api/chat", payload)?;
    if response["done"] != true || response["done_reason"] == "length" {
        return Err(invalid(
            "Ollama did not finish the response. Try a narrower request.",
        ));
    }
    Ok(response)
}

pub(crate) fn generate(model: &str, system: &str, evidence: &Value) -> StorageResult<String> {
    let response = send(&payload(model, system, evidence, true))?;
    Ok(response["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

// Bound optional context only. Never shorten a review target or the user's
// actual instructions, and never mark an oversized request as reviewed.
pub(super) fn compact(body: &mut Value) {
    let campaign = &body["campaign"];
    body["campaign"] = json!({
        "name":campaign["name"], "speakers":campaign["party"]["channelMembers"],
        "defaults":campaign["party"]["defaultActors"], "current":campaign["cast"]["current"],
        "timeUnit":campaign["timeUnit"]
    });
    limit_references(&mut body["references"]);
    if let Some(other) = body["otherSessionExcerpts"].as_array_mut() {
        other.truncate(4);
    }
    // Leave enough space for tools and the model response on local Ask.
    let limit = if body["entries"].is_array() {
        5000
    } else {
        3400
    };
    let mut length = body.to_string().len();
    for key in [
        "otherSessionExcerpts",
        "foundryEvents",
        "preceding",
        "following",
        "references",
        "selectedExcerpts",
    ] {
        let Some(array) = body.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        while length > limit {
            let Some(value) = array.pop() else { break };
            length = length.saturating_sub(value.to_string().len());
        }
    }
}

pub(super) fn limit_references(value: &mut Value) {
    if let Some(parts) = value.as_array_mut() {
        parts.truncate(2);
        for part in parts {
            if let Some(text) = part["text"].as_str() {
                part["text"] = json!(&text[..text.floor_char_boundary(text.len().min(620))]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_local_weights_before_sending_dialogue() -> StorageResult<()> {
        let request = payload("qwen3:1.7b", "system", &json!("private"), false);
        let mut calls = 0;
        let mut post = |url: &str, body: &Value| {
            calls += 1;
            assert_eq!(url, "http://127.0.0.1:11434/api/show");
            assert_eq!(*body, json!({"model":"qwen3:1.7b"}));
            Ok(json!({"details":{"format":"gguf"},"remote_host":"example.org"}))
        };
        assert!(checked_chat(&request, &mut post).is_err());
        assert_eq!(calls, 1);
        let answer = checked_chat(&request, |url, body| match url {
            "http://127.0.0.1:11434/api/show" => Ok(json!({"details":{"format":"gguf"}})),
            "http://127.0.0.1:11434/api/chat" => {
                assert!(body.to_string().contains("private"));
                Ok(json!({"done":true,"message":{"content":"Here"}}))
            }
            _ => panic!("Unexpected destination"),
        })?;
        assert_eq!(answer["message"]["content"], "Here");
        Ok(())
    }

    #[test]
    fn rejects_cloud_and_limits_resources() {
        for name in [
            "qwen3:cloud",
            "qwen:4b-CLOUD",
            "foo@cloud",
            "https://example.org",
            "",
        ] {
            assert!(check_name(name).is_err());
        }
        let mut details = json!({"details":{"format":"gguf"}});
        assert!(installed(&details));
        details["remote_model"] = json!("aliased");
        assert!(!installed(&details));
        let data = payload("qwen3:1.7b", "question", &json!({}), true);
        assert_eq!(data["think"], false);
        assert_eq!(data["keep_alive"], 0);
        assert_eq!(data["options"]["num_ctx"], 4096);
        assert_eq!(data["options"]["num_thread"], 2);
    }
}
