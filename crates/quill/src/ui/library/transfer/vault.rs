//! Selective, read-only folder import. Each page defaults to Skip. Only a
//! reviewed write can change the private book, never the selected folder.
use super::*;
use std::path::Path;
mod files;
mod panel;
use files::{Index, MAX_SELECTION};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Decision {
    Skip,
    Copy,
    Update(Uuid),
    Link(Uuid),
}

impl Decision {
    fn writes(self) -> bool {
        matches!(self, Self::Copy | Self::Update(_))
    }
}

struct Page {
    index: usize,
    item: Material,
    links: BTreeSet<usize>,
    images: BTreeSet<usize>,
    mentions: usize,
    cover: Option<(usize, Arc<gpui::Image>)>,
    action: Decision,
}

impl Page {
    fn target(&self) -> Option<Uuid> {
        match self.action {
            Decision::Skip => None,
            Decision::Copy => Some(self.item.id),
            Decision::Update(id) | Decision::Link(id) => Some(id),
        }
    }
}

pub(super) struct Folder {
    index: Arc<Index>,
    selected: BTreeSet<usize>,
    pages: Vec<Page>,
    current: usize,
    generation: u64,
    page: usize,
}

impl Folder {
    fn new(index: Index) -> Self {
        Self {
            index: Arc::new(index),
            selected: BTreeSet::new(),
            pages: Vec::new(),
            current: 0,
            generation: 0,
            page: 0,
        }
    }

    fn links(&self, source: &Page) -> Vec<Uuid> {
        self.pages
            .iter()
            .filter(|other| source.links.contains(&other.index))
            .filter_map(Page::target)
            .collect()
    }

    fn save(&self, route: Route, book: &mut Book, path: &Path) -> StorageResult<BTreeSet<Uuid>> {
        let stale = || io::Error::other("Review the selection again");
        if route.from != Obsidian
            || !route.from.supports(route.to)
            || self.generation != book.generation()
        {
            return Err(stale().into());
        }
        let mut changed = BTreeSet::new();
        let mut entries = Vec::new();
        for page in &self.pages {
            let Some(id) = page.target() else {
                continue;
            };
            let plan = Plan::new(&page.item, route, book);
            if page.action == Decision::Link(id) {
                if plan.previous.is_none_or(|target| target.id != id) {
                    return Err(stale().into());
                }
                continue;
            }
            let item = if page.action == Decision::Copy {
                if book.items.iter().any(|entry| entry.id == id) {
                    return Err(stale().into());
                }
                let mut item = plan.copy().ok_or_else(stale)?;
                item.id = id;
                item.links = self.links(page);
                if let Some((_, png)) = &page.cover {
                    item.png = Some(STANDARD.encode(&png.bytes));
                    item.has_image = true;
                }
                item
            } else {
                plan.update()
                    .filter(|item| item.id == id)
                    .ok_or_else(stale)?
            };
            if item.kind != page.item.kind
                || !item.valid()
                || !changed.insert(id)
                || book.drafts.iter().flatten().any(|d| d.id == id)
            {
                return Err(stale().into());
            }
            entries.push(item.into_private());
        }
        if entries.is_empty() {
            return Err(stale().into());
        }
        book.change(path, |book| {
            for item in &entries {
                book.remember_claim(item);
            }
            book.tool_access.retain(|id, _| !changed.contains(id));
            book.items.retain(|entry| !changed.contains(&entry.id));
            book.items.splice(0..0, entries);
        })?;
        Ok(changed)
    }
}

impl Desktop {
    pub(super) fn pick_vault(&mut self, cx: &Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Choose folder").into()),
        });
        let token = Uuid::new_v4();
        let campaign = self.active;
        let route = self.materials.transfer.route;
        self.materials.transfer.pending = Some(token);
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {return;};
            let Some(root) = paths.into_iter().next() else {return;};
            let result = runtime.spawn_blocking(move || Index::scan(&root)).await.ok().flatten();
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.materials.transfer;
                if app.active != campaign || state.pending != Some(token) || state.route != route { return; }
                state.pending = None;
                if let Some(index) = result {
                    state.imported = None;
                    state.folder = Some(Folder::new(index));
                } else {
                    app.error = Some(tr("Choose a readable folder with Markdown files and at most 10,000 entries.").into());
                }
                cx.notify();
            });
        }).detach();
    }

    fn load_selection(&mut self, cx: &Context<Self>) {
        let state = &mut self.materials.transfer;
        let Some(folder) = &state.folder else {
            return;
        };
        let index = Arc::clone(&folder.index);
        let selected = folder.selected.clone();
        let kind = if state.route.to == Journal {
            Kind::Knowledge
        } else {
            Kind::Note
        };
        let token = Uuid::new_v4();
        state.pending = Some(token);
        let campaign = self.active;
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime.spawn_blocking(move || index.load(&selected, kind)).await.ok().flatten();
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.materials.transfer;
                if app.active != campaign || state.pending != Some(token) { return; }
                state.pending = None;
                let Some(folder) = &mut state.folder else {return;};
                if let Some(pages) = result {
                    folder.generation = app.materials.book.generation();
                    folder.pages = pages;
                    folder.current = 0;
                } else {
                    app.error = Some(tr("Check the selected notes. Use short titles and non-empty UTF-8 files up to 1 MiB each, 8 MiB total.").into());
                }
                cx.notify();
            });
        }).detach();
    }

    fn load_cover(&mut self, image: usize, cx: &Context<Self>) {
        let state = &mut self.materials.transfer;
        let Some(folder) = &state.folder else {
            return;
        };
        let Some(page) = folder
            .pages
            .get(folder.current)
            .filter(|p| p.images.contains(&image))
        else {
            return;
        };
        let id = page.item.id;
        let index = Arc::clone(&folder.index);
        let token = Uuid::new_v4();
        state.pending = Some(token);
        let campaign = self.active;
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || index.cover(image))
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.materials.transfer;
                if app.active != campaign || state.pending != Some(token) {
                    return;
                }
                state.pending = None;
                let Some(folder) = &mut state.folder else {
                    return;
                };
                let Some(page) = folder
                    .pages
                    .get_mut(folder.current)
                    .filter(|p| p.item.id == id && p.action == Decision::Copy)
                else {
                    return;
                };
                if let Some(png) = result {
                    page.cover = Some((image, png));
                } else {
                    app.error = Some(tr("Could not open this image.").into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_selection(&mut self, cx: &mut Context<Self>) {
        let m = &mut self.materials;
        let Some(folder) = &m.transfer.folder else {
            return;
        };
        let Some(path) = m.path.as_deref() else {
            return;
        };
        if m.campaign != self.active
            || m.edit.is_some()
            || m.share.is_some()
            || m.failed
            || m.transfer.pending.is_some()
        {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
        } else if let Ok(ids) = folder.save(m.transfer.route, &mut m.book, path) {
            for id in ids {
                m.board.invalidate(id);
            }
            m.transfer.folder = None;
            self.inform(tr("Import finished"), cx);
        } else {
            self.error = Some(tr("Could not save these changes. Check the notebook and review the selection again.").into());
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
