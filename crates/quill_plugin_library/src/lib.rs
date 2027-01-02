//! Local, data-only plugin library. Only an explicit catalogue refresh uses the network.
//! Packages never receive a filesystem handle, host credentials or an execution context.
mod catalog;

pub use catalog::{CATALOG_URL, Catalog};
pub use quill_design::plugins::Entry;

/// Safe, context-free failures for native hosts. No paths, form values or response bodies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The remote catalogue could not be retrieved.
    Network,
    /// A manifest, digest, attribution or version failed validation.
    Invalid,
    /// This plugin or page is no longer available.
    Unavailable,
    /// The open snapshot was superseded by another edit.
    Stale,
    /// The submitted controls do not match this page.
    Draft,
    /// The library could not be read or saved.
    Storage,
    /// Storage is full.
    Full,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Network => "Could not reach the plugin library. Try again later.",
            Self::Invalid => "The plugin library failed validation.",
            Self::Unavailable => "This plugin is no longer available.",
            Self::Stale => "The library has changed. Reopen it before saving.",
            Self::Draft => "Check the plugin fields and try again.",
            Self::Storage => "Could not read or save the local plugin library.",
            Self::Full => "The local plugin library is full. Remove a plugin first.",
        })
    }
}
impl std::error::Error for Error {}

mod store;
pub use store::Library;

#[cfg(test)]
mod tests;
