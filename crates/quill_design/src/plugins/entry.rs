//! Public catalogue metadata for presentation. No storage handles, URLs or code.

/// A catalogue item, including installation state for this device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Local catalogue key.
    pub id: String,
    /// Plain display name.
    pub name: String,
    /// Plain overview of the package.
    pub description: String,
    /// Display attribution in the reviewed catalogue.
    pub publisher: String,
    /// Available version, or the installed version if delisted.
    pub version: String,
    /// Whether the curated entry comes from PWQ.
    pub official: bool,
    /// Exact version installed on the current device.
    pub installed: Option<String>,
    /// Whether controls may be displayed.
    pub enabled: bool,
    /// A newer version from the same publisher is available to install.
    pub update_available: bool,
}
