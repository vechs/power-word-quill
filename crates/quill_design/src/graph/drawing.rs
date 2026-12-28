//! Project the same logical scene onto GPUI and SVG paths. This module has
//! no record keys or labels. Only validated numeric points become SVG data.
use super::{Position, Scene};
use serde::Serialize;
use std::fmt::Write as _;

/// Visual role of a painted path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ink {
    /// Background alignment dots.
    Grid,
    /// Link from the central entry.
    Outbound,
    /// Link to the central entry.
    Inbound,
    /// Link between neighbours.
    Related,
    /// Filled triangle at the target.
    Arrow,
}

/// Stroke, dash and tint shared by both renderers. A zero width denotes a fill.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Pen {
    /// Palette role.
    pub kind: Ink,
    /// Tint opacity.
    pub opacity: f32,
    /// Stroke thickness in logical pixels.
    pub width: f32,
    /// Optional dash and gap in logical pixels.
    pub dasharray: Option<[f32; 2]>,
}

impl Ink {
    fn pen(self) -> Pen {
        let (opacity, width, dasharray) = match self {
            Self::Grid => (0.26, 1.3, Some([1.3, 19.7])),
            Self::Outbound => (0.85, 1.8, None),
            Self::Inbound => (0.60, 1.3, Some([5., 5.])),
            Self::Related => (0.42, 1.3, Some([5., 5.])),
            Self::Arrow => (0.88, 0., None),
        };
        Pen {
            kind: self,
            opacity,
            width,
            dasharray,
        }
    }
}

/// Each edge can cross at most one bridge. Keep the coordinates on the
/// stack so repainting and resizing need no temporary per-link allocation.
#[derive(Debug)]
pub enum Route {
    /// Direct, centre-to-centre projection clipped at the cards.
    Straight([(f32, f32); 2]),
    /// Turn between two neighbouring columns.
    Turn([(f32, f32); 4]),
    /// Travel in a lane above intermediate columns.
    Bridge([(f32, f32); 6]),
}

impl Route {
    /// All vertices from source to target, in logical pixels.
    pub fn as_slice(&self) -> &[(f32, f32)] {
        match self {
            Self::Straight(points) => points,
            Self::Turn(points) => points,
            Self::Bridge(points) => points,
        }
    }
}

/// A connector or arrowhead in logical viewport coordinates.
#[derive(Debug)]
pub struct Connector {
    /// Visible points in order. At most six for a bridge across columns.
    pub line: Route,
    /// Target and the two outer corners.
    pub arrow: [(f32, f32); 3],
    /// Connector stroke.
    pub stroke: Pen,
    /// Arrow fill.
    pub fill: Pen,
}

/// Horizontal dotted grid lines, left to right.
pub fn grid(width: f32, height: f32) -> (Pen, impl Iterator<Item = [(f32, f32); 2]>) {
    (
        Ink::Grid.pen(),
        (10..height as usize)
            .step_by(21)
            .map(move |y| [(10., y as f32), (width, y as f32)]),
    )
}

