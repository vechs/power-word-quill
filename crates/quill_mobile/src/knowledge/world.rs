//! Explicit relay browsing and publication from Transfer. Never persist a
//! registration or use the transcript GM label to decide access.
use super::*;
use foundry::{AutoSyncStatus, Client};
use quill_design::vtt::{Books, Provider};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct World {
    pub(super) url: String,
    pub(super) token: String,
    preset: Option<quill_sync::CampaignVtt>,
    pub(super) preview: Vec<String>,
    lookup: Option<std::sync::mpsc::Receiver<quill_sync::CampaignVtt>>,
    client: Option<Client>,
    import: Option<String>,
    revoked: Option<String>,
    offline: bool,
    list: Value,
    books: Books,
    pack: Value,
    doc: Value,
    busy: bool,
    refresh: bool,
    offset: usize,
    detail_offset: usize,
    inline_page: usize,
    inventory_page: usize,
    confirm: Option<&'static str>,
    audience: BTreeSet<String>,
    packs: BTreeSet<String>,
    status: AutoSyncStatus,
    message: String,
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn name(v: &Value) -> &str {
    v["name"].as_str().unwrap_or_default()
}

impl World {
    pub(super) fn owlbear(&self, state: &ClientState) -> bool {
        self.preset.as_ref().is_some_and(|p| {
            quill_design::vtt::supports(
                &p.provider,
                quill_design::vtt::Capability::CharacterSelection,
            ) && p.current(state)
        })
    }
    pub(super) fn preview_labels(&mut self, input: &str, state: &ClientState) {
        self.preview.clear();
        if !self.owlbear(state) || state.shared.role != "owner" {
            return;
        }
        if let Some(labels) = quill_design::vtt::owlbear_selection(input) {
            self.preview = labels;
            self.message.clear();
        } else {
            self.message =
                "Paste the JSON from the PWQ Owlbear extension with up to 100 character labels."
                    .into();
        }
    }

    fn connect(&mut self, offline: bool) {
        if self.client.is_some() {
            return;
        }
        match Client::connect(&self.url, &self.token, offline) {
            Ok(client) => {
                self.client = Some(client);
                self.token.clear();
                self.offline = offline;
                self.busy = true;
                self.message.clear();
            }
            Err(error) => self.message = error.into(),
        }
    }
    fn revoke(&mut self) {
        if let Some(id) = self.import.take() {
            self.revoked = Some(id);
        }
    }
    fn disconnect(&mut self, message: &str) {
        self.revoke();
        *self = Self {
            url: if self.preset.is_none() {
                std::mem::take(&mut self.url)
            } else {
                String::new()
            },
            revoked: self.revoked.take(),
            message: message.into(),
            ..Self::default()
        };
    }
    fn request(&mut self, request: Value) {
        if self.busy {
            return;
        }
        self.confirm = None;
        if self.client.as_ref().is_some_and(|c| c.send(request)) {
            self.busy = true;
        } else {
            self.disconnect("Connection closed. Reconnect to continue.");
        }
    }
    fn reset(&mut self) {
        self.revoke();
        self.list = Value::Null;
        self.books = Books::default();
        self.doc = Value::Null;
        self.pack = Value::Null;
        self.audience.clear();
        self.confirm = None;
        self.offset = 0;
        self.packs.clear();
        if let Some(c) = &self.client {
            c.set_auto_sync(None);
        }
    }
    fn reload(&mut self) {
        self.reset();
        self.refresh = self.busy;
        if !self.busy {
            self.request(json!({"op":"list"}));
        }
    }
    fn docs(&self) -> &[Value] {
        if self.pack.is_null() {
            rows(&self.list["docs"])
        } else {
            rows(&self.pack["docs"])
        }
    }
    fn directory(&self) -> &Value {
        if self.pack.is_null() {
            &self.list
        } else {
            &self.pack
        }
    }
    fn paginated(&self) -> bool {
        [&self.pack, &self.list]
            .iter()
            .any(|d| d["cursor"].is_string() || d["next"].is_string())
    }
    fn directory_request(&self, advance: bool) -> Option<Value> {
        if self.busy || self.offline || !self.doc.is_null() {
            return None;
        }
        let mut request = if self.pack.is_null() {
            json!({"op":"list"})
        } else {
            json!({"op":"pack","pack":self.pack["pack"].as_str()?})
        };
        if advance {
            request["cursor"] = json!(self.directory()["next"].as_str()?);
        }
        Some(request)
    }
    fn switch_directory(&mut self, request: Value) {
        if self
            .directory_request(request.get("cursor").is_some())
            .as_ref()
            != Some(&request)
        {
            return;
        }
        self.revoke();
        if self.pack.is_null() {
            self.reset();
        } else {
            self.pack = Value::Null;
            self.offset = 0;
        }
        self.request(request);
    }
    fn pack_position(&self) -> Option<(usize, usize)> {
        if self.offline || self.pack.is_null() || self.doc["kind"] != "journal" {
            return None;
        }
        if let Some(page) = self.doc["page"].as_u64() {
            Some((page as usize, self.doc["pageCount"].as_u64()? as usize))
        } else {
            let count = rows(&self.doc["pages"]).len();
            (count > 1 && self.inline_page < count).then_some((self.inline_page + 1, count))
        }
    }
    fn turn(&mut self, target: usize) {
        let Some((page, count)) = self.pack_position() else {
            return;
        };
        if self.busy || !(1..=count).contains(&target) || target.abs_diff(page) != 1 {
            return;
        }
        if self.doc["page"].is_u64() {
            self.request(json!({"op":"read","uuid":self.doc["uuid"],"page":target}));
        } else {
            self.inline_page = target - 1;
            self.detail_offset = 0;
        }
    }
    fn page_blocks(&self) -> &[Value] {
        if self.doc["pages"].is_null() {
            return rows(&self.doc["blocks"]);
        }
        quill_design::vtt::inline_page(&self.doc, self.inline_page).unwrap_or_default()
    }
    fn index_books(&mut self) {
        self.books = Books::index(
            Provider::Foundry,
            rows(&self.list["docs"])
                .iter()
                .enumerate()
                .filter(|(_, d)| d["kind"] == "journal")
                .filter_map(|(i, d)| Some((i, d["uuid"].as_str()?))),
        );
    }
    fn page(&self) -> Option<quill_design::vtt::Page> {
        if !self.pack.is_null() || self.doc["kind"] != "journal" {
            return None;
        }
        self.books.page(
            self.docs()
                .iter()
                .position(|d| d["uuid"] == self.doc["uuid"])?,
        )
    }
    fn apply_delta(&mut self, v: &Value) -> bool {
        if !v["base"].is_u64()
            || !v["seq"].is_u64()
            || self.list["truncated"] == true
            || self.list["seq"] != v["base"]
            || v["base"].as_u64().and_then(|n| n.checked_add(1)) != v["seq"].as_u64()
            || !v["remove"].is_array()
            || !v["upsert"].is_array()
            || rows(&v["upsert"]).len() + rows(&v["remove"]).len() > 10_000
        {
            return false;
        }
        let Some(docs) = self.list["docs"].as_array_mut() else {
            return false;
        };
        let known: BTreeSet<_> = docs.iter().filter_map(|d| d["uuid"].as_str()).collect();
        if rows(&v["remove"])
            .iter()
            .any(|id| !id.as_str().is_some_and(|id| known.contains(id)))
        {
            return false;
        }
        let mut changed = BTreeSet::new();
        for id in rows(&v["remove"])
            .iter()
            .chain(rows(&v["upsert"]).iter().map(|d| &d["uuid"]))
        {
            let Some(id) = id.as_str() else { return false };
            if id.is_empty() || id.starts_with("Compendium.") || !changed.insert(id) {
                return false;
            }
        }
        // Keep unchanged page positions when an edit renames a sibling.
        let positions = docs
            .iter()
            .enumerate()
            .filter_map(|(i, d)| Some((d["uuid"].as_str()?.to_string(), i)))
            .collect::<std::collections::HashMap<_, _>>();
        let removals = rows(&v["remove"]);
        let additions = rows(&v["upsert"])
            .iter()
            .filter(|row| !positions.contains_key(row["uuid"].as_str().unwrap_or_default()))
            .count();
        if docs.len() - removals.len() + additions > 10_000 {
            return false;
        }
        for row in rows(&v["upsert"]) {
            if let Some(&i) = positions.get(row["uuid"].as_str().unwrap_or_default()) {
                docs[i] = row.clone();
            } else {
                docs.push(row.clone());
            }
        }
        let removed: BTreeSet<_> = removals.iter().filter_map(Value::as_str).collect();
        docs.retain(|doc| !removed.contains(doc["uuid"].as_str().unwrap_or_default()));
        self.index_books();
        self.list["seq"] = v["seq"].clone();
        self.offset = 0;
        true
    }
    fn matches(&self, doc: &Value) -> bool {
        if (!doc["pages"].is_null()
            && (self.offline
                || self.pack.is_null()
                || quill_design::vtt::inline_page(doc, 0).is_none()))
            || !doc["uuid"].as_str().is_some_and(|id| !id.is_empty())
            || !doc["revision"].is_string()
            || !doc["text"].is_string()
            || !matches!(doc["access"].as_str(), Some("owner" | "observer"))
            || !matches!(
                doc["kind"].as_str(),
                Some("journal" | "item" | "actor" | "scene")
            )
        {
            return false;
        }
        // Live, unmanaged gameplay updates can change the revision without
        // changing any directory fields. Match the desktop exception exactly.
        let gameplay = !self.offline
            && self.pack.is_null()
            && doc["kind"] != "journal"
            && doc["managed"] == false
            && doc["revision"]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        self.docs().iter().any(|listed| {
            (listed["revision"] == doc["revision"] || gameplay)
                && [
                    "uuid", "kind", "name", "subtype", "access", "parent", "managed", "audience",
                    "links",
                ]
                .iter()
                .all(|&key| listed[key] == doc[key])
        })
    }
    fn receive(&mut self, mut v: Value) {
        let op = v["op"].as_str().unwrap_or_default();
        if matches!(op, "invalidate" | "error") {
            self.revoke();
        }
        if op == "invalidate" {
            // Drop any old detail immediately. Consume an outstanding operation
            // before issuing a fresh list on the same ordered connection.
            self.doc = Value::Null;
            self.confirm = None;
            if v["delta"] == true && !self.busy && !self.paginated() && self.list["seq"].is_u64() {
                self.request(json!({"op":"sync","since":self.list["seq"]}));
            } else {
                self.reload();
            }
            return;
        }
        self.busy = false;
        if op == "cleared" {
            self.disconnect("Offline copies cleared.");
            return;
        }
        if op == "published" {
            self.message = "Published in Foundry.".into();
            self.reload();
            return;
        }
        if self.refresh {
            self.reload();
            return;
        }
        match op {
            "list" => {
                self.reset();
                self.list = v;
                self.index_books();
            }
            "delta" => {
                if !self.apply_delta(&v) {
                    self.reload()
                }
            }
            "pack" => {
                self.pack = v;
                self.offset = 0;
            }
            "read" => {
                let doc = &v["doc"];
                if self.matches(doc)
                    && (self.doc["page"].is_null() || self.doc["pageCount"] == doc["pageCount"])
                {
                    self.inline_page = 0;
                    self.inventory_page = 0;
                    self.doc = v["doc"].take();
                    self.detail_offset = 0;
                } else {
                    self.message = "Document changed. Open it again.".into();
                    self.reload();
                }
            }
            "saved" => self.message = "Saved a temporary offline copy on the relay.".into(),
            "error" => match v["code"].as_str() {
                Some("rejected") => self.message = "The Foundry GM declined or timed out.".into(),
                Some("conflict") => self.message = quill_design::vtt::JOURNAL_CONFLICT.into(),
                Some("busy") => self.message = "Foundry is busy. Try again later.".into(),
                Some("stale") => {
                    self.message = "The library changed. Choose the document again.".into();
                    self.reload();
                }
                _ => self.disconnect("Access unavailable. Check your Foundry connection."),
            },
            _ => self.disconnect("Unexpected relay response."),
        }
    }
    fn configure(&mut self, selection: Option<BTreeSet<String>>) {
        self.confirm = None;
        if self.client.as_ref().is_some_and(|c| {
            c.set_auto_sync(selection.as_ref().map(|s| s.iter().cloned().collect()))
        }) {
            self.packs = selection.unwrap_or_default();
            self.message.clear();
        } else {
            self.message = "Choose up to 32 compendiums.".into()
        }
    }
}

impl Reader {
    pub(super) fn poll_world(&mut self) -> bool {
        let k = &mut self.knowledge;
        let w = &mut k.world;
        let mut changed = false;
        if w.preset.as_ref().is_some_and(|v| !v.current(&self.state)) {
            w.disconnect("Campaign access changed. Choose the relay again.");
            w.url.clear();
            changed = true;
        }
        if let Some(rx) = &w.lookup {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    w.lookup = None;
                    changed = true;
                    match result {
                        Ok(preset)
                            if preset.current(&self.state)
                                && preset.provider == "foundry"
                                && !preset.relay_url.is_empty() =>
                        {
                            w.url = preset.relay_url.clone();
                            w.message = format!(
                                "{} · Check the relay address before entering your Foundry token.",
                                preset.world
                            );
                            w.preset = Some(preset);
                        }
                        Ok(preset)
                            if preset.current(&self.state)
                                && quill_design::vtt::supports(
                                    &preset.provider,
                                    quill_design::vtt::Capability::CharacterSelection,
                                ) =>
                        {
                            w.preset = Some(preset);
                        }
                        Ok(preset) if preset.current(&self.state) => {
                            w.message =
                                "No Foundry relay is shared with you in this campaign.".into()
                        }
                        _ => {
                            w.message = "Campaign unavailable. Check your server connection.".into()
                        }
                    }
                }
            }
        }
        while let Some(c) = &w.client {
            let status = c.auto_sync_status();
            if status != w.status {
                w.status = status;
                changed = true;
            }
            match c.poll() {
                Ok(Some(v)) => w.receive(v),
                Ok(None) => break,
                Err(reason) => w.disconnect(reason),
            }
            changed = true;
        }
        // Request failures and explicit disconnects can also happen between
        // polls. Retire only the corresponding pending import.
        if let Some(id) = w.revoked.take()
            && k.transfer.imported.as_ref().is_some_and(|e| e.id == id)
        {
            changed = true;
            k.transfer.imported = None;
            k.notice = "Access changed. Choose the journal again.".into();
        }
        changed
    }

    pub(super) fn world_panel(&self, publish: Option<&Entry>, cx: &Context<Self>) -> Div {
        let w = &self.knowledge.world;
        let mut pane = stack().when(!w.message.is_empty(), |v| {
            v.child(label(w.message.clone()).text_color(rgb(colours().accent)))
        });
        if w.client.is_none() {
            if w.lookup.is_some() {
                return pane.child(label("Checking campaign relay…"));
            }
            if self.visible_campaign() {
                pane = pane.child(action(
                    "campaign-relay",
                    "Use campaign VTT",
                    false,
                    cx,
                    |r| {
                        if r.visible_campaign()
                            && let Some(c) = &r.client
                            && r.knowledge.world.client.is_none()
                        {
                            r.knowledge.input = None;
                            r.knowledge.world = World {
                                lookup: Some(c.campaign_vtt(&r.state)),
                                ..World::default()
                            };
                        }
                    },
                ));
            }
            if w.owlbear(&self.state) {
                pane = pane.child(title("Owlbear Rodeo"));
                if publish.is_some() {
                    return pane.child(label(
                        "Owlbear is a read-only preview. Select it as the source instead.",
                    ));
                }
                if self.state.shared.role != "owner" {
                    return pane.child(label(
                        "Only a campaign GM can preview an Owlbear selection.",
                    ));
                }
                pane=pane.child(label("Preview selected character labels on this phone. Nothing is saved or sent to your campaign."))
                    .child(action("owlbear-preview","Paste selection",true,cx,|r|r.prompt(Input::Owlbear)));
                if !w.preview.is_empty() {
                    pane = pane.child(action("owlbear-clear", "Clear preview", false, cx, |r| {
                        r.knowledge.world.preview.clear()
                    }));
                    for (i, name) in w.preview.iter().enumerate() {
                        pane = pane.child(
                            label(name.clone())
                                .id(("owlbear-label", i))
                                .role(Role::Label)
                                .aria_label(name.clone()),
                        );
                    }
                }
                return pane;
            }
            return pane
                .child(label("Credentials last only for this Knowledge visit."))
                .child(action(
                    "relay-url",
                    if w.url.is_empty() {
                        "HTTPS relay URL"
                    } else {
                        &w.url
                    },
                    false,
                    cx,
                    |r| r.prompt(Input::Relay),
                ))
                .child(action(
                    "relay-token",
                    if w.token.is_empty() {
                        "Enter Foundry token"
                    } else {
                        "Change token"
                    },
                    false,
                    cx,
                    |r| r.prompt(Input::Token),
                ))
                .child(
                    row()
                        .child(action("relay-live", "Connect live", true, cx, |r| {
                            r.poll_world();
                            r.knowledge.world.connect(false)
                        }))
                        .when(publish.is_none(), |v| {
                            v.child(action("relay-offline", "Offline copies", false, cx, |r| {
                                r.poll_world();
                                r.knowledge.world.connect(true)
                            }))
                        }),
                );
        }
        pane = pane.child(
            row()
                .child(label(if w.offline {
                    "Relay copies"
                } else {
                    "Live library"
                }))
                .child(label(name(&w.list).to_owned()))
                .child(action("relay-stop", "Disconnect", false, cx, |r| {
                    let k = &mut r.knowledge;
                    if k.transfer
                        .imported
                        .as_ref()
                        .is_some_and(|e| k.world.import.as_ref() == Some(&e.id))
                    {
                        k.transfer.imported = None;
                    }
                    k.world.disconnect("")
                })),
        );
        if w.busy {
            return pane.child(label("Waiting for Foundry…"));
        }
        if let Some(entry) = publish {
            return pane.child(self.publish_panel(entry, cx));
        }
        if w.list["snapshots"] == true {
            pane = pane.child(self.snapshot_panel(cx));
        }
        if !w.doc.is_null() {
            let doc = &w.doc;
            pane = pane.child(action("world-up", "Back to documents", false, cx, |r| {
                r.knowledge.world.doc = Value::Null;
                r.knowledge.world.confirm = None;
            }));
            if let Some(parent) = doc["parent"].as_str().filter(|s| !s.is_empty()) {
                pane = pane.child(label(parent.to_owned()));
            }
            if let Some(page) = w.page() {
                let mut nav = row().child(label(format!("Page {} of {}", page.number, page.count)));
                for (id, text, index) in [
                    ("world-page-prev", "Previous page", page.previous),
                    ("world-page-next", "Next page", page.next),
                ] {
                    let Some(i) = index else { continue };
                    let source = doc["uuid"].clone();
                    let target = w.docs()[i]["uuid"].clone();
                    nav = nav.child(action(id, text, false, cx, move |r| {
                        r.poll_world();
                        let world = &mut r.knowledge.world;
                        if !world.busy
                            && world.doc["uuid"] == source
                            && world.page() == Some(page)
                            && world.docs().get(i).is_some_and(|d| d["uuid"] == target)
                        {
                            world.request(json!({"op":"read","uuid":target}));
                        }
                    }));
                }
                pane = pane.child(nav);
            }
            pane = pane.child(title(name(doc).to_owned()));
            if let Some((page, count)) = w.pack_position() {
                let mut nav = row().child(label(format!("Page {page} of {count}")));
                for (id, text, target) in [
                    ("book-prev", "Previous page", page.saturating_sub(1)),
                    ("book-next", "Next page", page + 1),
                ] {
                    if !(1..=count).contains(&target) {
                        continue;
                    }
                    let uuid = doc["uuid"].clone();
                    let revision = doc["revision"].clone();
                    nav = nav.child(action(id, text, false, cx, move |r| {
                        r.poll_world();
                        let world = &mut r.knowledge.world;
                        if world.doc["uuid"] == uuid
                            && world.doc["revision"] == revision
                            && world.pack_position() == Some((page, count))
                        {
                            world.turn(target);
                        }
                    }));
                }
                pane = pane.child(nav);
                if let Some(title) = doc["pageName"].as_str() {
                    pane = pane.child(label(title.to_owned()));
                }
            }
            pane = pane.child(w.details(cx));
            if let Some(gear) = quill_design::vtt::inventory(w.docs(), doc, w.inventory_page) {
                pane = pane.child(title(gear.heading.to_owned()));
                if gear.count > 1 {
                    let mut controls =
                        row().child(label(format!("{} / {}", gear.number, gear.count)));
                    for (id, label, number) in [
                        ("gear-prev", "Previous", gear.number - 1),
                        ("gear-next", "Next", gear.number + 1),
                    ] {
                        if !(1..=gear.count).contains(&number) {
                            continue;
                        }
                        let source = doc["uuid"].clone();
                        let version = doc["revision"].clone();
                        controls = controls.child(action(id, label, false, cx, move |r| {
                            r.poll_world();
                            let world = &mut r.knowledge.world;
                            if !world.busy
                                && world.doc["uuid"] == source
                                && world.doc["revision"] == version
                                && quill_design::vtt::inventory(
                                    world.docs(),
                                    &world.doc,
                                    number - 1,
                                )
                                .is_some()
                            {
                                world.inventory_page = number - 1;
                            }
                        }));
                    }
                    pane = pane.child(controls);
                }
                for index in gear.rows {
                    let source = doc["uuid"].clone();
                    let target = w.docs()[index]["uuid"].clone();
                    pane = pane.child(action(
                        ("world-gear", index),
                        name(&w.docs()[index]),
                        false,
                        cx,
                        move |r| {
                            r.poll_world();
                            let world = &mut r.knowledge.world;
                            if !world.busy
                                && world.doc["uuid"] == source
                                && world
                                    .docs()
                                    .get(index)
                                    .is_some_and(|row| row["uuid"] == target)
                                && quill_design::vtt::inventory(
                                    world.docs(),
                                    &world.doc,
                                    world.inventory_page,
                                )
                                .is_some_and(|gear| gear.rows.contains(&index))
                            {
                                world.request(json!({"op":"read","uuid":target}));
                            }
                        },
                    ));
                }
            }
            if w.list["gm"] == true
                && doc["kind"] == "journal"
                && doc.get("page").is_none()
                && !w.offline
            {
                let uuid = doc["uuid"].clone();
                let revision = doc["revision"].clone();
                pane = pane.child(action(
                    "world-copy",
                    "Use journal in Transfer",
                    true,
                    cx,
                    move |r| {
                        r.poll_world();
                        let k = &mut r.knowledge;
                        let w = &k.world;
                        if w.busy
                            || w.offline
                            || w.list["gm"] != true
                            || w.doc["uuid"] != uuid
                            || w.doc["revision"] != revision
                            || w.doc["kind"] != "journal"
                            || w.doc.get("page").is_some()
                        {
                            return;
                        }
                        let mut e = Entry::new("Notebook", "Unverified");
                        e.title = name(&w.doc).into();
                        e.text = w.doc["text"].as_str().unwrap_or_default().into();
                        k.world.import = Some(e.id.clone());
                        k.transfer.imported = Some(e);
                        k.world.doc = Value::Null;
                    },
                ));
            }
            return pane;
        }
        let query = self.knowledge.query.trim().to_lowercase();
        let packs = if w.pack.is_null() {
            rows(&w.list["packs"])
        } else {
            &[]
        };
        if !w.pack.is_null() {
            pane = pane.child(action("world-up", "All documents", false, cx, |r| {
                r.knowledge.world.pack = Value::Null;
                r.knowledge.world.offset = 0;
            }));
        }
        if w.paginated() && !w.offline {
            let mut pager = row();
            for (id, text, advance) in [
                ("directory-first", "Start over", false),
                ("directory-next", "Next directory page", true),
            ] {
                if !advance && !w.directory()["cursor"].is_string() {
                    continue;
                }
                if let Some(op) = w.directory_request(advance) {
                    pager = pager.child(action(id, text, false, cx, move |r| {
                        r.poll_world();
                        r.knowledge.world.switch_directory(op.clone());
                    }));
                }
            }
            if w.directory()["next"].is_string() || w.directory()["cursor"].is_string() {
                pane = pane
                    .child(label("Search covers the current directory page."))
                    .child(pager);
            }
        }
        let mut items = packs
            .iter()
            .map(|d| (true, d))
            .chain(w.docs().iter().map(|d| (false, d)))
            .filter(|(_, d)| quill_design::vtt::matches_labels(d, &query))
            .skip(w.offset);
        for (i, (pack, d)) in items.by_ref().take(12).enumerate() {
            let id = d[if pack { "id" } else { "uuid" }].clone();
            let kind = if pack {
                "Compendium"
            } else {
                d["kind"].as_str().unwrap_or_default()
            };
            pane = pane.child(action(
                ("world-doc", i),
                d["parent"].as_str().filter(|s| !s.is_empty()).map_or_else(
                    || format!("{} · {kind}", name(d)),
                    |parent| format!("{parent} › {}", name(d)),
                ),
                false,
                cx,
                move |r| {
                    r.knowledge.world.request(if pack {
                        json!({"op":"pack","pack":id})
                    } else {
                        json!({"op":"read","uuid":id})
                    });
                },
            ));
        }
        pane.child(
            row()
                .when(w.offset > 0, |v| {
                    v.child(action("world-prev", "Previous", false, cx, |r| {
                        r.knowledge.world.offset = r.knowledge.world.offset.saturating_sub(12)
                    }))
                })
                .when(items.next().is_some(), |v| {
                    v.child(action("world-next", "Next", false, cx, |r| {
                        r.knowledge.world.offset += 12
                    }))
                }),
        )
    }

    fn snapshot_panel(&self, cx: &Context<Self>) -> Div {
        let w = &self.knowledge.world;
        let mut v = stack();
        let running = !matches!(w.status, AutoSyncStatus::Off);
        let mut controls = row();
        if w.list["autoSync"] == true && !w.offline {
            let status = match w.status {
                AutoSyncStatus::Off => "Sync offline".to_string(),
                AutoSyncStatus::Syncing { saved, total } => {
                    format!("Syncing {saved}/{total} · Stop")
                }
                AutoSyncStatus::Partial { saved, total } => {
                    format!("Partial {saved}/{total} · Stop")
                }
                AutoSyncStatus::Ready { saved } => format!("Synced {saved} · Stop"),
                AutoSyncStatus::Unavailable => "Unavailable · Stop".into(),
            };
            controls = controls.child(action("world-auto", status, running, cx, move |r| {
                let w = &mut r.knowledge.world;
                if running {
                    w.configure(None)
                } else {
                    w.confirm = Some("auto")
                }
            }));
            if running && let Some(id) = w.pack["pack"].as_str() {
                let selected = w.packs.contains(id);
                let pack = id.to_owned();
                controls = controls.child(action(
                    "world-sync-pack",
                    if selected {
                        "Stop syncing pack"
                    } else {
                        "Sync this pack offline"
                    },
                    selected,
                    cx,
                    move |r| {
                        let w = &mut r.knowledge.world;
                        let mut selection = w.packs.clone();
                        if !selection.remove(&pack) {
                            selection.insert(pack.clone());
                        }
                        w.configure(Some(selection));
                    },
                ));
            }
        }
        if !w.offline && !w.doc.is_null() && w.doc["kind"] != "scene" {
            controls = controls.child(action("world-save", "Save offline", false, cx, |r| {
                r.knowledge.world.confirm = Some("save")
            }));
        }
        v = v.child(
            controls.child(action("world-clear", "Clear copies", false, cx, |r| {
                r.knowledge.world.confirm = Some("clear")
            })),
        );
        if let Some(choice) = w.confirm {
            let prompt = match choice {
                "auto" => {
                    "Keep temporary copies of accessible journals, actors and items on this relay while connected? Choose compendiums separately. Copies remain until cleared or expired."
                }
                "save" => "Save a temporary copy of this document on the relay?",
                _ => "Clear your offline copies on the relay and disconnect?",
            };
            v = v.child(
                card().child(prompt).child(
                    row()
                        .child(action("confirm-world", "Confirm", true, cx, move |r| {
                            let w = &mut r.knowledge.world;
                            if w.confirm != Some(choice) || w.busy {
                                return;
                            }
                            match choice {
                                "auto" => w.configure(Some(BTreeSet::new())),
                                "save" => w.request(json!({"op":"snapshot","uuid":w.doc["uuid"]})),
                                _ => {
                                    w.configure(None);
                                    w.request(json!({"op":"clear"}));
                                }
                            }
                        }))
                        .child(action("cancel-world", "Cancel", false, cx, |r| {
                            r.knowledge.world.confirm = None
                        })),
                ),
            );
        }
        v
    }

    fn publish_panel(&self, e: &Entry, cx: &Context<Self>) -> Div {
        let w = &self.knowledge.world;
        if w.offline || w.list["gm"] != true {
            return stack().child(label("Connect live as the Foundry GM to publish."));
        }
        if e.shared
            || e.title.trim().is_empty()
            || e.title.chars().count() > 160
            || e.text.trim().is_empty()
            || e.text.chars().count() > 32768
        {
            return stack().child(label(
                "Choose a private entry up to 160 title characters and 32,768 body characters.",
            ));
        }
        let mut audience = row()
            .child(action(
                "world-gm",
                "GM only",
                w.audience.is_empty(),
                cx,
                |r| r.knowledge.world.audience.clear(),
            ))
            .child(action(
                "world-all",
                "All current and future players",
                w.audience.contains("*"),
                cx,
                |r| r.knowledge.world.audience = BTreeSet::from(["*".into()]),
            ));
        for (i, player) in rows(&w.list["players"]).iter().take(256).enumerate() {
            let Some(id) = player["id"].as_str().filter(|id| *id != "*") else {
                continue;
            };
            let selected = w.audience.contains(id);
            let key = id.to_owned();
            audience = audience.child(action(
                ("world-player", i),
                format!("{} ({id})", name(player)),
                selected,
                cx,
                move |r| {
                    let a = &mut r.knowledge.world.audience;
                    a.remove("*");
                    if !a.remove(&key) {
                        a.insert(key.clone());
                    }
                },
            ));
        }
        let payload = json!({"op":"publish","name":e.title,"text":e.text,"audience":w.audience,"uuid":"","revision":""});
        stack()
            .child(label("New journal page · title and body only"))
            .child(label(quill_design::vtt::journal_destination(false)))
            .child(title(e.title.clone()))
            .child(e.text.clone())
            .child(label("Audience"))
            .child(audience)
            .child(label("Publishing requires approval in Foundry."))
            .child(action(
                "world-publish",
                "Send for GM approval",
                true,
                cx,
                move |r| {
                    r.poll_world();
                    let w = &mut r.knowledge.world;
                    if !w.busy && w.list["gm"] == true && payload["audience"] == json!(w.audience) {
                        w.request(payload.clone());
                    }
                },
            ))
    }
}

