//! Portable Knowledge prototype. A host supplies one already-authorised snapshot.
//! Replace the entire entity on campaign or identity change. Edits and copies are
//! deliberately confined to this instance, with no persistence or provider access.

mod neighbourhood;
mod prose;
mod render;
pub use neighbourhood::neighbourhood;
use serde::Deserialize;
use std::{collections::HashSet, fmt};

/// Navigation shared between native and browser hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// Browse and edit one document.
    Journal,
    /// Group entries by verification status.
    Board,
    /// Traverse the links of a selected document.
    Graph,
    /// Sort entries by story date.
    Timeline,
    /// Preview and copy a document within the temporary journal.
    Transfer,
}

impl Tab {
    /// Canonical display order.
    pub const ALL: [Self; 5] = [
        Self::Journal,
        Self::Board,
        Self::Graph,
        Self::Timeline,
        Self::Transfer,
    ];

    /// Display label.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Journal => "Journal",
            Self::Board => "Board",
            Self::Graph => "Graph",
            Self::Timeline => "Timeline",
            Self::Transfer => "Transfer",
        }
    }

    /// Recognise a host navigation command.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|tab| tab.as_str().eq_ignore_ascii_case(name))
    }
}

/// A host-projected journal entry. Never include secrets or inaccessible content.
#[derive(Default, Deserialize)]
pub struct Entry {
    /// Stable identifier within the snapshot.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Body in plain text.
    #[serde(default)]
    pub text: String,
    /// Collection name.
    #[serde(default)]
    pub category: String,
    /// Document type if no collection was supplied.
    #[serde(default)]
    pub kind: String,
    /// Evidence status.
    #[serde(default)]
    pub status: String,
    /// Story date in YYYY-MM-DD order, empty if undated.
    #[serde(default)]
    pub event_date: String,
    /// Searchable labels.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Outgoing document identifiers.
    #[serde(default)]
    pub related: Vec<String>,
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry").finish_non_exhaustive()
    }
}

impl Entry {
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || [
                &self.title,
                &self.text,
                &self.category,
                &self.kind,
                &self.status,
                &self.event_date,
            ]
            .into_iter()
            .chain(&self.tags)
            .any(|s| s.to_lowercase().contains(query))
    }
}

/// Presentation input. The host filters permissions before constructing this value.
#[derive(Deserialize, Default)]
pub struct Snapshot {
    /// Visible campaign name.
    pub campaign: String,
    /// Only documents available to the current viewer.
    pub items: Vec<Entry>,
}

impl fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Snapshot")
            .field("count", &self.items.len())
            .finish_non_exhaustive()
    }
}

/// Five views over a single ephemeral library. Methods used externally need a
/// GPUI notification from their host after a state change.
pub struct Knowledge {
    snapshot: Snapshot,
    tab: Tab,
    query: String,
    selected: Option<usize>,
    edit: Option<String>,
    editor: Option<fn(&str, &str, &str)>,
    read_only: bool,
    newest_first: bool,
    history: Vec<usize>,
    palette: quill_design::Palette,
}

impl fmt::Debug for Knowledge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Knowledge")
            .field("tab", &self.tab)
            .field("snapshot", &self.snapshot)
            .finish_non_exhaustive()
    }
}

