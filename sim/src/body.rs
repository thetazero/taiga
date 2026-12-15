//! How the player and animals bump into blocks. A body is a box; its position is the middle of its bottom.

use crate::shape::{self, Part, Steps};
use crate::{Block, Point, World};
use glam::{IVec3, Vec3};

/// Kept between a body and what it touches, so rounding never puts it inside.
pub(crate) const GAP: f32 = 0.001;
/// What's walked up without jumping, like snow.
pub(crate) const STEP: f32 = 0.51;

#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub pos: Point,
    pub width: f32,
    pub height: f32,
    /// How many more layers it sinks into loose snow than usual.
    pub sinks: u8,
}

fn overlap(min: Vec3, max: Vec3, part: &Part) -> bool {
    min.cmplt(part.max).all() && max.cmpgt(part.min).all()
}

impl World {
    /// What stops bodies in a cell, in the world, if they sink this many more layers into loose snow.
    fn obstacles(&self, p: IVec3, sinks: u8) -> impl Iterator<Item = Part> {
        let block = self.at(p).unwrap_or_default();
        // Feet get through the snow on a step, or it'd be too high, unless it fills the cell.
        let parts = match self.steps(p) {
            Some(steps) if self.buried(p) < 8 => steps.parts(),
            _ if block.is_slab() && self.buried(p) < 8 => [Some(shape::slab(block)), None, None],
            _ => {
                let height = self.standing_height_with(p, sinks);
                let inset = self.inset(p).with_y(0.0);
                let part = Part { min: inset, max: (1.0 - inset).with_y(height), capped: false };
                [(height > 0.0).then_some(part), None, None]
            }
        };
        parts.into_iter().flatten().map(move |part| part.moved(p.as_vec3()))
    }

    /// Whether a point is over or in the slab or the lower step of the stairs in a cell.
    pub fn is_lower_step(&self, p: IVec3, at: Point) -> bool {
        let is_low = |steps: Steps| !steps.stairs.upside_down && !steps.is_high(at - Point::from(p.as_vec3()));
        self.at(p).is_some_and(Block::is_low_slab) || self.steps(p).is_some_and(is_low)
    }

    /// Whether a point is in the open half under an upper slab, or under stairs that are upside down.
    pub(crate) fn is_under_step(&self, p: IVec3, at: Point) -> bool {
        let is_open = |steps: Steps| steps.stairs.upside_down && !steps.is_high(at - Point::from(p.as_vec3()));
        let is_under = self.at(p).is_some_and(Block::is_top_slab) || self.steps(p).is_some_and(is_open);
        is_under && at.y < p.y as f32 + 0.5
    }
}

impl Body {
    pub fn min(&self) -> Vec3 {
        self.pos.raw() - Vec3::new(self.width / 2.0, 0.0, self.width / 2.0)
    }

    pub fn max(&self) -> Vec3 {
        self.pos.raw() + Vec3::new(self.width / 2.0, self.height, self.width / 2.0)
    }

    /// How much of `distance` it can go along an axis before hitting a block.
    /// Checks everything on the way, so no speed gets through a wall.
    pub fn free_distance(&self, world: &World, axis: usize, distance: f32) -> f32 {
        let (min, max) = (self.min(), self.max());
        // So much that it's still there once it's rounded, which is more the farther it is from the middle of the world.
        let gap = GAP.max(min[axis].abs() * 2.0 * f32::EPSILON);
        let (mut swept_min, mut swept_max) = (min, max);
        if distance < 0.0 {
            swept_min[axis] += distance - gap;
        } else {
            swept_max[axis] += distance + gap;
        }
        let (lo, hi) = (swept_min.floor().as_ivec3(), swept_max.floor().as_ivec3());
        let mut free = distance;
        for x in lo.x..=hi.x {
            // From one lower, because fences are higher than their block.
            for y in lo.y - 1..=hi.y {
                for z in lo.z..=hi.z {
                    let parts = world.obstacles(IVec3::new(x, y, z), self.sinks);
                    for part in parts.filter(|p| overlap(swept_min, swept_max, p)) {
                        // Never push backwards out of a block.
                        if distance < 0.0 {
                            free = free.max((part.max[axis] + gap - min[axis]).min(0.0));
                        } else {
                            free = free.min((part.min[axis] - gap - max[axis]).max(0.0));
                        }
                    }
                }
            }
        }
        free
    }

    /// The cells with something solid in them that it's inside of.
    pub fn touched(&self, world: &World) -> Vec<IVec3> {
        let (lo, hi) = (self.min().floor().as_ivec3(), self.max().floor().as_ivec3());
        let cells = (lo.x..=hi.x).flat_map(|x| (lo.y - 1..=hi.y).map(move |y| (x, y)));
        let cells = cells.flat_map(|(x, y)| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z)));
        let solid = |p: &IVec3| world.obstacles(*p, self.sinks).any(|part| overlap(self.min(), self.max(), &part));
        cells.filter(solid).collect()
    }

    /// Whether any part of it is inside a cell.
    pub fn overlaps(&self, cell: IVec3) -> bool {
        let cell = Point::from(cell.as_vec3()).near(self.pos);
        self.min().cmplt(cell + 1.0).all() && self.max().cmpgt(cell).all()
    }

    /// The point of it that's the closest to another.
    pub fn nearest(&self, to: Point) -> Point {
        to.near(self.pos).clamp(self.min(), self.max()).into()
    }

    /// How far along a ray it's hit, if it is.
    pub fn hit(&self, from: Point, direction: Vec3) -> Option<f32> {
        let from = from.near(self.pos);
        let a = (self.min() - from) / direction;
        let b = (self.max() - from) / direction;
        let (enters, leaves) = (a.min(b).max_element(), a.max(b).min_element());
        (leaves >= enters.max(0.0)).then_some(enters.max(0.0))
    }
}
