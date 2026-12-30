//! Personal view definitions only. Keep the Notebook, live selections and zoom
//! on device. Targets are resolved against the authorised catalogue at display.
use super::*;
pub(crate) mod atlas;
use crate::ui::highlights::categories::Categories;
use explore::{Arrangement, Diagram, GraphView, SavedView};
use quill_design::{knowledge::Direction, timeline::FantasyCalendar};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

const BOOK: &str = "Notebook.json";
const COLOURS: &str = "highlight-categories.json";
const MAX_VIEWS: usize = 512;

#[derive(Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct GraphFilter {
    direction: Direction,
    relation: Option<Relation>,
    expanded: bool,
    layers: u8,
}

impl From<GraphView> for GraphFilter {
    fn from(view: GraphView) -> Self {
        Self {
            direction: view.direction,
            relation: view.relation,
            expanded: view.expanded,
            layers: view.layers,
        }
    }
}

impl GraphFilter {
    fn local(self, zoom: i8) -> GraphView {
        GraphView {
            direction: self.direction,
            relation: self.relation,
            expanded: self.expanded,
            layers: self.layers,
            zoom,
        }
    }
}

type Bookmark = (Uuid, GraphFilter, usize);

#[derive(Serialize, Deserialize, Clone, Copy, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Layout {
    root: Uuid,
    filter: GraphFilter,
    page: usize,
}

