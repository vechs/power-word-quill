pub mod actors;
pub mod archive;
pub mod assistant;
mod bin_cleanup;
pub mod campaigns;
pub mod chapters;
pub mod foundry;
pub mod obsidian;
pub mod vault_refs;
mod ffi;
pub mod intelligence;
pub mod references;
pub mod replace;
pub mod review;
pub mod revisions;
pub mod rewhisper;
pub mod speech;
pub mod health;
pub mod vault;
#[cfg(feature = "whisper")]
pub mod whisper;
pub mod transfer;
pub mod zip_export;

use std::io;

pub type StorageResult<T> = Result<T, Box<dyn std::error::Error>>;

fn invalid(message: impl Into<String>) -> Box<dyn std::error::Error> {
    io::Error::new(io::ErrorKind::InvalidInput, message.into()).into()
}

fn exists(path: &std::path::Path) -> StorageResult<bool> {
    Ok(path.try_exists()?)
}

pub mod recording;
