//! Anonymous discovery for a proposed native update.
use crate::signin::{Servers, origin};
use serde_json::Value;
use std::time::Duration;

/// A server-specific advisory. All variants allow the user to continue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    /// The advertised API list excludes the new client's wire major.
    Incompatible,
    /// The server could not be contacted within the request deadline.
    Unreachable,
    /// The public endpoint is missing, redirected or returned invalid data.
    Unverified,
}

fn supports(bytes: &[u8], api: u64) -> Result<(), Issue> {
    let server: Value = serde_json::from_slice(bytes).map_err(|_| Issue::Unverified)?;
    let offered = server["server"]["apis"]
        .as_array()
        .ok_or(Issue::Unverified)?;
    if server["schema"] != 1
        || offered.is_empty()
        || !offered.iter().all(|v| v.as_u64().is_some_and(|n| n > 0))
    {
        return Err(Issue::Unverified);
    }
    if offered.iter().any(|v| v.as_u64() == Some(api)) {
        Ok(())
    } else {
        Err(Issue::Incompatible)
    }
}

fn read(url: &str) -> Result<Vec<u8>, Issue> {
    let mut response = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(crate::wire::provider())
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(3)))
        .build()
        .new_agent()
        .get(url)
        .header("User-Agent", "Power-Word-Quill")
        .header("Accept", "application/json")
        .header("Cache-Control", "no-cache")
        .call()
        .map_err(|_| Issue::Unreachable)?;
    if response.status() != 200 {
        return Err(Issue::Unverified);
    }
    response
        .body_mut()
        .with_config()
        .limit(16384)
        .read_to_vec()
        .map_err(|_| Issue::Unverified)
}

/// Check the active server and every dated connection in local history.
/// Call off the UI thread only when installation is requested.
pub fn update_warnings(servers: &Servers, active: Option<&str>, api: u64) -> Vec<(String, Issue)> {
    assess(servers, active, api, read)
}

fn assess(
    servers: &Servers,
    active: Option<&str>,
    api: u64,
    fetch: impl Fn(&str) -> Result<Vec<u8>, Issue> + Sync,
) -> Vec<(String, Issue)> {
    let active = active.and_then(origin);
    let targets: Vec<_> = active
        .iter()
        .chain(servers.previous(active.as_deref()))
        .collect();
    let mut warnings = Vec::new();
    // Keep confirmation order independent of network timing. A failed probe
    // must never hide a later server or prevent the user continuing.
    for batch in targets.chunks(4) {
        std::thread::scope(|scope| {
            let checks: Vec<_> = batch
                .iter()
                .map(|&base| {
                    let fetch = &fetch;
                    let job = std::thread::Builder::new().spawn_scoped(scope, move || {
                        let bytes = fetch(&format!("{base}/compatibility.json"))?;
                        supports(&bytes, api)
                    });
                    (base, job)
                })
                .collect();
            for (base, job) in checks {
                let result = job
                    .ok()
                    .and_then(|job| job.join().ok())
                    .unwrap_or(Err(Issue::Unverified));
                if let Err(issue) = result {
                    warnings.push((base.clone(), issue));
                }
            }
        });
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    const CURRENT: &[u8] = br#"{"schema":1,"server":{"apis":[1,2],"release":"0.1.0"}}"#;
    const OLD: &[u8] = br#"{"schema":1,"server":{"apis":[1]}}"#;

    #[test]
    fn active_mismatch_does_not_hide_any_saved_server_or_duplicate_requests() {
        let mut servers = Servers::default();
        servers.save("https://unused.example", "Never signed in");
        for url in [
            "https://ok.example",
            "https://down.example",
            "https://table.example/b",
            "https://missing.example",
            "https://broken.example",
            "https://table.example/a/",
        ] {
            servers.connected(url, None);
        }
        let called = Mutex::new(Vec::new());
        let fetch = |url: &str| {
            called.lock().expect("requests").push(url.to_owned());
            match url {
                "https://table.example/a/compatibility.json" => Ok(OLD.to_vec()),
                "https://table.example/b/compatibility.json"
                | "https://down.example/compatibility.json" => Err(Issue::Unreachable),
                "https://broken.example/compatibility.json" => Ok(b"html".to_vec()),
                "https://missing.example/compatibility.json" => Err(Issue::Unverified),
                "https://ok.example/compatibility.json" => Ok(CURRENT.to_vec()),
                _ => Err(Issue::Incompatible),
            }
        };
        for active in [Some("https://table.example/a/"), None] {
            assert_eq!(
                assess(&servers, active, 2, fetch),
                vec![
                    ("https://table.example/a".into(), Issue::Incompatible),
                    ("https://broken.example".into(), Issue::Unverified),
                    ("https://missing.example".into(), Issue::Unverified),
                    ("https://table.example/b".into(), Issue::Unreachable),
                    ("https://down.example".into(), Issue::Unreachable),
                ]
            );
            let mut requests = called.lock().expect("requests");
            assert_eq!(requests.len(), 6);
            assert!(
                requests
                    .iter()
                    .any(|url| url == "https://ok.example/compatibility.json")
            );
            requests.clear();
        }
        servers.clear_history(None);
        assert!(assess(&servers, None, 2, fetch).is_empty());
        assert!(called.lock().expect("requests").is_empty());
        assert_eq!(
            assess(&servers, Some("https://table.example/a"), 2, fetch),
            vec![("https://table.example/a".into(), Issue::Incompatible)]
        );
    }

    #[test]
    fn compatibility_requires_an_explicit_valid_api_list() {
        assert_eq!(supports(CURRENT, 2), Ok(()));
        assert_eq!(supports(OLD, 2), Err(Issue::Incompatible));
        for bad in [
            r#"{"schema":1,"server":{"apis":[]}}"#,
            r#"{"schema":1,"server":{"apis":[1,"2"]}}"#,
            "{}",
        ] {
            assert_eq!(supports(bad.as_bytes(), 2), Err(Issue::Unverified));
        }
    }
}