/// Route visible directed links. Invalid endpoints and self-links are ignored.
pub fn connectors<'a>(
    positions: &'a [Position],
    edges: &'a [(usize, usize)],
    layered: bool,
    width: f32,
    height: f32,
) -> impl Iterator<Item = Connector> + 'a {
    edges.iter().filter_map(move |&(from, to)| {
        let a = *positions.get(from)?;
        let b = *positions.get(to)?;
        let dx = (b.x - a.x) * width;
        let dy = (b.y - a.y) * height;
        let length = dx.hypot(dy);
        if length < 1. {
            return None;
        }
        let (line, (x, y), ux, uy) = if layered && a.x != b.x {
            let sign = dx.signum();
            let x0 = (a.x + sign * a.width * 0.5) * width;
            let y0 = a.y * height;
            let x = (b.x - sign * b.width * 0.5) * width - sign * 2.;
            let y = b.y * height;
            let line = if dx.abs() > a.width * width * 2. {
                let bridge = 82. + (a.x * 12.).round();
                let start = x0 + sign * 16.;
                let end = x - sign * 18.;
                Route::Bridge([
                    (x0, y0),
                    (start, y0),
                    (start, bridge),
                    (end, bridge),
                    (end, y),
                    (x, y),
                ])
            } else {
                Route::Turn([(x0, y0), (x0 + sign * 10., y0), (x - sign * 12., y), (x, y)])
            };
            (line, (x, y), sign, 0.)
        } else {
            let (ux, uy) = (dx / length, dy / length);
            // Intersect the centre-to-centre ray with each card's edge.
            let inset =
                |p: Position| 0.5 / (ux.abs() / (p.width * width)).max(uy.abs() / p.height) + 2.;
            let start = (a.x * width + ux * inset(a), a.y * height + uy * inset(a));
            let end = (b.x * width - ux * inset(b), b.y * height - uy * inset(b));
            (Route::Straight([start, end]), end, ux, uy)
        };
        let arrow = [
            (x, y),
            (x - ux * 11. + uy * 5., y - uy * 11. - ux * 5.),
            (x - ux * 11. - uy * 5., y - uy * 11. + ux * 5.),
        ];
        let ink = match (from, to) {
            (0, _) => Ink::Outbound,
            (_, 0) => Ink::Inbound,
            _ => Ink::Related,
        };
        Some(Connector {
            line,
            arrow,
            stroke: ink.pen(),
            fill: Ink::Arrow.pen(),
        })
    })
}

/// Numeric SVG commands and their paint attributes, with no embedded markup.
#[derive(Debug, Serialize)]
pub struct SvgPath {
    #[serde(flatten)]
    pen: Pen,
    d: String,
}

impl SvgPath {
    fn new(pen: Pen) -> Self {
        Self {
            pen,
            d: String::new(),
        }
    }
    fn add(&mut self, points: &[(f32, f32)]) {
        for (i, (x, y)) in points.iter().enumerate() {
            let op = if i == 0 { 'M' } else { 'L' };
            write!(self.d, "{op}{x:.2} {y:.2}").expect("write to string");
        }
        if self.pen.width == 0. {
            self.d.push('Z');
        }
    }
}

impl Scene {
    /// Project each visible path at the current surface size, after zoom or resize.
    pub fn svg_paths(&self, width: f32, height: f32) -> Vec<SvgPath> {
        if !(1. ..=65536.).contains(&width) || !(1. ..=65536.).contains(&height) {
            return vec![];
        }
        let (pen, rows) = grid(width, height);
        let mut grid = SvgPath::new(pen);
        for row in rows {
            grid.add(&row)
        }
        let mut result = Vec::with_capacity(1 + 2 * self.edges.len());
        result.push(grid);
        for edge in connectors(&self.positions, &self.edges, self.layered, width, height) {
            let mut line = SvgPath::new(edge.stroke);
            line.add(edge.line.as_slice());
            let mut arrow = SvgPath::new(edge.fill);
            arrow.add(&edge.arrow);
            result.extend([line, arrow]);
        }
        result
    }
}

/// Heading and frame metrics at the application's default scale.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct CardStyle {
    /// Title text size in scaled logical pixels.
    pub title_size: f32,
    /// Title line height in scaled logical pixels.
    pub line_height: f32,
    /// Maximum visible lines.
    pub lines: u8,
    /// Horizontal inset at 16px per rem.
    pub padding: f32,
    /// Card radius at 16px per rem.
    pub radius: f32,
    /// Muted contribution to the border of neighbouring cards.
    pub border_blend: f32,
    /// Accent contribution to the selected card's background.
    pub accent_blend: f32,
}

