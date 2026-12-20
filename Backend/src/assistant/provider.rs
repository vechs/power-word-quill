use crate::{invalid, StorageResult};
use serde_json::{json, Value};
use std::time::Duration;

fn provider(input: &Value) -> StorageResult<&str> {
    match input["provider"].as_str() {
        Some(p @ ("openai" | "gemini" | "claude")) => Ok(p),
        _ => Err(invalid("Choose an AI provider.")),
    }
}

pub(super) struct Client {
    provider: String,
    model: String,
    key: String,
    agent: ureq::Agent,
}

impl Client {
    pub(super) fn new(input: &Value) -> StorageResult<Self> {
        let provider = provider(input)?;
        let model = input["model"].as_str().unwrap_or_default().trim();
        if model.is_empty() {
            return Err(invalid("Choose a model."));
        }
        let key = input["key"].as_str().unwrap_or_default().trim().to_owned();
        if key.is_empty() || !key.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(invalid("Save a valid API key in Settings."));
        }
        let agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .new_agent();
        Ok(Self {
            agent,
            model: model.into(),
            provider: provider.into(),
            key,
        })
    }

    pub(super) fn complete(&self, system: &str, body: Value) -> StorageResult<String> {
        let url = match self.provider.as_str() {
            "openai" => "https://api.openai.com/v1/responses",
            "gemini" => "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
            "claude" => "https://api.anthropic.com/v1/messages",
            _ => return Err(invalid("Unknown provider.")),
        };
        let request = self
            .agent
            .post(url)
            .header("Content-Type", "application/json");
        let message = json!({"role":"user","content":body.to_string()});
        let (request, payload) = if self.provider == "claude" {
            (
                request
                    .header("x-api-key", self.key.as_str())
                    .header("anthropic-version", "2023-06-01"),
                json!({"model":self.model,"system":system,"max_tokens":8192,"messages":[message]}),
            )
        } else {
            let payload = if self.provider == "openai" {
                json!({"model":self.model, "store":false, "instructions":system, "input":[message]})
            } else {
                json!({"model":self.model,"messages":[{"role":"system","content":system},message]})
            };
            (
                request.header("Authorization", format!("Bearer {}", self.key)),
                payload,
            )
        };
        // Never echo request headers, provider error bodies or user content into diagnostics.
        let mut response =
            request
                .send(payload.to_string().as_bytes())
                .map_err(|error| match error {
                    ureq::Error::StatusCode(code) => invalid(format!(
                        "Provider returned HTTP {code}. Check the model, API key and quota."
                    )),
                    _ => invalid(
                        "Could not reach the AI provider. Check your connection or try again.",
                    ),
                })?;
        let answer: Value = serde_json::from_slice(
            &response
                .body_mut()
                .with_config()
                .limit(2_000_000)
                .read_to_vec()?,
        )?;
        self.text(&answer)
    }

    fn text(&self, answer: &Value) -> StorageResult<String> {
        let text = if self.provider == "openai" {
            // Responses can contain reasoning or tool items before the message.
            answer["output"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|item| item["type"] == "message")
                .flat_map(|item| item["content"].as_array().into_iter().flatten())
                .filter(|block| block["type"] == "output_text")
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else if self.provider == "claude" {
            answer["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            answer["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        };
        if text.trim().is_empty() {
            return Err(invalid("The provider did not return an answer."));
        }
        Ok(text)
    }
}

#[test]
fn extract_only_visible_provider_text() -> StorageResult<()> {
    let presets = super::request(json!({"action":"models"}))?;
    for &(id, _, models) in super::PROVIDERS {
        assert_eq!(presets[id], json!(models));
        let client = Client::new(&json!({"key":"fixture","provider":id,"model":models[0]}))?;
        let answer = match id {
            "openai" => json!({"output":[{"type":"reasoning"},{"type":"message","content":[
                {"type":"refusal"},{"type":"output_text","text":"Answer"}]}]}),
            "claude" => {
                json!({"content":[{"type":"thinking","thinking":"internal"},{"type":"text","text":"Answer"}]})
            }
            "gemini" => json!({"choices":[{"message":{"content":"Answer"}}]}),
            _ => panic!("Add a response fixture for {id}"),
        };
        assert_eq!(client.text(&answer)?, "Answer");
        assert!(client.text(&json!({})).is_err());
    }
    Ok(())
}
