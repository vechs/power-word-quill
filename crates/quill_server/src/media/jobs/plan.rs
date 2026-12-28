//! A worker advertises model names and compute class. Its registration still
//! limits which kinds of jobs it may claim. No paths or hardware IDs cross.
use super::*;

const MODELS: [&str; 4] = ["small", "medium", "turbo", "large"];

impl Job {
    pub(super) fn valid_options(&self) -> bool {
        self.model.as_deref().is_none_or(|m| MODELS.contains(&m))
            && matches!(self.compute.as_deref(), None | Some("cpu" | "gpu"))
            && match (self.start_ms, self.end_ms) {
                (None, None) => true,
                (Some(start), Some(end)) => start < end,
                _ => false,
            }
            && (self.kind != "llm"
                || self.model.is_none()
                    && self.compute.is_none()
                    && self.start_ms.is_none()
                    && !self.diarise)
            && self
                .not_before_ms
                .is_none_or(|ms| (0..=253402300799999).contains(&ms))
    }
}

pub(super) struct Offer<'a> {
    pub(super) compute: Option<&'a str>,
    pub(super) models: Vec<&'a str>,
}

impl<'a> Offer<'a> {
    pub(super) fn parse(headers: &'a HeaderMap) -> ApiResult<Self> {
        let compute = match headers.get("PWQ-Compute") {
            Some(value) => Some(value.to_str().map_err(|_| bad())?),
            None => None,
        };
        if !matches!(compute, None | Some("cpu" | "gpu")) {
            return Err(bad());
        }
        let models: Vec<_> = match headers.get("PWQ-Models") {
            None => vec![],
            Some(value) => value.to_str().map_err(|_| bad())?.split(',').collect(),
        };
        if models.len() > 8
            || models.iter().any(|m| {
                !MODELS.contains(m)
                    && !matches!(*m, "whisper" | "rewhisper" | "llm" | "diarisation")
            })
        {
            return Err(bad());
        }
        Ok(Self { compute, models })
    }
}
