pub mod archive;
pub mod campaigns;
pub mod references;
pub mod review;
pub mod rewhisper;
mod ffi;
pub mod zip_export;
pub mod speech;
#[cfg(feature = "whisper")]
pub mod whisper;

use std::io;

pub type StorageResult<T> = Result<T, Box<dyn std::error::Error>>;

fn invalid(message: impl Into<String>) -> Box<dyn std::error::Error> {
    io::Error::new(io::ErrorKind::InvalidInput, message.into()).into()
}

fn exists(path: &std::path::Path) -> StorageResult<bool> {
    Ok(path.try_exists()?)
}

pub mod recording;
