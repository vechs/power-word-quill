//! Selective, read-only folder import. Each page defaults to Skip. Only a
//! reviewed write can change the private book, never the selected folder.
use super::*;
use std::path::Path;
mod files;
mod panel;
use files::{Index, LoadError, MAX_SELECTION};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Decision {
    Skip,
    Copy,
    Update(Uuid, [bool; 2]),
    Link(Uuid),
}

impl Decision {
    fn writes(self) -> bool {
        matches!(self, Self::Copy | Self::Update(..))
    }
}

// The preview is descriptive only. Save rebuilds the authorised plan and
// checks the book generation rather than trusting a cached classification.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Preview {
    New,
    Conflict,
    Current,
    Changes([bool; 2]),
}

impl Preview {
    fn compare(page: &Page, batch: &[Page], route: Route, book: &Book) -> Self {
        let plan = Plan::new(&page.item, route, book);
        if let Some(previous) = plan.previous {
            let differences = plan.differences();
            if !differences.contains(&true) {
                return Self::Current;
            }
            if book
                .drafts
                .iter()
                .flatten()
                .any(|draft| draft.id == previous.id)
            {
                return Self::Conflict;
            }
            return Self::Changes(differences);
        }
        if plan.ambiguous
            || plan.same_title
            || batch.iter().any(|other| {
                other.index != page.index
                    && plan::matching_titles(&other.item.title, &page.item.title)
            })
        {
            Self::Conflict
        } else {
            Self::New
        }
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
    preview: Preview,
}

impl Page {
    fn target(&self) -> Option<Uuid> {
        match self.action {
            Decision::Skip => None,
            Decision::Copy => Some(self.item.id),
            Decision::Update(id, _) | Decision::Link(id) => Some(id),
        }
    }
}

pub(super) struct Folder {
    index: Arc<Index>,
    mapped: BTreeSet<usize>,
    saved_only: bool,
    selected: BTreeSet<usize>,
    pages: Vec<Page>,
    current: usize,
    generation: u64,
    page: usize,
    invalid: Option<usize>,
}

impl Folder {
    fn saved_identities(route: Route, book: &Book) -> BTreeSet<String> {
        let kind = match route.to {
            Journal => Kind::Knowledge,
            Notebook => Kind::Note,
            _ => return BTreeSet::new(),
        };
        book.items
            .iter()
            .filter(|entry| entry.author.is_none() && entry.kind == kind)
            .filter_map(
                |entry| match (route.from, entry.transfer_origin.as_ref()?) {
                    (Obsidian, TransferOrigin::Markdown(key))
                    | (LegendKeeper, TransferOrigin::LegendKeeper(key)) => Some(key.clone()),
                    // A World Anvil file needs the selected article's IDs as well.
                    _ => None,
                },
            )
            .collect()
    }

    fn new(index: Index, mapped: BTreeSet<usize>) -> Self {
        Self {
            index: Arc::new(index),
            mapped,
            saved_only: false,
            selected: BTreeSet::new(),
            pages: Vec::new(),
            current: 0,
            generation: 0,
            page: 0,
            invalid: None,
        }
    }

    fn begin_review(&mut self, mut pages: Vec<Page>, route: Route, book: &Book) {
        self.generation = book.generation();
        for i in 0..pages.len() {
            pages[i].preview = Preview::compare(&pages[i], &pages, route, book);
        }
        self.pages = pages;
        self.current = 0;
    }

    pub(super) fn review_item(&self, generation: u64) -> Option<&Material> {
        (self.generation == generation).then_some(&self.pages.get(self.current)?.item)
    }

    pub(super) fn stage_update(&mut self, source: Key, target: Uuid, fields: [bool; 2]) {
        if let Some(page) = self
            .pages
            .get_mut(self.current)
            .filter(|p| p.item.key() == source)
        {
            page.action = Decision::Update(target, fields);
            page.cover = None;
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
        if route.from != self.index.source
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
                if route.from != Obsidian || plan.previous.is_none_or(|target| target.id != id) {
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
                if route.from != Obsidian && (!page.links.is_empty() || page.cover.is_some()) {
                    return Err(stale().into());
                }
                item.links = self.links(page);
                if let Some((_, png)) = &page.cover {
                    item.png = Some(STANDARD.encode(&png.bytes));
                    item.has_image = true;
                }
                item
            } else {
                let Decision::Update(_, take) = page.action else {
                    return Err(stale().into());
                };
                plan.update(take)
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
        self.materials.transfer.imported = None;
        self.materials.transfer.pending = Some(token);
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let Some(root) = prompt
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|paths| paths.into_iter().next())
            else {
                let _ = this.update(cx, |app, cx| {
                    if app.materials.transfer.pending == Some(token) {
                        app.materials.transfer.pending = None;
                        cx.notify();
                    }
                });
                return;
            };
            let Some(identities) = this.update(cx, |app, _| {
                let state = &app.materials.transfer;
                (app.active == campaign && state.pending == Some(token) && state.route == route)
                    .then(|| Folder::saved_identities(route, &app.materials.book))
            }).ok().flatten() else {
                return;
            };
            let result = runtime
                .spawn_blocking(move || {
                    let index = Index::scan(&root, route.from)?;
                    let mapped = index.mapped(&identities);
                    Some((index, mapped))
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.materials.transfer;
                if app.active != campaign || state.pending != Some(token) || state.route != route {
                    return;
                }
                state.pending = None;
                if let Some((index, mapped)) = result {
                    state.folder = Some(Folder::new(index, mapped));
                } else {
                    app.error = Some(
                        tr("Choose a readable folder with matching files and at most 10,000 entries.")
                            .into(),
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_selection(&mut self, cx: &Context<Self>) {
        let state = &mut self.materials.transfer;
        let Some(folder) = &state.folder else {
            return;
        };
        let index = Arc::clone(&folder.index);
        let selected = folder.selected.clone();
        let route = state.route;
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
            let result = runtime
                .spawn_blocking(move || index.load(&selected, kind))
                .await
                .unwrap_or(Err(LoadError::Selection));
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.materials.transfer;
                if app.active != campaign || state.route != route || state.pending != Some(token) {
                    return;
                }
                state.pending = None;
                let Some(folder) = &mut state.folder else {
                    return;
                };
                folder.invalid = None;
                match result {
                    Ok(pages) => {
                        folder.begin_review(pages, route, &app.materials.book);
                    }
                    Err(LoadError::File(index)) => folder.invalid = Some(index),
                    Err(LoadError::Selection) => {
                        app.error = Some(
                            tr("Choose up to 24 files, 1 MiB each and 8 MiB in total.").into(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
