//! Only the currently authorised, live directory is searchable. Never copy
//! Foundry data into the PWQ server, persistent drafts or the demo.
use super::*;
mod article;

const PAGE: usize = 12;
#[derive(Default)]
pub(super) struct Library {
    pub(super) visible: bool,
    connected: bool,
    dirty: bool,
    pending: String,
    directory: Value,
    cursor: String,
    pack: String,
    requested_page: Option<u64>,
    show_packs: bool,
    expanded: std::collections::BTreeSet<String>,
    books: quill_design::vtt::Books,
    selected: Option<usize>,
    doc: Value,
    page: usize,
}

impl Library {
    fn reset(&mut self) {
        self.pending.clear();
        self.cursor.clear();
        self.pack.clear();
        self.requested_page = None;
        self.show_packs = false;
        self.expanded.clear();
        self.dirty = false;
        self.directory = Value::Null;
        self.books = Default::default();
        self.selected = None;
        self.doc = Value::Null;
        self.page = 0;
    }
    fn entries(&self, query: &str) -> Vec<(usize, &Value)> {
        let query = query.trim().to_lowercase();
        arr(&self.directory, "docs")
            .iter()
            .enumerate()
            .filter(|(_, doc)| {
                query.is_empty()
                    || ["kind", "parent", "category", "name"]
                        .iter()
                        .any(|key| s(doc, key).to_lowercase().contains(&query))
            })
            .collect()
    }
}

