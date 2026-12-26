//! Local text links are chosen by the reader, never parsed from the body.
//! Keep bytes out of the private book and paths out of publication.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Component, Path},
};
use view::{row, stack};

const MAX_FILES: usize = 4;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Link {
    pub id: Uuid,
    pub description: String,
    path: PathBuf,
    digest: String,
}

pub(super) struct Preview {
    token: Uuid,
    owner: Uuid,
    link: Uuid,
    body: Option<Field>,
}

fn supported(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return false;
        }
    }
    path.is_absolute()
        && path.to_str().is_some()
        && path.components().all(|component| match component {
            Component::Normal(part) => part
                .to_str()
                .is_some_and(|s| !s.contains(char::is_control) && !s.contains(':')),
            Component::ParentDir | Component::CurDir => false,
            _ => true,
        })
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt") || ext.eq_ignore_ascii_case("md"))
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
    meta.is_file() && (1..=MAX_BYTES as u64).contains(&meta.len())
}

fn read(path: &Path) -> Option<String> {
    if !supported(path)
        || path.canonicalize().ok()? != path
        || !regular(&path.symlink_metadata().ok()?)
    {
        return None;
    }
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open, openat};
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let mut fd = open("/", flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
        for component in path.components().skip(1) {
            let Component::Normal(name) = component else {
                return None;
            };
            fd = openat(&fd, name, flags, Mode::empty()).ok()?;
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
            .open(path)
            .ok()?
    };
    if !regular(&file.metadata().ok()?) {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= MAX_BYTES
        && !text.trim().is_empty()
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')))
    .then_some(text)
}

impl Link {
    fn choose(selected: &Path) -> Option<Self> {
        if !supported(selected) || !regular(&selected.symlink_metadata().ok()?) {
            return None;
        }
        let path = selected.canonicalize().ok()?;
        let text = read(&path)?;
        if selected.canonicalize().ok()? != path || !regular(&selected.symlink_metadata().ok()?) {
            return None;
        }
        Some(Self {
            id: Uuid::new_v4(),
            description: String::new(),
            path,
            digest: quill_sync::digest(text.as_bytes()),
        })
    }

    fn verified(&self) -> Option<String> {
        let text = read(&self.path)?;
        (quill_sync::digest(text.as_bytes()) == self.digest).then_some(text)
    }
}

impl Material {
    pub(super) fn valid_files(&self) -> bool {
        self.local_files.is_empty()
            || (self.author.is_none()
                && self.local_files.len() <= MAX_FILES
                && self.local_files.iter().enumerate().all(|(i, link)| {
                    !link.id.is_nil()
                        && link.digest.len() == 64
                        && link.digest.bytes().all(|b| b.is_ascii_hexdigit())
                        && supported(&link.path)
                        && !link.description.trim().is_empty()
                        && link.description.len() <= 240
                        && !link.description.contains(char::is_control)
                        && self.local_files[..i]
                            .iter()
                            .all(|other| other.id != link.id && other.path != link.path)
                }))
    }
}

impl Materials {
    fn file_scope(&self, campaign: Option<Uuid>, folder: &Path) -> bool {
        campaign.is_some()
            && self.campaign == campaign
            && self.path.as_deref() == Some(folder.join("Notebook.json").as_path())
            && !self.failed
            && self.share.is_none()
    }
}

impl Desktop {
    fn current_file_scope(&self, campaign: Option<Uuid>) -> bool {
        self.active == campaign
            && self
                .library()
                .is_some_and(|library| self.materials.file_scope(campaign, &library.folder))
    }

    fn pick_text_link(&self, cx: &Context<Self>) {
        let Some(edit) = self
            .materials
            .edit
            .as_ref()
            .filter(|edit| edit.item.author.is_none())
        else {
            return;
        };
        let owner = edit.item.id;
        let title = edit.title.clone();
        let campaign = self.active;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Link text file").into()),
        });
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(files))) = prompt.await else {
                return;
            };
            let [path] = files.as_slice() else { return };
            let current = |app: &Self| {
                app.current_file_scope(campaign)
                    && app.materials.edit.as_ref().is_some_and(|edit| {
                        edit.title == title
                            && edit.item.key() == (false, owner)
                            && edit.item.local_files.len() < MAX_FILES
                    })
            };
            if !this.update(cx, |app, _| current(app)).unwrap_or(false) {
                return;
            }
            let path = path.clone();
            let chosen = runtime
                .spawn_blocking(move || Link::choose(&path))
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                if !current(app) {
                    return;
                }
                let Some(edit) = &mut app.materials.edit else {
                    return;
                };
                if let Some(link) = chosen.filter(|link| {
                    !edit
                        .item
                        .local_files
                        .iter()
                        .any(|old| old.path == link.path)
                }) {
                    edit.file_labels
                        .push(notebook::watched_field(link.id, "", cx));
                    edit.item.local_files.push(link);
                    app.material_changed(cx);
                } else {
                    app.error =
                        Some(tr("Choose a different UTF-8 .txt or .md file up to 256 KiB.").into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn preview_link(&mut self, owner: Uuid, id: Uuid, editing: bool, cx: &Context<Self>) {
        let campaign = self.active;
        let editor = self.materials.edit.as_ref().map(|e| e.title.clone());
        let generation = self.materials.book.generation();
        let current = move |app: &Self| -> Option<Link> {
            let m = &app.materials;
            if !app.current_file_scope(campaign) {
                return None;
            }
            let item = if editing {
                let e = m.edit.as_ref()?;
                if editor.as_ref()? != &e.title {
                    return None;
                }
                &e.item
            } else {
                if m.book.generation() != generation {
                    return None;
                }
                m.find((false, owner))?
            };
            if item.key() != (false, owner) {
                return None;
            }
            item.local_files.iter().find(|file| file.id == id).cloned()
        };
        let Some(link) = current(self) else { return };
        let token = Uuid::new_v4();
        self.materials.file_preview = Some(Preview {
            token,
            owner,
            link: id,
            body: None,
        });
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let expected = link.digest.clone();
            let result = runtime
                .spawn_blocking(move || link.verified())
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                if app.materials.file_preview.as_ref().is_none_or(|p| p.token != token) {
                    return;
                }
                if current(app).is_none_or(|file| file.digest != expected) {
                    app.materials.file_preview = None;
                } else if let Some(text) = result {
                    if let Some(preview) = &mut app.materials.file_preview {
                        preview.body = Some(field(text, cx));
                    }
                } else {
                    app.materials.file_preview = None;
                    app.error = Some(tr(
                        "File missing or changed. Remove the link and choose the file again to review a new version.",
                    ).into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn linked_files(
        &self,
        item: &Material,
        edit: Option<&Editor>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if item.author.is_some() || (edit.is_none() && item.local_files.is_empty()) {
            return None;
        }
        let mut panel = stack().gap_2();
        let owner = item.id;
        let editing = edit.is_some();
        if !item.local_files.is_empty() {
            panel = panel.child(heading(tr("Linked files")));
        }
        for (i, file) in item.local_files.iter().enumerate() {
            let id = file.id;
            let name = file
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_else(|| tr("Source unavailable"))
                .to_owned();
            let open = self
                .materials
                .file_preview
                .as_ref()
                .filter(|p| p.owner == owner && p.link == id);
            let mut bar = row().child(label(name.clone()).whitespace_normal());
            if let Some(edit) = edit {
                let (_, description, _) =
                    edit.file_labels.iter().find(|(file, _, _)| *file == id)?;
                bar = bar.child(
                    input(
                        ("linked-file-label", i),
                        description,
                        tr("File description"),
                    )
                    .flex_1()
                    .min_w(px(155.)),
                );
            } else {
                bar = bar.child(
                    div()
                        .child(file.description.clone())
                        .flex_1()
                        .min_w(px(120.)),
                );
            }
            let expanded = open.is_some();
            let action = if expanded {
                tr("Hide")
            } else {
                tr("Read file")
            };
            bar = bar.child(
                button(("linked-file-read", i), action)
                    .aria_label(format!("{action} · {name} · {}", file.description))
                    .aria_expanded(expanded)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if expanded {
                            app.materials.file_preview = None;
                        } else {
                            app.preview_link(owner, id, editing, cx);
                        }
                        cx.notify();
                    })),
            );
            if editing {
                bar = bar.child(
                    button(("linked-file-remove", i), tr("Unlink file")).on_click(cx.listener(
                        move |app, _, _, cx| {
                            if let Some(edit) = &mut app.materials.edit
                                && edit.item.key() == (false, owner)
                            {
                                edit.item.local_files.retain(|file| file.id != id);
                                edit.file_labels.retain(|(file, _, _)| *file != id);
                                app.materials.file_preview = None;
                                app.material_changed(cx);
                            }
                        },
                    )),
                );
            }
            panel = panel.child(bar);
            if let Some(preview) = open {
                panel = if let Some(body) = &preview.body {
                    panel.child(
                        div()
                            .id(("linked-file-text", i))
                            .max_h(px(300.))
                            .overflow_y_scroll()
                            .p_3()
                            .bg(color(BACKGROUND))
                            .child(field_view(body, "", true, true)),
                    )
                } else {
                    panel.child(label(tr("Loading…")))
                };
            }
        }
        if editing {
            let mut options = row();
            if item.local_files.len() < MAX_FILES {
                options = options.child(
                    button("link-file", tr("Link text file"))
                        .on_click(cx.listener(|app, _, _, cx| app.pick_text_link(cx))),
                );
            }
            panel = panel.child(
                options
                    .child(label(".txt · .md · 256 KiB"))
                    .child(label(tr("Linked files stay on this device.")).whitespace_normal()),
            );
        }
        Some(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_reads_require_the_active_private_campaign_and_folder() {
        let campaign = Some(Uuid::new_v4());
        let folder = Path::new("Synthetic");
        let mut materials = Materials {
            campaign,
            path: Some(folder.join("Notebook.json")),
            ..Materials::default()
        };
        assert!(materials.file_scope(campaign, folder));
        assert!(!materials.file_scope(None, folder));
        assert!(!materials.file_scope(Some(Uuid::new_v4()), folder));
        assert!(!materials.file_scope(campaign, Path::new("Moved")));
        materials.begin_share(Material::new(Kind::Note, "Note".into(), "Body".into()));
        assert!(!materials.file_scope(campaign, folder));
    }

    #[test]
    fn book_retains_only_the_link_and_refuses_modified_or_missing_content() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let note = dir.path().join("Beacon.md");
        let path = dir.path().join("Notebook.json");
        let body = "# Tide\r\n[Do not follow](https://example.invalid/)\n<script>inert</script>";
        fs::write(&note, body)?;
        let mut link = Link::choose(&note).expect("local text");
        assert_eq!(link.verified().as_deref(), Some(body));
        link.description = "Lamp instructions".into();
        let mut item = Material::new(Kind::Handout, "Tower".into(), "Read aloud".into());
        let tool_revision = item.tool_revision();
        item.local_files.push(link);
        assert!(item.valid());
        assert_eq!(item.tool_revision(), tool_revision);
        assert!(!item.matches("instructions"));
        assert!(
            item.template_draft()
                .expect("template")
                .local_files
                .is_empty()
        );
        assert_eq!(sources::markdown(&item), "# Tower\n\nRead aloud\n");
        let mut reader = Materials::default();
        reader.begin_share(item.clone());
        let proposal = reader.share.expect("proposal");
        assert!(proposal.local_files.is_empty());
        assert!(!serde_json::to_string(&proposal)?.contains("Beacon.md"));
        let mut book = Book::default();
        book.save(&path, item.clone(), 0)?;
        let json = fs::read_to_string(&path)?;
        assert!(!json.contains("example.invalid"));
        let restored = Book::read(&path)?;
        let saved = &restored.items[0].local_files[0];
        assert_eq!(saved.description, "Lamp instructions");
        assert_eq!(saved.verified().as_deref(), Some(body));
        item.author = Some(Uuid::new_v4());
        assert!(!item.valid() && item.into_private().local_files.is_empty());
        fs::write(&note, "Edited file")?;
        assert!(saved.verified().is_none());
        assert_eq!(
            Link::choose(&note).expect("relink").verified().as_deref(),
            Some("Edited file")
        );
        fs::remove_file(&note)?;
        assert!(saved.verified().is_none());
        Ok(())
    }

    #[test]
    fn descriptions_are_required_and_files_are_bounded_and_unique() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut item = Material::new(Kind::Knowledge, "Map".into(), "East".into());
        for i in 0..=MAX_FILES {
            let path = dir.path().join(format!("Note{i}.TXT"));
            fs::write(&path, "Test")?;
            item.local_files.push(Link::choose(&path).expect("link"));
            assert!(!item.valid());
            item.local_files[i].description = "Text".into();
            assert_eq!(item.valid(), i < MAX_FILES);
        }
        item.local_files.truncate(2);
        item.local_files[0].description = "a".repeat(241);
        assert!(!item.valid());
        item.local_files[0] = item.local_files[1].clone();
        assert!(!item.valid());
        item.local_files[0].id = Uuid::new_v4();
        assert!(!item.valid());
        let invalid = dir.path().join("binary.txt");
        for data in [vec![], vec![0], vec![0xff], vec![b'a'; MAX_BYTES + 1]] {
            fs::write(&invalid, data)?;
            assert!(Link::choose(&invalid).is_none());
        }
        let script = dir.path().join("script.html");
        fs::write(&script, "Some HTML")?;
        assert!(Link::choose(&script).is_none());
        assert!(!supported(Path::new("../Outside.md")));
        assert!(!supported(Path::new("https://example.invalid/secret.txt")));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn replacing_a_linked_file_or_ancestor_with_a_symlink_fails_closed() -> StorageResult<()> {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("Original");
        let alternate = dir.path().join("Other");
        fs::create_dir(&folder)?;
        fs::create_dir(&alternate)?;
        let source = folder.join("A.txt");
        let copy = alternate.join("A.txt");
        fs::write(&source, "Identical")?;
        fs::write(&copy, "Identical")?;
        let link = Link::choose(&source).expect("file");
        fs::remove_file(&source)?;
        symlink(&copy, &source)?;
        assert!(Link::choose(&source).is_none() && link.verified().is_none());
        fs::rename(&folder, dir.path().join("Moved"))?;
        symlink(&alternate, &folder)?;
        assert!(link.verified().is_none());
        Ok(())
    }
}
