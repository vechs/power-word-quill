//! Geometric placement aid. Scores are relative suitability, not probabilities.
use super::{
    room::{bounds, Point},
    Layout, Seat,
};
use std::f32::consts::TAU;

/// Step between candidate array centres in centimetres.
pub const STEP: f32 = 10.;
/// Minimum seat separation used by both the editor and calibration validation.
pub const MIN_DEGREES: f32 = 12.;

/// One candidate on the table.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    /// Position in centimetres.
    pub point: Point,
    /// Smallest angular separation of any pair of seats.
    pub degrees: f32,
    /// Range to the most distant seat in centimetres.
    pub farthest: f32,
    /// Relative suitability from zero to one.
    pub score: f32,
}

/// Available cells, including poorly separated directions, and the best feasible cell.
#[derive(Default, Debug)]
pub struct Placement {
    /// Cell size in centimetres. Very large tables use a coarser grid.
    pub step: f32,
    /// One candidate per clear grid cell.
    pub cells: Vec<Candidate>,
    /// No recommendation if all locations are blocked or ambiguous.
    pub best: Option<Candidate>,
}

// A point-in-polygon test plus clearance from *every* segment, including
// reentrant corners. Keep the entire cell on the table.
fn clear(table: &[Point], [x, y]: Point, radius: f32, want_inside: bool) -> bool {
    let Some(&start) = table.last() else {
        return false;
    };
    let [mut ax, mut ay] = start;
    let mut inside = false;
    for &[bx, by] in table {
        let (dx, dy) = (bx - ax, by - ay);
        if (ay > y) != (by > y) && x < ax + dx * (y - ay) / dy {
            inside = !inside;
        }
        let length = dx * dx + dy * dy;
        if length > 0. {
            let t = (((x - ax) * dx + (y - ay) * dy) / length).clamp(0., 1.);
            if (x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2) < radius * radius {
                return false;
            }
        }
        [ax, ay] = [bx, by];
    }
    inside == want_inside
}

fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn evaluate(point: Point, seats: &[Point], bearings: &mut Vec<f32>) -> Option<Candidate> {
    bearings.clear();
    let mut nearest = f32::MAX;
    let mut farthest = 0_f32;
    for &seat in seats {
        bearings.push((seat[1] - point[1]).atan2(seat[0] - point[0]).to_degrees());
        let r = distance(point, seat);
        nearest = nearest.min(r);
        farthest = farthest.max(r);
    }
    if nearest < 10. || bearings.is_empty() {
        return None;
    }
    bearings.sort_unstable_by(f32::total_cmp);
    let wrap = 360. + bearings[0] - bearings[bearings.len() - 1];
    let degrees = bearings
        .windows(2)
        .map(|p| p[1] - p[0])
        .fold(wrap, f32::min);
    // Normalize by the ideal minimum gap for this roster. Prefer balanced
    // distances, then a shorter path to the most distant participant.
    let separation = (degrees * bearings.len() as f32 / 360.).clamp(0., 1.);
    let range = 1. / (1. + (farthest / 200.).powi(2));
    let score = 0.6 * separation + 0.25 * nearest / farthest + 0.15 * range;
    Some(Candidate {
        point,
        degrees,
        farthest,
        score,
    })
}

impl Layout {
    fn blocked_at(&self, p: Point, pad: f32) -> bool {
        self.blocked.iter().any(|[a, b]| {
            (0..2).all(|i| p[i] >= a[i].min(b[i]) - pad && p[i] <= a[i].max(b[i]) + pad)
        })
    }

    // Anchor to the outline centre rather than the room origin. Translating
    // the floor plan or changing the editor grid cannot alter the ranking.
    fn positions(&self) -> (f32, Vec<Point>) {
        let Some((center, size)) = bounds(&self.outline) else {
            return (STEP, vec![]);
        };
        let step = STEP.max(size[0].max(size[1]) / 100.);
        let [nx, ny] = size.map(|n| (n / (2. * step)).min(50.) as i32);
        let mut points = vec![];
        for row in -ny..=ny {
            for col in -nx..=nx {
                let p = [center[0] + col as f32 * step, center[1] + row as f32 * step];
                if !self.blocked_at(p, step / 2.)
                    && clear(
                        &self.outline,
                        p,
                        step * std::f32::consts::FRAC_1_SQRT_2,
                        true,
                    )
                {
                    points.push(p);
                }
            }
        }
        (step, points)
    }

