//! Prepare a delayed or interrupted publication away from GPUI. The worker
//! never writes. At most one session's byte snapshots cross back to the writer.

use super::*;
use std::io::{Read, Write};

pub(crate) struct Publication {
    journal: Vec<u8>,
    output: Option<Vec<u8>>,
    suffix: Vec<u8>,
    pending: bool,
}

fn ordinary(path: &Path) -> StorageResult<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::other("Expected an ordinary JSONL file").into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn matches(file: &mut fs::File, expected: &[u8]) -> io::Result<bool> {
    if file.metadata()?.len() != expected.len() as u64 {
        return Ok(false);
    }
    let mut buf = [0; 16 * 1024];
    for chunk in expected.chunks(buf.len()) {
        if let Err(error) = file.read_exact(&mut buf[..chunk.len()]) {
            return if error.kind() == io::ErrorKind::UnexpectedEof {
                Ok(false)
            } else {
                Err(error)
            };
        }
        if chunk != &buf[..chunk.len()] {
            return Ok(false);
        }
    }
    Ok(file.read(&mut buf[..1])? == 0)
}

impl Publication {
    pub(crate) fn prepare(library: &Library, id: Uuid, at: f64) -> StorageResult<Option<Self>> {
        let package = archive::package(&library.folder, id);
        let journal_path = package.join("feed-journal.jsonl");
        if !ordinary(&journal_path)? {
            return Ok(None);
        }
        let journal = fs::read(journal_path)?;
        let path = library.feed_path(id);
        let output = ordinary(&path)?.then(|| fs::read(path)).transpose()?;
        let entries = Feed::decode(&journal)?;
        let cursor = Feed::cursor_for(&entries, output.as_deref().unwrap_or_default())?;
        let (suffix, next) = Feed::suffix(&entries, cursor, at)?;
        Ok(Some(Self {
            journal,
            output,
            suffix,
            pending: next.0 < entries.len(),
        }))
    }

    /// Keep the serialized append tiny. A changed prefix goes back through
    /// validation, including same-size external rewrites and new partial tails.
    pub(crate) fn publish(self, library: &Library, id: Uuid) -> StorageResult<bool> {
        let path = archive::package(&library.folder, id).join("feed-journal.jsonl");
        if !ordinary(&path)? {
            return Ok(false); // moved to the Bin since discovery
        }
        let _edit = archive::session_edit(&library.folder, id)?;
        if !matches(&mut fs::File::open(path)?, &self.journal)? {
            return Ok(true);
        }
        let output = library.feed_path(id);
        if ordinary(&output)? != self.output.is_some() {
            return Ok(true);
        }
        let existing = self.output.as_deref();
        if existing.is_none() && self.suffix.is_empty() {
            return Ok(self.pending);
        }
        let mut file = fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(existing.is_none())
            .open(output)?;
        if let Some(bytes) = existing
            && !matches(&mut file, bytes)?
        {
            return Ok(true);
        }
        file.write_all(&self.suffix)?;
        Ok(self.pending)
    }
}
