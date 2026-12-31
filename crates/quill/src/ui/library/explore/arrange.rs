//! Private graph arrangements. A layout is a set of fractional card centres,
//! never a copy of a material or a change to a relationship.
use super::*;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub(in crate::ui::library) struct Diagram {
    pub(in crate::ui::library) root: Uuid,
    pub(in crate::ui::library) filter: GraphView,
    pub(in crate::ui::library) page: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::ui::library) struct Arrangement {
    pub(in crate::ui::library) diagram: Diagram,
    pub(in crate::ui::library) positions: BTreeMap<Uuid, [f32; 2]>,
}

impl Arrangement {
    pub(super) fn includes(&self, id: Uuid) -> bool {
        self.diagram.root == id || self.positions.contains_key(&id)
    }
}

#[derive(Clone)]
pub(super) struct Canvas {
    diagram: Diagram,
    ids: Vec<Uuid>,
    original: Vec<Position>,
    height: f32,
}

impl Canvas {
    pub(super) fn new(
        visible: &[&Material],
        original: Vec<Position>,
        filter: GraphView,
        page: usize,
        height: f32,
    ) -> Self {
        Self {
            diagram: Diagram {
                root: visible[0].id,
                filter,
                page,
            },
            original,
            ids: visible.iter().map(|m| m.id).collect(),
            height,
        }
    }

    // A resize must never make two cards overlap. Reserve their height on
    // the smallest supported canvas and keep the bridge strip clear in Layers.
    fn fit(&self, positions: &BTreeMap<Uuid, [f32; 2]>) -> Option<Vec<Position>> {
        if positions.len() != self.ids.len() {
            return None;
        }
        let mut layout: Vec<Position> = Vec::with_capacity(self.ids.len());
        for (&id, original) in self.ids.iter().zip(&self.original) {
            let [x, y] = *positions.get(&id)?;
            let layer = self.diagram.filter.depth() > 0;
            let top = if layer { 92. } else { 0. };
            if !x.is_finite()
                || !y.is_finite()
                || layer && x != original.x
                || x < original.width * 0.5
                || x > 1. - original.width * 0.5
                || y < (top + original.height * 0.5) / self.height
                || y > 1. - original.height * 0.5 / self.height
                || layout.iter().any(|other| {
                    (x - other.x).abs() < (original.width + other.width) * 0.5
                        && (y - other.y).abs() * self.height
                            < (original.height + other.height) * 0.5
                })
            {
                return None;
            }
            layout.push(Position { x, y, ..*original });
        }
        Some(layout)
    }

    fn defaults(&self) -> BTreeMap<Uuid, [f32; 2]> {
        self.ids
            .iter()
            .copied()
            .zip(self.original.iter().map(|p| [p.x, p.y]))
            .collect()
    }

    pub(super) fn layout(&self, book: &Book, draft: Option<&Draft>) -> Vec<Position> {
        draft
            .map(|d| &d.positions)
            .or_else(|| {
                book.arrangements
                    .iter()
                    .find(|a| a.diagram == self.diagram)
                    .map(|a| &a.positions)
            })
            .and_then(|points| self.fit(points))
            .unwrap_or_else(|| self.original.clone())
    }

    pub(super) fn automatic(&self, layout: &[Position]) -> bool {
        self.original == layout
    }
    pub(super) fn defaults_for_overview(&self) -> Vec<Position> {
        self.original.clone()
    }

    pub(super) fn edit_button(
        &self,
        layout: &[Position],
        narrow: bool,
        cx: &Context<Desktop>,
    ) -> Stateful<Div> {
        let points = self
            .ids
            .iter()
            .copied()
            .zip(layout.iter().map(|p| [p.x, p.y]))
            .collect::<BTreeMap<_, _>>();
        let canvas = self.clone();
        graph_action(narrow, "arrange-graph", quill_design::tools::Tool::Arrange).on_click(
            cx.listener(move |app, _, _, cx| {
                let state = &mut app.materials.explore;
                if state.tab == Tab::Graph && state.graph == canvas.diagram.filter {
                    state.fit = None;
                    state.arrange = Some(Draft::new(canvas.clone(), points.clone()));
                    cx.notify();
                }
            }),
        )
    }
}

pub(super) struct Draft {
    token: Uuid,
    canvas: Canvas,
    positions: BTreeMap<Uuid, [f32; 2]>,
    selected: Option<Uuid>,
    undo: Vec<BTreeMap<Uuid, [f32; 2]>>,
    bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
}

impl Draft {
    fn new(canvas: Canvas, positions: BTreeMap<Uuid, [f32; 2]>) -> Self {
        Self {
            token: Uuid::new_v4(),
            canvas,
            positions,
            selected: None,
            undo: vec![],
            bounds: Rc::default(),
        }
    }

    pub(super) fn matches(&self, canvas: &Canvas) -> bool {
        self.canvas.diagram == canvas.diagram
            && self.canvas.ids == canvas.ids
            && self.canvas.original == canvas.original
    }