impl Knowledge {
    /// Decode a synthetic campaign fixture or a host's authorised projection.
    ///
    /// # Errors
    /// Returns a generic error for malformed data or missing or duplicate identifiers.
    pub fn from_json(json: &str) -> Result<Self, &'static str> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Source {
            Wrapped { sample: Snapshot },
            Direct(Snapshot),
        }
        let snapshot = match serde_json::from_str(json).map_err(|_| "Invalid journal snapshot")? {
            Source::Direct(snapshot) | Source::Wrapped { sample: snapshot } => snapshot,
        };
        Self::from_snapshot(snapshot)
    }

    /// Construct a fresh view, dropping unknown, duplicate and reflexive links.
    ///
    /// # Errors
    /// Rejects empty and duplicate identifiers, so links and edits have one target.
    pub fn from_snapshot(mut snapshot: Snapshot) -> Result<Self, &'static str> {
        let mut ids = HashSet::new();
        for entry in &snapshot.items {
            if entry.id.trim().is_empty() || !ids.insert(entry.id.clone()) {
                return Err("Invalid journal identifier");
            }
        }
        for entry in &mut snapshot.items {
            let mut seen = HashSet::new();
            entry
                .related
                .retain(|id| id != &entry.id && ids.contains(id) && seen.insert(id.clone()));
        }
        let selected = snapshot
            .items
            .iter()
            .position(|e| e.kind == "knowledge")
            .or_else(|| snapshot.items.first().map(|_| 0));
        Ok(Self {
            snapshot,
            tab: Tab::Journal,
            selected,
            query: String::new(),
            edit: None,
            editor: None,
            read_only: false,
            newest_first: false,
            history: Vec::new(),
            palette: quill_design::original_gold(false),
        })
    }

    /// Current authorised campaign label.
    pub fn campaign(&self) -> &str {
        &self.snapshot.campaign
    }

    /// Hide editing and transfer for an observation-only host. Cancels any
    /// pending editor request. Hosts must still filter access before projection.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
        if read_only {
            self.cancel_edit();
            if self.tab == Tab::Transfer {
                self.tab = Tab::Journal;
            }
        }
    }

    /// Whether the host has disabled all mutations.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Tabs available under this host's capabilities.
    pub fn available_tabs(&self) -> impl Iterator<Item = Tab> {
        Tab::ALL
            .into_iter()
            .filter(|tab| !self.read_only || *tab != Tab::Transfer)
    }

    /// Active view.
    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// Change views without losing the current search or entry.
    pub fn set_tab(&mut self, tab: Tab) {
        if self.available_tabs().any(|item| item == tab) {
            self.tab = tab;
        }
    }

    /// Current selection after search filtering.
    pub fn selected_id(&self) -> Option<&str> {
        self.selected.map(|i| self.snapshot.items[i].id.as_str())
    }

    fn visible(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.snapshot
            .items
            .iter()
            .enumerate()
            .filter(|(_, e)| e.matches(&self.query))
    }

    /// Direct links in both directions within the currently visible set.
    pub fn connections(&self) -> Vec<usize> {
        let Some(center) = self.selected else {
            return Vec::new();
        };
        let selected = &self.snapshot.items[center];
        self.visible()
            .filter(|(_, entry)| {
                selected.related.contains(&entry.id) || entry.related.contains(&selected.id)
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Resolve a visible position returned by the list or graph.
    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.snapshot
            .items
            .get(index)
            .filter(|e| e.matches(&self.query))
    }

    /// Recenter the graph, keeping a short trail for Back.
    pub fn follow(&mut self, index: usize) -> bool {
        let Some(previous) = self.selected else {
            return false;
        };
        if !self.connections().contains(&index) {
            return false;
        }
        if self.history.len() == 32 {
            self.history.remove(0);
        }
        self.history.push(previous);
        self.selected = Some(index);
        true
    }

    /// Return to the preceding graph node in this search.
    pub fn back(&mut self) -> bool {
        if let Some(previous) = self.history.pop() {
            self.selected = Some(previous);
            return true;
        }
        false
    }

    /// Retrieve story order without substituting a revision date for missing dates.
    pub fn timeline(&self) -> Vec<usize> {
        let mut dates = self
            .visible()
            .filter(|(_, e)| !e.event_date.is_empty())
            .collect::<Vec<_>>();
        dates.sort_by(|(_, a), (_, b)| {
            let order = a.event_date.cmp(&b.event_date);
            if self.newest_first {
                order.reverse()
            } else {
                order
            }
        });
        dates.into_iter().map(|(i, _)| i).collect()
    }

    /// Reverse dated groups while retaining the order of entries on a single day.
    pub fn reverse_timeline(&mut self) {
        self.newest_first = !self.newest_first;
    }

    /// Copy only the visible title and text into a temporary, unverified draft.
    /// Requires a reviewed source id. No permissions, tags or secret fields transfer.
    pub fn copy_selected(&mut self, reviewed_id: &str) -> bool {
        if self.read_only {
            return false;
        }
        let Some(source) = self.selected else {
            return false;
        };
        let entry = &self.snapshot.items[source];
        if entry.id != reviewed_id || self.edit.is_some() {
            return false;
        }
        let title = format!("{} (copy)", entry.title);
        let text = entry.text.clone();
        if !self.save("", &title, &text) {
            return false;
        }
        if let Some(copy) = self.selected {
            self.snapshot.items[copy]
                .related
                .push(reviewed_id.to_owned());
        }
        true
    }

    /// Request a new draft or an edit to the visible selection.
    pub fn request_edit(&mut self, new: bool) {
        if self.read_only {
            return;
        }
        self.edit = if new {
            Some(String::new())
        } else {
            self.selected_id().map(str::to_owned)
        };
        if let (Some(editor), Some((id, title, text))) = (self.editor, self.editor_request()) {
            editor(id, title, text);
        }
    }

    /// Current case-folded search.
    pub fn search(&self) -> &str {
        &self.query
    }

    /// Count of entries available for this query, across all views.
    pub fn visible_count(&self) -> usize {
        self.visible().count()
    }

    /// Filter this campaign, preserving selection where possible.
    pub fn set_search(&mut self, query: &str) {
        let query = query.trim().to_lowercase();
        if query == self.query {
            return;
        }
        self.history.clear();
        self.query = query;
        if !self
            .selected
            .is_some_and(|i| self.snapshot.items[i].matches(&self.query))
        {
            let first = self.visible().next().map(|(i, _)| i);
            self.selected = first;
        }
    }

    /// Select a visible entry, ignoring unknown or filtered identifiers.
    pub fn focus(&mut self, id: &str) -> bool {
        let index = self.visible().find(|(_, e)| e.id == id).map(|(i, _)| i);
        if index.is_some() {
            self.history.clear();
            self.selected = index;
        }
        index.is_some()
    }

    /// Ask the host to open an editor with the id, title and body. An empty
    /// identifier requests a new document.
    pub fn set_editor(&mut self, editor: fn(&str, &str, &str)) {
        self.editor = Some(editor);
    }

    /// Read the current editor request if using an observer instead of a callback.
    pub fn editor_request(&self) -> Option<(&str, &str, &str)> {
        let id = self.edit.as_deref()?;
        if id.is_empty() {
            return Some(("", "", ""));
        }
        let entry = self.snapshot.items.iter().find(|e| e.id == id)?;
        Some((id, &entry.title, &entry.text))
    }

    /// Dismiss the editor without applying a change.
    pub fn cancel_edit(&mut self) {
        self.edit = None;
    }

    /// Apply a temporary draft and open it. Empty id creates an entry. Unknown
    /// targets, stale requests and blank titles do not modify the snapshot.
    pub fn save(&mut self, id: &str, title: &str, text: &str) -> bool {
        if self.read_only
            || title.trim().is_empty()
            || self.edit.as_ref().is_some_and(|pending| pending != id)
        {
            return false;
        }
        let i = if id.is_empty() {
            let index = self.snapshot.items.len();
            let mut seq = index;
            let id = loop {
                let candidate = format!("draft-{seq}");
                if !self.snapshot.items.iter().any(|e| e.id == candidate) {
                    break candidate;
                }
                seq += 1;
            };
            self.snapshot.items.push(Entry {
                id,
                kind: "note".into(),
                ..Entry::default()
            });
            index
        } else if let Some(i) = self.snapshot.items.iter().position(|entry| entry.id == id) {
            i
        } else {
            return false;
        };
        let entry = &mut self.snapshot.items[i];
        entry.title = title.trim().to_owned();
        entry.text = text.to_owned();
        self.edit = None;
        if !entry.matches(&self.query) {
            self.query.clear();
        }
        self.history.clear();
        self.selected = Some(i);
        self.tab = Tab::Journal;
        true
    }
}

#[cfg(test)]
mod tests;