impl CardStyle {
    /// Fit the title to available space without expanding compact cards.
    pub fn new(index: usize, compact: bool, height: f32, scale: f32) -> Self {
        let center = index == 0;
        let (size, line, wrap) = match (compact, center) {
            (true, _) => (if center { 16. } else { 14. }, 18., height >= 42. * scale),
            (false, true) => (22., 25., true),
            (false, false) => (17., 21., false),
        };
        Self {
            title_size: size * scale,
            line_height: line * scale,
            lines: if wrap { 2 } else { 1 },
            padding: if compact { 4. } else { 16. },
            radius: 8.,
            border_blend: 0.22,
            accent_blend: 0.14,
        }
    }
}

impl Scene {
    /// Resolve a card's appearance at the standard browser text scale.
    pub fn card_style(&self, index: usize) -> CardStyle {
        CardStyle::new(
            index,
            self.compact,
            self.positions.get(index).map_or(0., |p| p.height),
            1.,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> Scene {
        let position = |x| Position {
            x,
            y: 0.5,
            width: 0.20,
            height: 80.,
        };
        Scene {
            positions: vec![position(0.2), position(0.8)],
            edges: vec![(0, 1), (1, 0)],
            layered: false,
            compact: false,
            width: 500.,
            height: 400.,
        }
    }

    #[test]
    fn svg_projects_card_intersections_and_arrows_at_the_current_size() {
        let scene = scene();
        let paths = scene.svg_paths(500., 400.);
        assert_eq!(paths.len(), 5);
        assert_eq!(paths[0].pen.kind, Ink::Grid);
        assert_eq!(paths[1].d, "M152.00 200.00L348.00 200.00");
        assert_eq!(paths[1].pen.kind, Ink::Outbound);
        assert_eq!(paths[2].d, "M348.00 200.00L337.00 195.00L337.00 205.00Z");
        assert_eq!(paths[3].d, "M348.00 200.00L152.00 200.00");
        assert_eq!(paths[4].d, "M152.00 200.00L163.00 205.00L163.00 195.00Z");
        assert_eq!(
            scene.svg_paths(1000., 500.)[1].d,
            "M302.00 250.00L698.00 250.00"
        );
        let attributes = serde_json::to_value(&paths).expect("serialize SVG path data");
        assert_eq!(attributes[3]["kind"], "inbound");
        assert_eq!(attributes[3]["dasharray"], serde_json::json!([5., 5.]));
        assert_eq!(attributes[4]["kind"], "arrow");
        assert_eq!(attributes[4]["width"], 0.);
    }

    #[test]
    fn long_layered_links_bridge_intermediate_columns() {
        let mut scene = scene();
        scene.layered = true;
        scene.positions.push(Position {
            x: 0.5,
            y: 0.75,
            width: 0.2,
            height: 80.,
        });
        scene.edges.push((2, 1));
        let paths = scene.svg_paths(500., 400.);
        assert_eq!(
            paths[1].d,
            "M150.00 200.00L166.00 200.00L166.00 84.00L330.00 84.00L330.00 200.00L348.00 200.00"
        );
        assert_eq!(
            paths[5].d,
            "M300.00 300.00L310.00 300.00L336.00 200.00L348.00 200.00"
        );
        assert_eq!(paths[5].pen.kind, Ink::Related);
    }

    #[test]
    fn hidden_surfaces_and_stale_indices_do_not_create_connectors() {
        let mut scene = scene();
        scene.edges = vec![(0, 0), (1, 2), (3, 0)];
        assert_eq!(scene.svg_paths(500., 400.).len(), 1);
        for invalid in [0., -1., f32::NAN, f32::INFINITY, 65537.] {
            assert!(scene.svg_paths(500., invalid).is_empty());
            assert!(scene.svg_paths(invalid, 400.).is_empty());
        }
    }

    #[test]
    fn compact_cards_wrap_only_where_both_lines_fit() {
        let mut scene = scene();
        assert_eq!(scene.card_style(0).lines, 2);
        assert_eq!(scene.card_style(1).lines, 1);
        scene.compact = true;
        assert_eq!(scene.card_style(1).lines, 2);
        scene.positions[1].height = 28.;
        assert_eq!(scene.card_style(1).lines, 1);
        assert_eq!(CardStyle::new(0, true, 45., 1.5).lines, 1);
    }
}
