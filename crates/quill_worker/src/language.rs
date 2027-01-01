//! The operator chooses exactly one backend. A lease cannot select a URL,
//! add tools, override provider limits or forward a PWQ authorisation header.
use super::{Completion, Job, LIMIT, Result, Worker, endpoint};
use quill_config as env;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Serialize, Deserialize)]
pub(super) struct Usage {
    #[serde(skip_deserializing)]
    model: String,
    #[serde(alias = "prompt_tokens")]
    input_tokens: u64,
    #[serde(alias = "completion_tokens")]
    output_tokens: u64,
}

enum Backend {
    Ollama,
    Chat { bearer: Option<String> },
}

pub(super) struct Language {
    backend: Backend,
    url: Url,
    model: String,
    label: String,
    context: usize,
    output: usize,
}

fn configured(key: &str) -> Result<Option<String>> {
    match env::var(key) {
        Ok(raw) if !raw.trim().is_empty() => Ok(Some(raw.trim().to_owned())),
        Ok(_) | Err(env::VarError::NotPresent) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn limit(key: &str, default: usize) -> Result<usize> {
    Ok(configured(key)?
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(default))
}

// Exclude filesystem paths and provider URLs from worker metadata. An
// operator can supply a public alias even for a privately named model.
fn valid_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b':'))
}

impl Language {
    pub(super) fn load() -> Result<Option<Self>> {
        let provider = configured("PWQ_LLM_PROVIDER")?;
        let (backend, url, model) = match provider.as_deref().unwrap_or("ollama") {
            "ollama" => {
                let Some(model) = configured("PWQ_OLLAMA_MODEL")? else {
                    if provider.is_some() {
                        return Err("Missing Ollama model".into());
                    }
                    return Ok(None);
                };
                (
                    Backend::Ollama,
                    endpoint(
                        &configured("PWQ_OLLAMA_URL")?
                            .unwrap_or_else(|| "http://127.0.0.1:11434/api/generate".to_owned()),
                    )?,
                    model,
                )
            }
            "openai-compatible" => {
                let url = endpoint(&configured("PWQ_OPENAI_URL")?.ok_or("Missing chat URL")?)?;
                let model = configured("PWQ_OPENAI_MODEL")?.ok_or("Missing chat model")?;
                let bearer = configured("PWQ_OPENAI_API_KEY")?;
                (Backend::Chat { bearer }, url, model)
            }
            _ => return Err("Unknown language provider".into()),
        };
        let context = limit("PWQ_LLM_CONTEXT_TOKENS", 32768)?;
        let output = limit("PWQ_LLM_OUTPUT_TOKENS", 4096)?;
        if !(2048..=1048576).contains(&context)
            || !(1..=65536).contains(&output)
            || output + 256 >= context
        {
            return Err("Invalid context or output token limit".into());
        }
        let label = configured("PWQ_LLM_MODEL_LABEL")?.unwrap_or_else(|| {
            if valid_label(&model) {
                model.clone()
            } else {
                provider.unwrap_or_else(|| "ollama".into())
            }
        });
        if !valid_label(&label) {
            return Err("Invalid model label".into());
        }
        Ok(Some(Self {
            label,
            backend,
            url,
            model,
            context,
            output,
        }))
    }

    // Conservative planning bound for byte-level tokenizers with a separate
    // allowance for the operator's chat template. Actual usage comes only from the model.
    pub(super) fn label(&self) -> &str {
        &self.label
    }
    pub(super) fn token_limits(&self) -> (usize, usize) {
        (self.context, self.output)
    }

    pub(super) fn prompt_bytes(&self) -> usize {
        (self.context - self.output - 256).min(131072)
    }

    fn input(&self, prompt: &str) -> Result<Value> {
        if prompt.len() > self.prompt_bytes() || prompt.trim().is_empty() || prompt.contains('\0') {
            return Err("Invalid prompt or prompt exceeds model context".into());
        }
        Ok(match self.backend {
            Backend::Ollama => json!({
                "model":self.model, "prompt":prompt, "stream":false,
                "options":{"num_ctx": self.context,"num_predict":self.output}
            }),
            Backend::Chat { .. } => json!({
                "model":self.model, "messages":[{"role":"user","content":prompt}],
                "max_completion_tokens":self.output, "stream":false
            }),
        })
    }