    fn move_to(&mut self, id: Uuid, [x, y]: [f32; 2]) -> bool {
        let Some(index) = self.canvas.ids.iter().position(|&k| k == id) else {
            return false;
        };
        let layer = self.canvas.diagram.filter.depth() > 0;
        let base = self.canvas.original[index];
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let x = if layer {
            base.x
        } else {
            x.clamp(base.width * 0.5, 1. - base.width * 0.5)
        };
        let top = if layer { 92. } else { 0. };
        let y = y.clamp(
            (top + base.height * 0.5) / self.canvas.height,
            1. - base.height * 0.5 / self.canvas.height,
        );
        let mut next = self.positions.clone();
        let Some(old) = next.insert(id, [x, y]) else {
            return false;
        };
        // Dropping on another card offers the same swap as two clicks.
        for (&key, pos) in self.canvas.ids.iter().zip(&self.canvas.original) {
            if key != id
                && let Some(&[dx, dy]) = self.positions.get(&key)
                && (x - dx).abs() <= pos.width * 0.5
                && (y - dy).abs() * self.canvas.height <= pos.height * 0.5
            {
                next.insert(key, old);
                next.insert(id, [dx, dy]);
                break;
            }
        }
        if self.canvas.fit(&next).is_none() {
            return false;
        }
        self.change(next);
        true
    }

    fn change(&mut self, next: BTreeMap<Uuid, [f32; 2]>) {
        self.selected = None;
        if next != self.positions {
            if self.undo.len() >= 32 {
                self.undo.remove(0);
            }
            self.undo.push(std::mem::replace(&mut self.positions, next));
        }
    }

    fn pick(&mut self, id: Uuid) -> bool {
        if let Some(source) = self.selected.take() {
            if id != source
                && let Some(&target) = self.positions.get(&id)
            {
                if self.canvas.diagram.filter.depth() > 0
                    && self
                        .positions
                        .get(&source)
                        .is_some_and(|p| p[0] != target[0])
                {
                    return false;
                }
                return self.move_to(source, target);
            }
        } else {
            self.selected = Some(id);
        }
        true
    }

    fn save(&self, book: &mut Book) {
        let diagram = self.canvas.diagram;
        book.arrangements.retain(|a| a.diagram != diagram);
        if self.positions != self.canvas.defaults() {
            book.arrangements.push(Arrangement {
                diagram,
                positions: self.positions.clone(),
            });
        }
    }
}

struct Drag {
    token: Uuid,
    id: Uuid,
    title: String,
}
struct Preview(String, gpui::Point<gpui::Pixels>);
impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().pt(self.1.y).pl(self.1.x).child(
            label(self.0.clone())
                .text_color(color(ACCENT))
                .bg(color(PANEL))
                .border_1()
                .border_color(color(ACCENT))
                .p_2()
                .rounded_md()
                .max_w(ui_px(180.))
                .truncate(),
        )
    }
}

fn feedback(app: &mut Desktop, ok: bool, cx: &mut Context<Desktop>) {
    if !ok {
        app.inform(
            tr("Choose a free space or swap cards in the same layer."),
            cx,
        );
    }
    cx.notify();
}