impl From<Diagram> for Layout {
    fn from(d: Diagram) -> Self {
        Self {
            root: d.root,
            filter: d.filter.into(),
            page: d.page,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Positions {
    diagram: Layout,
    positions: BTreeMap<Uuid, [f32; 2]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Views {
    colours: Categories,
    calendar: Option<FantasyCalendar>,
    saved: Vec<SavedView>,
    graphs: Vec<Bookmark>,
    arrangements: Vec<Positions>,
}

fn valid_graph(id: Uuid, filter: GraphFilter, page: usize) -> bool {
    !id.is_nil() && filter.layers <= 8 && page <= 1_000_000
}

fn bookmarks(book: &Book) -> impl Iterator<Item = (Uuid, GraphView, usize)> + '_ {
    book.graph_views
        .iter()
        .copied()
        .chain(book.graph_view.map(|(id, view)| (id, view, 0)))
}

impl Views {
    fn validate(&self) -> StorageResult<()> {
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        if !self.colours.valid()
            || self.calendar.as_ref().is_some_and(|c| !c.valid())
            || self.saved.len() > MAX_VIEWS
            || self.graphs.len() > MAX_VIEWS
            || self.arrangements.len() > MAX_VIEWS
            || !self
                .saved
                .iter()
                .all(|view| view.valid_unique(&mut ids, &mut names))
            || !self
                .graphs
                .iter()
                .copied()
                .enumerate()
                .all(|(index, key @ (id, filter, page))| {
                    valid_graph(id, filter, page) && !self.graphs[..index].contains(&key)
                })
            || !self.arrangements.iter().enumerate().all(|(index, item)| {
                let Layout { root, filter, page } = item.diagram;
                valid_graph(root, filter, page)
                    && !self.arrangements[..index]
                        .iter()
                        .any(|a| a.diagram == item.diagram)
                    && (1..=256).contains(&item.positions.len())
                    && item
                        .positions
                        .iter()
                        .all(|(id, xy)| !id.is_nil() && xy.iter().all(|n| (0.0..=1.0).contains(n)))
            })
        {
            return Err("Invalid personal views".into());
        }
        Ok(())
    }
}

pub(crate) fn snapshot(folder: &Path) -> StorageResult<Value> {
    let book = Book::read(&folder.join(BOOK))?;
    let mut graphs = Vec::new();
    for (id, view, page) in bookmarks(&book) {
        let key = (id, view.into(), page);
        if !graphs.contains(&key) {
            graphs.push(key);
        }
        if graphs.len() > MAX_VIEWS {
            return Err("Too many bookmarks".into());
        }
    }
    // A layout can have multiple device-specific zoom variants. Project the
    // most recently saved one and preserve the local variants on receipt.
    let mut arrangements = Vec::new();
    for item in book.arrangements.into_iter().rev() {
        let diagram = item.diagram.into();
        if !arrangements
            .iter()
            .any(|p: &Positions| p.diagram == diagram)
        {
            arrangements.push(Positions {
                diagram,
                positions: item.positions,
            });
        }
        if arrangements.len() > MAX_VIEWS {
            return Err("Too many layouts".into());
        }
    }
    arrangements.reverse();
    let views = Views {
        colours: store::read(&folder.join(COLOURS))?.unwrap_or_default(),
        calendar: book.story_calendar,
        saved: book.saved_views,
        graphs,
        arrangements,
    };
    views.validate()?;
    Ok(serde_json::to_value(views)?)
}

pub(crate) fn apply(folder: &Path, body: &Value) -> StorageResult<()> {
    let views: Views = serde_json::from_value(body.clone())?;
    views.validate()?;
    // Reject unrecognised fields (including zoom), default substitutions and
    // malformed dates, even inside legacy types whose disk readers are lenient.
    if serde_json::to_value(&views)? != *body {
        return Err("Invalid personal view fields".into());
    }
    let path = folder.join(BOOK);
    let mut book = Book::read(&path)?;
    let mut graphs = Vec::new();
    for (id, filter, page) in views.graphs {
        let start = graphs.len();
        graphs.extend(
            bookmarks(&book)
                .filter(|&(i, v, p)| (i, GraphFilter::from(v), p) == (id, filter, page)),
        );
        if graphs.len() == start {
            graphs.push((id, filter.local(0), page));
        }
    }
    let mut arrangements = Vec::new();
    for Positions { diagram, positions } in views.arrangements {
        let mut matches = book
            .arrangements
            .iter()
            .filter(|a| Layout::from(a.diagram) == diagram)
            .peekable();
        // Canvas keys include zoom locally. Bind an incoming arrangement
        // to the local bookmark so that restoring it actually uses the layout.
        let zoom = graphs
            .iter()
            .find_map(|&(id, filter, page)| {
                (id == diagram.root
                    && page == diagram.page
                    && GraphFilter::from(filter) == diagram.filter)
                    .then_some(filter.zoom)
            })
            .unwrap_or_default();
        let mut target = Diagram {
            root: diagram.root,
            filter: diagram.filter.local(zoom),
            page: diagram.page,
        };
        while let Some(existing) = matches.next() {
            if matches.peek().is_some() {
                arrangements.push(existing.clone());
            } else {
                target = existing.diagram;
            }
        }
        arrangements.push(Arrangement {
            diagram: target,
            positions,
        });
    }
    let colours = folder.join(COLOURS);
    let previous = store::read::<Categories>(&colours)?.unwrap_or_default();
    store::write(&colours, &views.colours)?;
    if let Err(error) = book.change(&path, |b| {
        b.saved_views = views.saved;
        b.story_calendar = views.calendar;
        b.graph_view = None;
        b.graph_views = graphs;
        b.arrangements = arrangements;
    }) {
        store::write(&colours, &previous)?;
        return Err(error);
    }
    Ok(())
}

impl Desktop {
    pub(crate) fn refresh_portable_views(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.materials.path.as_ref()
            && self.materials.campaign == self.active
            && self
                .library()
                .is_some_and(|lib| lib.folder.join(BOOK) == *path)
        {
            let result = Book::read(path);
            if let Some(book) = self.result(result, cx) {
                self.materials.book = book;
                self.materials.failed = false;
            } else {
                self.materials.failed = true;
            }
        }
        self.load_categories(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_saved_definitions_move_and_the_receiving_device_keeps_its_zoom() -> StorageResult<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let note = Material::new(Kind::Note, "Private title".into(), "Private text".into());
        let id = note.id;
        let filter = GraphView {
            zoom: 3,
            layers: 2,
            ..GraphView::default()
        };
        Book::default().change(&a.path().join(BOOK), |book| {
            book.items.push(note);
            book.graph_view = Some((id, filter));
            book.arrangements.push(Arrangement {
                diagram: Diagram {
                    root: id,
                    filter,
                    page: 0,
                },
                positions: BTreeMap::from([(id, [0.25, 0.5])]),
            });
            book.story_calendar = FantasyCalendar::parse("Orbit", "Dawn=32", "Mist, Rain");
        })?;
        let mut body = snapshot(a.path())?;
        assert!(!body.to_string().contains("Private"));
        assert!(!body.to_string().contains("zoom"));
        body["colours"]["names"][0] = json!("Witnesses");
        body["saved"] = json!([{
            "id":Uuid::new_v4(), "name":"Lead board", "query":"dawn",
            "screen":{"Board":{"group":"Status","compact":true,"focus":null,"skip_empty":true}}
        }]);
        let target = b.path().join(BOOK);
        Book::default().change(&target, |book| {
            book.drafts[0] = Some(Material::new(Kind::Note, "Local".into(), "Draft".into()));
            book.graph_views
                .push((id, GraphView { zoom: -1, ..filter }, 0));
        })?;
        apply(b.path(), &body)?;
        let local = Book::read(&target)?;
        assert!(local.items.is_empty());
        assert_eq!(
            local.drafts[0].as_ref().map(|v| v.text.as_str()),
            Some("Draft")
        );
        assert_eq!(local.graph_views[0].1.zoom, -1);
        assert_eq!(local.arrangements[0].diagram.filter.zoom, -1);
        assert_eq!(snapshot(b.path())?, body);
        Ok(())
    }

    #[test]
    fn malformed_preferences_never_overwrite_either_file() -> StorageResult<()> {
        let d = tempfile::tempdir()?;
        let folder = d.path();
        let base = snapshot(folder)?;
        let id = Uuid::new_v4();
        let filter = json!({"direction":"Both","expanded":false,"relation":null,"layers":1});
        let mut with_zoom = filter.clone();
        with_zoom["zoom"] = json!(2);
        for (key, value) in [
            ("graphs", json!([[id, with_zoom, 0]])),
            ("graphs", json!([[id, filter, 0], [id, filter, 0]])),
            (
                "arrangements",
                json!([{"diagram":{"root":id,"filter":filter,"page":0},"positions":{(id.to_string()):[0.0,2.0]}}]),
            ),
            (
                "calendar",
                json!({"name":"Broken","months":[],"weekdays":[]}),
            ),
            ("items", json!([])),
        ] {
            let mut bad = base.clone();
            bad[key] = value;
            assert!(apply(folder, &bad).is_err());
        }
        assert!(!folder.join(BOOK).exists());
        assert!(!folder.join(COLOURS).exists());
        Ok(())
    }
}