    fn completion(&self, bytes: &[u8]) -> Result<Completion> {
        let (text, usage) = match self.backend {
            Backend::Ollama => {
                #[derive(Deserialize)]
                struct Generation {
                    response: String,
                    done: Option<bool>,
                    done_reason: Option<String>,
                    prompt_eval_count: Option<u64>,
                    eval_count: Option<u64>,
                }
                let data: Generation = serde_json::from_slice(bytes)?;
                if data.done == Some(false)
                    || data.done_reason.as_deref().is_some_and(|s| s != "stop")
                {
                    return Err("Incomplete model response".into());
                }
                let usage = data.prompt_eval_count.zip(data.eval_count).map(
                    |(input_tokens, output_tokens)| Usage {
                        model: String::new(),
                        input_tokens,
                        output_tokens,
                    },
                );
                (data.response, usage)
            }
            Backend::Chat { .. } => {
                #[derive(Deserialize)]
                struct Reply {
                    choices: [Choice; 1],
                    usage: Option<Usage>,
                }
                #[derive(Deserialize)]
                struct Choice {
                    finish_reason: String,
                    message: Message,
                }
                #[derive(Deserialize)]
                struct Message {
                    content: String,
                    refusal: Option<String>,
                }
                let Reply {
                    choices: [choice],
                    usage,
                } = serde_json::from_slice(bytes)?;
                if choice.finish_reason != "stop" || choice.message.refusal.is_some() {
                    return Err("No completed answer".into());
                }
                (choice.message.content, usage)
            }
        };
        if text.trim().is_empty()
            || text.contains('\0')
            || usage.as_ref().is_some_and(|u| {
                u.output_tokens > self.output as u64
                    || u.input_tokens.saturating_add(u.output_tokens) > self.context as u64
            })
        {
            return Err("Invalid language response".into());
        }
        let mut completion = Completion::new(text, None);
        completion.usage = usage.map(|mut counts| {
            self.label.clone_into(&mut counts.model);
            counts
        });
        Ok(completion)
    }
}

impl Worker {
    pub(super) async fn llm(&self, job: &Job) -> Result<Completion> {
        let language = self.language.as_ref().ok_or("Missing language backend")?;
        let payload = language.input(job.prompt.as_deref().ok_or("Missing prompt")?)?;
        let mut request = self.http.post(language.url.clone()).json(&payload);
        if let Backend::Chat { bearer: Some(key) } = &language.backend {
            request = request.bearer_auth(key);
        }
        let mut reply = request.timeout(Duration::from_secs(1800)).send().await?;
        if !reply.status().is_success() {
            return Err("Model unavailable".into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = reply.chunk().await? {
            if bytes.len() + chunk.len() > LIMIT {
                return Err("Worker result too large".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        language.completion(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn language(backend: Backend) -> Language {
        Language {
            backend,
            url: endpoint("https://model.example.org/").expect("url"),
            model: "test".into(),
            label: "public".into(),
            context: 8192,
            output: 256,
        }
    }

    #[test]
    fn model_labels_exclude_paths_and_urls() {
        assert!(valid_label("archive-qa:v1.0"));
        for unsafe_name in [
            "https://model.example.org/model",
            "/models/secret",
            "..",
            "x\\name",
            "a b",
            "a\n",
        ] {
            assert!(!valid_label(unsafe_name))
        }
    }

    #[test]
    fn local_generation_obeys_budget_and_reports_only_actual_usage() {
        let local = language(Backend::Ollama);
        assert!(local.input(&"a".repeat(local.prompt_bytes())).is_ok());
        assert!(local.input(&"a".repeat(local.prompt_bytes() + 1)).is_err());
        assert_eq!(
            local.input("hello").expect("input")["options"],
            json!({"num_ctx":8192,"num_predict":256})
        );
        assert!(
            local
                .completion(br#"{"response":"partial","done_reason":"length"}"#)
                .is_err()
        );
        assert!(
            local
                .completion(br#"{"response":"partial","done":false}"#)
                .is_err()
        );
        let result=local.completion(br#"{"response":"hey","done":true,"done_reason":"stop","prompt_eval_count":111,"eval_count":10}"#).expect("result");
        assert_eq!(
            serde_json::to_value(result).expect("output"),
            json!({"result":"hey","usage":{"model":"public","input_tokens":111,"output_tokens":10}})
        );
        let absent = local
            .completion(br#"{"response":"hey"}"#)
            .expect("no counts");
        assert_eq!(
            serde_json::to_value(absent).expect("output"),
            json!({"result":"hey"})
        );
    }

    #[test]
    fn single_chat_completion_drops_metadata_and_rejects_incomplete_answers() {
        let chat = language(Backend::Chat {
            bearer: Some("private".into()),
        });
        assert_eq!(
            chat.input("Hello").expect("input"),
            json!({"model":"test","messages":[{"role":"user","content":"Hello"}],"stream":false,"max_completion_tokens":256})
        );
        let mut answer = json!({"choices":[{"message":{"content":"Hey","reasoning":"ignored"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}});
        let read = |value: &Value| chat.completion(value.to_string().as_bytes());
        let output = read(&answer).expect("output");
        assert_eq!(
            serde_json::to_value(output).expect("format"),
            json!({"result":"Hey","usage":{"model":"public","input_tokens":10,"output_tokens":5}})
        );
        for reason in ["length", "content_filter", "tool_calls"] {
            answer["choices"][0]["finish_reason"] = json!(reason);
            assert!(read(&answer).is_err());
        }
        answer["choices"][0]["finish_reason"] = json!("stop");
        answer["usage"]["completion_tokens"] = json!(257);
        assert!(read(&answer).is_err());
    }
}
