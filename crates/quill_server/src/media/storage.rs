//! A key is always derived from the upload UUID, byte offset and SHA-256.
//! The configured storage root is trusted. Never traverse links below it.
use super::*;
use opendal_core::Operator;
mod inflight;
mod s3;
#[cfg(unix)]
use std::io;

pub(super) enum Storage {
    #[cfg(unix)]
    Local(std::fs::File),
    Objects(Operator, inflight::Reads),
}

impl Storage {
    fn objects(store: Operator) -> Self {
        Self::Objects(store, inflight::Reads::default())
    }

    pub(super) fn open() -> ApiResult<Self> {
        match env::var("PWQ_S3_BUCKET") {
            Ok(bucket) => return s3::open(&bucket).map(Self::objects),
            Err(env::VarError::NotPresent) => {}
            Err(env::VarError::NotUnicode(_)) => return Err(unavailable()),
        }
        let root = env::var_os("PWQ_MEDIA_DIR").unwrap_or_else(|| "./data/media".into());
        std::fs::create_dir_all(&root)?;
        #[cfg(unix)]
        {
            Ok(Self::Local(disk::open(&root)?))
        }
        #[cfg(not(unix))]
        {
            filesystem(std::path::Path::new(&root)).map(Self::objects)
        }
    }

    pub(super) async fn write(
        &'static self,
        id: Uuid,
        start: i64,
        digest: &str,
        data: Bytes,
    ) -> ApiResult<()> {
        if !probe::ready()
            || start < 0
            || !valid_digest(digest)
            || !(1..=CHUNK).contains(&data.len())
        {
            return Err(unavailable());
        }
        match self {
            #[cfg(unix)]
            Self::Local(root) => {
                let name = format!("{start}-{digest}");
                tokio::task::spawn_blocking(move || disk::write(root, id, &name, &data))
                    .await
                    .map_err(|_| unavailable())??;
            }
            Self::Objects(store, _) => {
                store
                    .write(&key(id, start, digest), data)
                    .await
                    .map_err(|_| unavailable())?;
            }
        }
        Ok(())
    }

    pub(super) async fn verified(
        &'static self,
        id: Uuid,
        start: i64,
        len: i64,
        digest: &str,
    ) -> ApiResult<Bytes> {
        if !probe::ready()
            || start < 0
            || !(1..=CHUNK as i64).contains(&len)
            || !valid_digest(digest)
        {
            return Err(unavailable());
        }
        let checked = |data: Bytes| {
            if data.len() != len as usize || checksum(&data) != digest {
                return Err(unavailable());
            }
            Ok(data)
        };
        match self {
            #[cfg(unix)]
            Self::Local(root) => {
                let name = format!("{start}-{digest}");
                let data =
                    tokio::task::spawn_blocking(move || disk::read(root, id, &name, len as usize))
                        .await
                        .map_err(|_| unavailable())??;
                checked(data)
            }
            Self::Objects(store, active) => {
                let object = (key(id, start, digest), len as u64);
                active
                    .read(&object, async {
                        checked(read_object(store, &object.0, object.1).await?)
                    })
                    .await
            }
        }
    }

    pub(super) async fn remove(&'static self, id: Uuid, start: i64, digest: &str) -> ApiResult<()> {
        if start < 0 || !valid_digest(digest) {
            return Err(unavailable());
        }
        match self {
            #[cfg(unix)]
            Self::Local(root) => {
                let name = format!("{start}-{digest}");
                tokio::task::spawn_blocking(move || disk::remove(root, id, &name))
                    .await
                    .map_err(|_| unavailable())??;
            }
            // OpenDAL single-object deletion succeeds for absent keys.
            Self::Objects(store, _) => store
                .delete(&key(id, start, digest))
                .await
                .map_err(|_| unavailable())?,
        }
        Ok(())
    }

    pub(super) async fn inventory(&'static self) -> ApiResult<Vec<String>> {
        match self {
            #[cfg(unix)]
            Self::Local(root) => Ok(tokio::task::spawn_blocking(move || disk::inventory(root))
                .await
                .map_err(|_| unavailable())??),
            Self::Objects(store, _) => {
                let mut entries = store
                    .lister_with("audio/")
                    .recursive(true)
                    .await
                    .map_err(|_| unavailable())?;
                let mut keys = Vec::new();
                while let Some(entry) = entries.next().await {
                    let entry = entry.map_err(|_| unavailable())?;
                    if !entry.metadata().is_dir() {
                        keys.push(entry.path().to_owned());
                    }
                }
                Ok(keys)
            }
        }
    }
}

// Read one byte beyond the expected size to reject overlong objects without
// buffering arbitrarily large responses or racing a separate HEAD request.
pub(super) async fn read_object(store: &Operator, path: &str, len: u64) -> ApiResult<Bytes> {
    let data = store
        .read_with(path)
        .limit(len + 1)
        .await
        .map_err(|_| unavailable())?;
    if data.len() as u64 != len {
        return Err(unavailable());
    }
    Ok(data.to_bytes())
}

