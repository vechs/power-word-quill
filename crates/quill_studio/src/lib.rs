//! Developer Knowledge host and optional web portal renderer.
//! Only the browser controller communicates with the server.
use quill_design::studio_palette as palette;

#[cfg(feature = "studio")]
mod gallery;
#[cfg(all(feature = "studio", not(target_family = "wasm")))]
pub use gallery::preview;
#[cfg(all(feature = "portal", target_family = "wasm"))]
use gallery::web;

#[cfg(all(feature = "graph", target_family = "wasm"))]
mod graph;

#[cfg(all(feature = "hybrid", not(feature = "portal"), target_family = "wasm"))]
#[path = "portal/hybrid.rs"]
mod portal;

#[cfg(all(feature = "portal", any(target_family = "wasm", test)))]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "Native unit tests exercise only the field codecs")
)]
mod portal;