    /// Rank grid positions by worst pair separation, range and balance.
    pub fn placement(&self) -> Placement {
        if self.seats.len() < 2 || self.outline.len() < 3 {
            return Placement::default();
        }
        let (step, points) = self.positions();
        let seats: Vec<_> = self.seats.iter().map(|s| s.point).collect();
        let mut bearings = Vec::with_capacity(seats.len());
        let cells: Vec<_> = points
            .into_iter()
            .filter_map(|p| evaluate(p, &seats, &mut bearings))
            .collect();
        let best = cells
            .iter()
            .filter(|c| c.degrees >= MIN_DEGREES)
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .copied();
        Placement { cells, best, step }
    }

    /// Search rotations of evenly spaced directions around clear microphone
    /// positions. Re-evaluate the winning seats across the entire heatmap.
    /// Returns a new uncalibrated plan or None if the constraints cannot be met.
    pub fn optimise(&self, roster: &[String]) -> Option<Self> {
        if self.outline.len() < 3
            || roster.is_empty()
            || roster.len() > (360. / MIN_DEGREES) as usize
        {
            return None;
        }
        let (center, size) = bounds(&self.outline)?;
        let (_, points) = self.positions();
        // Sample clear positions nearest a coarse lattice, including the
        // centre and the nearest remaining position when it is obstructed.
        let mut seeds = Vec::new();
        for row in -2..=2 {
            for col in -2..=2 {
                let aim = [
                    center[0] + size[0] * col as f32 / 5.,
                    center[1] + size[1] * row as f32 / 5.,
                ];
                let nearest = points
                    .iter()
                    .min_by(|a, b| distance(**a, aim).total_cmp(&distance(**b, aim)))?;
                if !seeds.contains(nearest) {
                    seeds.push(*nearest);
                }
            }
        }
        let mut best: Option<(f32, Point, Vec<Point>)> = None;
        let mut bearings = Vec::with_capacity(roster.len());
        for origin in seeds {
            // Try uniform bearings and, for long narrow tables, stretch
            // the angular pattern to create more space along the long sides.
            for phase in 0..48 {
                let mut seats = Vec::with_capacity(roster.len());
                for i in 0..roster.len() {
                    let mut angle =
                        TAU * (i as f32 + (phase % 24) as f32 / 24.) / roster.len() as f32;
                    if phase >= 24 {
                        angle = (angle.sin() * size[1]).atan2(angle.cos() * size[0]);
                    }
                    let Some(p) = self.outside_seat(origin, angle) else {
                        break;
                    };
                    if (0..2).any(|i| !(0. ..=self.room.size[i]).contains(&p[i]))
                        || self.blocked_at(p, 25.)
                        || seats.iter().any(|&other| distance(other, p) < 55.)
                    {
                        break;
                    }
                    seats.push(p);
                }
                if seats.len() != roster.len() {
                    continue;
                }
                let candidate = evaluate(origin, &seats, &mut bearings)?;
                if candidate.degrees >= MIN_DEGREES
                    && best
                        .as_ref()
                        .is_none_or(|(score, _, _)| candidate.score > *score)
                {
                    best = Some((candidate.score, origin, seats));
                }
            }
        }
        let (_, mic, positions) = best?;
        let mut next = self.clone();
        next.seats = positions
            .into_iter()
            .zip(roster)
            .map(|(point, speaker)| Seat {
                point,
                speaker: speaker.clone(),
                calibration: None,
            })
            .collect();
        next.mic = mic;
        if roster.len() > 1 {
            next.mic = next.placement().best?.point;
        }
        Some(next)
    }

