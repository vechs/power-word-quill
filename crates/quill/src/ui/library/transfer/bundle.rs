//! A user-reviewed collection of plain Markdown pages, completely separate
//! from campaign transfer archives. Only reviewed text enters the ZIP.
use super::*;
use std::{io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

const MAX_PAGES: usize = 24;
const MAX_FILE: usize = 1024 * 1024;
const MAX_TOTAL: usize = MAX_FILE * 8;
const PER_PAGE: usize = 32;

#[derive(Clone)]
struct Page {
    id: Uuid,
    title: String,
    markdown: String,
}

impl Page {
    fn filename(&self, index: usize) -> String {
        // A numbered prefix keeps duplicate titles distinct and avoids
        // reserved platform names. A title can never supply a path.
        let mut name = String::new();
        for ch in self.title.chars() {
            if name.len() + ch.len_utf8() > 96 {
                break;
            }
            if ch.is_alphanumeric() || matches!(ch, '-' | '_') {
                name.push(ch);
            } else if !name.is_empty() && !name.ends_with(' ') {
                name.push(' ');
            }
        }
        let stem = name.trim_end();
        format!(
            "{:02}-{}.md",
            index + 1,
            if stem.is_empty() { "Page" } else { stem }
        )
    }
}

#[derive(Clone)]
pub(super) struct Batch {
    campaign: Uuid,
    path: PathBuf,
    generation: u64,
    route: Route,
    page: usize,
    preview: Option<Uuid>,
    pages: Vec<Page>,
}

impl Batch {
    fn start(materials: &Materials, route: Route) -> Option<Self> {
        if !matches!(route.from, Journal | Notebook)
            || !matches!(route.to, Obsidian | LegendKeeper)
            || materials.failed
            || materials.transfer.route != route
            || materials.transfer.pending.is_some()
        {
            return None;
        }
        Some(Self {
            campaign: materials.campaign?,
            path: materials.path.clone()?,
            generation: materials.book.generation(),
            route,
            page: 0,
            preview: None,
            pages: Vec::new(),
        })
    }

    fn current(&self, app: &Desktop) -> bool {
        let m = &app.materials;
        Some(self.campaign) == app.active
            && m.campaign == app.active
            && !m.failed
            && m.path.as_ref() == Some(&self.path)
            && m.book.generation() == self.generation
            && m.transfer.route == self.route
    }

    fn source<'a>(&self, book: &'a Book, id: Uuid) -> Option<&'a Material> {
        let mut matches = book.items.iter().filter(|item| item.id == id);
        let source = matches.next()?;
        (!id.is_nil()
            && source.author.is_none()
            && matches.next().is_none()
            && (source.kind == Kind::Knowledge) == (self.route.from == Journal))
            .then_some(source)
    }

    fn toggle(&mut self, book: &Book, id: Uuid) -> bool {
        if self.generation != book.generation() || self.preview != Some(id) {
            return false;
        }
        if let Some(index) = self.pages.iter().position(|page| page.id == id) {
            self.pages.remove(index);
            return true;
        }
        let Some(item) = self.source(book, id) else {
            return false;
        };
        if self.pages.len() >= MAX_PAGES
            || item.title.trim().is_empty()
            || item.title.contains(char::is_control)
            || item.text.trim().is_empty()
            || item.text.contains('\0')
        {
            return false;
        }
        let markdown = sources::markdown(item);
        let total: usize = self.pages.iter().map(|page| page.markdown.len()).sum();
        if markdown.len() > MAX_FILE || total + markdown.len() > MAX_TOTAL {
            return false;
        }
        self.pages.push(Page {
            id,
            title: item.title.clone(),
            markdown,
        });
        true
    }

    fn write(&self, path: &Path) -> StorageResult<()> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
            || self.pages.is_empty()
            || self.pages.len() > MAX_PAGES
        {
            return Err(invalid().into());
        }
        let book = Book::read(&self.path)?;
        if self.generation != book.generation()
            || self.pages.iter().any(|page| {
                self.source(&book, page.id).is_none_or(|item| {
                    item.title != page.title || sources::markdown(item) != page.markdown
                })
            })
        {
            return Err(invalid().into());
        }
        let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
        let mut zip = ZipWriter::new(file.as_file_mut());
        for (i, page) in self.pages.iter().enumerate() {
            zip.start_file(page.filename(i), SimpleFileOptions::default())?;
            zip.write_all(page.markdown.as_bytes())?;
        }
        zip.finish()?.sync_all()?;
        file.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }
}

