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
    prefix: String,
}
impl Cache {
    pub fn new(directory: &Path, key: &[u8; 32]) -> io::Result<Self> {
        let dir = directory.join("pwq-reader-v1");
        fs::create_dir_all(&dir)?;
        let key = LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| invalid())?,
        );
        Ok(Self {
            dir,
            key,
            prefix: String::new(),
        })
    }
    // Existing installations keep their original unprefixed cache. Subsequent
    // workspaces get separate authenticated names, including for offline edits.
    #[cfg(feature = "server-client")]
    pub fn scoped(&self, original: &str, target: &str) -> io::Result<Self> {
        let first = match self.read::<String>("primary")? {
            Some(scope) => scope,
            None if original == target => original.to_owned(),
            None => {
                self.write("primary", &original)?;
                original.to_owned()
            }
        };
        Ok(Self {
            dir: self.dir.clone(),
            key: self.key.clone(),
            prefix: if first == target {
                String::new()
            } else {
                format!("{target}-")
            },
        })
    }
    fn filename(&self, name: &str) -> String {
        match name {
            "account" | "primary" => name.to_owned(),
            _ => format!("{}{name}", self.prefix),
        }
    }
    pub fn clear(&mut self) -> io::Result<()> {
        self.prefix.clear();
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
            let Some(name) = name
                .to_str()
                .and_then(|n| n.strip_prefix(&self.prefix))
                .filter(|n| n.len() == 64)
            else {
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
        let name = self.filename(name);
        let mut bytes = match fs::read(self.dir.join(&name)) {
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
        let name = self.filename(name);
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

/// Encrypted device-only journal files, isolated from transcript cache eviction.
#[cfg(feature = "server-client")]
pub struct JournalStore(Cache);

#[cfg(feature = "server-client")]
impl std::fmt::Debug for JournalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JournalStore").finish_non_exhaustive()
    }
}

#[cfg(feature = "server-client")]
impl JournalStore {
    /// Open a store with the platform-protected device key.
    /// # Errors
    /// Fails when the private directory or key is unavailable.
    pub fn open(directory: &Path, key: &[u8; 32]) -> io::Result<Self> {
        let master = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
        let journal = ring::hmac::sign(&master, b"pwq-reader-v1/journal");
        Ok(Self(Cache::new(
            &directory.join("journals"),
            journal.as_ref().try_into().map_err(|_| invalid())?,
        )?))
    }

    /// Read only the requested account and campaign.
    /// # Errors
    /// Returns an error on authentication, format or storage failure.
    pub fn load<T: serde::de::DeserializeOwned>(&self, scope: &str) -> io::Result<Option<T>> {
        self.0.read(&digest(scope.as_bytes()))
    }

    /// Atomically replace one private journal.
    /// # Errors
    /// Returns an error if the new data cannot be encoded or persisted.
    pub fn save(&self, scope: &str, data: &impl Serialize) -> io::Result<()> {
        self.0.write(&digest(scope.as_bytes()), data)
    }
}

#[cfg(all(test, feature = "server-client"))]
#[test]
fn private_books_are_isolated_and_authenticated() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let book = JournalStore::open(dir.path(), &[1; 32])?;
    book.save("room/one", &"lantern")?;
    assert_eq!(book.load::<String>("room/two")?, None);
    assert_eq!(book.load::<String>("room/one")?.as_deref(), Some("lantern"));
    assert!(
        JournalStore::open(dir.path(), &[2; 32])?
            .load::<String>("room/one")
            .is_err()
    );
    Ok(())
}
