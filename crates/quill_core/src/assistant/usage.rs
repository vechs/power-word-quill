//! In-memory totals from OpenAI Responses. Never retain the response itself.
use crate::{invalid, StorageResult};
use serde_json::{json, Value};

#[derive(Default)]
pub(super) struct ReviewUsage {
    responses: usize,
    reported: usize,
    input: u64,
    cached: u64,
    writes: u64,
    output: u64,
    reasoning: u64,
    incomplete_cache: bool,
    incomplete_reasoning: bool,
}

impl ReviewUsage {
    pub(super) fn record(&mut self, response: &Value) {
        self.responses += 1;
        let usage = &response["usage"];
        let (Some(input), Some(output)) = (
            usage["input_tokens"].as_u64(),
            usage["output_tokens"].as_u64(),
        ) else {
            return;
        };
        let details = &usage["input_tokens_details"];
        let cached = details["cached_tokens"].as_u64().unwrap_or(0);
        let writes = details["cache_write_tokens"].as_u64().unwrap_or(0);
        let reasoning = usage["output_tokens_details"]["reasoning_tokens"]
            .as_u64()
            .unwrap_or(0);
        if cached > input || writes > input - cached || reasoning > output {
            return;
        }
        self.incomplete_cache |= details["cached_tokens"].as_u64().is_none()
            || details["cache_write_tokens"].as_u64().is_none();
        self.incomplete_reasoning |= usage["output_tokens_details"]["reasoning_tokens"]
            .as_u64()
            .is_none();
        self.reported += 1;
        self.input += input;
        self.cached += cached;
        self.writes += writes;
        self.output += output;
        self.reasoning += reasoning;
    }

    pub(super) fn finish(self, result: StorageResult<Value>) -> StorageResult<Value> {
        if self.responses == 0 {
            return result;
        }
        let mut summary = format!(
            "Usage reported for {} of {} responses.",
            self.reported, self.responses
        );
        if self.reported > 0 {
            summary.push_str(&format!(" {} input tokens", self.input));
            if !self.incomplete_cache || self.cached + self.writes > 0 {
                summary.push_str(&format!(
                    " ({} cached, {} cache writes reported)",
                    self.cached, self.writes
                ));
            }
            summary.push_str(&format!(", {} output tokens", self.output));
            if !self.incomplete_reasoning {
                summary.push_str(&format!(" ({} reasoning)", self.reasoning));
            }
            summary.push('.');
        }
        let mut result = result.map_err(|error| invalid(format!("{error}\n{summary}")))?;
        result["answer"] = json!(format!(
            "{}\n{summary}",
            result["answer"].as_str().unwrap_or_default()
        ));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_and_reasoning_are_subsets_of_token_totals() {
        let mut usage = ReviewUsage::default();
        for input in [272_000, 272_001] {
            usage.record(&json!({"usage":{"input_tokens":input,"output_tokens":10000,
                "input_tokens_details":{"cached_tokens":100000,"cache_write_tokens":72000},
                "output_tokens_details":{"reasoning_tokens":8000}}}));
        }
        let result = usage
            .finish(Ok(json!({"answer":"Done."})))
            .expect("usage report");
        let answer = result["answer"].as_str().expect("JSON string");
        assert!(answer.contains("20000 output tokens (16000 reasoning)"));
        assert!(answer.contains("544001 input tokens"));
    }

    #[test]
    fn partial_usage_survives_an_interruption() {
        let mut usage = ReviewUsage::default();
        usage.record(&json!({"usage":{"input_tokens":100,"output_tokens":10}}));
        usage.record(&json!({}));
        let error = usage
            .finish(Err(invalid("Interrupted")))
            .expect_err("interruption")
            .to_string();
        assert!(error.contains("Interrupted") && error.contains("100 input tokens"));
        assert!(error.contains("1 of 2 responses"));
    }
}
