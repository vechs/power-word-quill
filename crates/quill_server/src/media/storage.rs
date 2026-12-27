//! A key is always derived from the upload UUID, byte offset and SHA-256.
//! The configured storage root is trusted. Never traverse links below it.
use super::*;
use futures_util::TryStreamExt;
#[cfg(unix)]
use std::io;

pub(super) enum Storage {
    #[cfg(unix)]
    Local(std::fs::File),
    Objects(Box<dyn ObjectStore>),
}

impl Storage {
    pub(super) fn open() -> ApiResult<Self> {
        if let Ok(bucket) = env::var("PWQ_S3_BUCKET") {
            let client = AmazonS3Builder::from_env()
                .with_bucket_name(bucket)
                // Cleanup authorises one immutable chunk at a time. Preserve the
                // single-object DELETE contract on S3-compatible stores.
                .with_disable_bulk_delete(true)
                .build()
                .map_err(|_| unavailable())?;
            return Ok(Self::Objects(Box::new(client)));
        }
        let root = env::var_os("PWQ_MEDIA_DIR").unwrap_or_else(|| "./data/media".into());
        std::fs::create_dir_all(&root)?;
        #[cfg(unix)]
        {
            Ok(Self::Local(disk::open(&root)?))
        }
        #[cfg(not(unix))]
        {
            Ok(Self::Objects(Box::new(
                object_store::local::LocalFileSystem::new_with_prefix(root)
                    .map_err(|_| unavailable())?,
            )))
        }
    }

    pub(super) async fn write(
        &'static self,
        id: Uuid,
        start: i64,
        digest: &str,
        data: Bytes,
    ) -> ApiResult<()> {
        if !probe::ready() {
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
            Self::Objects(store) => {
                store
                    .put(&key(id, start, digest), data.into())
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
        if !probe::ready() || !(1..=CHUNK as i64).contains(&len) || !valid_digest(digest) {
            return Err(unavailable());
        }
        let data = match self {
            #[cfg(unix)]
            Self::Local(root) => {
                let name = format!("{start}-{digest}");
                tokio::task::spawn_blocking(move || disk::read(root, id, &name, len as usize))
                    .await
                    .map_err(|_| unavailable())??
            }
            Self::Objects(store) => {
                let result = store
                    .get(&key(id, start, digest))
                    .await
                    .map_err(|_| unavailable())?;
                if result.meta.size != len as u64 {
                    return Err(unavailable());
                }
                result.bytes().await.map_err(|_| unavailable())?
            }
        };
        if data.len() != len as usize || checksum(&data) != digest {
            return Err(unavailable());
        }
        Ok(data)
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
            Self::Objects(store) => match store.delete(&key(id, start, digest)).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => (),
                Err(_) => return Err(unavailable()),
            },
        }
        Ok(())
    }

    pub(super) async fn inventory(&'static self) -> ApiResult<Vec<String>> {
        match self {
            #[cfg(unix)]
            Self::Local(root) => Ok(tokio::task::spawn_blocking(move || disk::inventory(root))
                .await
                .map_err(|_| unavailable())??),
            Self::Objects(store) => store
                .list(Some(&Key::from("audio")))
                .map_ok(|m| m.location.to_string())
                .try_collect()
                .await
                .map_err(|_| unavailable()),
        }
    }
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
