//! Prepare a delayed or interrupted publication away from GPUI. The worker
//! never writes. At most one session's byte snapshots cross back to the writer.

use super::*;
use std::io::{BufRead, BufReader, Read, Write};

/// Discovery normally compares identical JSON bytes. Validate the typed
/// envelope but avoid constructing two JSON trees and the writer's indexes.
/// Older feeds may have different whitespace or field ordering.
pub(super) fn complete(journal: &Path, output: &Path) -> StorageResult<bool> {
    if !ordinary(journal)? {
        return Ok(false);
    }
    let mut entries = BufReader::new(fs::File::open(journal)?);
    let mut rows = if ordinary(output)? {
        Some(BufReader::new(fs::File::open(output)?))
    } else {
        None
    };
    let mut entry = Vec::new();
    let mut row = Vec::new();
    loop {
        entry.clear();
        entries.read_until(b'\n', &mut entry)?;
        if !entry.ends_with(b"\n") {
            return match rows {
                Some(mut rows) => Ok(rows.fill_buf()?.is_empty()),
                None => Ok(true),
            };
        }
        if entry.len() == 1 {
            continue;
        }
        let Some(rows) = rows.as_mut() else {
            return Ok(false);
        };
        row.clear();
        rows.read_until(b'\n', &mut row)?;
        let Some(raw) = row.strip_suffix(b"\n") else {
            return Ok(false);
        };
        let record = serde_json::from_slice::<JournalEntry<&serde_json::value::RawValue>>(&entry)?
            .record
            .get();
        if raw != record.as_bytes()
            && serde_json::from_slice::<Value>(raw)? != serde_json::from_str::<Value>(record)?
        {
            return Ok(false);
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum PublicationStatus {
    Complete,
    Retry,
    // After a clock adjustment, an old journal can block for hours or days.
    // Its records are durable and will also be rediscovered on next open.
    Deferred(f64),
}

pub(crate) struct Publication {
    journal: Vec<u8>,
    output: Option<Vec<u8>>,
    suffix: Vec<u8>,
    status: PublicationStatus,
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
            status: match entries.get(next.0) {
                None => PublicationStatus::Complete,
                // Allow normal three-second speech delays to drain on quit.
                Some(entry) if entry.publish_at <= at + 5. => PublicationStatus::Retry,
                Some(entry) => PublicationStatus::Deferred(entry.publish_at),
            },
        }))
    }

    /// Keep the serialized append tiny. A changed prefix goes back through
    /// validation, including same-size external rewrites and new partial tails.
    pub(crate) fn publish(self, library: &Library, id: Uuid) -> StorageResult<PublicationStatus> {
        let path = archive::package(&library.folder, id).join("feed-journal.jsonl");
        if !ordinary(&path)? {
            return Ok(PublicationStatus::Complete); // moved to the Bin since discovery
        }
        let _edit = archive::session_edit(&library.folder, id)?;
        if !matches(&mut fs::File::open(path)?, &self.journal)? {
            return Ok(PublicationStatus::Retry);
        }
        let output = library.feed_path(id);
        if ordinary(&output)? != self.output.is_some() {
            return Ok(PublicationStatus::Retry);
        }
        let existing = self.output.as_deref();
        if existing.is_none() && self.suffix.is_empty() {
            return Ok(self.status);
        }
        let mut file = fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(existing.is_none())
            .open(output)?;
        if let Some(bytes) = existing
            && !matches(&mut file, bytes)?
        {
            return Ok(PublicationStatus::Retry);
        }
        file.write_all(&self.suffix)?;
        Ok(self.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_legacy_order_and_skip_only_unterminated_private_records() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let journal = tmp.path().join("journal");
        let feed = tmp.path().join("feed");
        let row = json!({"seq":1,"type":"correction","ref":1,"text":"Bridge"});
        let encoded = encoded(&JournalEntry {
            line_id: Uuid::new_v4(),
            record: row,
            line: None,
            edit_group: None,
            publish_at: 0.,
        })?;
        fs::write(&journal, [encoded.as_slice(), b"\n{unfinished"].concat())?;
        assert!(!complete(&journal, &feed)?);
        let legacy = b"{ \"type\":\"correction\", \"seq\":1, \"text\":\"Bridge\", \"ref\":1 }\r\n";
        fs::write(&feed, legacy)?;
        assert!(complete(&journal, &feed)?);
        assert_eq!(fs::read(&feed)?, legacy);
        fs::write(&feed, &legacy[..legacy.len() - 1])?;
        assert!(!complete(&journal, &feed)?);
        fs::write(&feed, [legacy.as_slice(), b"{extra"].concat())?;
        assert!(!complete(&journal, &feed)?);
        fs::write(&feed, legacy)?;
        fs::write(&journal, [encoded.as_slice(), b"{}\n"].concat())?;
        assert!(!complete(&journal, &feed)?);
        fs::write(&journal, b"{}\n")?;
        assert!(complete(&journal, &feed).is_err());
        Ok(())
    }
}