#[cfg(any(not(unix), test))]
fn filesystem(root: &std::path::Path) -> ApiResult<Operator> {
    opendal::install_default();
    let staging = root.join(".staging");
    let fs = opendal::services::Fs::default()
        .root(root.to_str().ok_or_else(unavailable)?)
        .atomic_write_dir(staging.to_str().ok_or_else(unavailable)?);
    Operator::new(fs).map_err(|_| unavailable())
}

fn valid_digest(d: &str) -> bool {
    d.len() == 64
        && d.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(unix)]
mod disk {
    use super::*;
    use rustix::{
        fs::{AtFlags, Dir, Mode, OFlags, mkdirat, openat, renameat, unlinkat},
        io::Errno,
    };
    use std::{
        fs::File,
        io::{Read, Write},
    };

    const DIR: OFlags = OFlags::DIRECTORY
        .union(OFlags::RDONLY)
        .union(OFlags::CLOEXEC)
        .union(OFlags::NOFOLLOW);

    pub(super) fn open(root: &std::ffi::OsStr) -> io::Result<File> {
        let base = File::from(rustix::fs::open(root, DIR, Mode::empty())?);
        directory(&base, "audio", true)
    }
    fn directory(root: &File, name: &str, create: bool) -> io::Result<File> {
        if create {
            match mkdirat(root, name, Mode::RWXU) {
                Ok(()) => root.sync_all()?,
                Err(Errno::EXIST) => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(File::from(openat(root, name, DIR, Mode::empty())?))
    }
    fn unlink(dir: &File, name: &str) -> io::Result<()> {
        match unlinkat(dir, name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
    pub(super) fn write(root: &File, id: Uuid, name: &str, data: &[u8]) -> io::Result<()> {
        let dir = directory(root, &id.to_string(), true)?;
        // A blocking filesystem task can outlive its HTTP request and SQL
        // transaction. Keep staging, rename and cleanup serialized on disk.
        dir.lock()?;
        // An interrupted upload can leave this exact staging name behind.
        let part = format!("{name}.part");
        unlink(&dir, &part)?;
        let mut out = File::from(openat(
            &dir,
            part.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::WRONLY | OFlags::NOFOLLOW,
            Mode::RUSR | Mode::WUSR,
        )?);
        out.write_all(data)?;
        out.sync_all()?;
        renameat(&dir, part.as_str(), &dir, name)?;
        dir.sync_all()
    }
    pub(super) fn read(root: &File, id: Uuid, name: &str, len: usize) -> io::Result<Bytes> {
        let dir = directory(root, &id.to_string(), false)?;
        let file = File::from(openat(
            &dir,
            name,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )?);
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("Unexpected chunk type"));
        }
        let mut data = Vec::with_capacity(len);
        file.take(len as u64 + 1).read_to_end(&mut data)?;
        Ok(data.into())
    }
    pub(super) fn remove(root: &File, id: Uuid, name: &str) -> io::Result<()> {
        let dir = match directory(root, &id.to_string(), false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        dir.lock()?;
        unlink(&dir, &format!("{name}.part"))?;
        unlink(&dir, name)?;
        dir.sync_all()
    }
    pub(super) fn inventory(root: &File) -> io::Result<Vec<String>> {
        let mut keys = Vec::new();
        for entry in Dir::read_from(root)? {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy();
            if id == "." || id == ".." {
                continue;
            }
            if Uuid::parse_str(&id).is_err() {
                keys.push(format!("audio/{id}"));
                continue;
            }
            let dir = directory(root, &id, false)?;
            for item in Dir::read_from(&dir)? {
                let item = item?;
                let name = item.file_name().to_string_lossy();
                if name != "." && name != ".." {
                    keys.push(format!("audio/{id}/{name}"))
                }
            }
        }
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn portable_filesystem_reuses_existing_keys_and_rejects_wrong_lengths() {
        let root = tempfile::tempdir().expect("temporary media directory");
        let id = Uuid::new_v4();
        let bytes = b"sample audio";
        let name = key(id, 0, &checksum(bytes));
        let path = root.path().join(&name);
        std::fs::create_dir_all(path.parent().expect("upload directory")).expect("create upload");
        std::fs::write(&path, bytes).expect("legacy chunk");

        let store = filesystem(root.path()).expect("portable filesystem");
        let len = bytes.len() as u64;
        assert_eq!(
            read_object(&store, &name, len)
                .await
                .expect("read")
                .as_ref(),
            bytes
        );
        assert!(read_object(&store, &name, len - 1).await.is_err());
        assert!(read_object(&store, &name, len + 1).await.is_err());
        let next = key(id, len as i64, &checksum(b"next"));
        store.write(&next, "next").await.expect("write");
        assert_eq!(
            std::fs::read(root.path().join(&next)).expect("read back"),
            b"next"
        );
        store.delete(&next).await.expect("delete");
        store.delete(&next).await.expect("retry delete");
        let keys: Vec<_> = store
            .list_with("audio/")
            .recursive(true)
            .await
            .expect("inventory")
            .into_iter()
            .filter(|e| !e.metadata().is_dir())
            .map(|e| e.path().to_owned())
            .collect();
        assert_eq!(keys, [name]);
    }
}
