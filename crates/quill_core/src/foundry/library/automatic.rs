//! Background copies share the ordered library socket. Only UUIDs, revisions
//! and expiry times are needed here. Bodies never pass through this queue.
use super::*;
use std::collections::BTreeMap;

/// Progress for this live connection. Counts cover permitted directory rows,
/// excluding scenes, and include compendiums as their indexes arrive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoSyncStatus {
    /// Automatic copies have not been requested.
    #[default]
    Off,
    /// Checking the directory or waiting for a checked copy.
    Syncing {
        /// Copies already current on the relay.
        saved: usize,
        /// Known eligible rows.
        total: usize,
    },
    /// Every eligible row was current at the last check.
    Ready {
        /// Number of current copies.
        saved: usize,
    },
    /// A directory was truncated, a copy failed or a storage limit was reached.
    Partial {
        /// Number of current copies.
        saved: usize,
        /// Known eligible rows.
        total: usize,
    },
    /// This relay cannot currently make automatic copies.
    Unavailable,
}

#[derive(Default)]
pub(super) struct Control {
    selection: Option<Vec<String>>,
    changed: bool,
    pub status: AutoSyncStatus,
}

impl Control {
    pub fn set(&mut self, mut selection: Option<Vec<String>>) -> bool {
        if let Some(packs) = &mut selection {
            packs.sort_unstable();
            packs.dedup();
            if packs.len() > 32 || packs.iter().any(|p| !valid_pack(p)) {
                return false;
            }
        }
        if self.selection != selection {
            self.status = if selection.is_some() {
                AutoSyncStatus::Syncing { saved: 0, total: 0 }
            } else {
                AutoSyncStatus::Off
            };
            self.selection = selection;
            self.changed = true;
        }
        true
    }
}