impl App {
    pub(super) fn library_action(&mut self, action: &str) {
        if !matches!(
            self.get("relay-stream"),
            "paired" | "connecting" | "connected"
        ) {
            return;
        }
        let relay = &mut self.accounts.relay;
        let lib = &mut relay.library;
        match action {
            "a:relay-library-hide" => lib.visible = false,
            "a:relay-library" => {
                lib.visible = true;
                if !lib.connected && lib.pending.is_empty() {
                    lib.pending = "connecting".into();
                    let d = &relay.preset;
                    let e = json!({"kind":"a:relay-library","epoch":self.form_epoch,"relay":d["relay_url"],"world":d["world"]});
                    self.notice.clear();
                    self.effect(e);
                } else if lib.connected
                    && lib.pending.is_empty()
                    && (lib.dirty || lib.directory.is_null())
                {
                    self.library_action("a:relay-library-list");
                }
            }
            _ if !lib.visible || !lib.connected || !lib.pending.is_empty() => {}
            "a:relay-library-packs" if !arr(&lib.directory, "packs").is_empty() => {
                lib.show_packs = !lib.show_packs;
                lib.page = 0;
            }
            _ if action.starts_with("a:relay-library-pack:") && lib.show_packs => {
                let Some(entry) = action
                    .rsplit(':')
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .and_then(|i| arr(&lib.directory, "packs").get(i))
                else {
                    return;
                };
                let pack = s(entry, "id").to_owned();
                if pack.is_empty() {
                    return;
                }
                lib.reset();
                lib.pending = "pack".into();
                lib.pack = pack;
                let effect = json!({"kind":"a:relay-request","epoch":self.form_epoch,"request":{"op":"pack","pack":lib.pack}});
                self.set("relay-filter", "");
                self.effect(effect);
            }
            "a:relay-library-before" | "a:relay-library-after" if !lib.pack.is_empty() => {
                let Some(page) = lib.doc["page"].as_u64() else {
                    return;
                };
                let count = lib.doc["pageCount"].as_u64().unwrap_or_default();
                let target = if action.ends_with("before") {
                    page.saturating_sub(1)
                } else {
                    page.saturating_add(1)
                };
                if !(1..=count).contains(&target) {
                    return;
                }
                lib.pending = s(&lib.doc, "uuid").to_owned();
                lib.doc = Value::Null;
                lib.requested_page = Some(target);
                let effect = json!({"kind":"a:relay-request","epoch":self.form_epoch,"request":{"op":"read","uuid":lib.pending,"page":target}});
                self.effect(effect);
            }
            "a:relay-library-more" => {
                let cursor = s(&lib.directory, "next").to_owned();
                if cursor.is_empty() {
                    return;
                }
                let pack = std::mem::take(&mut lib.pack);
                lib.reset();
                lib.cursor = cursor;
                let request = if pack.is_empty() {
                    lib.pending = "list".into();
                    json!({"op":"list","cursor":lib.cursor})
                } else {
                    lib.pending = "pack".into();
                    lib.pack = pack;
                    json!({"op":"pack","pack":lib.pack,"cursor":lib.cursor})
                };
                let effect =
                    json!({"kind":"a:relay-request","epoch":self.form_epoch,"request":request});
                self.effect(effect);
            }
            "a:relay-library-books" => {
                if lib.expanded.is_empty() {
                    lib.expanded = arr(&lib.directory, "docs")
                        .iter()
                        .filter_map(|d| {
                            quill_design::vtt::Provider::Foundry
                                .book(s(d, "uuid"))
                                .map(str::to_owned)
                        })
                        .collect();
                } else {
                    lib.expanded.clear();
                }
                lib.page = 0;
            }
            _ if action.starts_with("a:relay-library-book:") => {
                if let Some(id) = action
                    .rsplit(':')
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .and_then(|i| arr(&lib.directory, "docs").get(i))
                    .and_then(|d| quill_design::vtt::Provider::Foundry.book(s(d, "uuid")))
                    && !lib.expanded.remove(id)
                {
                    lib.expanded.insert(id.to_owned());
                }
            }
            "a:relay-library-list" => {
                self.notice.clear();
                lib.reset();
                lib.pending = "list".into();
                self.effect(json!({"kind":"a:relay-request","epoch":self.form_epoch,"request":{"op":"list"}}));
            }
            "a:relay-library-next" => lib.page = lib.page.saturating_add(1),
            "a:relay-library-previous" => lib.page = lib.page.saturating_sub(1),
            "a:relay-library-filter" => lib.page = 0,
            "a:relay-library-back" => lib.doc = Value::Null,
            _ => {
                let Some(index) = action
                    .strip_prefix("a:relay-library-read:")
                    .and_then(|v| v.parse::<usize>().ok())
                else {
                    return;
                };
                let Some(doc) = arr(&lib.directory, "docs").get(index) else {
                    return;
                };
                lib.selected = Some(index);
                lib.pending = s(doc, "uuid").into();
                let e = json!({"kind":"a:relay-request","epoch":self.form_epoch,"request":{"op":"read","uuid":lib.pending}});
                self.effect(e);
            }
        }
    }
    pub(super) fn library_notification(&mut self, mut msg: Value) {
        let lib = &mut self.accounts.relay.library;
        match s(&msg, "state") {
            "library-ready" if lib.pending == "connecting" => {
                lib.connected = true;
                lib.pending.clear();
                if lib.visible {
                    self.library_action("a:relay-library-list");
                }
            }
            "library-refresh" if lib.connected && lib.visible && lib.dirty => {
                self.library_action("a:relay-library-list");
            }
            "library-closed" => {
                lib.reset();
                lib.connected = false;
                self.notice="Library closed. Check player approval, Allow desktop library and other readers in Foundry.".into();
            }
            "library" if lib.connected => {
                let data = &mut msg["data"];
                match s(data, "op") {
                    // The relay replaces an in-flight response with this frame.
                    // Drop all readable data synchronously, including a document
                    // already on screen. Coalesce bursts to one directory read.
                    "invalidate" if !lib.dirty => {
                        lib.reset();
                        lib.dirty = true;
                        if lib.visible {
                            self.effect(json!({"kind":"a:relay-refresh","epoch":self.form_epoch}));
                        }
                    }
                    _ if lib.dirty => {}
                    op @ ("pack" | "list")
                        if lib.pending == op
                            && (op == "list"
                                || !lib.pack.is_empty() && data["pack"] == lib.pack)
                            && arr(data, "packs").len() <= 512
                            && quill_design::vtt::directory_page(
                                &lib.cursor,
                                s(data, "cursor"),
                                s(data, "next"),
                                data["truncated"] == true,
                            )
                            && data["docs"].is_array()
                            && arr(data, "docs").len() <= 10_000 =>
                    {
                        lib.books = quill_design::vtt::Books::index(
                            quill_design::vtt::Provider::Foundry,
                            arr(data, "docs")
                                .iter()
                                .enumerate()
                                .filter(|(_, d)| s(d, "kind") == "journal")
                                .map(|(i, d)| (i, s(d, "uuid"))),
                        );
                        lib.directory = data.take();
                        lib.pending.clear();
                    }
                    "read"
                        if lib.selected.is_some()
                            && !lib.pending.is_empty()
                            && data["doc"]["uuid"] == lib.pending
                            && match data["doc"]["page"].as_u64() {
                                None => {
                                    lib.requested_page.is_none()
                                        && data["doc"]["page"].is_null()
                                        && data["doc"]["pageCount"].is_null()
                                }
                                Some(n) => {
                                    !lib.pack.is_empty()
                                        && n == lib.requested_page.unwrap_or(1)
                                        && n > 0
                                        && data["doc"]["pageCount"]
                                            .as_u64()
                                            .is_some_and(|count| count >= n && count <= 10000)
                                }
                            } =>
                    {
                        lib.requested_page = None;
                        lib.doc = data["doc"].take();
                        lib.pending.clear();
                    }
                    _ => {
                        lib.reset();
                        self.notice="The library changed or access was denied. Refresh to check permissions.".into();
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn library_rows(&self, rows: &mut Vec<Node>) {
        let lib = &self.accounts.relay.library;
        if lib.dirty {
            rows.push(caption(
                "p",
                "Foundry changed. Refreshing the authorised library…",
            ));
        } else if !lib.pending.is_empty() {
            rows.push(caption("p", "Loading from Foundry…"));
        } else if !lib.connected {
            rows.push(command("Reconnect library", "a:relay-library"));
        } else if lib.doc.is_object() {
            rows.push(command("Back to library", "a:relay-library-back"));
            if let Some(page) = lib.selected.and_then(|index| lib.books.page(index)) {
                let mut controls = Vec::new();
                if let Some(prev) = page.previous {
                    controls.push(command(
                        "Previous page",
                        format!("a:relay-library-read:{prev}"),
                    ));
                }
                controls.push(text(
                    "span",
                    format!("Page {} of {}", page.number, page.count),
                ));
                if let Some(next) = page.next {
                    controls.push(command("Next page", format!("a:relay-library-read:{next}")));
                }
                rows.push(row(controls));
            }
            let doc = &lib.doc;
            if let Some(n) = doc["page"].as_u64() {
                let count = doc["pageCount"].as_u64().unwrap_or(n);
                rows.push(row(vec![
                    command("Previous page", "a:relay-library-before").disabled(n <= 1),
                    text("span", format!("Page {n} of {count}")),
                    command("Next page", "a:relay-library-after").disabled(n >= count),
                ]));
                rows.push(text("small", s(doc, "pageName")));
            }
            rows.push(text("small", s(doc, "parent")));
            if !s(doc, "category").is_empty() {
                rows.push(text("small", s(doc, "category")));
            }
            rows.push(text("h3", s(doc, "name")));
            for detail in arr(doc, "details").iter().take(24) {
                rows.push(row(vec![
                    text("strong", s(detail, "label")),
                    text("span", s(detail, "value")),
                ]));
            }
            if let Some(article) = article::render(&lib.directory, doc) {
                rows.push(article);
            } else if s(doc, "text").trim().is_empty() && arr(doc, "details").is_empty() {
                rows.push(caption("small", "No details are shared for this entry."));
            } else {
                rows.push(text("p", s(doc, "text")).class("foundry-body"));
            }
            if s(doc, "kind") == "actor" && !s(doc, "uuid").is_empty() {
                let carrier = s(doc, "uuid");
                let inventory = arr(&lib.directory, "docs")
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| {
                        d["kind"] == "item"
                            && s(d, "uuid")
                                .split_once(".Item.")
                                .is_some_and(|(owner, _)| owner == carrier)
                    });
                for (number, (i, d)) in inventory.take(100).enumerate() {
                    if number == 0 {
                        rows.push(caption("h3", "Inventory"));
                    }
                    rows.push(
                        button(s(d, "name"), format!("a:relay-library-read:{i}"))
                            .class("foundry-entry"),
                    );
                }
            }
        } else {
            rows.push(command(
                if lib.pack.is_empty() {
                    "Refresh library"
                } else {
                    "Back to world"
                },
                "a:relay-library-list",
            ));
            let packs = arr(&lib.directory, "packs");
            if !packs.is_empty() {
                rows.push(command(
                    if lib.show_packs {
                        "World documents"
                    } else {
                        "Compendiums"
                    },
                    "a:relay-library-packs",
                ));
            }
            if lib.directory.is_null() {
                return;
            }
            let filter = self.get("relay-filter");
            rows.push(
                field("search", "relay-filter", filter)
                    .hint("Find a journal, actor or item")
                    .action("a:relay-library-filter"),
            );
            if lib.show_packs {
                let q = filter.trim().to_lowercase();
                let selected = packs
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| s(p, "name").to_lowercase().contains(&q))
                    .collect::<Vec<_>>();
                let pages = selected.len().div_ceil(PAGE);
                let page = lib.page.min(pages.saturating_sub(1));
                if pages == 0 {
                    rows.push(caption("small", "No matching entries."));
                }
                if pages > 1 {
                    rows.push(row(vec![
                        command("Previous", "a:relay-library-previous").disabled(page == 0),
                        text("span", format!("{} / {pages}", page + 1)),
                        command("Next", "a:relay-library-next").disabled(page + 1 >= pages),
                    ]));
                }
                for (i, p) in selected.into_iter().skip(page * PAGE).take(PAGE) {
                    rows.push(
                        button(
                            format!("{} · {}", s(p, "kind"), s(p, "name")),
                            format!("a:relay-library-pack:{i}"),
                        )
                        .class("foundry-entry"),
                    );
                }
                return;
            }
            let provider = quill_design::vtt::Provider::Foundry;
            let browsing = filter.trim().is_empty();
            let mut entries = lib.entries(filter);
            if browsing && entries.iter().any(|(i, _)| lib.books.page(*i).is_some()) {
                rows.push(command(
                    if lib.expanded.is_empty() {
                        "Expand all journals"
                    } else {
                        "Collapse all journals"
                    },
                    "a:relay-library-books",
                ));
                entries.retain(|(i, d)| {
                    lib.books.page(*i).is_none_or(|p| {
                        p.number == 1
                            || provider
                                .book(s(d, "uuid"))
                                .is_some_and(|k| lib.expanded.contains(k))
                    })
                });
            }
            if !s(&lib.directory, "next").is_empty() {
                rows.push(command("Next directory batch", "a:relay-library-more"));
            }
            let pages = entries.len().div_ceil(PAGE);
            if pages == 0 {
                rows.push(caption("small", "No matching entries."));
            }
            if lib.directory["truncated"] == true {
                rows.push(caption("small", "Foundry returned a partial directory."));
            }
            let page = lib.page.min(pages.saturating_sub(1));
            if pages > 1 {
                rows.push(row(vec![
                    command("Previous", "a:relay-library-previous").disabled(page == 0),
                    text("span", format!("{} / {pages}", page + 1)),
                    command("Next", "a:relay-library-next").disabled(page + 1 >= pages),
                ]));
            }
            for (i, doc) in entries.into_iter().skip(page * PAGE).take(PAGE) {
                if browsing
                    && let Some(p) = lib.books.page(i)
                    && let Some(id) = provider.book(s(doc, "uuid"))
                {
                    let open = lib.expanded.contains(id);
                    if p.number == 1 {
                        rows.push(
                            button(
                                format!(
                                    "{} {} · {}",
                                    if open { "▾" } else { "▸" },
                                    s(doc, "parent"),
                                    p.count
                                ),
                                format!("a:relay-library-book:{i}"),
                            )
                            .class("foundry-entry"),
                        );
                    }
                    if open {
                        rows.push(
                            button(
                                format!(
                                    "{}  {}",
                                    p.number,
                                    ["category", "name"]
                                        .into_iter()
                                        .map(|key| s(doc, key))
                                        .filter(|v| !v.is_empty())
                                        .collect::<Vec<_>>()
                                        .join(" · ")
                                ),
                                format!("a:relay-library-read:{i}"),
                            )
                            .class("foundry-entry journal-page"),
                        );
                    }
                    continue;
                }
                let title = ["kind", "parent", "name"]
                    .into_iter()
                    .map(|key| s(doc, key))
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                rows.push(
                    text("button", title)
                        .class("foundry-entry")
                        .action(format!("a:relay-library-read:{i}")),
                );
            }
        }
    }
}
