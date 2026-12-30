//! Portable campaign storage, transcription and review for Power Word Quill.

// Only expose the listed diagnostics. Payloads can contain private speech,
// documents, recording paths or native pointers.
macro_rules! debug_summary {
    ($ty:ident, $($label:literal => $field:ident $(.$method:ident())?),+ $(,)?) => {
        impl std::fmt::Debug for $ty {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($ty))
                    $(.field($label, &self.$field$(.$method())?))+
                    .finish_non_exhaustive()
            }
        }
    };
}

/// Campaign actor catalogues and per-session casts.
pub mod actors;
/// Private session packages and journal replay.
pub mod archive;
pub mod assistant;
mod bin_cleanup;
pub mod campaign_replica;
/// Campaign registry and storage migration.
pub mod campaigns;
pub mod chapters;
pub mod classification;
pub mod foundry;
pub mod health;
pub mod speaker_replica;
/// Local evidence review over a caller-authorised campaign snapshot.
pub use quill_intelligence::review as intelligence;
pub mod models;
pub mod obsidian;
pub mod processing;
/// Reference document import and citation lookup.
pub mod references;
pub mod releases;
pub mod replace;
/// On-device transcription review and decisions.
pub mod review;
pub mod revisions;
/// Audio-based review of an existing entry.
pub mod rewhisper;
pub mod search;
/// Voice activity gating and speaker attribution.
pub mod speech;
pub mod storage;
pub mod timing;
pub mod transfer;
pub mod vault;
pub mod vault_refs;
/// Local Whisper inference and accelerator selection.
#[cfg(feature = "whisper")]
pub mod whisper;
/// Streaming ZIP archive writer.
pub mod zip_export;

use std::io;

/// Result of a fallible storage or service operation.
pub type StorageResult<T> = Result<T, Box<dyn std::error::Error>>;

fn invalid(message: impl Into<String>) -> Box<dyn std::error::Error> {
    io::Error::new(io::ErrorKind::InvalidInput, message.into()).into()
}

fn exists(path: &std::path::Path) -> StorageResult<bool> {
    Ok(path.try_exists()?)
}

/// Synchronized mixed and individual audio tracks.
pub mod recording;

/// Directional audio for a calibrated four-microphone array.
pub mod spatial;