impl Desktop {
    pub(super) fn open_markdown_batch(&mut self, route: Route, cx: &mut Context<Self>) {
        if let Some(batch) = Batch::start(&self.materials, route).filter(|b| b.current(self)) {
            self.materials.transfer.bundle = Some(batch);
            cx.notify();
        }
    }

    fn export_markdown_batch(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.materials.transfer.bundle.as_ref().filter(|b| {
            b.current(self) && !b.pages.is_empty() && self.materials.transfer.pending.is_none()
        }) else {
            return;
        };
        let name = if batch.route.to == Obsidian {
            "Obsidian-Markdown.zip"
        } else {
            "LegendKeeper-Markdown.zip"
        };
        let request = Uuid::new_v4();
        self.materials.transfer.pending = Some(request);
        let prompt = cx.prompt_for_new_path(&self.settings.root, Some(name));
        cx.spawn(async move |this,cx| {
            let path = prompt.await.ok().and_then(Result::ok).flatten();
            let chosen = this.update(cx, |app, cx| {
                let state = &app.materials.transfer;
                if state.pending != Some(request) { return None; }
                if let Some(path) = path && let Some(batch) = state.bundle.as_ref().filter(|b| b.current(app)) {
                    return Some((batch.clone(), app.runtime.clone(), path));
                }
                app.materials.transfer.pending = None;
                cx.notify();
                None
            });
            let Ok(Some((batch, runtime, path))) = chosen else { return; };
            let ok = runtime
                .spawn_blocking(move || batch.write(&path).is_ok())
                .await
                .unwrap_or(false);
            let _ = this.update(cx, |app,cx| {
                let state = &mut app.materials.transfer;
                if state.pending != Some(request) {return;}
                state.pending = None;
                if ok {
                    state.bundle = None;
                    app.inform(tr("Export finished"),cx);
                } else {
                    app.error = Some(tr("Check the selected entries and choose a new .zip file. Existing files are never overwritten.").into());
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}

impl Desktop {
    fn select_markdown_preview(
        &self,
        id: Uuid,
        name: String,
        active: bool,
        selected: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let prefix = if selected { "included" } else { "candidate" };
        menu_item(SharedString::from(format!("markdown-{prefix}-{id}")), name)
            .when(active, |d| d.bg(color(SELECTED)).text_color(color(ACCENT)))
            .truncate()
            .on_click(cx.listener(move |app, _, _, cx| {
                let state = &mut app.materials.transfer;
                if state.pending.is_none()
                    && let Some(batch) = &mut state.bundle
                {
                    batch.preview = Some(id);
                    cx.notify();
                }
            }))
    }

    pub(super) fn markdown_batch(
        &self,
        batch: &Batch,
        query: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let state = &self.materials.transfer;
        let current = batch.current(self);
        let busy = state.pending.is_some();
        let controls = row()
            .child(heading(format!(
                "{} → {}",
                batch.route.from.label(),
                batch.route.to.label()
            )))
            .child(label(format!("{} / {MAX_PAGES}", batch.pages.len())))
            .child(div().flex_1())
            .when(busy, |d| d.child(tr("Exporting…")))
            .when(!busy, |d| {
                d.child(
                    button("markdown-cancel", tr("Cancel")).on_click(cx.listener(
                        |app, _, _, cx| {
                            if app.materials.transfer.pending.is_none() {
                                app.materials.transfer.bundle = None;
                                cx.notify();
                            }
                        },
                    )),
                )
            })
            .when(current && !busy && !batch.pages.is_empty(), |d| {
                d.child(
                    transfer_button("markdown-export", "export.svg", tr("Export to ZIP"), true)
                        .on_click(cx.listener(|app, _, _, cx| app.export_markdown_batch(cx))),
                )
            });
        let root = stack().flex_1().min_h_0().p_4().child(controls);
        if !current {
            return root
                .child(label(tr(
                    "Export interrupted. Check the changed notes before trying again.",
                )))
                .into_any_element();
        }
        let entries: Vec<_> = self
            .materials
            .transferable(query)
            .filter(|item| item.author.is_none())
            .collect();
        let pages = entries.len().div_ceil(PER_PAGE).max(1);
        let page = batch.page.min(pages - 1);
        let mut nav = row().child(label(format!("{} / {pages}", page + 1)));
        for (id, caption, next) in [
            ("markdown-prev", tr("Previous"), page.checked_sub(1)),
            (
                "markdown-next",
                tr("Next"),
                (page + 1 < pages).then_some(page + 1),
            ),
        ] {
            if let Some(next) = next {
                nav = nav.child(
                    button(id, caption).on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(batch) = &mut app.materials.transfer.bundle {
                            batch.page = next;
                            cx.notify();
                        }
                    })),
                );
            }
        }
        let files = transfer_panel()
            .min_w_0()
            .child(label(tr("Source")))
            .child(nav)
            .child(
                div()
                    .id(("markdown-candidates", page))
                    .max_h(px(186.))
                    .overflow_y_scroll()
                    .when(entries.is_empty(), |d| {
                        d.child(tr("No matching materials."))
                    })
                    .children(
                        entries
                            .iter()
                            .skip(page * PER_PAGE)
                            .take(PER_PAGE)
                            .enumerate()
                            .map(|(i, item)| {
                                let id = item.id;
                                // Use the displayed position for duplicate rows. The
                                // preview independently requires one private identity.
                                let title = format!("{} · {}", collection_name(item), item.title);
                                div().id(("markdown-candidate-row", i)).child(
                                    self.select_markdown_preview(
                                        id,
                                        title,
                                        batch.preview == Some(id),
                                        false,
                                        cx,
                                    ),
                                )
                            }),
                    ),
            )
            .child(label(tr("Included in this copy")))
            .child(
                div()
                    .id("markdown-included")
                    .max_h(px(172.))
                    .overflow_y_scroll()
                    .children(batch.pages.iter().enumerate().map(|(i, entry)| {
                        self.select_markdown_preview(
                            entry.id,
                            entry.filename(i),
                            batch.preview == Some(entry.id),
                            true,
                            cx,
                        )
                    })),
            );
        let mut preview = transfer_panel().min_w_0().child(heading(tr("Preview")));
        if let Some(id) = batch.preview {
            if let Some(entry) = batch.source(&self.materials.book, id) {
                let included = batch.pages.iter().any(|p| p.id == id);
                let summary = Plan::new(entry, batch.route, &self.materials.book).summary();
                preview = preview.child(div().id(SharedString::from(format!("markdown-page-{id}")))
                    .max_h(px(305.)).overflow_y_scroll().p_3().bg(color(BACKGROUND)).child(sources::markdown(entry)))
                    .when(!summary.is_empty(), |d| d.child(label(tr("Included / available"))).child(summary))
                    .when(!busy, |d| d.child(button("markdown-toggle",if included {tr("Remove")} else {tr("Include in ZIP")})
                        .on_click(cx.listener(move |app,_,_,cx| {
                            let materials = &mut app.materials;
                            if materials.transfer.pending.is_none()
                                && let Some(batch) = &mut materials.transfer.bundle
                                && !batch.toggle(&materials.book,id) {
                                app.error = Some(tr("Choose up to 24 private entries, 1 MiB each and 8 MiB total.").into());
                            }
                            cx.notify();
                        }))));
            } else {
                preview = preview.child(label(tr("Source unavailable")));
            }
        }
        root.child(label(tr(
            "Choose up to 24 private entries, 1 MiB each and 8 MiB total.",
        )))
        .child(label(tr(
            "Review each Markdown file. Extract the ZIP before importing. No upload.",
        )))
        .child(
            div()
                .id("markdown-batch")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_3()
                        .child(files)
                        .child(preview),
                ),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Read};

    fn fixture(folder: &Path) -> StorageResult<Materials> {
        let path = folder.join("Notebook.json");
        let mut materials = Materials {
            campaign: Some(Uuid::new_v4()),
            path: Some(path.clone()),
            ..Default::default()
        };
        materials.transfer.route = Route {
            from: Journal,
            to: LegendKeeper,
        };
        let mut selected = Material::new(
            Kind::Knowledge,
            "../Beacon/港".into(),
            format!("Last ferry\n![[image:{}]]", Uuid::new_v4()),
        );
        selected.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Hidden".into(),
            revealed: true,
        });
        selected.tags.push("Hidden".into());
        selected.profile.fields = "Hidden".into();
        selected.sources.push(Source {
            label: "Hidden".into(),
            target: SourceTarget::Markdown,
        });
        let other = Material::new(
            Kind::Knowledge,
            selected.title.clone(),
            "First vessel".into(),
        );
        let mut foreign = Material::new(Kind::Knowledge, "Hidden".into(), "Hidden".into());
        foreign.author = Some(Uuid::new_v4());
        let local = Material::new(Kind::Note, "Hidden".into(), "Hidden".into());
        materials
            .book
            .change(&path, |b| b.items.extend([selected, other, foreign, local]))?;
        Ok(materials)
    }

    #[test]
    fn only_reviewed_private_markdown_is_written_to_a_new_archive() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let m = fixture(dir.path())?;
        let original = fs::read(m.path.as_ref().expect("notebook"))?;
        let mut export = Batch::start(&m, m.transfer.route).expect("batch");
        let file = dir.path().join("Pages.zip");
        assert!(export.write(&file).is_err());
        for (i, item) in m.book.items.iter().enumerate() {
            assert!(!export.toggle(&m.book, item.id));
            export.preview = Some(item.id);
            assert_eq!(export.toggle(&m.book, item.id), i < 2);
        }
        assert!(export.write(&file.with_extension("md")).is_err());
        export.write(&file)?;
        let saved = fs::read(&file)?;
        assert!(export.write(&file).is_err());
        assert_eq!(fs::read(&file)?, saved);
        let mut archive = zip::ZipArchive::new(fs::File::open(file)?)?;
        assert_eq!(archive.len(), 2);
        for (i, expected) in ["Last ferry\n[Image omitted]", "First vessel"]
            .into_iter()
            .enumerate()
        {
            let mut page = archive.by_index(i)?;
            assert_eq!(page.name()?, format!("0{}-Beacon 港.md", i + 1));
            let mut text = String::new();
            page.read_to_string(&mut text)?;
            assert_eq!(text, format!("# ../Beacon/港\n\n{expected}\n"));
        }
        assert_eq!(fs::read(&export.path)?, original);
        Ok(())
    }

