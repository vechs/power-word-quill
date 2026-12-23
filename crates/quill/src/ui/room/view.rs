use super::*;
use quill_core::spatial::Room;

type Point = [f32; 2];

#[derive(Clone, Copy)]
pub(super) struct View {
    pub zoom: f32,
    pan: Point,
    pub drag: Option<(gpui::Point<Pixels>, Point)>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: [0.; 2],
            drag: None,
        }
    }
}

// The canvas has a 2:1 aspect ratio. Letterbox the room instead of stretching
// the table. All markers, drawing and pointer events use the same transform.
#[derive(Clone, Copy)]
pub(super) struct Projection {
    room: Room,
    origin: Point,
    span: Point,
}
impl Projection {
    pub fn project(self, [x, y]: Point) -> Point {
        [
            (x - self.origin[0]) / self.span[0],
            (y - self.origin[1]) / self.span[1],
        ]
    }
    pub fn at(self, rect: Bounds<Pixels>, p: gpui::Point<Pixels>) -> Point {
        let x = (p.x - rect.left()) / rect.size.width;
        let y = (p.y - rect.top()) / rect.size.height;
        [
            self.origin[0] + x * self.span[0],
            self.origin[1] + y * self.span[1],
        ]
    }
    pub fn contains(self, p: Point) -> bool {
        (0..2).all(|i| (0. ..=self.room.size[i]).contains(&p[i]))
    }
    pub fn paint(self, w: &mut Window, project: impl Fn(Point) -> gpui::Point<Pixels>) {
        let a = project([0., 0.]);
        let b = project(self.room.size);
        w.paint_quad(gpui::fill(Bounds::from_corners(a, b), color(BACKGROUND)));
        let mut grid = PathBuilder::stroke(px(1.));
        for axis in 0..2 {
            let extent = self.room.size[axis];
            // Thin very dense lines when zoomed out without changing snapping.
            let stride = self.room.grid * (self.span[0] / 100. / self.room.grid).ceil().max(1.);
            let first = (self.origin[axis] / stride).ceil().max(0.) as usize;
            let last =
                ((self.origin[axis] + self.span[axis]).min(extent) / stride).floor() as usize;
            for n in first..=last.min(first.saturating_add(120)) {
                let mut start = [0., 0.];
                start[axis] = n as f32 * stride;
                let mut end = self.room.size;
                end[axis] = start[axis];
                grid.move_to(project(start));
                grid.line_to(project(end));
            }
        }
        grid.move_to(a);
        grid.line_to(point(a.x, b.y));
        grid.line_to(b);
        grid.line_to(point(b.x, a.y));
        grid.close();
        if let Ok(path) = grid.build() {
            w.paint_path(
                path,
                if self.room.snap {
                    color(ACCENT).alpha(0.48)
                } else {
                    color(BORDER)
                },
            );
        }
    }
}

impl View {
    pub fn projection(self, room: Room) -> Projection {
        let h = room.size[1].max(room.size[0] / 2.) / self.zoom;
        let span = [h * 2., h];
        let origin = std::array::from_fn(|i| (room.size[i] - span[i]) * 0.5 + self.pan[i]);
        Projection { room, origin, span }
    }
    fn constrain(&mut self, room: Room) {
        let span = self.projection(room).span;
        for (i, length) in span.into_iter().enumerate() {
            // Keep at least a quarter of the smaller extent visible, even at 100%.
            let limit = (room.size[i] + length) * 0.5 - room.size[i].min(length) * 0.25;
            self.pan[i] = self.pan[i].clamp(-limit, limit);
        }
    }
    pub fn start(&mut self, p: gpui::Point<Pixels>) {
        self.drag = Some((p, self.pan));
    }
    pub fn drag_to(&mut self, room: Room, rect: Bounds<Pixels>, p: gpui::Point<Pixels>) {
        if let Some((start, pan)) = self.drag {
            let proj = self.projection(room);
            let before = proj.at(rect, start);
            let after = proj.at(rect, p);
            self.pan = std::array::from_fn(|i| pan[i] + before[i] - after[i]);
            self.constrain(room);
        }
    }
    pub fn reveal(&mut self, room: Room, p: Point) {
        let proj = self.projection(room);
        let fraction = proj.project(p);
        for i in 0..2 {
            self.pan[i] += (fraction[i] - fraction[i].clamp(0.05, 0.95)) * proj.span[i];
        }
        self.constrain(room);
    }
    pub fn nudge(&mut self, room: Room, delta: Point) {
        let span = self.projection(room).span;
        for i in 0..2 {
            self.pan[i] += delta[i] * span[i] * 0.1;
        }
        self.constrain(room);
    }
    fn change_zoom(&mut self, room: Room, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(1., 32.);
        if self.zoom == 1. {
            self.pan = [0.; 2];
        }
        self.constrain(room);
    }
}

impl Editor {
    pub(super) fn view_controls(&self, cx: &Context<Desktop>) -> Div {
        let mut row = div().flex().items_center().flex_wrap().gap_1();
        for (i, title) in ["−", "+", tr("Reset Zoom"), tr("Pan")]
            .into_iter()
            .enumerate()
        {
            if i == 1 {
                row = row.child(label(format!("{:.0}%", self.view.zoom * 100.)));
            }
            row = row.child(
                button(("room-view", i), title)
                    .aria_label(match i {
                        0 => tr("Zoom out"),
                        1 => tr("Zoom in"),
                        _ => title,
                    })
                    .when(i == 3 && self.tool == Tool::Pan, |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::Room(e)) = &mut v.dialog {
                            match i {
                                0 => e.view.change_zoom(e.layout.room, 1. / 1.5),
                                1 => e.view.change_zoom(e.layout.room, 1.5),
                                2 => e.view = View::default(),
                                _ => {
                                    e.heat.draft = None;
                                    e.tool = if e.tool == Tool::Pan {
                                        Tool::Add
                                    } else {
                                        Tool::Pan
                                    };
                                }
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letterboxing_zoom_and_panning_share_one_pointer_mapping() {
        let mut view = View::default();
        let room = Room {
            size: [400., 800.],
            ..Room::default()
        };
        let rect = Bounds::new(point(px(20.), px(30.)), gpui::size(px(600.), px(300.)));
        let fit = view.projection(room);
        assert_eq!(fit.project([0., 0.]), [0.375, 0.]);
        assert!(!fit.contains(fit.at(rect, rect.origin)));
        view.start(point(px(100.), px(100.)));
        view.drag_to(room, rect, point(px(70.), px(85.)));
        let p = view.projection(room).project(room.center());
        assert!(p[0] < 0.5 && p[1] < 0.5);
        view.nudge(room, [1., 0.]);
        assert!(view.projection(room).project(room.center())[0] < 0.5);
        view = View::default();
        view.change_zoom(room, 6.);
        view.start(point(px(90.), px(80.)));
        view.drag_to(room, rect, point(px(45.), px(50.)));
        let projection = view.projection(room);
        let [x, y] = projection.project([200., 400.]);
        assert!(x < 0.5 && y < 0.5);
        let p = projection.at(
            rect,
            rect.origin + point(rect.size.width * x, rect.size.height * y),
        );
        assert!((p[0] - 200.).abs() < 0.001 && (p[1] - 400.).abs() < 0.001);
        view.change_zoom(room, 0.01);
        assert_eq!(view.projection(room).project([200., 400.]), [0.5, 0.5]);
    }
}
