//! Local, data-only plugin library. Only an explicit catalogue refresh uses the network.
//! Packages never receive a filesystem handle, host credentials or an execution context.
mod catalog;
mod error;
mod store;

use catalog::LIMIT;
use std::time::Duration;
use url::Url;

pub use catalog::Catalog;
pub use error::Error;
pub use quill_design::plugins::Entry;
pub use store::Library;

/// The reviewed catalogue, served independently of PWQ Server.
pub const CATALOG_URL: &str = "https://vechs.github.io/power-word-quill/plugins/index.json";
const OFFLINE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/catalog.json"));

impl Catalog {
    fn offline() -> Result<Self, Error> {
        Self::parse(OFFLINE)
    }

    /// Validate a static index with the same limits and schema used by the build.
    /// # Errors
    /// Rejects corrupt data, unsupported packages and unrecognised fields.
    pub fn verify(input: impl std::io::Read) -> Result<(), Error> {
        Self::read(input).map(|_| ())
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

#[cfg(test)]
mod tests;
