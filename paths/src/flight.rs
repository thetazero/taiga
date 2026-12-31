//! The way through the air.

use crate::{Gait, Ground, Reach};
use glam::{IVec3, Vec3};
use taiga_matter::places::PlaceSet;
use taiga_matter::rays::march;
use taiga_matter::{Block, Point};

/// How many cells one flies straight, at most.
const STRAIGHT: usize = 8;

/// Whether nothing flies through a block.
pub fn stops_flight(block: Block) -> bool {
    block.is_solid() && !block.is_leaves()
}

impl Ground<'_> {
    /// Whether one can't fly through a cell. It gets through leaves.
    pub fn stops_flight(self, p: IVec3) -> bool {
        self.chunks.at(p).is_none_or(stops_flight)
    }

    /// Whether something of this size, which is less than a block, flies straight from one point to another.
    pub fn is_open(self, from: Point, to: Point, (width, height): (f32, f32)) -> bool {
        let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
        let half = Vec3::new(width, height, width) / 2.0 - 0.005;
        (0..8).all(|corner| {
            let side = |bit: i32| if corner & bit == 0 { -1.0 } else { 1.0 };
            let from = from + half * Vec3::new(side(1), side(2), side(4));
            !march(from, direction, distance).any(|s| self.stops_flight(s.pos))
        })
    }

    /// The way through the air to a point for something of this size, if there's one: where it turns, and that point. It looks
    /// at so many cells at most.
    pub fn way_by_air(self, from: Point, size: (f32, f32), to: Point, most: usize) -> Option<Vec<Point>> {
        if self.is_open(from, to, size) {
            return Some(vec![to]);
        }
        let gait = Gait { flies: true, ..Gait::default() };
        let goal = to.floor().as_ivec3();
        let reach = Reach::look(self, &gait, (from, size.0), &PlaceSet::from_iter([goal]), most)?;
        let mut ways: Vec<_> = reach.cells(reach.found?).into_iter().map(|p| Point::from(p.as_vec3() + 0.5)).collect();
        if !self.is_open(*ways.last()?, to, size) {
            return None;
        }
        ways.push(to);
        // From corner to corner.
        let (mut points, mut at, mut i) = (Vec::new(), from, 0);
        while i < ways.len() {
            let last = (i + STRAIGHT).min(ways.len() - 1);
            let next = (i + 1..=last).rev().find(|&j| self.is_open(at, ways[j], size)).unwrap_or(i);
            at = ways[next];
            points.push(at);
            i = next + 1;
        }
        Some(points)
    }
}
