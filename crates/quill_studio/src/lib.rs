//! Developer Knowledge host and optional web portal renderer.
//! Only the browser controller communicates with the server.
#[cfg(any(feature = "studio", all(target_family = "wasm", feature = "hybrid")))]
use quill_design::studio_palette as palette;

#[cfg(feature = "studio")]
mod gallery;
#[cfg(all(feature = "studio", not(target_family = "wasm")))]
pub use gallery::preview;
#[cfg(all(feature = "portal", target_family = "wasm"))]
use gallery::web;

#[cfg(any(
    all(test, feature = "browser"),
    all(target_family = "wasm", feature = "hybrid", not(feature = "portal"))
))]
mod graph_projection;

#[cfg(all(feature = "hybrid", not(feature = "portal"), target_family = "wasm"))]
#[path = "portal/hybrid.rs"]
mod portal;

#[cfg(all(feature = "portal", any(target_family = "wasm", test)))]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "Native unit tests exercise only the field codecs")
)]
mod portal;
