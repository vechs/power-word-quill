//! GPUI browser editor for a local Power Word Quill session feed.

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(any(test, target_family = "wasm"))]
mod feed;

#[cfg(any(test, target_family = "wasm"))]
use feed::TAGS;
#[cfg(any(test, target_family = "wasm"))]
#[path = "../../quill_core/src/search/query.rs"]
mod query;
#[cfg(any(test, target_family = "wasm"))]
mod search;

// Native builds exercise the feed reader through the test harness.
#[cfg(not(any(test, target_family = "wasm")))]
use {chrono as _, serde as _, serde_json as _};
