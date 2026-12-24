//! Pinned whisper.cpp models shared by packaging and explicit in-app downloads.

use ring::digest::{Context, SHA256};
use serde::Deserialize;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

#[derive(Deserialize)]
struct Catalogue {
    base: String,
    models: [Model; 4],
}

static CATALOGUE: LazyLock<Catalogue> = LazyLock::new(|| {
    serde_json::from_str(include_str!("models.json")).expect("bundled model catalogue")
});

/// A model with a fixed upstream revision, file length and digest.
#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Model {
    /// Whisper size or variant name.
    pub name: String,
    /// Package and local download filename.
    pub file: String,
    /// Expected download length.
    pub bytes: u64,
    sha256: String,
}

/// Models in picker order, starting with the default English Small.
pub fn presets() -> &'static [Model; 4] {
    &CATALOGUE.models
}

impl Model {
    /// Device-local path, outside signed bundles and campaign archives.
    pub fn local_path(&self) -> Option<PathBuf> {
        dirs::data_local_dir().map(|dir| dir.join("power-word-quill/models").join(&self.file))
    }

    /// Fetch on a worker only after an explicit choice. Return false from
    /// the progress callback to cancel, including when the dialog closes.
    ///
    /// # Errors
    /// Fails on network, verification or storage errors, or cancellation.
    pub fn download(&'static self, progress: impl FnMut(u8) -> bool) -> io::Result<PathBuf> {
        let path = self
            .local_path()
            .ok_or_else(|| io::Error::other("No local data folder"))?;
        let client = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build()
            .new_agent();
        let mut response = client
            .get(format!("{}{}", CATALOGUE.base, self.file))
            .call()
            .map_err(io::Error::other)?;
        self.install(&path, response.body_mut().as_reader(), progress)?;
        Ok(path)
    }

    fn install(
        &self,
        path: &Path,
        mut source: impl Read,
        mut progress: impl FnMut(u8) -> bool,
    ) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing model directory"))?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        let mut digest = Context::new(&SHA256);
        let mut buffer = vec![0; 128 * 1024];
        let mut total = 0u64;
        loop {
            if !progress((total * 100 / self.bytes) as u8) {
                return Err(io::Error::other("Download cancelled"));
            }
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.bytes {
                return Err(io::Error::other("Unexpected model size"));
            }
            file.write_all(&buffer[..n])?;
            digest.update(&buffer[..n]);
        }
        use std::fmt::Write as _;
        let mut hex = String::with_capacity(64);
        for byte in digest.finish().as_ref() {
            write!(&mut hex, "{byte:02x}").expect("writing to a string");
        }
        if total != self.bytes || hex != self.sha256 {
            return Err(io::Error::other("Model verification failed"));
        }
        file.as_file().sync_all()?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_models_have_distinct_pinned_files() {
        assert_eq!(
            presets().each_ref().map(|m| m.name.as_str()),
            ["Small", "Medium", "Turbo", "Large"]
        );
        for preset in presets() {
            assert!(preset.file.starts_with("ggml-") && preset.file.ends_with(".bin"));
            assert_eq!(preset.sha256.len(), 64);
            assert!(preset.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        assert!(presets()
            .windows(2)
            .all(|pair| pair[0].bytes < pair[1].bytes && pair[0].file != pair[1].file));
    }

    #[test]
    fn only_complete_verified_downloads_replace_a_model() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("model.bin");
        fs::write(&path, b"prior")?;
        let model = Model {
            name: "test".into(),
            file: "model.bin".into(),
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        for source in ["ab", "abd", "abcd"] {
            assert!(model.install(&path, source.as_bytes(), |_| true).is_err());
        }
        assert!(model.install(&path, &b"abc"[..], |_| false).is_err());
        assert_eq!(fs::read(&path)?, b"prior");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        model.install(&path, &b"abc"[..], |_| true)?;
        assert_eq!(fs::read(path)?, b"abc");
        Ok(())
    }
}
