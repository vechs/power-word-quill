//! Check the candidate's wire requirement before starting the installer helper.
use super::*;
use serde_json::Value;

fn read(url: &str, github: bool) -> io::Result<Option<Vec<u8>>> {
    let result = ureq::Agent::config_builder()
        .https_only(github)
        .max_redirects(if github { 5 } else { 0 })
        .timeout_global(Some(Duration::from_secs(6)))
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

fn supports(apis: Option<&[u8]>, candidate: &[u8], tag: &str, hash: &str) -> io::Result<bool> {
    if quill_sync::digest(candidate) != hash {
        return Err(invalid());
    }
    let manifest: Value = serde_json::from_slice(candidate)?;
    if manifest["schema"] != 1 || manifest["desktop"]["release"] != tag {
        return Err(invalid());
    }
    let api = manifest["desktop"]["requires_api"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(invalid)?;
    // A connected legacy server with no discovery route already speaks our API.
    let Some(apis) = apis else {
        return Ok(api == quill_sync::compatibility::API);
    };
    let server: Value = serde_json::from_slice(apis)?;
    if server["schema"] != 1 {
        return Err(invalid());
    }
    let offered = server["server"]["apis"].as_array().ok_or_else(invalid)?;
    Ok(offered.iter().any(|v| v.as_u64() == Some(api)))
}

pub(crate) fn compatible(release: &Release, origin: Option<&str>) -> io::Result<bool> {
    let (Some(origin), Some((url, hash))) = (origin, release.contract()) else {
        return Ok(true);
    };
    let candidate = read(&url, true)?.ok_or_else(invalid)?;
    let apis = read(
        &format!("{}/compatibility.json", origin.trim_end_matches('/')),
        false,
    )?;
    supports(apis.as_deref(), &candidate, release.version(), hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_protocols_not_build_numbers() -> io::Result<()> {
        let server = br#"{"schema":1,"server":{"apis":[1,2],"release":"0.1.0"}}"#;
        let candidate = br#"{"schema":1,"desktop":{"release":"1.0.0","requires_api":2}}"#;
        let digest = quill_sync::digest(candidate);
        assert!(supports(Some(server), candidate, "1.0.0", &digest)?);
        assert!(!supports(None, candidate, "1.0.0", &digest)?);
        assert!(!supports(
            Some(br#"{"schema":1,"server":{"apis":[1]}}"#),
            candidate,
            "1.0.0",
            &digest
        )?);
        assert!(supports(Some(server), candidate, "1.0.1", &digest).is_err());
        assert!(supports(Some(server), candidate, "1.0.0", "wrong").is_err());
        assert!(supports(Some(b"html"), candidate, "1.0.0", &digest).is_err());
        Ok(())
    }
}
