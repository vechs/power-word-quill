//! Local estimates in USD for GPT-6.2 Sol Standard reviews. This is a guard
//! against accidental overspend, not an account-level billing guarantee.
use super::usage::ReviewUsage;
use crate::{archive, invalid, StorageResult};
use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, time::SystemTime};

#[derive(Default, Deserialize, Serialize)]
struct SessionUsage {
    input: u64,
    output: u64,
    cost: f64,
}
#[derive(Default, Deserialize, Serialize)]
struct Month {
    input: u64,
    output: u64,
    requests: u64,
    entries: u64,
    cost: f64,
    reserved: f64,
    #[serde(default)]
    sessions: BTreeMap<String, SessionUsage>,
}
type Ledger = BTreeMap<String, Month>;

fn month() -> String {
    let now: DateTime<Utc> = SystemTime::now().into();
    format!("{}-{:02}", now.year(), now.month())
}

fn load(folder: &Path) -> StorageResult<Ledger> {
    let raw = archive::read_json(&folder.join("SolReviewUsage.json"))?;
    Ok(if raw.is_null() {
        Ledger::new()
    } else {
        serde_json::from_value(raw)?
    })
}

fn scope(input: &Value) -> String {
    input["session"]
        .as_str()
        .map_or_else(|| "all".into(), str::to_ascii_lowercase)
}

pub(super) fn sol(input: &Value) -> bool {
    input["provider"] == "openai"
        && input["model"]
            .as_str()
            .is_some_and(|s| s.trim() == "gpt-6.2-sol")
}

fn limit(input: &Value, key: &str) -> StorageResult<f64> {
    let cents = match input.get(key) {
        None => 0,
        Some(v) => v.as_u64().ok_or_else(|| invalid("Invalid Sol budget."))?,
    };
    Ok(if cents == 0 {
        f64::INFINITY
    } else {
        cents as f64 / 100.
    })
}

fn rates(tokens: usize) -> (f64, f64) {
    if tokens > 272_000 {
        (5., 15.)
    } else {
        (2.5, 10.)
    }
}

pub(super) fn estimate(
    folder: &Path,
    input: &Value,
    entries: usize,
    bytes: &[usize],
) -> StorageResult<String> {
    let mut answer = format!("{entries} entries · {} requests", bytes.len());
    if sol(input) {
        let mut ledger = load(folder)?;
        let current = month();
        let m = ledger.entry(current.clone()).or_default();
        let output_per_entry = if m.entries > 0 {
            m.output as f64 / m.entries as f64
        } else {
            50.
        };
        let value = bytes
            .iter()
            .map(|&len| {
                let tokens = len.div_ceil(3);
                let (write, output) = rates(tokens);
                (write * tokens as f64
                    + output * output_per_entry * entries as f64 / bytes.len() as f64)
                    / 1e6
            })
            .sum::<f64>();
        answer.push_str(&format!(" · roughly US${value:.4} at Standard rates. Campaign Sol reviews · {current} UTC · {} input / {} output · US${:.4} estimated.",m.input,m.output,m.cost));
        if let Some(session) = m
            .sessions
            .get(&scope(input))
            .filter(|_| input["session"].is_string())
        {
            answer.push_str(&format!(
                " This session · US${:.4} of that total.",
                session.cost
            ));
        }
        if m.reserved > 0. {
            answer.push_str(&format!(
                " US${:.4} reserved for unconfirmed usage.",
                m.reserved
            ));
        }
        for (key, label) in [
            ("reviewCents", "review"),
            ("monthlyCents", "monthly campaign"),
        ] {
            let usd = limit(input, key)?;
            if usd.is_finite() {
                answer.push_str(&format!(" US${usd:.2} {label} limit."));
            }
        }
    } else {
        answer.push_str(". Cost estimates and budgets only apply to GPT-6.2 Sol.");
    }
    Ok(answer)
}