    #[test]
    fn batch_rechecks_route_generation_identity_and_size_before_writing() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut m = fixture(dir.path())?;
        for target in [Journal, Notebook, Foundry, WorldAnvil] {
            m.transfer.route.to = target;
            assert!(Batch::start(&m, m.transfer.route).is_none());
        }
        m.transfer.route.to = Obsidian;
        let mut export = Batch::start(&m, m.transfer.route).expect("batch");
        let id = m.book.items[0].id;
        export.preview = Some(id);
        let mut duplicate = m.book.items[0].clone();
        m.book.items.push(duplicate.clone());
        assert!(!export.toggle(&m.book, id));
        m.book.items.pop();
        assert!(export.toggle(&m.book, id));
        let file = dir.path().join("Stale.zip");
        m.book
            .change(&export.path, |b| b.items[0].text = "Revised".into())?;
        assert!(export.write(&file).is_err());
        assert!(!file.exists());
        let mut fresh = Batch::start(&m, m.transfer.route).expect("batch");
        duplicate.id = Uuid::new_v4();
        duplicate.text = "x".repeat(MAX_FILE);
        fresh.preview = Some(duplicate.id);
        m.book.items.push(duplicate.clone());
        assert!(!fresh.toggle(&m.book, duplicate.id));
        Ok(())
    }
}
