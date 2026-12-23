//! Geometry shared by the editor, capture plan and automatic seat layout.
use super::Layout;
use serde::{Deserialize, Serialize};

pub(super) type Point = [f32; 2];

/// Room measurements stored in centimetres independently of the UI language and units.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Room {
    /// Horizontal and vertical extents of the floor plan.
    pub size: Point,
    /// Distance between neighbouring grid lines.
    pub grid: f32,
    /// Snap new placements to grid intersections.
    pub snap: bool,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            size: [600., 300.],
            grid: 50.,
            snap: false,
        }
    }
}

impl Room {
    /// Check bounds before computing viewport scales or grid counts.
    pub fn valid(self) -> bool {
        self.size.iter().all(|v| v.is_finite() && *v > 0.)
            && self.grid.is_finite()
            && self.grid > 0.
    }

    /// Physical centre of the plan.
    pub fn center(self) -> Point {
        self.size.map(|n| n * 0.5)
    }

    /// Limit placement to the plan and optionally round to the nearest intersection.
    pub fn place(self, p: Point) -> Point {
        std::array::from_fn(|i| {
            let n = if self.snap {
                (p[i] / self.grid).round() * self.grid
            } else {
                p[i]
            };
            n.clamp(0., self.size[i])
        })
    }
}

/// Invalid measurements leave the existing layout intact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeError {
    /// Invalid dimensions or incomplete table shape.
    Invalid,
    /// An explicit shrink would put a marker or part of the table outside the room.
    Outside,
}

pub(super) fn bounds(points: &[Point]) -> Option<(Point, Point)> {
    let mut lo = *points.first()?;
    let mut hi = lo;
    for p in points {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    Some((
        std::array::from_fn(|i| lo[i] + (hi[i] - lo[i]) * 0.5),
        std::array::from_fn(|i| hi[i] - lo[i]),
    ))
}

impl Layout {
    /// Width and depth of the tabletop's bounding box, including custom polygons.
    pub fn table_size(&self) -> Point {
        bounds(&self.outline).map_or([0.; 2], |(_, size)| size)
    }

    /// Scale the outline about its centre, preserving absolute distances between
    /// people, the microphone and exclusions. An unchanged room grows to fit.
    /// # Errors
    /// Rejects invalid dimensions or explicit room sizes that would crop the plan.
    pub fn resize(&mut self, table: Point, room: Room) -> Result<(), SizeError> {
        if !room.valid() || !table.iter().all(|v| v.is_finite() && *v >= 0.) {
            return Err(SizeError::Invalid);
        }
        let mut next = self.clone();
        if table != self.table_size() {
            let (center, old) = bounds(&self.outline).ok_or(SizeError::Invalid)?;
            if self.outline.len() < 3 || old.contains(&0.) || table.contains(&0.) {
                return Err(SizeError::Invalid);
            }
            for p in &mut next.outline {
                for i in 0..2 {
                    p[i] = center[i] + (p[i] - center[i]) / old[i] * table[i];
                }
            }
        }
        next.room.grid = room.grid;
        next.room.snap = room.snap;
        next.fit(room.size)?;
        *self = next;
        Ok(())
    }

    // Room bounds change about the centre. Shift the origin for all objects
    // together so no existing arrival-time calibration needs to change.
    fn fit(&mut self, mut size: Point) -> Result<(), SizeError> {
        let center = self.room.center();
        let mut required = [0_f32; 2];
        for p in self
            .outline
            .iter()
            .chain(self.blocked.iter().flatten())
            .chain(self.seats.iter().map(|s| &s.point))
            .chain([&self.mic])
        {
            for i in 0..2 {
                required[i] = required[i].max(2. * (p[i] - center[i]).abs());
            }
        }
        for i in 0..2 {
            if required[i] > size[i] + 0.001 {
                if size[i] != self.room.size[i] {
                    return Err(SizeError::Outside);
                }
                size[i] = (required[i] + 100.).ceil();
            }
        }
        if !size.iter().all(|n| n.is_finite()) {
            return Err(SizeError::Invalid);
        }
        let delta: Point = std::array::from_fn(|i| (size[i] - self.room.size[i]) * 0.5);
        for p in self
            .outline
            .iter_mut()
            .chain(self.blocked.iter_mut().flatten())
            .chain(self.seats.iter_mut().map(|s| &mut s.point))
            .chain([&mut self.mic])
        {
            for i in 0..2 {
                p[i] += delta[i];
            }
        }
        self.room.size = size;
        Ok(())
    }
}
