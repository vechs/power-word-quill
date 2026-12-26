//! Stable desktop update metadata. Never execute assets or trust remote URLs.
use ring::digest::{Context, SHA256};
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

const REPOSITORY: &str = "https://github.com/vechs/power-word-quill";

/// The matching release archive and its SHA-256 as reported by GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    version: String,
    filename: String,
    bytes: u64,
    digest: [u8; 32],
}

fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for slot in &mut numbers {
        let n = parts.next()?;
        if n.len() > 1 && n.starts_with('0') || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = n.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

fn filename(os: &str, arch: &str) -> Option<String> {
    let cpu = match arch {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        _ => return None,
    };
    let suffix = match os {
        "macos" if cpu == "arm64" => "zip",
        "windows" => "zip",
        "linux" => "tar.gz",
        _ => return None,
    };
    Some(format!("power-word-quill-{os}-{cpu}.{suffix}"))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid release metadata")
}

impl Release {
    /// Return a newer stable release for this specific CPU and OS, if available.
    ///
    /// # Errors
    /// Rejects malformed or incomplete releases and unsupported platforms.
    pub fn newer(
        metadata: &Value,
        installed: &str,
        os: &str,
        arch: &str,
    ) -> io::Result<Option<Self>> {
        if metadata["draft"] != false || metadata["prerelease"] != false {
            return Err(invalid());
        }
        let tag = metadata["tag_name"].as_str().ok_or_else(invalid)?;
        if version(tag).ok_or_else(invalid)? <= version(installed).ok_or_else(invalid)? {
            return Ok(None);
        }
        let filename = filename(os, arch).ok_or_else(invalid)?;
        let mut matches = metadata["assets"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .filter(|a| a["name"] == filename);
        let asset = matches.next().ok_or_else(invalid)?;
        if matches.next().is_some() || asset["state"] != "uploaded" {
            return Err(invalid());
        }
        let bytes = asset["size"]
            .as_u64()
            .filter(|s| *s > 0)
            .ok_or_else(invalid)?;
        let hex = asset["digest"]
            .as_str()
            .and_then(|s| s.strip_prefix("sha256:"))
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(invalid)?;
        let mut digest = [0; 32];
        for (i, byte) in digest.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| invalid())?;
        }
        Ok(Some(Self {
            version: tag.into(),
            filename,
            bytes,
            digest,
        }))
    }

    /// Stable version without a prefix.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// URL for the release notes on the upstream repository.
    pub fn notes(&self) -> String {
        format!("{REPOSITORY}/releases/tag/{}", self.version)
    }

    /// URL for exactly the matching archive.
    pub fn download(&self) -> String {
        format!(
            "{REPOSITORY}/releases/download/{}/{}",
            self.version, self.filename
        )
    }

    /// Match the bytes of a manually selected archive without extracting it.
    ///
    /// # Errors
    /// Returns errors when a local file cannot be inspected or read.
    pub fn verify(&self, path: &Path) -> io::Result<bool> {
        if !path.symlink_metadata()?.is_file() {
            return Ok(false);
        }
        let mut file = fs::File::open(path)?;
        if file.metadata()?.len() != self.bytes {
            return Ok(false);
        }
        let mut digest = Context::new(&SHA256);
        let mut buffer = vec![0; 128 * 1024];
        let mut remaining = self.bytes;
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            let Some(left) = remaining.checked_sub(n as u64) else {
                return Ok(false);
            };
            remaining = left;
            digest.update(&buffer[..n]);
        }
        Ok(remaining == 0 && digest.finish().as_ref() == self.digest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn metadata() -> Value {
        json!({"draft":false,"prerelease":false,"tag_name":"0.10.1",
        "assets":[{"name":"power-word-quill-linux-arm64.tar.gz","size":3,"state":"uploaded",
            "browser_download_url":"file:///ignored", "digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}]})
    }

    #[test]
    fn stable_platform_artifacts_are_pinned_to_the_upstream() -> io::Result<()> {
        let m = metadata();
        let get = |v| Release::newer(&m, v, "linux", "aarch64");
        assert!(get("0.10.1")?.is_none() && get("1.0.0")?.is_none());
        let release = get("0.9.99")?.ok_or_else(invalid)?;
        assert_eq!(release.download(),"https://github.com/vechs/power-word-quill/releases/download/0.10.1/power-word-quill-linux-arm64.tar.gz");
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.tar.gz");
        for (content, matches) in [("abc", true), ("abd", false), ("abcd", false), ("", false)] {
            fs::write(&path, content)?;
            assert_eq!(release.verify(&path)?, matches);
        }
        for (os, arch, suffix) in [
            ("linux", "x86_64", "linux-amd64.tar.gz"),
            ("windows", "x86_64", "windows-amd64.zip"),
            ("windows", "aarch64", "windows-arm64.zip"),
            ("macos", "aarch64", "macos-arm64.zip"),
        ] {
            assert_eq!(
                filename(os, arch),
                Some(format!("power-word-quill-{suffix}"))
            );
            assert!(Release::newer(&m, "0.9.1", os, arch).is_err());
        }
        Ok(())
    }

    #[test]
    fn reject_incomplete_or_ambiguous_releases() {
        for bad in [
            "1.2.3-alpha",
            "01.2.3",
            "1.2.3/../../x",
            "1.2.+3",
            "v1.2.3",
            "1.2",
            "1.2.3.4",
        ] {
            assert!(version(bad).is_none());
        }
        let check = |m: &Value| assert!(Release::newer(m, "0.9.0", "linux", "aarch64").is_err());
        for key in ["draft", "prerelease"] {
            let mut m = metadata();
            m[key] = json!(true);
            check(&m);
        }
        for key in ["digest", "size", "state", "name"] {
            let mut m = metadata();
            m["assets"][0][key] = Value::Null;
            check(&m);
        }
        let mut m = metadata();
        m["assets"] = json!([m["assets"][0], m["assets"][0]]);
        check(&m);
    }
}