impl Draft {
    pub(super) fn node(
        &self,
        node: Stateful<Div>,
        item: &Material,
        cx: &Context<Desktop>,
    ) -> Stateful<Div> {
        let id = item.id;
        let token = self.token;
        node.cursor_move()
            .aria_selected(self.selected == Some(id))
            .when(self.selected == Some(id), |v| {
                v.border_2().border_color(color(ACCENT)).bg(color(SELECTED))
            })
            .on_drag(
                Drag {
                    token,
                    id,
                    title: item.title.clone(),
                },
                |drag, offset, _, cx| cx.new(|_| Preview(drag.title.clone(), offset)),
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                if let Some(draft) = &mut app.materials.explore.arrange
                    && draft.token == token
                {
                    let ok = draft.pick(id);
                    feedback(app, ok, cx);
                }
            }))
    }

    pub(super) fn stage(&self, stage: Div, cx: &Context<Desktop>) -> Div {
        let bounds = Rc::clone(&self.bounds);
        stage
            .child(
                gpui::canvas(move |rect, _, _| bounds.set(rect), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .on_drop(cx.listener(|app, drag: &Drag, window, cx| {
                if let Some(draft) = &mut app.materials.explore.arrange
                    && draft.token == drag.token
                {
                    let rect = draft.bounds.get();
                    let point = window.mouse_position() - rect.origin;
                    let ok = draft.move_to(
                        drag.id,
                        [
                            f32::from(point.x) / f32::from(rect.size.width),
                            f32::from(point.y) / f32::from(rect.size.height),
                        ],
                    );
                    feedback(app, ok, cx);
                }
            }))
    }

    pub(super) fn footer(&self, cx: &Context<Desktop>) -> Div {
        let token = self.token;
        view::row()
            .flex_none()
            .px_4()
            .py_2()
            .when(!self.undo.is_empty(), |row| {
                row.child(button("layout-undo", tr("Undo")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(draft) = &mut app.materials.explore.arrange
                            && draft.token == token
                            && let Some(old) = draft.undo.pop()
                        {
                            draft.positions = old;
                            draft.selected = None;
                            cx.notify();
                        }
                    },
                )))
            })
            .child(
                button("layout-reset", tr("Reset layout")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(draft) = &mut app.materials.explore.arrange
                            && draft.token == token
                        {
                            draft.change(draft.canvas.defaults());
                            cx.notify();
                        }
                    },
                )),
            )
            .child(div().flex_1())
            .child(button("layout-cancel", tr("Cancel")).on_click(cx.listener(
                move |app, _, _, cx| {
                    app.materials.explore.arrange = None;
                    app.materials.explore.viewport.last.set(None);
                    cx.notify();
                },
            )))
            .child(
                button("layout-save", tr("Save layout"))
                    .bg(color(ACCENT))
                    .text_color(color(BACKGROUND))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let m = &mut app.materials;
                        if app.active == m.campaign
                            && m.explore.tab == Tab::Graph
                            && let Some(draft) = &m.explore.arrange
                            && draft.token == token
                            && let Some(path) = m.path.as_deref()
                        {
                            if m.book.change(path, |b| draft.save(b)).is_ok() {
                                m.explore.arrange = None;
                                m.explore.viewport.last.set(None);
                            } else {
                                app.error = Some(tr("Could not save graph view.").into());
                            }
                            cx.notify();
                        }
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Material {
        Material::new(Kind::Knowledge, "Beacon".into(), "The signal".into())
    }

    #[test]
    fn staged_card_swaps_round_trip_and_reset_without_changing_materials() -> StorageResult<()> {
        let (a, b, c) = (entry(), entry(), entry());
        let canvas = Canvas::new(
            &[&a, &b, &c],
            graph_layout(2),
            GraphView::default(),
            0,
            460.,
        );
        let mut draft = Draft::new(canvas.clone(), canvas.defaults());
        let mut book = Book::default();
        let original = draft.positions.clone();
        assert!(draft.pick(b.id) && draft.pick(c.id));
        assert_eq!(draft.positions[&b.id], original[&c.id]);
        assert!(book.arrangements.is_empty());
        assert_eq!(draft.undo[0], original);
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Notebook.json");
        book.change(&path, |book| draft.save(book))?;
        let mut restored = Book::read(&path)?;
        let layout = canvas.layout(&restored, None);
        assert_eq!(layout[1].x, original[&c.id][0]);
        assert!(restored.items.is_empty());
        let next = Canvas::new(
            &[&a, &b, &c],
            graph_layout(2),
            GraphView::default(),
            1,
            460.,
        );
        assert!(next.layout(&restored, None) == next.original);
        let changed = Canvas::new(
            &[&a, &b, &entry()],
            graph_layout(2),
            GraphView::default(),
            0,
            460.,
        );
        assert!(changed.layout(&restored, None) == changed.original);
        draft.change(canvas.defaults());
        draft.save(&mut book);
        assert!(book.arrangements.is_empty());
        restored.forget_graph_center(c.id);
        assert!(restored.arrangements.is_empty());
        Ok(())
    }

    #[test]
    fn avoid_overlap_bad_coordinates_and_unsafe_dependency_reordering() {
        let (a, b, c) = (entry(), entry(), entry());
        let canvas = Canvas::new(
            &[&a, &b, &c],
            graph_layout(2),
            GraphView::default(),
            0,
            460.,
        );
        let mut draft = Draft::new(canvas.clone(), canvas.defaults());
        assert!(!draft.move_to(c.id, [f32::NAN, 0.1]));
        assert!(!draft.move_to(b.id, [0.65, 0.49]));
        assert!(draft.positions == canvas.defaults());
        assert!(draft.move_to(b.id, [2., 1.]));
        assert!(draft.positions[&b.id][0] < 1. && draft.positions[&b.id][1] < 1.);
        let mut state = State::default();
        state.prerequisites();
        let mut a = a;
        a.links = vec![b.id, c.id];
        a.relations.insert(b.id, Relation::DependsOn);
        a.relations.insert(c.id, Relation::DependsOn);
        let entries = [a, b, c];
        let links = Links::new(&entries);
        let layers = network::build(
            state.graph,
            &links,
            &entries[0],
            &[&entries[1], &entries[2]],
        );
        let canvas = Canvas::new(
            &layers.nodes,
            layers.positions,
            state.graph,
            0,
            layers.height,
        );
        let mut draft = Draft::new(canvas.clone(), canvas.defaults());
        assert!(draft.pick(entries[0].id));
        assert!(!draft.pick(entries[1].id));
        assert!(draft.pick(entries[1].id) && draft.pick(entries[2].id));
        assert!(draft.move_to(entries[0].id, [0.9, 0.75]));
        assert_eq!(draft.positions[&entries[0].id][0], canvas.original[0].x);
    }
}
