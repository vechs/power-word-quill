//! Stable desktop update metadata and verification. Never trust remote asset URLs.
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
    contract: Option<String>,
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

/// Skip releases already included in the build, even if the checkout's
/// package version is older than its reachable release tags.
pub fn update_baseline<'a>(package: &'a str, included: impl Iterator<Item = &'a str>) -> &'a str {
    included
        .chain(std::iter::once(package))
        .filter_map(|tag| Some((version(tag)?, tag)))
        .max_by_key(|(number, _)| *number)
        .map_or(package, |(_, tag)| tag)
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
        let mut contracts = metadata["assets"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .filter(|a| a["name"] == "compatibility.json");
        let contract = if let Some(file) = contracts.next() {
            if contracts.next().is_some()
                || file["state"] != "uploaded"
                || !matches!(file["size"].as_u64(), Some(1..=16384))
            {
                return Err(invalid());
            }
            Some(
                file["digest"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("sha256:"))
                    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or_else(invalid)?
                    .to_ascii_lowercase(),
            )
        } else {
            None
        };
        Ok(Some(Self {
            contract,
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

    /// Fixed upstream contract URL and GitHub digest, absent on legacy releases.
    pub fn contract(&self) -> Option<(String, &str)> {
        self.contract.as_deref().map(|hash| {
            (
                format!(
                    "{REPOSITORY}/releases/download/{}/compatibility.json",
                    self.version
                ),
                hash,
            )
        })
    }

    /// Download size reported by GitHub for the exact platform archive.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Copy a bounded response and check its SHA-256 before it may be unpacked.
    ///
    /// # Errors
    /// Returns an error for a truncated, oversized or mismatched response or failed I/O.
    pub fn copy_verified(&self, input: impl Read, output: impl io::Write) -> io::Result<()> {
        self.copy_verified_with_progress(input, output, |_| Ok(()))
    }

    /// Report whole percentages once each, reserving 100 for verified, flushed bytes.
    ///
    /// # Errors
    /// Returns a verification, transfer or progress callback error.
    pub fn copy_verified_with_progress(
        &self,
        mut input: impl Read,
        mut output: impl io::Write,
        mut report: impl FnMut(u8) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut previous = 0;
        let mut digest = Context::new(&SHA256);
        let mut buffer = vec![0; 128 * 1024];
        let mut remaining = self.bytes;
        while remaining > 0 {
            let limit = remaining.min(buffer.len() as u64) as usize;
            let n = input.read(&mut buffer[..limit])?;
            if n == 0 {
                return Err(invalid());
            }
            digest.update(&buffer[..n]);
            output.write_all(&buffer[..n])?;
            remaining -= n as u64;
            let percent = (u128::from(self.bytes - remaining) * 100 / u128::from(self.bytes)) as u8;
            if percent > previous && percent < 100 {
                report(percent)?;
                previous = percent;
            }
        }
        if input.read(&mut buffer[..1])? != 0 || digest.finish().as_ref() != self.digest {
            return Err(invalid());
        }
        output.flush()?;
        report(100)
    }

    /// Match the bytes of a manually selected archive without extracting it.
    ///
    /// # Errors
    /// Returns errors when a local file cannot be inspected or read.
    pub fn verify(&self, path: &Path) -> io::Result<bool> {
        if !path.symlink_metadata()?.is_file() {
            return Ok(false);
        }
        let file = fs::File::open(path)?;
        match self.copy_verified(file, io::sink()) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok(false),
            Err(e) => Err(e),
        }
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
    fn contract_is_optional_but_must_be_unique_bounded_and_hashed() -> io::Result<()> {
        let mut m = metadata();
        let parse =
            |m: &Value| Release::newer(m, "0.9.99", "linux", "aarch64")?.ok_or_else(invalid);
        assert!(parse(&m)?.contract().is_none());
        let mut asset = m["assets"][0].clone();
        asset["name"] = json!("compatibility.json");
        m["assets"]
            .as_array_mut()
            .ok_or_else(invalid)?
            .push(asset.clone());
        let (url, hash) = parse(&m)?
            .contract()
            .map(|(url, h)| (url, h.to_owned()))
            .ok_or_else(invalid)?;
        assert_eq!(
            url,
            format!("{REPOSITORY}/releases/download/0.10.1/compatibility.json")
        );
        assert_eq!(hash.len(), 64);
        m["assets"][1]["size"] = json!(16385);
        assert!(parse(&m).is_err());
        m["assets"][1] = asset.clone();
        m["assets"].as_array_mut().ok_or_else(invalid)?.push(asset);
        assert!(parse(&m).is_err());
        Ok(())
    }

    #[test]
    fn progress_only_completes_for_a_verified_download() -> io::Result<()> {
        let release =
            Release::newer(&metadata(), "0.9.99", "linux", "aarch64")?.ok_or_else(invalid)?;
        for (suffix, valid) in [("c", true), ("", false), ("d", false), ("cd", false)] {
            let mut values = Vec::new();
            let input = "a"
                .as_bytes()
                .chain("b".as_bytes())
                .chain(suffix.as_bytes());
            let result = release.copy_verified_with_progress(input, io::sink(), |value| {
                values.push(value);
                Ok(())
            });
            assert_eq!(result.is_ok(), valid);
            assert_eq!(
                values,
                if valid {
                    vec![33, 66, 100]
                } else {
                    vec![33, 66]
                }
            );
        }
        Ok(())
    }

    #[test]
    fn stable_platform_artifacts_are_pinned_to_the_upstream() -> io::Result<()> {
        let m = metadata();
        let get = |v| Release::newer(&m, v, "linux", "aarch64");
        assert!(get("0.10.1")?.is_none() && get("1.0.0")?.is_none());
        let release = get("0.9.99")?.ok_or_else(invalid)?;
        assert_eq!(
            release.download(),
            "https://github.com/vechs/power-word-quill/releases/download/0.10.1/power-word-quill-linux-arm64.tar.gz"
        );
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.tar.gz");
        for (content, matches) in [("abc", true), ("abd", false), ("abcd", false), ("", false)] {
            let mut copied = Vec::new();
            assert_eq!(
                release
                    .copy_verified(content.as_bytes(), &mut copied)
                    .is_ok(),
                matches
            );
            assert!(copied.len() <= release.bytes() as usize);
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
    fn local_updates_skip_releases_already_in_the_checkout() {
        assert_eq!(
            update_baseline("0.5.2", ["0.6.3", "0.6.2"].into_iter()),
            "0.6.3"
        );
        assert_eq!(
            update_baseline("0.6.9", ["0.6.10", "1.2.3.4"].into_iter()),
            "0.6.10"
        );
        assert_eq!(update_baseline("1.0.0", ["0.6.3"].into_iter()), "1.0.0");
        assert_eq!(update_baseline("0.5.2", std::iter::empty()), "0.5.2");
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
