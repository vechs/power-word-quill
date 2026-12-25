//! Encrypt the identity, catalog, overrides and opened sessions separately.
//! The OS supplies a persistent random master key. Authenticate the file name
//! as well as its contents so a cache entry cannot be substituted for another.
use super::{wire::*, *};
use ring::aead::{self, Aad, LessSafeKey, Nonce};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Pair {
    pub identity: Identity,
    pub endpoint: Endpoint,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Saved {
    pub revision: String,
    pub lines: Vec<Line>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Index {
    pub catalog: Option<Catalog>,
    pub colours: BTreeMap<String, u8>,
}
pub(super) struct Cache {
    dir: PathBuf,
    key: LessSafeKey,
}
impl Cache {
    pub fn new(directory: &Path, key: &[u8; 32]) -> io::Result<Self> {
        let dir = directory.join("pwq-reader-v1");
        fs::create_dir_all(&dir)?;
        let key = LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| invalid())?,
        );
        Ok(Self { dir, key })
    }
    pub fn clear(&self) -> io::Result<()> {
        for item in fs::read_dir(&self.dir)? {
            let item = item?;
            if item.file_type()?.is_file() {
                fs::remove_file(item.path())?;
            }
        }
        Ok(())
    }
    pub fn retain(&self, catalog: &Catalog) -> io::Result<Vec<String>> {
        let ids: BTreeMap<_, _> = catalog
            .sessions
            .iter()
            .map(|s| (digest(s.id.as_bytes()), s.id.clone()))
            .collect();
        let mut cached = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|n| n.len() == 64) else {
                continue;
            };
            if let Some(id) = ids.get(name) {
                cached.push(id.clone());
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(cached)
    }
    pub fn read<T: serde::de::DeserializeOwned>(&self, name: &str) -> io::Result<Option<T>> {
        let mut bytes = match fs::read(self.dir.join(name)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let (nonce, cipher) = bytes.split_at_mut_checked(12).ok_or_else(invalid)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| invalid())?;
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(name.as_bytes()), cipher)
            .map_err(|_| invalid())?;
        Ok(Some(serde_json::from_slice(plain)?))
    }
    pub fn write(&self, name: &str, data: &impl Serialize) -> io::Result<()> {
        let nonce = random()?;
        let mut bytes = nonce.to_vec();
        serde_json::to_writer(&mut bytes, data)?;
        let tag = self
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(name.as_bytes()),
                &mut bytes[12..],
            )
            .map_err(|_| invalid())?;
        bytes.extend_from_slice(tag.as_ref());
        atomic(&self.dir.join(name), &bytes)
    }
}
