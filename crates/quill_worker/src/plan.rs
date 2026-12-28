//! Only advertise operator-supplied model names. Never take filesystem paths
//! from the queue, including when a server returns an unrecognised label.
use super::*;
use std::ffi::OsString;

const PRESETS: [(&str, &str); 4] = [
    ("small", "PWQ_WHISPER_SMALL_MODEL"),
    ("medium", "PWQ_WHISPER_MEDIUM_MODEL"),
    ("turbo", "PWQ_WHISPER_TURBO_MODEL"),
    ("large", "PWQ_WHISPER_LARGE_MODEL"),
];

fn configured(key: &str) -> Option<OsString> {
    env::var_os(key).filter(|s| !s.is_empty())
}

fn model(kind: &str, preset: Option<&str>) -> Option<OsString> {
    match preset {
        Some(label) => PRESETS
            .iter()
            .find(|(name, _)| *name == label)
            .and_then(|(_, key)| configured(key)),
        None if kind == "rewhisper" => {
            configured("PWQ_REWHISPER_MODEL").or_else(|| configured("PWQ_WHISPER_MODEL"))
        }
        None => configured("PWQ_WHISPER_MODEL"),
    }
}

pub(super) fn diariser() -> Option<std::path::PathBuf> {
    configured("PWQ_DIARISER")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
}

fn compute() -> &'static str {
    if env::var("PWQ_WORKER_GPU").as_deref() == Ok("1") {
        "gpu"
    } else {
        "cpu"
    }
}

pub(super) fn offer(
    mut request: RequestBuilder,
    language: Option<&super::language::Language>,
) -> RequestBuilder {
    let mut names = Vec::new();
    for kind in ["whisper", "rewhisper"] {
        if model(kind, None).is_some() {
            names.push(kind);
        }
    }
    for (name, key) in PRESETS {
        if configured(key).is_some() {
            names.push(name);
        }
    }
    if let Some(language) = language {
        let (context, output) = language.token_limits();
        request = request
            .header("PWQ-Intelligence", "1")
            .header("PWQ-Model-Alias", language.label())
            .header("PWQ-Context-Tokens", context)
            .header("PWQ-Output-Tokens", output)
            .header("PWQ-Prompt-Bytes", language.prompt_bytes());
        names.push("llm");
    }
    if diariser().is_some() {
        names.push("diarisation");
    }
    let req = request.header("PWQ-Compute", compute());
    if names.is_empty() {
        req
    } else {
        req.header("PWQ-Models", names.join(","))
    }
}

impl Job {
    pub(super) fn model(&self) -> Result<OsString> {
        if self
            .compute
            .as_deref()
            .is_some_and(|class| class != compute())
        {
            return Err("Compute class unavailable".into());
        }
        model(&self.kind, self.model.as_deref()).ok_or_else(|| "Missing model".into())
    }

    pub(super) fn window(&self) -> Result<Option<(u32, u32)>> {
        match (self.start_ms, self.end_ms) {
            (None, None) => Ok(None),
            (Some(start), Some(end)) if start < end => Ok(Some((start, end))),
            _ => Err("Invalid time range".into()),
        }
    }
}