// Native text only. Preserve emphasis without running Foundry actions,
// opening unapproved URLs or requesting linked documents in offline mode.
fn inline(block: &Value, prefix: String) -> gpui::StyledText {
    let mut text = prefix;
    let mut styles = Vec::new();
    for run in rows(&block["runs"]).iter().take(1024) {
        let start = text.len();
        text.push_str(run["text"].as_str().unwrap_or_default());
        if text.len() == start {
            continue;
        }
        let marked = run["link"] == true || run["uuid"].is_string() || run["href"].is_string();
        styles.push((
            start..text.len(),
            gpui::HighlightStyle {
                font_weight: (run["bold"] == true || block["header"] == true)
                    .then_some(FontWeight::BOLD),
                font_style: (run["italic"] == true).then_some(gpui::FontStyle::Italic),
                color: marked.then(|| rgb(colours().accent).into()),
                background_color: (run["code"] == true).then(|| rgb(colours().border).into()),
                underline: (run["underline"] == true).then_some(gpui::UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                strikethrough: (run["strike"] == true).then_some(gpui::StrikethroughStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ));
    }
    gpui::StyledText::new(text).with_highlights(styles)
}

impl World {
    fn details(&self, cx: &Context<Reader>) -> Div {
        let mut body = stack();
        for detail in rows(&self.doc["details"]).iter().take(24) {
            let (Some(label), Some(value)) = (detail["label"].as_str(), detail["value"].as_str())
            else {
                continue;
            };
            body = body.child(
                row()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(colours().accent))
                            .child(label.to_owned()),
                    )
                    .child(value.to_owned()),
            );
        }
        let blocks = self.page_blocks();
        if blocks.is_empty() {
            return body.child(self.doc["text"].as_str().unwrap_or_default().to_owned());
        }
        const PAGE_SIZE: usize = 18;
        let mut lines = blocks
            .iter()
            .enumerate()
            .flat_map(|(i, b)| {
                let count = if b["kind"] == "table" {
                    rows(&b["rows"]).len()
                } else {
                    1
                };
                (0..count).map(move |n| (i, b, n))
            })
            .skip(self.detail_offset);
        for (i, b, n) in lines.by_ref().take(PAGE_SIZE) {
            let kind = b["kind"].as_str().unwrap_or_default();
            let level = b["level"].as_u64().unwrap_or_default().min(6) as f32;
            let element = match kind {
                "rule" => div().h(px(1.)).bg(rgb(colours().border)),
                "table" => div().child(
                    div()
                        .id(("foundry-table", i * 256 + n))
                        .overflow_x_scroll()
                        .flex()
                        .children(rows(&b["rows"][n]).iter().take(24).map(|cell| {
                            div()
                                .w(px(132.))
                                .flex_none()
                                .p_2()
                                .border_1()
                                .border_color(rgb(colours().border))
                                .child(inline(cell, String::new()))
                        })),
                ),
                "heading" => div()
                    .font_family("Noto Serif")
                    .font_weight(FontWeight::BOLD)
                    .text_size(px((24. - level).max(17.)))
                    .child(inline(b, String::new())),
                "quote" => div()
                    .border_l_2()
                    .border_color(rgb(colours().accent))
                    .pl_2()
                    .italic()
                    .child(inline(b, String::new())),
                "bullet" | "number" => div().pl(px(level * 8.)).child(inline(
                    b,
                    if kind == "bullet" {
                        "•  ".into()
                    } else {
                        format!("{}.  ", b["number"])
                    },
                )),
                _ => div().child(inline(b, String::new())),
            };
            body = body.child(element);
        }
        body.child(
            row()
                .when(self.detail_offset > 0, |v| {
                    v.child(action("doc-earlier", "Earlier", false, cx, |r| {
                        r.knowledge.world.detail_offset =
                            r.knowledge.world.detail_offset.saturating_sub(PAGE_SIZE)
                    }))
                })
                .when(lines.next().is_some(), |v| {
                    v.child(action("doc-more", "Read more", false, cx, |r| {
                        r.knowledge.world.detail_offset += PAGE_SIZE
                    }))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directory_actions_are_live_scoped_and_replaced_on_invalidation() {
        let cursor = "a".repeat(64);
        let mut w = World {
            list: json!({"seq":4,"next":cursor,"truncated":true,"docs":[]}),
            ..Default::default()
        };
        assert_eq!(
            w.directory_request(true),
            Some(json!({"op":"list","cursor":cursor}))
        );
        w.pack = json!({"pack":"pf.guide","next":cursor,"truncated":true,"docs":[]});
        assert_eq!(
            w.directory_request(true),
            Some(json!({"op":"pack","pack":"pf.guide","cursor":cursor}))
        );
        assert_eq!(
            w.directory_request(false),
            Some(json!({"op":"pack","pack":"pf.guide"}))
        );
        w.offline = true;
        assert_eq!(w.directory_request(true), None);
        w.offline = false;
        w.receive(json!({"op":"invalidate","delta":true}));
        assert!(w.pack.is_null() && w.list.is_null());
    }

    #[test]
    fn inline_pack_journals_show_only_the_selected_blocks() {
        let mut w = World {
            doc: json!({"uuid":"Compendium.p.docs.JournalEntry.a","kind":"journal","pages":[0,2],"blocks":[{"kind":"heading"},{"kind":"paragraph"},{"kind":"heading"}]}),
            pack: json!({"pack":"p.docs"}),
            detail_offset: 18,
            ..Default::default()
        };
        assert_eq!(w.pack_position(), Some((1, 2)));
        assert_eq!(w.page_blocks().len(), 2);
        w.turn(2);
        assert_eq!(w.detail_offset, 0);
        assert_eq!(w.page_blocks().len(), 1);
        w.turn(3);
        assert_eq!(w.pack_position(), Some((2, 2)));
        w.turn(1);
        assert_eq!(w.page_blocks().len(), 2);
    }

    #[test]
    fn journal_order_survives_renames_but_loses_revoked_siblings() {
        let mut w = World::default();
        let page = |book: &str, id: &str| json!({"uuid":format!("JournalEntry.{book}.JournalEntryPage.{id}"),"kind":"journal","parent":"Same","name":id});
        w.receive(json!({"op":"list","seq":1,"docs":[page("a","z"),page("b","x"),page("a","a")]}));
        w.doc = page("a", "z");
        assert_eq!(w.page().and_then(|p| p.next), Some(2));
        let mut renamed = w.doc.clone();
        renamed["name"] = json!("Edited");
        w.receive(json!({"op":"delta","base":1,"seq":2,"remove":[],"upsert":[renamed]}));
        assert_eq!(name(&w.docs()[0]), "Edited");
        assert_eq!(w.page().and_then(|p| p.next), Some(2));
        w.receive(
            json!({"op":"delta","base":2,"seq":3,"remove":[page("a","a")["uuid"]],"upsert":[]}),
        );
        assert!(w.page().is_none());
        w.reset();
        assert!(w.books.page(0).is_none());
    }

    #[test]
    fn delta_only_updates_current_world_rows() {
        let mut world = World {
            list: json!({"seq":3,"docs":[{"uuid":"Item.A"}]}),
            ..Default::default()
        };
        let mut change = json!({"base":3,"seq":4,"remove":["Item.A"],"upsert":[{"uuid":"Item.B"}]});
        assert!(world.apply_delta(&change));
        assert_eq!(world.docs(), rows(&change["upsert"]));
        assert!(!world.apply_delta(&change));
        change["base"] = json!(4);
        change["seq"] = json!(5);
        change["upsert"][0]["uuid"] = json!("Compendium.world.tools.Item.B");
        assert!(!world.apply_delta(&change));
    }

    #[test]
    fn invalidation_discards_pending_detail_and_confirmation() {
        let mut w = World {
            busy: true,
            import: Some("copy".into()),
            list: json!({"gm":true}),
            doc: json!({"uuid":"JournalEntry.x"}),
            confirm: Some("save"),
            ..Default::default()
        };
        w.receive(json!({"op":"invalidate"}));
        assert!(w.import.is_none());
        assert_eq!(w.revoked.as_deref(), Some("copy"));
        assert!(w.list.is_null() && w.doc.is_null() && w.refresh && w.confirm.is_none());
        w.receive(json!({"op":"read","doc":{"uuid":"JournalEntry.x"}}));
        assert!(w.doc.is_null());
    }

    #[test]
    fn read_requires_current_permissions_and_journal_revision() {
        let row = json!({"uuid":"JournalEntry.x","access":"owner","kind":"journal","revision":"one","name":"Example"});
        let w = World {
            list: json!({"docs":[row]}),
            ..Default::default()
        };
        let mut doc = row;
        doc["text"] = json!("Body");
        assert!(w.matches(&doc));
        doc["access"] = json!("observer");
        assert!(!w.matches(&doc));
        doc["access"] = json!("owner");
        doc["revision"] = json!("two");
        assert!(!w.matches(&doc));
    }

    #[test]
    fn stale_grant_loses_pending_copy_even_before_next_poll() {
        let mut w = World {
            import: Some("copy".into()),
            ..Default::default()
        };
        w.disconnect("Closed");
        assert!(w.import.is_none());
        assert_eq!(w.revoked.as_deref(), Some("copy"));
    }
}
