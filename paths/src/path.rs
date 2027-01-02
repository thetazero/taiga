//! A path that was found, and how to go along it.

use crate::center;
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use taiga_chunks::chunk_manager::ChunkManager;
use taiga_matter::Point;
use taiga_matter::bodies::GAP;

/// How close one comes to the middle of a cell before it goes on.
pub const ARRIVES: f32 = 0.3;
/// How far ahead on the line from one point of the path to the next one aims, in blocks.
const AHEAD: f32 = 0.7;

/// The way a body goes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Path {
    /// The cells where it turns, jumps or works, up to where it ends.
    points: Vec<IVec3>,
    at: usize,
    /// Where the line to the next of them starts.
    from: Point,
    /// What it's for, if it gets there. The path may end on the way to that, if it's far.
    #[serde(skip)]
    pub(crate) goal: Option<IVec3>,
    /// Whether it gets there, and doesn't just get closer.
    pub arrives: bool,
}

impl Path {
    /// One through these cells, to the last of them.
    pub fn through(from: Point, points: Vec<IVec3>) -> Self {
        Self { points, at: 0, from, goal: None, arrives: true }
    }

    /// The cells where it turns, jumps or works, from the first on.
    pub fn points(&self) -> &[IVec3] {
        &self.points
    }

    /// The same, but it's not for anything there.
    pub fn for_nothing(self) -> Self {
        Self { goal: None, arrives: false, ..self }
    }

    /// The same, and then on to one more cell, which is what it's for.
    pub(crate) fn and_then(mut self, to: IVec3) -> Self {
        self.points.push(to);
        Self { goal: Some(to), ..self }
    }

    /// Where it goes next, unless it's at the end.
    pub fn next(&self) -> Option<IVec3> {
        self.points.get(self.at).copied()
    }

    pub fn end(&self) -> Option<IVec3> {
        self.points.last().copied()
    }

    /// What it's on its way to, however far that is, or where it ends if it gets to none.
    pub fn goal(&self) -> Option<IVec3> {
        self.goal.or_else(|| self.end())
    }

    /// Whether it's for this cell, and gets there.
    pub fn is_for(&self, p: IVec3) -> bool {
        self.goal == Some(p)
    }

    /// Whether it ends on the way to its goal, as that's far.
    pub fn ends_partway(&self) -> bool {
        self.arrives && self.goal.is_some_and(|goal| self.end() != Some(goal))
    }

    /// Whether it's at such an end, and has to look for the rest of the way.
    pub fn is_through_a_part(&self) -> bool {
        self.next().is_none() && self.ends_partway()
    }

    /// Go on with it from here: where it goes next, and which way that is. In loose snow, its feet float so `deep`.
    pub fn go_on(&mut self, chunks: &ChunkManager, pos: Point, deep: f32) -> Option<(IVec3, Vec3)> {
        while let Some(p) = self.next() {
            let to = center(p) - pos;
            // It falls the rest of the way. In loose snow, it floats over where it goes, but for the end.
            let lowest = match chunks.is_full_of_loose_snow(p) {
                true if self.goal == Some(p) => -2.0 * GAP,
                true => f32::NEG_INFINITY,
                false => -1.3,
            };
            if to.with_y(0.0).length() > ARRIVES || !(lowest..0.7).contains(&rise(chunks, pos, p, deep)) {
                break;
            }
            self.at += 1;
            self.from = center(p);
        }
        let next = self.next()?;
        // Along the line that's free, as it may not be right from here.
        let flat = |p: Point| p.with_y(0.0);
        let aim = along(flat(self.from), flat(center(next)), flat(pos), AHEAD);
        Some((next, (aim - flat(pos)).normalize_or_zero()))
    }
}

/// Where to aim from a point to get onto a line and along it.
pub fn along(from: Point, to: Point, at: Point, ahead: f32) -> Point {
    let way = to - from;
    let direction = way.normalize_or_zero();
    from + direction * ((at - from).dot(direction).max(0.0) + ahead).min(way.length())
}

/// How far up a cell is from where someone is whose feet float so `deep` in loose snow. If it's on top of that, they're
/// there as soon as they float under it.
pub fn rise(chunks: &ChunkManager, from: Point, p: IVec3, deep: f32) -> f32 {
    let up = center(p).y - from.y;
    let is_on_snow = !chunks.is_full_of_loose_snow(p) && chunks.is_full_of_loose_snow(p - IVec3::Y);
    if is_on_snow { less_deep(up, deep) } else { up }
}

/// How far up something on or in loose snow is from where someone is, less how deep they float under it.
pub fn less_deep(up: f32, deep: f32) -> f32 {
    if up > 0.0 { (up - deep).max(0.0) } else { up }
}
