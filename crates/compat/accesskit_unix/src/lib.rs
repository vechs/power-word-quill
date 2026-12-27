//! Expose the NexAccess AT-SPI adapter under the name used by GPUI.

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use nexaccess_unix::Adapter;
