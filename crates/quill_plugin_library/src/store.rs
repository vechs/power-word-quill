use super::{Catalog, Entry, Error, catalog::Package};
use quill_design::plugins::Page;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

impl Catalog {
    pub(crate) fn find(&self, id: &str) -> Option<&Package> {
        self.entries.iter().find(|p| p.id == id)
    }
}

impl Package {
    pub(crate) fn follows(&self, old: &Self) -> Result<(), Error> {
        if self.publisher != old.publisher
            || self.official != old.official
            || self.version()? < old.version()?
            || (self.version == old.version && self.sha256 != old.sha256)
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

const MAX_BYTES: u64 = 3 * 1024 * 1024;
const MAX_INSTALLED: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Installed {
    package: Package,
    enabled: bool,
    revision: u64,
    settings: BTreeMap<String, Value>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    generation: u64,
    catalog: Catalog,
    installed: BTreeMap<String, Installed>,
}

impl State {
    fn read(dir: &Path) -> Result<Self, Error> {
        let path = dir.join("library.json");
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    generation: 0,
                    catalog: Catalog::offline()?,
                    installed: BTreeMap::new(),
                });
            }
            Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES => {}
            _ => return Err(Error::Storage),
        }
        let state: Self = serde_json::from_reader(
            File::open(path)
                .map_err(|_| Error::Storage)?
                .take(MAX_BYTES + 1),
        )
        .map_err(|_| Error::Invalid)?;
        state.check()?;
        Ok(state)
    }

    fn check(&self) -> Result<(), Error> {
        self.catalog.check()?;
        if self.installed.len() > MAX_INSTALLED {
            return Err(Error::Full);
        }
        for (id, item) in &self.installed {
            if *id != item.package.id || item.revision > self.generation {
                return Err(Error::Invalid);
            }
            item.package.check()?;
            item.package.pages(item.revision, &item.settings)?;
            if let Some(latest) = self.catalog.find(id) {
                latest.follows(&item.package)?;
            }
        }
        Ok(())
    }
}

/// An on-device snapshot. Clones can render independently but stale writes fail.
#[derive(Clone)]
pub struct Library {
    dir: PathBuf,
    state: State,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library")
            .field("installed", &self.state.installed.len())
            .finish_non_exhaustive()
    }
}

impl Library {
    /// Open an app-owned private directory, falling back to bundled choices on first use.
    /// # Errors
    /// Returns an error on an unreadable or invalid existing snapshot.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        Ok(Self {
            dir: dir.to_owned(),
            state: State::read(dir)?,
        })
    }

    fn change(&mut self, edit: impl FnOnce(&mut State) -> Result<(), Error>) -> Result<(), Error> {
        let mut next = self.state.clone();
        next.generation = next.generation.checked_add(1).ok_or(Error::Full)?;
        edit(&mut next)?;
        next.check()?;
        let bytes = serde_json::to_vec(&next).map_err(|_| Error::Invalid)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Full);
        }
        fs::create_dir_all(&self.dir).map_err(|_| Error::Storage)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join("library.lock"))
            .map_err(|_| Error::Storage)?;
        lock.try_lock().map_err(|_| Error::Stale)?;
        if State::read(&self.dir)?.generation != self.state.generation {
            return Err(Error::Stale);
        }
        let mut temp = NamedTempFile::new_in(&self.dir).map_err(|_| Error::Storage)?;
        temp.write_all(&bytes)
            .and_then(|()| temp.as_file().sync_all())
            .map_err(|_| Error::Storage)?;
        temp.persist(self.dir.join("library.json"))
            .map_err(|_| Error::Storage)?;
        self.state = next;
        Ok(())
    }

    /// List available packages, retaining locally installed entries that have been delisted.
    pub fn entries(&self) -> Vec<Entry> {
        let catalog = &self.state.catalog;
        let removed = self
            .state
            .installed
            .values()
            .map(|item| &item.package)
            .filter(|package| catalog.find(&package.id).is_none());
        catalog
            .entries
            .iter()
            .chain(removed)
            .map(|p| {
                let active = self.state.installed.get(&p.id);
                Entry {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    description: p.description.clone(),
                    publisher: p.publisher.clone(),
                    version: p.version.clone(),
                    official: p.official,
                    enabled: active.is_some_and(|item| item.enabled),
                    installed: active.map(|item| item.package.version.clone()),
                    update_available: active.is_some_and(|item| item.package.version != p.version),
                }
            })
            .collect()
    }

    /// Replace the cached catalogue while keeping installed versions pinned.
    /// # Errors
    /// Rejects downgrades, changed publishers, invalid catalogues and failed writes.
    pub fn refresh(&mut self, catalog: Catalog) -> Result<(), Error> {
        self.change(|state| {
            for package in &catalog.entries {
                if let Some(old) = state.catalog.find(&package.id) {
                    package.follows(old)?;
                }
            }
            state.catalog = catalog;
            Ok(())
        })
    }

    /// Install or explicitly upgrade a reviewed package on this device.
    /// # Errors
    /// Rejects missing packages, incompatible saved settings and failed writes.
    pub fn install(&mut self, id: &str) -> Result<(), Error> {
        self.change(|state| {
            let package = state.catalog.find(id).ok_or(Error::Unavailable)?.clone();
            let mut item = Installed {
                package,
                enabled: true,
                revision: state.generation,
                settings: BTreeMap::new(),
            };
            if let Some(old) = state.installed.remove(id) {
                item.enabled = old.enabled;
                item.settings = old.settings;
            }
            state.installed.insert(id.to_owned(), item);
            Ok(())
        })
    }

    /// Enable or hide installed pages without erasing saved fields.
    /// # Errors
    /// Rejects uninstalled packages and failed writes.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), Error> {
        self.change(|state| {
            let item = state.installed.get_mut(id).ok_or(Error::Unavailable)?;
            item.enabled = enabled;
            item.revision = state.generation;
            Ok(())
        })
    }

    /// Remove the locally pinned package and its saved fields.
    /// # Errors
    /// Rejects missing packages and failed writes.
    pub fn uninstall(&mut self, id: &str) -> Result<(), Error> {
        self.change(|state| {
            state.installed.remove(id).ok_or(Error::Unavailable)?;
            Ok(())
        })
    }

    /// Project all enabled local pages independently of server account pages.
    pub fn pages(&self) -> Vec<Page> {
        self.state
            .installed
            .keys()
            .flat_map(|id| self.pages_for(id))
            .collect()
    }

    /// Project enabled pages from one installed snapshot.
    pub fn pages_for(&self, id: &str) -> Vec<Page> {
        self.state
            .installed
            .get(id)
            .filter(|item| item.enabled)
            .and_then(|item| item.package.pages(item.revision, &item.settings).ok())
            .unwrap_or_default()
    }

    /// Save only the validated controls for the exact open local page.
    /// # Errors
    /// Rejects stale, disabled or unknown pages, invalid input and failed writes.
    pub fn save(&mut self, page: &Page, draft: &[String]) -> Result<(), Error> {
        let path = page.path();
        let (id, page_id) = path
            .strip_prefix("plugins/")
            .and_then(|p| p.split_once("/pages/"))
            .ok_or(Error::Unavailable)?;
        if !self.pages_for(id).contains(page) {
            return Err(Error::Stale);
        }
        let submission = page.submission(draft).ok_or(Error::Draft)?;
        self.change(|state| {
            let item = state.installed.get_mut(id).ok_or(Error::Unavailable)?;
            item.settings
                .insert(page_id.to_owned(), submission["values"].clone());
            item.revision = state.generation;
            Ok(())
        })
    }
}
