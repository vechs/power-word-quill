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
    sol_cost: f64,
    nonstandard: bool,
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
        let Some(regular) = input
            .checked_sub(cached)
            .and_then(|n| n.checked_sub(writes))
        else {
            return;
        };
        if reasoning > output {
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
        self.nonstandard |= !matches!(
            response["service_tier"].as_str(),
            None | Some("default" | "standard" | "auto")
        );

        // Standard USD per million tokens, default 30-minute cache. Apply the
        // long-context threshold per request. Reasoning is included in output.
        // https://developers.openai.com/api/docs/models/gpt-6.2-sol
        let long = input > 272_000;
        let prompt = regular as f64 * 2.0 + cached as f64 * 0.10 + writes as f64 * 2.50;
        let completion = output as f64 * if long { 15.0 } else { 10.0 };
        self.sol_cost += (prompt * if long { 2.0 } else { 1.0 } + completion) / 1_000_000.0;
    }

    pub(super) fn standard(&self) -> Option<(u64, u64, f64)> {
        (self.reported == self.responses && !self.nonstandard).then_some((
            self.input,
            self.output,
            self.sol_cost,
        ))
    }

    pub(super) fn finish(self, model: &str, result: StorageResult<Value>) -> StorageResult<Value> {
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
        if model == "gpt-6.2-sol" && self.reported == self.responses && !self.nonstandard {
            summary.push_str(&format!(
                " Estimated Standard cost for these responses is US${:.4}.",
                self.sol_cost
            ));
            if self.incomplete_cache {
                summary.push_str(" Unclassified input is priced at the regular rate.");
            }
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
    fn cache_and_reasoning_are_subsets_and_tiers_apply_per_request() {
        let mut usage = ReviewUsage::default();
        for input in [272_000, 272_001] {
            usage.record(&json!({"usage":{"input_tokens":input,"output_tokens":10000,
                "input_tokens_details":{"cached_tokens":100000,"cache_write_tokens":72000},
                "output_tokens_details":{"reasoning_tokens":8000}}}));
        }
        // $0.39 + $0.10 and $0.780004 + $0.15.
        assert!((usage.sol_cost - 1.420004).abs() < 1e-9);
        let result = usage
            .finish("gpt-6.2-sol", Ok(json!({"answer":"Done."})))
            .expect("usage report");
        let answer = result["answer"].as_str().expect("JSON string");
        assert!(answer.contains("20000 output tokens (16000 reasoning)"));
        assert!(answer.contains("$1.4200"));
    }

    #[test]
    fn no_dollar_total_for_partial_usage_other_models_or_nonstandard_rates() {
        for (model, tier, missing) in [
            ("gpt-6.2-sol", "default", true),
            ("custom", "default", false),
            ("gpt-6.2-sol", "priority", false),
        ] {
            let mut usage = ReviewUsage::default();
            usage.record(
                &json!({"service_tier":tier,"usage":{"input_tokens":100,"output_tokens":10}}),
            );
            if missing {
                usage.record(&json!({}));
            }
            let error = usage
                .finish(model, Err(invalid("Interrupted")))
                .expect_err("operation should fail")
                .to_string();
            assert!(error.contains("Interrupted") && error.contains("100 input tokens"));
            assert!(!error.contains('$'));
        }
    }
}
