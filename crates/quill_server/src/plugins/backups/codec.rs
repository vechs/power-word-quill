//! The legacy gzip contract. Only ordinary authored title and text survive.
use super::*;
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    io::{Read, Write},
};

pub(super) const MAX_OBJECT: usize = 32 * 1024 * 1024;
pub(super) const MAX_PLAIN: usize = 128 * 1024 * 1024;
pub(super) const LARGE: ApiError =
    ApiError(StatusCode::PAYLOAD_TOO_LARGE, "Snapshot exceeds size limit");
pub(super) const BROKEN: ApiError =
    ApiError(StatusCode::BAD_GATEWAY, "Snapshot verification failed");

#[derive(Serialize, Deserialize)]
pub(super) struct Body {
    pub(super) title: String,
    pub(super) text: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Document {
    pub(super) id: Uuid,
    pub(super) kind: String,
    pub(super) version: i64,
    pub(super) body: Body,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    pub(super) version: u8,
    pub(super) workspace: Uuid,
    pub(super) campaign: Uuid,
    pub(super) documents: Vec<Document>,
}

fn validate(snapshot: &Snapshot) -> ApiResult<()> {
    let mut ids = HashSet::new();
    for document in &snapshot.documents {
        let b = &document.body;
        if !matches!(document.kind.as_str(), "note" | "knowledge" | "handout")
            || !ids.insert(document.id)
            || b.title.trim().is_empty()
            || b.title.len() > 240
            || b.title.contains('\0')
            || b.text.trim().is_empty()
            || b.text.len() > 1_048_576
            || b.text.contains('\0')
        {
            return Err(BROKEN);
        }
    }
    Ok(())
}

fn digest(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut hash = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(&mut hash, "{byte:02x}").expect("writing to String");
    }
    hash
}

pub(super) fn encode(snapshot: &Snapshot) -> ApiResult<(Vec<u8>, String)> {
    validate(snapshot)?;
    let mut out = GzEncoder::new(Vec::new(), Compression::default());
    let mut plain = 0;
    // Stream encoded rows rather than allocating a second large JSON array.
    struct Writer<'a>(&'a mut GzEncoder<Vec<u8>>, &'a mut usize);
    impl Write for Writer<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.len() > MAX_PLAIN - *self.1 || self.0.get_ref().len() > MAX_OBJECT {
                return Err(io::Error::other("Snapshot too large"));
            }
            let n = self.0.write(buf)?;
            *self.1 += n;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }
    serde_json::to_writer(Writer(&mut out, &mut plain), snapshot).map_err(|_| LARGE)?;
    let bytes = out.finish()?;
    if bytes.len() > MAX_OBJECT {
        return Err(LARGE);
    }
    let hash = digest(&bytes);
    Ok((bytes, hash))
}

pub(super) fn decode(meta: &Meta, bytes: &[u8]) -> ApiResult<Vec<Document>> {
    if bytes.len() != meta.size || digest(bytes) != meta.digest {
        return Err(BROKEN);
    }
    let mut plain = Vec::new();
    MultiGzDecoder::new(bytes)
        .take((MAX_PLAIN + 1) as u64)
        .read_to_end(&mut plain)
        .map_err(|_| BROKEN)?;
    if plain.len() > MAX_PLAIN {
        return Err(LARGE);
    }
    let snapshot: Snapshot = serde_json::from_slice(&plain).map_err(|_| BROKEN)?;
    if snapshot.version != 1
        || snapshot.workspace != meta.scope.workspace
        || snapshot.campaign != meta.scope.campaign
    {
        return Err(BROKEN);
    }
    validate(&snapshot)?;
    Ok(snapshot.documents)
}
