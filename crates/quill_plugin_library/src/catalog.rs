use super::Error;
use quill_design::plugins::{Page, account_pages, expand_pages, valid_local_page};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use url::Url;

/// The reviewed catalogue, served independently of PWQ Server.
pub const CATALOG_URL: &str = "https://vechs.github.io/power-word-quill/plugins/index.json";
const OFFLINE: &[u8] = include_bytes!("../../../plugins/library/index.json");
const LIMIT: usize = 512 * 1024;

/// A bounded snapshot of packages. Refreshing never installs or upgrades a package.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    version: u32,
    pub(crate) entries: Vec<Package>,
}

impl std::fmt::Debug for Catalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Catalog")
            .field("entries", &self.entries.len())
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Package {
    pub id: String,
    pub name: String,
    pub description: String,
    pub publisher: String,
    pub version: String,
    pub official: bool,
    sha256: String,
    manifest: String,
}

impl Catalog {
    pub(crate) fn offline() -> Result<Self, Error> {
        Self::parse(OFFLINE)
    }

    /// Validate a static index using the same limits and schema as the native loader.
    /// # Errors
    /// Rejects corrupt data, unsupported packages and unrecognised fields.
    pub fn verify(input: impl std::io::Read) -> Result<(), Error> {
        use std::io::Read;
        let mut bytes = Vec::new();
        input
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Storage)?;
        Self::parse(&bytes).map(|_| ())
    }

    fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > LIMIT {
            return Err(Error::Invalid);
        }
        let catalog: Self = serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
        catalog.check()?;
        Ok(catalog)
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.version != 1 || self.entries.len() > 256 {
            return Err(Error::Invalid);
        }
        let mut ids = BTreeSet::new();
        for package in &self.entries {
            if !ids.insert(&package.id) {
                return Err(Error::Invalid);
            }
            package.check()?;
        }
        Ok(())
    }

    pub(crate) fn find(&self, id: &str) -> Option<&Package> {
        self.entries.iter().find(|p| p.id == id)
    }

    /// Fetch a reviewed catalogue from the configured HTTPS endpoint off the UI thread.
    /// No redirect following, credential forwarding, secondary downloads or server login.
    /// # Errors
    /// Returns an error for an untrusted URL, transport failure or invalid response.
    pub fn fetch(url: &str) -> Result<Self, Error> {
        let endpoint = Url::parse(url).map_err(|_| Error::Invalid)?;
        if endpoint.scheme() != "https"
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
        {
            return Err(Error::Invalid);
        }
        let mut response = ureq::Agent::config_builder()
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(12)))
            .build()
            .new_agent()
            .get(endpoint.as_str())
            .header("Accept", "application/json")
            .call()
            .map_err(|_| Error::Network)?;
        if response.status() != 200 {
            return Err(Error::Network);
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(LIMIT as u64)
            .read_to_vec()
            .map_err(|_| Error::Network)?;
        let mut catalog = Self::parse(&bytes)?;
        if endpoint.as_str() != CATALOG_URL {
            for entry in &mut catalog.entries {
                entry.official = false;
            }
        }
        Ok(catalog)
    }
}

fn digest(manifest: &str) -> String {
    use std::fmt::Write;
    Sha256::digest(manifest.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hash, byte| {
            let _ = write!(hash, "{byte:02x}");
            hash
        })
}

fn plain(label: &str, max: usize) -> bool {
    !label.trim().is_empty()
        && label.chars().count() <= max
        && !label
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

impl Package {
    pub(crate) fn version(&self) -> Result<Version, Error> {
        Version::parse(&self.version).map_err(|_| Error::Invalid)
    }

    pub(crate) fn follows(&self, old: &Self) -> Result<(), Error> {
        if self.publisher != old.publisher
            || self.official != old.official
            || self.version()? < old.version()?
            || (self.version == old.version && self.sha256 != old.sha256)
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        if !plain(&self.description, 320)
            || !plain(&self.publisher, 64)
            || !plain(&self.name, 64)
            || !self.version()?.build.is_empty()
            || self.manifest.len() > 32 * 1024
            || digest(&self.manifest) != self.sha256
        {
            return Err(Error::Invalid);
        }
        self.pages(0, &BTreeMap::new())?;
        Ok(())
    }

    pub(crate) fn pages(
        &self,
        revision: u64,
        settings: &BTreeMap<String, Value>,
    ) -> Result<Vec<Page>, Error> {
        let mut ui: Value = serde_json::from_str(&self.manifest).map_err(|_| Error::Invalid)?;
        ui.sort_all_objects();
        // Canonical UTF-8 rejects duplicate keys and prevents alternate payloads
        // from being silently discarded by the JSON decoder.
        if serde_json::to_string(&ui).map_err(|_| Error::Invalid)? != self.manifest {
            return Err(Error::Invalid);
        }
        let mut pages = expand_pages(&ui).ok_or(Error::Invalid)?;
        if !(1..=8).contains(&pages.len()) || !pages.iter().all(valid_local_page) {
            return Err(Error::Invalid);
        }
        let expected = pages.len();
        let mut populated = 0;
        for page in &mut pages {
            if page["component"] == "form" {
                let id = page["id"].as_str().ok_or(Error::Invalid)?;
                if let Some(values) = settings.get(id) {
                    populated += 1;
                    page["values"] = values.clone();
                } else {
                    page["values"] = json!({});
                }
                page["revision"] = json!(revision);
            }
        }
        let projected = account_pages(
            &json!([{"id":self.id, "name":self.publisher, "version":self.version, "pages":pages}]),
        );
        if projected.len() != expected || populated != settings.len() {
            return Err(Error::Invalid);
        }
        // The host projection discards unknown control keys. Require an exact round trip
        // for every saved page so stale or injected fields cannot survive unnoticed.
        for page in &projected {
            let path = page.path();
            let id = path.rsplit('/').next().ok_or(Error::Invalid)?;
            if let Some(values) = settings.get(id) {
                let draft = page
                    .controls
                    .iter()
                    .map(|c| c.initial.clone())
                    .collect::<Vec<_>>();
                if page.submission(&draft).ok_or(Error::Invalid)?["values"] != *values {
                    return Err(Error::Invalid);
                }
            }
        }
        Ok(projected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packaged_catalogue_is_valid() -> Result<(), Error> {
        let catalog = Catalog::offline()?;
        assert!(catalog.entries.iter().any(|entry| entry.official));
        assert!(catalog.entries.iter().any(|entry| !entry.official));
        Ok(())
    }
}