// Conservative input allowance of one token per UTF-8 byte plus framing.
// max_output_tokens caps visible and reasoning tokens together. Reconcile
// every response before parsing proposals, even interrupted/invalid output.
pub(super) struct Budget {
    spent: f64,
}
impl Budget {
    pub fn new() -> Self {
        Self { spent: 0. }
    }
    pub fn send(
        &mut self,
        folder: &Path,
        input: &Value,
        payload: &mut Value,
        entries: usize,
        send: impl FnOnce(&Value) -> StorageResult<Value>,
    ) -> StorageResult<Value> {
        if !self.spent.is_finite() {
            return Err(invalid(
                "Stopped before the next batch because the provider did not report Standard usage.",
            ));
        }
        let mut ledger = load(folder)?;
        let key = month();
        let m = ledger.entry(key.clone()).or_default();
        let available = (limit(input, "reviewCents")? - self.spent)
            .min(limit(input, "monthlyCents")? - m.cost - m.reserved);
        let path = folder.join("SolReviewUsage.json");
        let mut reserve = 0.;
        if available.is_finite() {
            let bytes = payload.to_string().len() + 256;
            let (input_rate, output_rate) = rates(bytes);
            let allowed =
                ((available * 1e6 - input_rate * bytes as f64) / output_rate).floor() as u64;
            if allowed < 1024 {
                return Err(invalid("Sol review budget too low for the next batch. Completed batches are saved. Check your limits in Settings."));
            }
            let cap = allowed.min(16384);
            payload["max_output_tokens"] = cap.into();
            payload["service_tier"] = "default".into();
            reserve = (input_rate * bytes as f64 + output_rate * cap as f64) / 1e6;
            m.reserved += reserve;
            archive::write_json(&path, &serde_json::to_value(&ledger)?)?;
        }
        let response = match send(payload) {
            Ok(value) => value,
            Err(error) if reserve > 0. => {
                // No completed response was returned. A synchronously rejected
                // request (e.g. missing credentials) should not spend the month.
                let m = ledger.entry(key).or_default();
                m.reserved = (m.reserved - reserve).max(0.);
                archive::write_json(&path, &serde_json::to_value(ledger)?)?;
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        let mut usage = ReviewUsage::default();
        usage.record(&response);
        let m = ledger.entry(key).or_default();
        if let Some((tokens, output, cost)) = usage.standard() {
            m.input += tokens;
            m.output += output;
            m.requests += 1;
            m.entries += entries as u64;
            m.cost += cost;
            let session = m.sessions.entry(scope(input)).or_default();
            session.input += tokens;
            session.output += output;
            session.cost += cost;
            m.reserved = (m.reserved - reserve).max(0.);
            self.spent += cost;
            archive::write_json(&path, &serde_json::to_value(ledger)?)?;
        } else if reserve > 0. {
            self.spent = f64::INFINITY;
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{provider::Client, request};
    use serde_json::json;
    use uuid::Uuid;

    fn fixture(folder: &Path, n: usize) -> StorageResult<Value> {
        let session = Uuid::new_v4();
        let pkg = archive::prepare_package(folder, session)?;
        let ids: Vec<_> = (0..n).map(|_| Uuid::new_v4()).collect();
        let mut s = String::new();
        for (i, id) in ids.iter().enumerate() {
            s.push_str(&json!({"id":id,"session":session,"time":i,"speaker":"June","text":format!("Private text {i}")}).to_string());
            s.push('\n');
        }
        std::fs::write(pkg.join("transcript.jsonl"), s)?;
        Ok(
            json!({"action":"ask","review":true,"reviewIds":ids,"session":session,"folder":folder,"provider":"openai","model":"gpt-6.2-sol","key":"TEST-KEY","prompt":"Secret instructions"}),
        )
    }

    fn response(text: &str) -> Value {
        json!({"output":[{"type":"message","content":[{"type":"output_text","text":text}]}],
           "usage":{"input_tokens":1000,"output_tokens":2000,
            "input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0}}})
    }

    #[test]
    fn incomplete_batches_resume_and_receipts_invalidate_with_context() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Test/.callnotes");
        let mut input = fixture(&folder, 81)?;
        let client = Client::new(&input)?;
        let mut plan = input.clone();
        plan["action"] = "reviewPlan".into();
        let _ = plan.as_object_mut().expect("JSON object").remove("key");
        let preview = request(plan.clone())?;
        assert_eq!(preview["entries"], 81);
        assert!(!folder.join("AIReviewReceipts.json").exists());
        assert!(!folder.join("SolReviewUsage.json").exists());
        let mut calls = 0;
        assert!(client
            .run(&folder, &input, |_| {
                calls += 1;
                Ok(response(if calls == 1 {
                    r#"{"suggestions":[]}"#
                } else {
                    "invalid"
                }))
            })
            .is_err());
        let preview = request(plan.clone())?;
        assert_eq!(preview["entries"], 1);
        assert_eq!(preview["skipped"], 80);
        let result = client.run(&folder, &input, |payload| {
            let body: Value = serde_json::from_str(
                payload["input"][0]["content"]
                    .as_str()
                    .expect("JSON string"),
            )?;
            assert_eq!(body["entries"].as_array().expect("JSON array").len(), 1);
            assert_eq!(body["entries"][0][5], "Private text 80");
            assert_eq!(body["preceding"].as_array().expect("JSON array").len(), 4);
            assert!(body["preceding"][0][0].is_null());
            Ok(response(r#"{"suggestions":[]}"#))
        })?;
        assert_eq!(result["entries"], 1);
        input["key"] = "rotated".into();
        let cached = Client::new(&input)?.run(&folder, &input, |_| panic!("charged twice"))?;
        assert_eq!(cached["entries"], 0);
        let ledger = load(&folder)?;
        let m = &ledger[&month()];
        assert_eq!(m.requests, 3);
        assert_eq!(m.input, 3000);
        assert_eq!(m.sessions[&scope(&input)].output, 6000);
        for (key, value) in [
            ("prompt", json!("new")),
            ("model", json!("different")),
            ("forceReview", json!(true)),
            ("history", json!(true)),
        ] {
            let mut other = plan.clone();
            other[key] = value;
            assert_eq!(request(other)?["entries"], 81);
        }
        let mut stale = input.clone();
        stale["confirmedEntries"] = 1.into();
        stale["prompt"] = "Different instructions".into();
        assert!(client
            .run(&folder, &stale, |_| panic!("exceeded confirmed scope"))
            .is_err());
        for file in ["AIReviewReceipts.json", "SolReviewUsage.json"] {
            let text = std::fs::read_to_string(folder.join(file))?;
            for secret in ["Private text", "TEST-KEY", "Secret instructions"] {
                assert!(!text.contains(secret));
            }
        }
        Ok(())
    }

    #[test]
    fn budgets_guard_every_request_and_meter_failed_parsing() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Test/.callnotes");
        let mut input = fixture(&folder, 1)?;
        let client = Client::new(&input)?;
        input["reviewCents"] = 1.into();
        assert!(client
            .run(&folder, &input, |_| panic!("overspent per-run budget"))
            .is_err());
        input["reviewCents"] = 10.into();
        input["monthlyCents"] = 3.into();
        let err = client
            .run(&folder, &input, |payload| {
                assert_eq!(payload["service_tier"], "default");
                assert!(
                    payload["max_output_tokens"]
                        .as_u64()
                        .expect("unsigned integer")
                        < 3000
                );
                Ok(response("broken"))
            })
            .expect_err("operation should fail");
        assert!(err.to_string().contains("invalid suggestion JSON"));
        assert!(client
            .run(&folder, &input, |_| panic!("overspent monthly budget"))
            .is_err());
        let m = &load(&folder)?[&month()];
        assert_eq!(m.requests, 1);
        assert!(m.reserved.abs() < 1e-9);
        Ok(())
    }
}
