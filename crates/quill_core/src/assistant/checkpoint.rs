//! Receipts contain only line IDs and content digests. Suggestions remain
//! in memory. An explicit rerun regenerates proposals after a restart.
use super::{review::NEIGHBOURS, Row};
use crate::{archive, references::Library, StorageResult};
use ring::digest::{Context, SHA256};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(super) struct Checkpoint {
    path: PathBuf,
    saved: BTreeMap<Uuid, String>,
    pending: BTreeMap<Uuid, String>,
}

impl Checkpoint {
    pub fn load(
        folder: &Path,
        input: &Value,
        system: &str,
        campaign: &Value,
        selected: &[Row],
        related: &[&Row],
        library: &Library,
    ) -> StorageResult<Self> {
        let path = folder.join("AIReviewReceipts.json");
        let raw = archive::read_json(&path)?;
        let saved = if raw.is_null() {
            BTreeMap::new()
        } else {
            serde_json::from_value(raw)?
        };
        // Context changes invalidate receipts conservatively. Hash optional
        // evidence once, irrespective of how the pending rows are rebatched.
        // Never hash the entire input, which also contains the provider key.
        let active: Vec<_> = library.documents.iter().filter(|doc| doc.active).collect();
        let common = hash(&(
            system,
            campaign,
            &input["provider"],
            &input["model"],
            &input["session"],
            input["prompt"].as_str().unwrap_or("").trim(),
            input["history"] == true,
            input["references"] == true,
            related,
            active,
        ))?;
        // Keep existing receipts valid when a default port is saved explicitly.
        let common = match super::LOCAL_SERVERS
            .iter()
            .find(|&&(id, _)| input["provider"] == id)
        {
            Some(&(_, default))
                if input["localPort"]
                    .as_u64()
                    .is_some_and(|p| p != u64::from(default)) =>
            {
                hash(&(&common, &input["localPort"]))?
            }
            _ => common,
        };
        let rows = selected
            .iter()
            .map(hash)
            .collect::<StorageResult<Vec<_>>>()?;
        let mut pending = BTreeMap::new();
        for (i, row) in selected.iter().enumerate() {
            let context = &rows[i.saturating_sub(NEIGHBOURS)..(i + NEIGHBOURS + 1).min(rows.len())];
            let digest = hash(&(&common, &rows[i], context))?;
            if input["forceReview"] == true || saved.get(&row.id) != Some(&digest) {
                pending.insert(row.id, digest);
            }
        }
        Ok(Self {
            path,
            saved,
            pending,
        })
    }
    pub fn pending(&self, row: &Row) -> bool {
        self.pending.contains_key(&row.id)
    }

    pub fn commit(&mut self, chunk: &[&Row]) -> StorageResult<()> {
        for row in chunk {
            if let Some(digest) = self.pending.remove(&row.id) {
                self.saved.insert(row.id, digest);
            }
        }
        archive::write_json(&self.path, &serde_json::to_value(&self.saved)?)
    }
}

// Stream larger campaigns into the digest instead of duplicating their texts.
fn hash<T: Serialize>(value: &T) -> StorageResult<String> {
    struct Sink(Context);
    impl std::io::Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut sink = Sink(Context::new(&SHA256));
    serde_json::to_writer(&mut sink, value)?;
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for b in sink.0.finish().as_ref() {
        write!(&mut hex, "{b:02x}")?;
    }
    Ok(hex)
}
