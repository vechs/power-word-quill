//! Check the candidate's wire requirement before starting the installer helper.
use super::*;
use serde_json::Value;

fn read(url: &str, github: bool) -> io::Result<Option<Vec<u8>>> {
    let result = ureq::Agent::config_builder()
        .https_only(github)
        .max_redirects(if github { 5 } else { 0 })
        .timeout_global(Some(Duration::from_secs(if github { 6 } else { 3 })))
        .build()
        .new_agent()
        .get(url)
        .header("User-Agent", "Power-Word-Quill")
        .header("Accept", "application/json")
        .header("Cache-Control", "no-cache")
        .call();
    let mut response = match result {
        Err(ureq::Error::StatusCode(404)) if !github => return Ok(None),
        Ok(r) if r.status().is_success() => r,
        _ => return Err(invalid()),
    };
    response
        .body_mut()
        .with_config()
        .limit(16384)
        .read_to_vec()
        .map(Some)
        .map_err(io::Error::other)
}

fn required(candidate: &[u8], tag: &str, hash: &str) -> io::Result<u64> {
    if quill_sync::digest(candidate) != hash {
        return Err(invalid());
    }
    let manifest: Value = serde_json::from_slice(candidate)?;
    if manifest["schema"] != 1 || manifest["desktop"]["release"] != tag {
        return Err(invalid());
    }
    manifest["desktop"]["requires_api"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(invalid)
}

fn supports(bytes: &[u8], api: u64) -> io::Result<bool> {
    let server: Value = serde_json::from_slice(bytes)?;
    let offered = server["server"]["apis"].as_array().ok_or_else(invalid)?;
    if server["schema"] != 1
        || offered.is_empty()
        || !offered.iter().all(|v| v.as_u64().is_some_and(|n| n > 0))
    {
        return Err(invalid());
    }
    Ok(offered.iter().any(|v| v.as_u64() == Some(api)))
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Warnings {
    pub(crate) incompatible: Vec<String>,
    pub(crate) unreachable: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Decision {
    Ready,
    Blocked(String),
    Warn(Warnings),
}

fn assess(
    api: u64,
    active: Option<&str>,
    previous: &[String],
    fetch: impl Fn(&str) -> io::Result<Option<Vec<u8>>> + Sync,
) -> Decision {
    let mut warnings = Warnings::default();
    let probe = |url: &str| {
        fetch(&format!("{url}/compatibility.json"))?
            .map(|data| supports(&data, api))
            .transpose()
    };
    if let Some(url) = active {
        // A connected legacy server already speaks the current API.
        match probe(url) {
            Ok(value) if !value.unwrap_or(api == quill_sync::compatibility::API) => {
                return Decision::Blocked(url.to_owned());
            }
            Err(_) => warnings.unreachable = Some(url.to_owned()),
            _ => {}
        }
    }
    // Old addresses are advisory. Keep the fan-out bounded and preserve the
    // history's stable order so confirmation always applies to the exact list.
    for batch in previous.chunks(4) {
        std::thread::scope(|scope| {
            let checks: Vec<_> = batch
                .iter()
                .filter(|url| Some(url.as_str()) != active)
                .filter_map(|url| {
                    std::thread::Builder::new()
                        .spawn_scoped(scope, || matches!(probe(url), Ok(Some(false))))
                        .ok()
                        .map(|job| (url, job))
                })
                .collect();
            for (url, job) in checks {
                if job.join().unwrap_or(false) {
                    warnings.incompatible.push(url.clone());
                }
            }
        });
    }
    if warnings == Warnings::default() {
        Decision::Ready
    } else {
        Decision::Warn(warnings)
    }
}

pub(crate) fn check(
    release: &Release,
    active: Option<&str>,
    previous: &[String],
) -> io::Result<Decision> {
    if active.is_none() && previous.is_empty() {
        return Ok(Decision::Ready);
    }
    let Some((url, hash)) = release.contract() else {
        return Ok(Decision::Ready);
    };
    let candidate = read(&url, true)?.ok_or_else(invalid)?;
    let api = required(&candidate, release.version(), hash)?;
    Ok(assess(api, active, previous, |url| read(url, false)))
}

#[cfg(test)]
mod tests {
    use super::*;
    const CURRENT: &[u8] = br#"{"schema":1,"server":{"apis":[1,2],"release":"0.1.0"}}"#;
    const OLD: &[u8] = br#"{"schema":1,"server":{"apis":[1]}}"#;

    #[test]
    fn compare_protocols_not_build_numbers() -> io::Result<()> {
        let candidate = br#"{"schema":1,"desktop":{"release":"1.0.0","requires_api":2}}"#;
        let digest = quill_sync::digest(candidate);
        let api = required(candidate, "1.0.0", &digest)?;
        assert!(supports(CURRENT, api)?);
        assert!(!supports(OLD, api)?);
        assert!(required(candidate, "1.0.1", &digest).is_err());
        assert!(required(candidate, "1.0.0", "wrong").is_err());
        assert!(supports(b"html", api).is_err());
        Ok(())
    }

    #[test]
    fn only_a_connected_mismatch_can_veto_an_update() {
        let old = "https://table.example/game";
        let previous = [
            old.to_owned(),
            "https://table.example/other".into(),
            "https://down.example".into(),
            "https://legacy.example".into(),
            "https://broken.example".into(),
            "https://second.example".into(),
        ];
        let fetch = |url: &str| match url {
            "https://table.example/game/compatibility.json"
            | "https://second.example/compatibility.json" => Ok(Some(OLD.to_vec())),
            "https://table.example/other/compatibility.json" => Ok(Some(CURRENT.to_vec())),
            "https://legacy.example/compatibility.json" => Ok(None),
            "https://broken.example/compatibility.json" => Ok(Some(b"html".to_vec())),
            _ => Err(invalid()),
        };
        for active in [None, Some("https://table.example/other")] {
            assert_eq!(
                assess(2, active, &previous, fetch),
                Decision::Warn(Warnings {
                    incompatible: vec![old.into(), "https://second.example".into()],
                    unreachable: None
                })
            );
        }
        assert_eq!(
            assess(2, Some(old), &previous, fetch),
            Decision::Blocked(old.into())
        );
        assert_eq!(assess(1, None, &previous, fetch), Decision::Ready);
        assert_eq!(assess(2, None, &previous[1..5], fetch), Decision::Ready);
        assert_eq!(
            assess(2, Some("https://down.example"), &[], fetch),
            Decision::Warn(Warnings {
                incompatible: vec![],
                unreachable: Some("https://down.example".into())
            })
        );
        assert_eq!(
            assess(
                quill_sync::compatibility::API,
                Some("https://legacy.example"),
                &[],
                fetch
            ),
            Decision::Ready
        );
    }
}