fn valid_pack(id: &str) -> bool {
    let part = |s: &str| {
        (1..=128).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    id.split_once('.').is_some_and(|(a, b)| part(a) && part(b))
}

type Documents = BTreeMap<String, String>;

fn documents(rows: &Value, pack: Option<&str>) -> Option<Documents> {
    let rows = rows.as_array().filter(|r| r.len() <= 10_000)?;
    let prefix = pack.map(|id| format!("Compendium.{id}."));
    let mut docs = Documents::new();
    for row in rows {
        match row["kind"].as_str()? {
            "journal" | "item" | "actor" => {}
            "scene" if pack.is_none() => continue,
            _ => return None,
        }
        let uuid = row["uuid"].as_str()?;
        let revision = row["revision"].as_str()?;
        if !(1..=512).contains(&uuid.len())
            || uuid.chars().any(char::is_control)
            || !prefix
                .as_ref()
                .map_or_else(|| !uuid.starts_with("Compendium."), |p| uuid.starts_with(p))
            || revision.len() != 64
            || !revision.bytes().all(|b| b.is_ascii_hexdigit())
            || docs.insert(uuid.to_owned(), revision.to_owned()).is_some()
        {
            return None;
        }
    }
    Some(docs)
}

struct Directory {
    seq: u64,
    docs: Documents,
    truncated: bool,
    // Remember counts only. A delta can never change a compendium. Foundry
    // sends full invalidations on changes to packs or their permissions.
    packs: BTreeMap<String, Option<(usize, bool)>>,
}

impl Directory {
    fn from_list(list: &Value) -> Option<Self> {
        if list["autoSync"] != true || list["snapshots"] != true || list["offline"] == true {
            return None;
        }
        let mut packs = BTreeMap::new();
        for pack in list["packs"].as_array().filter(|p| p.len() <= 512)? {
            let id = pack["id"].as_str()?;
            if !valid_pack(id) || packs.insert(id.to_owned(), None).is_some() {
                return None;
            }
        }
        Some(Self {
            seq: list["seq"].as_u64().filter(|seq| *seq > 0)?,
            docs: documents(&list["docs"], None)?,
            truncated: list["truncated"].as_bool()?,
            packs,
        })
    }

    fn delta(&mut self, reply: &Value) -> Option<bool> {
        if reply["base"].as_u64()? != self.seq
            || reply["seq"].as_u64()? != self.seq.checked_add(1)?
        {
            return None;
        }
        let upsert = documents(&reply["upsert"], None)?;
        let mut changed = !upsert.is_empty();
        for uuid in reply["remove"].as_array()? {
            changed |= self.docs.remove(uuid.as_str()?).is_some();
        }
        self.docs.extend(upsert);
        self.seq += 1;
        (self.docs.len() <= 10_000).then_some(changed)
    }
}

#[derive(Deserialize)]
struct Cached {
    uuid: String,
    revision: String,
    expires: i64,
}

#[derive(Default)]
struct Pass {
    copies: VecDeque<(String, String)>,
    packs: VecDeque<String>,
    // Embedded items can dwarf the rest of a world. Give selected packs
    // the first use of any space left after the main world documents.
    inventory: Vec<(String, String, bool)>,
    saved: usize,
    total: usize,
    partial: bool,
    free: usize,
    reserved: usize,
    margin: i64,
    renew: Option<i64>,
}

impl Pass {
    fn status(&self) -> AutoSyncStatus {
        let Self { saved, total, .. } = *self;
        if !self.copies.is_empty() || !self.packs.is_empty() {
            AutoSyncStatus::Syncing { saved, total }
        } else if self.partial || saved < total {
            AutoSyncStatus::Partial { saved, total }
        } else {
            AutoSyncStatus::Ready { saved }
        }
    }

    fn expire_at(&mut self, expires: i64) {
        let next = expires.saturating_sub(self.margin);
        self.renew = Some(self.renew.map_or(next, |t| t.min(next)));
    }

    fn enqueue(&mut self, docs: &Documents, cached: &[Cached], now: i64) {
        self.total += docs.len();
        let by_id: BTreeMap<_, _> = cached.iter().map(|c| (c.uuid.as_str(), c)).collect();
        let mut slots = self.free + self.reserved;
        // The remaining world UUIDs are ordered Actor, Item by the map.
        let journals = docs
            .iter()
            .filter(|(id, _)| id.starts_with("JournalEntry."));
        let others = docs
            .iter()
            .filter(|(id, _)| !id.starts_with("JournalEntry."));
        for (uuid, revision) in journals.chain(others) {
            let cached = by_id.get(uuid.as_str());
            if let Some(hit) = cached {
                if hit.revision == *revision && hit.expires > now + self.margin {
                    self.saved += 1;
                    self.expire_at(hit.expires);
                    continue;
                }
            }
            if uuid.starts_with("Actor.") && uuid.contains(".Item.") {
                if cached.is_none() {
                    if slots == 0 {
                        continue;
                    }
                    slots -= 1;
                }
                self.inventory
                    .push((uuid.clone(), revision.clone(), cached.is_some()));
            } else if cached.is_some() || self.free > 0 {
                self.free -= usize::from(cached.is_none());
                self.copies.push_back((uuid.clone(), revision.clone()));
            }
        }
    }

    fn plan(dir: &Directory, selected: &[String], reply: &Value, now: i64) -> Option<Self> {
        let ttl = reply["ttl"].as_i64().filter(|t| (1..=604800).contains(t))?;
        let limit = reply["limit"].as_u64().filter(|n| (1..=1024).contains(n))? as usize;
        let reserved = usize::try_from(reply["reserved"].as_u64()?).ok()?;
        let cached = Vec::<Cached>::deserialize(&reply["cached"]).ok()?;
        let mut pass = Self {
            partial: dir.truncated,
            margin: (ttl / 10).min(300),
            free: limit.checked_sub(reserved)?.checked_sub(cached.len())?,
            reserved,
            ..Self::default()
        };
        pass.enqueue(&dir.docs, &cached, now);
        for id in selected {
            let prefix = format!("Compendium.{id}.");
            let hits = cached.iter().filter(|c| c.uuid.starts_with(&prefix));
            if let Some((count, truncated)) = dir.packs[id] {
                let current = hits
                    .clone()
                    .filter(|c| c.expires > now + pass.margin)
                    .count();
                if current == count || (pass.free == 0 && current == hits.clone().count()) {
                    pass.saved += current;
                    pass.total += count;
                    pass.partial |= truncated;
                    if let Some(end) = hits.map(|c| c.expires).min() {
                        pass.expire_at(end);
                    }
                    continue;
                }
            }
            pass.packs.push_back(id.clone());
        }
        Some(pass)
    }

    fn next(&mut self) -> Option<Value> {
        // The relay holds one full pack index for eligibility checks. Drain
        // this pack's writes before requesting the next selected index.
        if let Some((uuid, revision)) = self.copies.pop_front() {
            Some(json!({"op":"snapshot", "uuid":uuid, "revision":revision}))
        } else {
            self.packs
                .pop_front()
                .map(|id| json!({"op":"pack","pack":id,"snapshot":true}))
        }
    }
}

// Foreground requests always get the next free socket turn. A quiet socket
// already has a 150 ms read timeout, so no separate poll thread is needed.
const PACE: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(super) struct Planner {
    directory: Option<Directory>,
    selected: Option<Vec<String>>,
    dirty: bool,
    plan_due: bool,
    pass: Pass,
    after: Option<Instant>,
}

impl Planner {
    fn status(&self, control: &Mutex<Control>, status: AutoSyncStatus) {
        let mut state = control.lock().unwrap_or_else(|e| e.into_inner());
        if !state.changed && state.selection.is_some() {
            state.status = status;
        }
    }

    fn restart(&mut self) {
        self.pass = Pass::default();
        self.plan_due = true;
    }

    pub fn foreground(&mut self, reply: &Value, control: &Mutex<Control>) {
        match reply["op"].as_str() {
            Some("list") => {
                // Let the UI re-authorize each full catalog with its own
                // registration, world, user and role before scheduling work.
                *control.lock().unwrap_or_else(|e| e.into_inner()) = Control::default();
                *self = Self {
                    directory: Directory::from_list(reply),
                    ..Self::default()
                };
            }
            Some("invalidate" | "published") => {
                self.dirty = true;
            }
            Some("delta") => {
                self.dirty = false;
                match self.directory.as_mut().and_then(|d| d.delta(reply)) {
                    None => {
                        self.directory = None;
                        self.status(control, AutoSyncStatus::Unavailable);
                    }
                    // Scene-only updates cannot affect a completed pass.
                    // Keep its existing expiry deadline without another plan.
                    Some(false)
                        if matches!(
                            control.lock().unwrap_or_else(|e| e.into_inner()).status,
                            AutoSyncStatus::Ready { .. }
                        ) => {}
                    Some(_) => self.restart(),
                }
            }
            _ => {}
        }
        self.after = Some(Instant::now() + PACE);
    }

    pub fn next(&mut self, control: &Mutex<Control>, now: i64) -> Option<Value> {
        {
            let mut state = control.lock().unwrap_or_else(|e| e.into_inner());
            if std::mem::take(&mut state.changed) {
                self.restart();
                self.selected.clone_from(&state.selection);
                if let Some(selected) = &mut self.selected {
                    if let Some(dir) = &self.directory {
                        selected.retain(|id| dir.packs.contains_key(id));
                    } else {
                        state.status = AutoSyncStatus::Unavailable;
                    }
                }
            }
        }
        let packs = self.selected.as_ref()?;
        let dir = self.directory.as_ref()?;
        if self.dirty || self.after.is_some_and(|t| Instant::now() < t) {
            return None;
        }
        if self.plan_due
            || (self.pass.copies.is_empty()
                && self.pass.packs.is_empty()
                && self.pass.renew.is_some_and(|t| now >= t))
        {
            self.plan_due = false;
            self.status(
                control,
                AutoSyncStatus::Syncing {
                    saved: 0,
                    total: dir.docs.len(),
                },
            );
            return Some(json!({"op":"autosync", "packs":packs}));
        }
        self.pass.next()
    }

    pub fn background(
        &mut self,
        request: &Value,
        reply: &Value,
        control: &Mutex<Control>,
        now: i64,
    ) {
        if self.dirty || control.lock().unwrap_or_else(|e| e.into_inner()).changed {
            return;
        }
        self.after = Some(Instant::now() + PACE);
        if self.apply(request, reply, now).is_none() {
            self.pass = Pass::default();
            self.status(control, AutoSyncStatus::Unavailable);
            return;
        }
        if self.pass.packs.is_empty() {
            for (uuid, revision, cached) in self.pass.inventory.drain(..) {
                if cached || self.pass.free > 0 {
                    self.pass.free -= usize::from(!cached);
                    self.pass.copies.push_back((uuid, revision));
                }
            }
        }
        let status = self.pass.status();
        if !matches!(status, AutoSyncStatus::Syncing { .. }) {
            // Very short operator TTLs and clock skew must not cause a busy
            // loop. A new validated delta can still trigger an earlier pass.
            if let Some(renew) = &mut self.pass.renew {
                *renew = (*renew).max(now + 30);
            }
        }
        self.status(control, status);
    }

    fn apply(&mut self, request: &Value, reply: &Value, now: i64) -> Option<()> {
        let dir = self.directory.as_mut()?;
        match reply["op"].as_str()? {
            "plan" => {
                self.pass = Pass::plan(dir, self.selected.as_ref()?, reply, now)?;
            }
            "saved" if request["uuid"] == reply["uuid"] => {
                let end = reply["expires"].as_i64()?;
                self.pass.expire_at(end);
                self.pass.saved += usize::from(end > now);
            }
            "pack" if request["pack"] == reply["pack"] => {
                let id = request["pack"].as_str()?;
                let docs = documents(&reply["docs"], Some(id))?;
                let truncated = reply["truncated"].as_bool()?;
                let reserved = usize::try_from(reply["reserved"].as_u64()?).ok()?;
                let cached = Vec::<Cached>::deserialize(&reply["cached"]).ok()?;
                if cached.len() > docs.len() {
                    return None;
                }
                self.pass.free += self
                    .pass
                    .reserved
                    .checked_sub(reserved)?
                    .saturating_sub(cached.len());
                self.pass.reserved = reserved;
                *dir.packs.get_mut(id)? = Some((docs.len(), truncated));
                self.pass.partial |= truncated;
                self.pass.enqueue(&docs, &cached, now);
            }
            "error" if request["op"] != "autosync" => {
                // A denied world read revokes the whole grant on the relay.
                // Never rebuild it from the remainder of a stale directory.
                if reply["code"] == "denied"
                    && request["uuid"]
                        .as_str()
                        .is_some_and(|id| !id.starts_with("Compendium."))
                {
                    self.directory = None;
                    return None;
                }
                self.pass.partial = true;
                if reply["code"] == "busy" {
                    // Byte and shared store quotas are known only to the
                    // relay. Still reconcile other selected pack indexes.
                    self.pass.copies.clear();
                    self.pass.inventory.clear();
                    self.pass.free = 0;
                }
            }
            _ => return None,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str, uuid: &str) -> Value {
        json!({"kind":kind,"uuid":uuid,"revision":"a".repeat(64)})
    }

    fn list() -> Value {
        json!({"op":"list","seq":1,"autoSync":true,"snapshots":true,
            "truncated":false,"packs":[{"id":"world.gear"},{"id":"world.other"}],
            "docs":[row("actor","Actor.one"),row("item","Item.two"),row("scene","Scene.here")]})
    }

    fn cached(uuid: &str) -> Value {
        json!({"uuid":uuid,"revision":"a".repeat(64),"expires":1000})
    }

    fn plan(cached: &[Value]) -> Value {
        json!({"op":"plan","cached":cached,"limit":128,"ttl":100,"reserved":0})
    }

    #[derive(Default)]
    struct Fixture {
        worker: Planner,
        ui: Mutex<Control>,
    }

    impl Fixture {
        fn live() -> Self {
            let mut f = Self::default();
            f.worker.foreground(&list(), &f.ui);
            f
        }

        fn next(&mut self) -> Option<Value> {
            self.worker.after = None;
            self.worker.next(&self.ui, 900)
        }

        fn answer(&mut self, reply: &Value) -> Value {
            let request = self.next().expect("scheduled request");
            self.worker.background(&request, reply, &self.ui, 900);
            request
        }

        fn set(&self, ids: &[&str]) {
            let mut ui = self.ui.lock().expect("control");
            assert!(ui.set(Some(ids.iter().map(|id| (*id).to_owned()).collect())));
        }

        fn status(&self) -> AutoSyncStatus {
            self.ui.lock().expect("control").status
        }
    }

    #[test]
    fn opt_in_is_bound_to_one_live_authorized_list() {
        let mut f = Fixture::live();
        assert!(f.next().is_none());
        assert!(!f.ui.lock().expect("control").set(Some(vec!["bad".into()])));
        f.set(&[]);
        let request = f.next().expect("opted in");
        assert_eq!(request, json!({"op":"autosync","packs":[]}));
        assert!(f.ui.lock().expect("control").set(None));
        f.worker.background(&request, &plan(&[]), &f.ui, 900);
        assert!(f.next().is_none());
        assert_eq!(f.status(), AutoSyncStatus::Off);
        f.set(&[]);
        f.answer(&plan(&[]));
        f.worker.foreground(&list(), &f.ui);
        assert!(f.next().is_none());
        assert_eq!(f.status(), AutoSyncStatus::Off);
        for field in ["offline", "autoSync", "snapshots"] {
            let mut unsupported = list();
            unsupported[field] = json!(field == "offline");
            f.worker.foreground(&unsupported, &f.ui);
            f.set(&[]);
            assert!(f.next().is_none());
            assert_eq!(f.status(), AutoSyncStatus::Unavailable);
        }
    }

    #[test]
    fn invalidation_cancels_old_queue_and_checks_consecutive_delta() {
        let mut f = Fixture::live();
        f.set(&[]);
        f.answer(&plan(&[]));
        let late = f.next().expect("first document");
        f.worker
            .foreground(&json!({"op":"invalidate","delta":true}), &f.ui);
        f.worker.background(
            &late,
            &json!({"op":"saved","uuid":late["uuid"],"expires":1000}),
            &f.ui,
            900,
        );
        assert!(f.next().is_none());
        f.worker.foreground(
            &json!({"op":"delta","base":1,"seq":2,"remove":["Item.two"],
            "upsert":[row("journal","JournalEntry.book.JournalEntryPage.new")]}),
            &f.ui,
        );
        f.answer(&plan(&[cached("Actor.one")]));
        assert_eq!(f.status(), AutoSyncStatus::Syncing { saved: 1, total: 2 });
        let id = "JournalEntry.book.JournalEntryPage.new";
        let write = f.answer(&json!({"op":"saved","uuid":id,"expires":1000}));
        assert_eq!(
            write,
            json!({"op":"snapshot","uuid":id,"revision":"a".repeat(64)})
        );
        assert_eq!(f.status(), AutoSyncStatus::Ready { saved: 2 });
        assert!(f.next().is_none());
        f.worker.foreground(
            &json!({"op":"delta","base":3,"seq":4,"remove":[],"upsert":[]}),
            &f.ui,
        );
        assert!(f.next().is_none());
        assert_eq!(f.status(), AutoSyncStatus::Unavailable);
    }

    #[test]
    fn scene_changes_leave_completed_sync_idle_until_renewal() {
        let mut f = Fixture::live();
        f.set(&[]);
        f.answer(&plan(&[cached("Actor.one"), cached("Item.two")]));
        f.worker
            .foreground(&json!({"op":"invalidate","delta":true}), &f.ui);
        f.worker.foreground(
            &json!({"op":"delta","base":1,"seq":2,"remove":[],
                "upsert":[row("scene","Scene.other")]}),
            &f.ui,
        );
        assert!(f.next().is_none());
        assert_eq!(f.status(), AutoSyncStatus::Ready { saved: 2 });
        assert_eq!(
            f.worker.next(&f.ui, 1000).expect("renewal")["op"],
            "autosync"
        );
    }

    #[test]
    fn interrupted_copy_resumes_after_the_checked_delta() {
        let mut f = Fixture::live();
        f.set(&[]);
        f.answer(&plan(&[]));
        f.answer(&json!({"op":"error","code":"stale"}));
        f.worker
            .foreground(&json!({"op":"invalidate","delta":true}), &f.ui);
        assert!(f.next().is_none());
        f.worker.foreground(
            &json!({"op":"delta","base":1,"seq":2,"remove":["Item.two"],"upsert":[]}),
            &f.ui,
        );
        assert_eq!(f.answer(&plan(&[]))["op"], "autosync");
        assert_eq!(f.next().expect("retry")["uuid"], "Actor.one");
    }

    #[test]
    fn only_selected_pack_and_no_index_reload_for_unrelated_world_delta() {
        let mut f = Fixture::live();
        f.set(&["world.gear", "world.inaccessible"]);
        let mut initial = plan(&[cached("Actor.one"), cached("Item.two")]);
        initial["reserved"] = json!(1);
        assert_eq!(
            f.answer(&initial),
            json!({"op":"autosync","packs":["world.gear"]})
        );
        let key = "Compendium.world.gear.Item.key";
        let packed = json!({"op":"pack","pack":"world.gear","docs":[row("item",key)],
            "truncated":false,"reserved":0,"cached":[cached(key)]});
        assert_eq!(
            f.answer(&packed),
            json!({"op":"pack","pack":"world.gear","snapshot":true})
        );
        assert_eq!(f.status(), AutoSyncStatus::Ready { saved: 3 });
        f.worker.foreground(
            &json!({"op":"delta","base":1,"seq":2,"remove":["Actor.one"],"upsert":[]}),
            &f.ui,
        );
        f.answer(&plan(&[cached(key), cached("Item.two")]));
        assert!(f.next().is_none());
        assert_eq!(f.status(), AutoSyncStatus::Ready { saved: 2 });
    }

    #[test]
    fn new_inventory_cannot_crowd_out_world_documents_or_selected_packs() {
        let mut f = Fixture::default();
        let mut directory = list();
        let page = "JournalEntry.book.JournalEntryPage.page";
        let pack_id = "Compendium.world.gear.Item.key";
        let docs = directory["docs"].as_array_mut().expect("directory");
        docs.push(row("journal", page));
        for i in 0..1000 {
            docs.push(row("item", &format!("Actor.one.Item.{i}")));
        }
        f.worker.foreground(&directory, &f.ui);
        f.set(&["world.gear"]);
        let mut small = plan(&[]);
        small["limit"] = json!(5);
        f.answer(&small);
        for uuid in [page, "Actor.one", "Item.two"] {
            let request = f.answer(&json!({"op":"saved","uuid":uuid,"expires":1000}));
            assert_eq!(request["uuid"], uuid);
        }
        let request = f.answer(
            &json!({"op":"pack","pack":"world.gear","docs":[row("item",pack_id)],
            "truncated":false,"reserved":0,"cached":[]}),
        );
        assert_eq!(request["op"], "pack");
        for uuid in [pack_id, "Actor.one.Item.0"] {
            let request = f.answer(&json!({"op":"saved","uuid":uuid,"expires":1000}));
            assert_eq!(request["uuid"], uuid);
        }
        assert!(f.next().is_none());
        assert_eq!(
            f.status(),
            AutoSyncStatus::Partial {
                saved: 5,
                total: 1004
            }
        );
    }

    #[test]
    fn quotas_and_busy_responses_stop_automatic_writes_without_spinning() {
        let mut f = Fixture::live();
        f.set(&[]);
        let mut small = plan(&[]);
        small["limit"] = json!(1);
        f.answer(&small);
        let write = f.answer(&json!({"op":"saved","uuid":"Actor.one","expires":1000}));
        assert_eq!(write["op"], "snapshot");
        assert_eq!(f.status(), AutoSyncStatus::Partial { saved: 1, total: 2 });
        assert!(f.next().is_none());
        f.worker.foreground(&list(), &f.ui);
        f.set(&[]);
        f.answer(&plan(&[]));
        f.answer(&json!({"op":"error","code":"busy"}));
        assert_eq!(f.status(), AutoSyncStatus::Partial { saved: 0, total: 2 });
        assert!(f.next().is_none());
    }

    #[test]
    fn world_denial_stops_the_queue_until_a_new_list() {
        let mut f = Fixture::live();
        f.set(&["world.gear"]);
        f.answer(&plan(&[]));
        f.answer(&json!({"op":"error","code":"denied"}));
        assert_eq!(f.status(), AutoSyncStatus::Unavailable);
        assert!(f.next().is_none());
        f.worker.foreground(
            &json!({"op":"delta","base":1,"seq":2,"remove":["Actor.one"],"upsert":[]}),
            &f.ui,
        );
        assert!(f.next().is_none());
    }

    #[test]
    fn pack_denial_allows_other_explicitly_selected_packs() {
        let mut f = Fixture::live();
        f.set(&["world.gear", "world.other"]);
        f.answer(&plan(&[cached("Actor.one"), cached("Item.two")]));
        assert_eq!(
            f.answer(&json!({"op":"error","code":"denied"}))["pack"],
            "world.gear"
        );
        let key = "Compendium.world.other.Item.new";
        let packed = json!({"op":"pack","pack":"world.other","docs":[row("item",key)],
            "truncated":false,"reserved":0,"cached":[]});
        assert_eq!(f.answer(&packed)["pack"], "world.other");
        let save = f.answer(&json!({"op":"saved","uuid":key,"expires":1000}));
        assert_eq!(
            save,
            json!({"op":"snapshot","uuid":key,"revision":"a".repeat(64)})
        );
        assert_eq!(f.status(), AutoSyncStatus::Partial { saved: 3, total: 3 });
        assert!(f.next().is_none());
    }

    #[test]
    fn renews_only_expiring_or_changed_revisions_with_a_bounded_pace() {
        let mut f = Fixture::live();
        f.set(&[]);
        let mut hit = cached("Actor.one");
        hit["expires"] = json!(910);
        let mut changed = cached("Item.two");
        changed["revision"] = json!("b".repeat(64));
        f.answer(&plan(&[hit, changed]));
        assert_eq!(f.worker.next(&f.ui, 900), None);
        let write = f.answer(&json!({"op":"saved","uuid":"Actor.one","expires":1000}));
        assert_eq!(write["uuid"], "Actor.one");
        let changed = f.answer(&json!({"op":"saved","uuid":"Item.two","expires":1000}));
        assert_eq!(changed["revision"], "a".repeat(64));
        assert!(f.next().is_none());
        assert!(f.worker.next(&f.ui, 989).is_none());
        assert_eq!(f.worker.next(&f.ui, 990).expect("renew")["op"], "autosync");
    }
}
