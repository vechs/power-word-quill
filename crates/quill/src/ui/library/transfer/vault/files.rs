//! The file index contains names only. Never construct a filesystem path
//! from Markdown. Resolve references against the selected directory listing.
use super::*;
use std::{fs, io::Read, path::Path};

const MAX_ENTRIES: usize = 10_000;
pub(super) const MAX_SELECTION: usize = 24;
const MAX_TEXT: usize = 8 * 1024 * 1024;

pub(super) struct Index {
    root: PathBuf,
    pub(super) notes: Vec<String>,
    images: Vec<String>,
    targets: BTreeMap<String, Option<Target>>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Target {
    Note(usize),
    Image(usize),
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return false;
        }
    }
    meta.is_dir() || meta.is_file()
}

fn visible(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.contains(char::is_control)
}

impl Index {
    pub(super) fn scan(folder: &Path) -> Option<Self> {
        let meta = folder.symlink_metadata().ok()?;
        if !regular(&meta) || !meta.is_dir() {
            return None;
        }
        let root = folder.canonicalize().ok()?;
        root.to_str()?;
        let mut dirs = vec![(root.clone(), String::new(), 0)];
        let mut notes = Vec::new();
        let mut images = Vec::new();
        let mut count = 0;
        while let Some((path, prefix, depth)) = dirs.pop() {
            if depth > 32 || path.canonicalize().ok()? != path {
                return None;
            }
            for entry in fs::read_dir(path).ok()? {
                count += 1;
                if count > MAX_ENTRIES {
                    return None;
                }
                let entry = entry.ok()?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if !visible(&name) {
                    continue;
                }
                let meta = entry.path().symlink_metadata().ok()?;
                if !regular(&meta) {
                    continue;
                }
                let relative = format!("{prefix}{name}");
                if meta.is_dir() {
                    dirs.push((entry.path(), format!("{relative}/"), depth + 1));
                } else if name.to_ascii_lowercase().ends_with(".md") {
                    notes.push(relative);
                } else if name.to_ascii_lowercase().ends_with(".png") {
                    images.push(relative);
                }
            }
        }
        if notes.is_empty() {
            return None;
        }
        notes.sort();
        let mut targets = BTreeMap::new();
        for (files, image) in [(&notes, false), (&images, true)] {
            for (i, name) in files.iter().enumerate() {
                let target = if image {
                    Target::Image(i)
                } else {
                    Target::Note(i)
                };
                for key in [name.as_str(), name.rsplit('/').next()?] {
                    targets
                        .entry(key.to_lowercase())
                        .and_modify(|entry| {
                            if *entry != Some(target) {
                                *entry = None;
                            }
                        })
                        .or_insert(Some(target));
                }
            }
        }
        Some(Self {
            root,
            notes,
            images,
            targets,
        })
    }

    fn open(&self, name: &str) -> Option<(PathBuf, fs::File)> {
        let mut path = self.root.clone();
        for component in name.split('/') {
            if !visible(component) {
                return None;
            }
            path.push(component);
            if !regular(&path.symlink_metadata().ok()?) {
                return None;
            }
        }
        if path.canonicalize().ok()? != path {
            return None;
        }
        #[cfg(unix)]
        let file = {
            use rustix::fs::{Mode, OFlags, open, openat};
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            let mut fd = open(&self.root, flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
            for component in name.split('/') {
                fd = openat(&fd, component, flags, Mode::empty()).ok()?;
            }
            fs::File::from(fd)
        };
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                .open(&path)
                .ok()?
        };
        let meta = file.metadata().ok()?;
        (regular(&meta) && meta.is_file()).then_some((path, file))
    }

    fn reference(&self, raw: &str, embed: bool) -> Option<Target> {
        let mut name = raw.split(['|', '#']).next()?.trim().to_lowercase();
        if name.len() > 1024 || !name.split('/').all(visible) {
            return None;
        }
        if !embed && !name.ends_with(".md") {
            name.push_str(".md");
        }
        let target = (*self.targets.get(&name)?)?;
        (embed == matches!(target, Target::Image(_))).then_some(target)
    }

    pub(super) fn load(&self, files: &BTreeSet<usize>, kind: Kind) -> Option<Vec<Page>> {
        if !(1..=MAX_SELECTION).contains(&files.len()) {
            return None;
        }
        let mut remaining = MAX_TEXT;
        let mut pages = Vec::new();
        for &index in files {
            let (path, file) = self.open(self.notes.get(index)?)?;
            let length = usize::try_from(file.metadata().ok()?.len()).ok()?;
            let item = sources::parse_markdown(&path, file, kind)?;
            remaining = remaining.checked_sub(length.max(item.text.len()))?;
            if !item.valid() || item.transfer_origin.is_none() {
                return None;
            }
            let mut page = Page {
                index,
                item,
                links: BTreeSet::new(),
                images: BTreeSet::new(),
                mentions: 0,
                cover: None,
                action: Decision::Skip,
            };
            // Only literal Obsidian wikilinks. Leave the body byte-for-byte
            // as parsed, including every unsupported construct.
            let mut rest = page.item.text.as_str();
            while let Some((prefix, body)) = rest.split_once("[[") {
                let Some((target, next)) = body.split_once("]]") else {
                    break;
                };
                rest = next;
                page.mentions += 1;
                if page.mentions > 1024 {
                    continue;
                }
                match self.reference(target, prefix.ends_with('!')) {
                    Some(Target::Note(id)) if id != index && files.contains(&id) => {
                        page.links.insert(id);
                    }
                    Some(Target::Image(id)) => {
                        page.images.insert(id);
                    }
                    _ => {}
                }
            }
            pages.push(page);
        }
        Some(pages)
    }

    pub(super) fn image_name(&self, index: usize) -> Option<&str> {
        self.images.get(index).map(String::as_str)
    }

    pub(super) fn cover(&self, index: usize) -> Option<Arc<gpui::Image>> {
        let (_, file) = self.open(self.image_name(index)?)?;
        let mut bytes = Vec::new();
        file.take(512 * 1024 + 1).read_to_end(&mut bytes).ok()?;
        clean_png(bytes)
    }
}