    // Intersect the ray with the outermost edge, including for concave tables.
    // Move far enough out for a chair, even when the ray grazes an edge.
    fn outside_seat(&self, origin: Point, angle: f32) -> Option<Point> {
        let (sin, cos) = angle.sin_cos();
        let mut a = *self.outline.last()?;
        let mut distance = 0_f32;
        for &b in &self.outline {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let (x, y) = (a[0] - origin[0], a[1] - origin[1]);
            let det = cos * dy - sin * dx;
            if det.abs() > 1e-5 && (-0.0001..=1.0001).contains(&((x * sin - y * cos) / det)) {
                distance = distance.max((x * dy - y * dx) / det);
            }
            a = b;
        }
        if distance == 0. {
            return None;
        }
        (4..=8)
            .map(|step| {
                let r = distance + 10. * step as f32;
                [origin[0] + cos * r, origin[1] + sin * r]
            })
            .find(|&p| clear(&self.outline, p, 25., false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::Seat;
    fn table() -> Layout {
        Layout {
            room: Default::default(),
            device: String::new(),
            mic: [80., 90.],
            outline: vec![[100., 50.], [500., 50.], [500., 250.], [100., 250.]],
            blocked: vec![],
            seats: [
                [200., 20.],
                [400., 20.],
                [540., 150.],
                [400., 280.],
                [200., 280.],
                [60., 150.],
            ]
            .into_iter()
            .map(|point| Seat {
                point,
                speaker: String::new(),
                calibration: None,
            })
            .collect(),
        }
    }

    #[test]
    fn centre_then_best_unblocked_and_no_suggestion_on_full_table() {
        let mut layout = table();
        let map = layout.placement();
        assert_eq!(map.best.expect("symmetric table").point, [300., 150.]);
        layout.blocked.push([[340., 200.], [260., 100.]]);
        let next = layout.placement().best.expect("unblocked area");
        assert!((next.point[0] - 300.).abs() > 45. || (next.point[1] - 150.).abs() > 55.);
        layout.blocked.push([[100., 50.], [500., 250.]]);
        let map = layout.placement();
        assert!(map.best.is_none() && map.cells.is_empty());
        assert_eq!(layout.mic, [80., 90.]);
    }

    #[test]
    fn equal_angles_favor_balanced_distances_when_seating_is_off_centre() {
        let mut layout = table();
        layout.seats.truncate(2);
        layout.seats[0].point = [80., 140.];
        layout.seats[1].point = [360., 140.];
        let best = layout.placement().best.expect("clear midpoint");
        assert_eq!(best.point, [220., 140.]);
        assert_eq!(best.farthest, 140.);
        assert_eq!(best.degrees, 180.);
    }

    #[test]
    fn excludes_concave_notch_and_rejects_coincident_seats() {
        let mut layout = table();
        layout
            .outline
            .splice(2..2, [[500., 90.], [240., 90.], [240., 210.], [500., 210.]]);
        let map = layout.placement();
        assert!(map.best.is_some());
        assert!(map
            .cells
            .iter()
            .all(|c| c.point[0] < 240. || !(90. ..=210.).contains(&c.point[1])));
        layout.seats[1].point = layout.seats[0].point;
        assert!(layout.placement().best.is_none());
        layout.seats.truncate(1);
        assert!(layout.placement().cells.is_empty());
    }

    #[test]
    fn resize_changes_search_area_and_retains_relative_placement() {
        let mut l = table();
        let before = l.placement().cells.len();
        l.blocked.push([[280., 130.], [320., 170.]]);
        let original = (l.seats[0].point, l.mic);
        l.resize([800., 400.], l.room).expect("room grows to fit");
        assert_eq!(l.table_size(), [800., 400.]);
        assert!(l.room.size[0] > 800. && l.room.size[1] > 400.);
        for i in 0..2 {
            assert_eq!(
                l.seats[0].point[i] - l.mic[i],
                original.0[i] - original.1[i]
            );
        }
        let map = l.placement();
        assert!(map.cells.len() > before * 3);
        assert!(map
            .cells
            .iter()
            .any(|c| c.point[0] > 600. && c.point[1] > 300.));
        assert!(!l.blocked_at(map.best.expect("clear recommendation").point, 5.));
        let saved = serde_json::to_value(&l).expect("layout");
        let smaller = super::super::Room {
            size: [200., 100.],
            ..l.room
        };
        assert!(l.resize([800., 400.], smaller).is_err());
        assert_eq!(serde_json::to_value(&l).expect("unchanged"), saved);
    }

    #[test]
    fn old_layout_grid_and_snap_are_independent_of_ranking() {
        let mut value = serde_json::to_value(table()).expect("plan");
        value.as_object_mut().expect("layout object").remove("room");
        let mut l: Layout = serde_json::from_value(value).expect("legacy room");
        assert_eq!(l.room.size, [600., 300.]);
        let expected = l.placement().best.expect("before").point;
        l.room.grid = 25.;
        l.room.snap = true;
        assert_eq!(l.room.place([36., 40.]), [25., 50.]);
        assert_eq!(l.placement().best.expect("after").point, expected);
    }

    #[test]
    fn optimisation_seats_full_roster_and_uses_best_clear_cell() {
        let mut l = table();
        let roster: Vec<_> = (1..=8).map(|i| format!("Member {i}")).collect();
        l.blocked.push([[265., 120.], [335., 180.]]);
        let next = l.optimise(&roster).expect("eight around a rectangle");
        assert_eq!(next.mic, next.placement().best.expect("best").point);
        assert!(!next.blocked_at(next.mic, 5.));
        assert_eq!(next.seats.len(), roster.len());
        for (i, seat) in next.seats.iter().enumerate() {
            assert_eq!(seat.speaker, roster[i]);
            assert!(seat.calibration.is_none());
            assert!(clear(&next.outline, seat.point, 25., false));
            assert!(next.seats[..i]
                .iter()
                .all(|s| distance(s.point, seat.point) >= 55.));
        }
        assert_eq!(l.seats.len(), 6);
        l.blocked.push([[0., 0.], [600., 300.]]);
        assert!(l.optimise(&roster).is_none());
    }
}
