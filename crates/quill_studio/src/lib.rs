//! Developer Knowledge host and optional web portal renderer.
//! Only the browser controller communicates with the server.
#[cfg(feature = "studio")]
use quill_design::studio_palette as palette;

#[cfg(feature = "studio")]
mod gallery;
#[cfg(all(feature = "studio", not(target_family = "wasm")))]
pub use gallery::preview;
#[cfg(all(feature = "portal", target_family = "wasm"))]
use gallery::web;

#[cfg(any(
    all(test, not(target_family = "wasm")),
    all(test, feature = "browser"),
    all(target_family = "wasm", feature = "hybrid", not(feature = "portal"))
))]
mod graph_projection;

#[cfg(all(feature = "hybrid", not(feature = "portal"), target_family = "wasm"))]
#[path = "portal/hybrid.rs"]
mod portal;

#[cfg(any(
    all(feature = "portal", target_family = "wasm"),
    all(test, feature = "studio", not(target_family = "wasm"))
))]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "Native unit tests exercise only the field codecs")
)]
mod portal;
