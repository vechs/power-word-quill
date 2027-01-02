//! The file index contains names only. Never construct a filesystem path
//! from Markdown. Resolve references against the selected directory listing.
use super::*;
use std::{fs, io::Read, path::Path};

const MAX_ENTRIES: usize = 10_000;
pub(super) const MAX_SELECTION: usize = 24;
const MAX_TEXT: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LoadError {
    Selection,
    File(usize),
}

pub(super) struct Index {
    pub(super) source: Endpoint,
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

// Decode a single UTF-8 component. Encoded separators and dot segments
// never acquire path semantics.
fn decode_name(mut input: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(input.len());
    while let Some((raw, tail)) = input.split_once('%') {
        bytes.extend_from_slice(raw.as_bytes());
        let pair = tail.get(..2)?;
        if !pair.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        bytes.push(u8::from_str_radix(pair, 16).ok()?);
        input = &tail[2..];
    }
    bytes.extend_from_slice(input.as_bytes());
    let name = String::from_utf8(bytes).ok()?;
    visible(&name).then_some(name)
}

impl Index {
    pub(super) fn scan(folder: &Path, source: Endpoint) -> Option<Self> {
        if !source.is_file() {
            return None;
        }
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
                } else if source.accepts(Path::new(&name)) {
                    notes.push(relative);
                } else if source == Obsidian && name.to_ascii_lowercase().ends_with(".png") {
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
                // A Markdown link has an exact relative destination. Keep
                // it separate from potentially ambiguous bare wikilinks.
                let exact = format!("/{name}");
                for key in [name.as_str(), name.rsplit('/').next()?, exact.as_str()] {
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
            source,
            root,
            notes,
            images,
            targets,
        })
    }

    // Snapshot only a selection hint. Opening a note still requires the
    // normal explicit file selection, path checks and fresh destination plan.
    pub(super) fn mapped(&self, identities: &BTreeSet<String>) -> BTreeSet<usize> {
        if identities.is_empty() {
            return BTreeSet::new();
        }
        self.notes
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                let path = self.root.join(name.split('/').collect::<PathBuf>());
                let identity = sources::markdown_identity(&path)?;
                identities.contains(&identity).then_some(index)
            })
            .collect()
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

    fn relative(&self, index: usize, raw: &str, embed: bool) -> Option<Target> {
        let raw = raw.split('#').next()?;
        if raw.is_empty() || raw.len() > 1024 || raw.contains(['?', '<', '>']) {
            return None;
        }
        // Resolve names against the scanned index, never the filesystem.
        // Parent steps are literal only and cannot leave the chosen root.
        let mut parts: Vec<_> = self
            .notes
            .get(index)?
            .split('/')
            .map(str::to_owned)
            .collect();
        parts.pop()?;
        for component in raw.split('/') {
            match component {
                "." => {}
                ".." => {
                    parts.pop()?;
                }
                name => parts.push(decode_name(name)?),
            }
        }
        let key = format!("/{}", parts.join("/")).to_lowercase();
        let target = (*self.targets.get(&key)?)?;
        (embed == matches!(target, Target::Image(_))).then_some(target)
    }

    fn references(&self, page: &mut Page, files: &BTreeSet<usize>) {
        // Literal wikilinks and simple inline Markdown links, including in
        // examples. Scan each line once and leave the source unmodified.
        for line in page.item.text.lines() {
            let mut rest = line;
            while let Some((prefix, body)) = rest.split_once('[') {
                let embed = prefix.ends_with('!');
                let (target, wiki) = if let Some(body) = body.strip_prefix('[') {
                    let Some((target, next)) = body.split_once("]]") else {
                        break;
                    };
                    rest = next;
                    (target, true)
                } else {
                    let Some((label, after)) = body.split_once(']') else {
                        break;
                    };
                    rest = after;
                    let Some(destination) = after.strip_prefix('(') else {
                        continue;
                    };
                    // Angle-bracket destinations can contain literal spaces
                    // and parentheses. Parse the delimiters before resolving
                    // against the same scanned, bounded index as bare links.
                    let (target, next) = if let Some(quoted) = destination.strip_prefix('<') {
                        let Some((target, tail)) = quoted.split_once('>') else {
                            break;
                        };
                        let Some(next) = tail.strip_prefix(')') else {
                            rest = tail;
                            continue;
                        };
                        (target, next)
                    } else {
                        let Some((target, next)) = destination.split_once(')') else {
                            break;
                        };
                        if target.contains('(') {
                            rest = next;
                            continue;
                        }
                        (target, next)
                    };
                    rest = next;
                    if label.contains('[') {
                        continue;
                    }
                    (target, false)
                };
                page.mentions += 1;
                if page.mentions > 1024 || target.len() > 1024 {
                    continue;
                }
                let target = if wiki {
                    self.reference(target, embed)
                } else {
                    self.relative(page.index, target, embed)
                };
                match target {
                    Some(Target::Note(id)) if id != page.index && files.contains(&id) => {
                        page.links.insert(id);
                    }
                    Some(Target::Image(id)) => {
                        page.images.insert(id);
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn load(&self, files: &BTreeSet<usize>, kind: Kind) -> Result<Vec<Page>, LoadError> {
        if !(1..=MAX_SELECTION).contains(&files.len()) {
            return Err(LoadError::Selection);
        }
        let mut remaining = MAX_TEXT;
        let mut pages = Vec::new();
        for &index in files {
            let invalid = LoadError::File(index);
            let (path, file) = self
                .open(self.notes.get(index).ok_or(LoadError::Selection)?)
                .ok_or(invalid)?;
            let length = usize::try_from(file.metadata().map_err(|_| invalid)?.len())
                .map_err(|_| invalid)?;
            let item = self.source.parse_file(&path, file, kind).ok_or(invalid)?;
            remaining = remaining
                .checked_sub(length.max(item.text.len()))
                .ok_or(LoadError::Selection)?;
            if !item.valid() || item.transfer_origin.is_none() {
                return Err(invalid);
            }
            let mut page = Page {
                index,
                item,
                links: BTreeSet::new(),
                images: BTreeSet::new(),
                mentions: 0,
                cover: None,
                action: Decision::Skip,
                preview: Preview::New,
            };
            if self.source == Obsidian {
                self.references(&mut page, files);
            }
            pages.push(page);
        }
        Ok(pages)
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
