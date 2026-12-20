//! How the player and animals bump into blocks. A body is a box; its position is the middle of its bottom.

use crate::block::Table;
use crate::shape::{self, Part, Steps};
use crate::world::Lookup;
use crate::{Block, Point, World};
use glam::{IVec3, Vec3};
use std::sync::LazyLock;

/// Kept between a body and what it touches, so rounding never puts it inside.
pub(crate) const GAP: f32 = 0.001;
/// How close to it what something rests on is.
const NEAR: f32 = 0.01;
/// What's walked up without jumping, like snow.
pub(crate) const STEP: f32 = 0.51;

#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub pos: Point,
    pub width: f32,
    pub height: f32,
    /// How many more layers it sinks into loose snow than usual.
    pub sinks: u8,
    /// Whether it gets through animal flaps: see `flaps`.
    pub fits_flaps: bool,
}

fn overlap(min: Vec3, max: Vec3, part: &Part) -> bool {
    min.cmplt(part.max).all() && max.cmpgt(part.min).all()
}

/// What of a block stops any body, if it's the same whatever is around it, and whoever asks: nothing, or one part.
fn always_stops(block: Block) -> Option<Option<Part>> {
    static STOPS: LazyLock<Table<Option<Option<Part>>>> = LazyLock::new(|| {
        Block::table(|block| {
            let depends = block.stands_in_snow() || block.lying_snow().is_some() || block.is_flap();
            if depends || block.stairs().is_some() || block.is_slab() || block.trapdoor().is_some() {
                return None;
            }
            let (height, inset) = (block.standing_height_with(0), block.inset().with_y(0.0));
            let part = Part { min: inset, max: (1.0 - inset).with_y(height), capped: false };
            Some((height > 0.0).then_some(part))
        })
    });
    STOPS[block as usize]
}

impl World {
    /// What stops bodies in a cell with this block, whose corner is at `at` for whoever asks, if they sink like this one into
    /// loose snow, and fit through as much.
    fn obstacles(&self, block: Option<Block>, p: IVec3, at: Vec3, body: &Body) -> impl Iterator<Item = Part> + use<> {
        // Every animal asks this about all that's around it, in every tick.
        let parts = match block.filter(|_| p.y >= 0).and_then(always_stops) {
            Some(part) => [part, None, None],
            None => self.find_obstacles(p, body),
        };
        parts.into_iter().flatten().map(move |part| part.moved(at))
    }

    /// The same from the corner of the cell, for any block.
    fn find_obstacles(&self, p: IVec3, body: &Body) -> [Option<Part>; 3] {
        let block = self.at(p).unwrap_or_default();
        // Feet get through the snow on a step, or it'd be too high, unless it fills the cell.
        match self.steps(p) {
            _ if body.fits_flaps && block.is_flap() => [None; 3],
            Some(steps) if self.buried(p) < 8 => steps.parts(),
            _ if block.is_slab() && self.buried(p) < 8 => [Some(shape::slab(block)), None, None],
            _ if let Some(lid) = block.trapdoor().filter(|t| !t.open && self.buried(p) == 0) => {
                [Some(lid.part()), None, None]
            }
            _ => {
                let height = self.standing_height_with(p, body.sinks);
                let inset = self.inset(p).with_y(0.0);
                let part = Part { min: inset, max: (1.0 - inset).with_y(height), capped: false };
                [(height > 0.0).then_some(part), None, None]
            }
        }
    }

    /// Whether a point is over or in the slab or the lower step of the stairs in a cell.
    pub fn is_lower_step(&self, p: IVec3, at: Point) -> bool {
        let is_low = |steps: Steps| !steps.stairs.upside_down && !steps.is_high(at - Point::from(p.as_vec3()));
        self.at(p).is_some_and(Block::is_low_slab) || self.steps(p).is_some_and(is_low)
    }

    /// Whether a point is in the open half under an upper slab or a trapdoor, or under stairs that are upside down.
    pub(crate) fn is_under_step(&self, p: IVec3, at: Point) -> bool {
        let is_open = |steps: Steps| steps.stairs.upside_down && !steps.is_high(at - Point::from(p.as_vec3()));
        let is_under =
            self.at(p).is_some_and(|b| b.is_top_slab() || b.is_shut_trapdoor()) || self.steps(p).is_some_and(is_open);
        is_under && at.y < p.y as f32 + 0.5
    }
}

/// How high steps up are tried, the highest first: under a low ceiling, there's only room for a lower one.
const STEPS_UP: [f32; 4] = [STEP, 0.375 + 2.0 * GAP, 0.25 + 2.0 * GAP, 0.125 + 2.0 * GAP];

/// Try to get further along an axis than `moved` by stepping up. `free` is how much of a distance along an axis it can go
/// from somewhere. Returns how far it gets then.
pub(crate) fn step_up(
    pos: &mut Point,
    (axis, wanted): (usize, f32),
    moved: f32,
    free: impl Fn(Point, usize, f32) -> f32,
) -> f32 {
    let start = *pos;
    let room = free(start, 1, STEP);
    let found = STEPS_UP.into_iter().find_map(|up| {
        let raised = start + Vec3::Y * up.min(room);
        let further = free(raised, axis, wanted);
        (further.abs() > moved.abs()).then_some((raised, further))
    });
    let Some((raised, further)) = found else { return moved };
    *pos = raised;
    pos.go(axis, further);
    pos.y += free(*pos, 1, start.y - pos.y);
    pos.go(axis, (start - *pos)[axis]);
    further
}

/// So many eighths of a block higher than somewhere, as snow lies in those.
pub(crate) fn eighths_up(y: f32, i: i32) -> f32 {
    ((y * 8.0).floor() + i as f32) / 8.0 + GAP
}

/// How high something in fallen snow, or anything else, has to get to be out of it. `touched` is what it touches at a
/// height. Nothing if it can't.
pub(crate) fn risen(world: &World, y: f32, touched: impl Fn(f32) -> Vec<IVec3>) -> Option<f32> {
    let mut snowed_in = false;
    for i in 1.. {
        // Snow gets deep while nobody's there.
        if i > 16 && !snowed_in {
            break;
        }
        let up = eighths_up(y, i);
        let touched = touched(up);
        if touched.is_empty() {
            return Some(up);
        }
        snowed_in = touched.iter().any(|&p| world.snow_at(p).is_some());
    }
    None
}

/// All the cells from the lowest to the highest.
pub(crate) fn cells_between(lo: IVec3, hi: IVec3) -> impl Iterator<Item = IVec3> {
    (lo.x..=hi.x).flat_map(move |x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))))
}

/// The columns that those are in.
pub(crate) fn columns_between(lo: IVec3, hi: IVec3) -> impl Iterator<Item = (i32, i32)> {
    (lo.x..=hi.x).flat_map(move |x| (lo.z..=hi.z).map(move |z| (x, z)))
}

impl Body {
    /// How far it reaches from its position, to both sides.
    fn reaches(&self) -> (Vec3, Vec3) {
        let half = Vec3::new(self.width / 2.0, 0.0, self.width / 2.0);
        (-half, half.with_y(self.height))
    }

    /// The column it's in, and its corners from there: so how it touches things is the same anywhere in the world.
    fn local(&self) -> (IVec3, Vec3, Vec3) {
        let base = self.pos.floor().as_ivec3().with_y(0);
        let (min, max) = self.reaches();
        let pos = self.pos - Point::from(base.as_vec3());
        (base, pos + min, pos + max)
    }

    /// The lowest and the highest of the cells that it's in. Both are counted from where it is, so those in between are all
    /// the others, also across the seam of the world.
    pub fn cells(&self) -> (IVec3, IVec3) {
        self.cells_within(Vec3::ZERO, Vec3::ZERO)
    }

    /// The same if its lowest corner and its highest were elsewhere by this much.
    pub fn cells_within(&self, low: Vec3, high: Vec3) -> (IVec3, IVec3) {
        let (base, min, max) = self.local();
        (base + (min + low).floor().as_ivec3(), base + (max + high).floor().as_ivec3())
    }

    /// How much of `distance` it can go along an axis before hitting a block.
    /// Checks everything on the way, so no speed gets through a wall.
    pub fn free_distance(&self, world: &World, axis: usize, distance: f32) -> f32 {
        let (base, min, max) = self.local();
        let (mut swept_min, mut swept_max) = (min, max);
        if distance < 0.0 {
            swept_min[axis] += distance - GAP;
        } else {
            swept_max[axis] += distance + GAP;
        }
        let (lo, hi) = (swept_min.floor().as_ivec3(), swept_max.floor().as_ivec3());
        let (mut free, blocks) = (distance, Lookup::new(world));
        for x in lo.x..=hi.x {
            // From one lower, because fences are higher than their block.
            for y in lo.y - 1..=hi.y {
                for z in lo.z..=hi.z {
                    let cell = IVec3::new(x, y, z);
                    let parts = world.obstacles(blocks.at(base + cell), base + cell, cell.as_vec3(), self);
                    for part in parts.filter(|p| overlap(swept_min, swept_max, p)) {
                        // Never push backwards out of a block.
                        if distance < 0.0 {
                            free = free.max((part.max[axis] + GAP - min[axis]).min(0.0));
                        } else {
                            free = free.min((part.min[axis] - GAP - max[axis]).max(0.0));
                        }
                    }
                }
            }
        }
        free
    }

    /// The cells that what's right under it is in, and how much of it is on each.
    pub fn rests_on(&self, world: &World) -> Vec<(IVec3, f32)> {
        let (base, min, max) = self.local();
        let (lo, hi) = ((min - Vec3::Y * NEAR).floor().as_ivec3(), max.floor().as_ivec3());
        let (mut found, blocks) = (Vec::new(), Lookup::new(world));
        // From one lower, because fences are higher than their block.
        for (x, y) in (lo.x..=hi.x).flat_map(|x| (lo.y - 1..=min.y.floor() as i32).map(move |y| (x, y))) {
            for cell in (lo.z..=hi.z).map(|z| IVec3::new(x, y, z)) {
                let parts = world.obstacles(blocks.at(base + cell), base + cell, cell.as_vec3(), self);
                let under = |part: &Part| part.min.y < min.y && part.max.y > min.y - NEAR;
                let over = |part: Part| (max.min(part.max) - min.max(part.min)).with_y(0.0).max(Vec3::ZERO);
                let area: f32 = parts.filter(under).map(over).map(|over| over.x * over.z).sum();
                if area > 0.0 {
                    found.push((base + cell, area));
                }
            }
        }
        found
    }

    /// The cells with something solid in them that it's inside of.
    pub fn touched(&self, world: &World) -> Vec<IVec3> {
        let (base, min, max) = self.local();
        let (lo, hi) = (min.floor().as_ivec3(), max.floor().as_ivec3());
        let cells = (lo.x..=hi.x).flat_map(|x| (lo.y - 1..=hi.y).map(move |y| (x, y)));
        let cells = cells.flat_map(|(x, y)| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z)));
        let blocks = Lookup::new(world);
        let solid = |p: &IVec3| {
            let mut parts = world.obstacles(blocks.at(base + p), base + p, p.as_vec3(), self);
            parts.any(|part| overlap(min, max, &part))
        };
        cells.filter(solid).map(|p| base + p).collect()
    }

    /// Whether any part of it is inside a cell.
    pub fn overlaps(&self, cell: IVec3) -> bool {
        self.touches(Point::from(cell.as_vec3()), Vec3::ONE)
    }

    /// Whether any part of it is inside a box, from the lowest corner of that.
    pub fn touches(&self, corner: Point, size: Vec3) -> bool {
        let (corner, (min, max)) = (corner - self.pos, self.reaches());
        min.cmplt(corner + size).all() && max.cmpgt(corner).all()
    }

    /// The point of it that's the closest to another.
    pub fn nearest(&self, to: Point) -> Point {
        let (min, max) = self.reaches();
        self.pos + (to - self.pos).clamp(min, max)
    }

    /// How far along a ray it's hit, if it is.
    pub fn hit(&self, from: Point, direction: Vec3) -> Option<f32> {
        let (from, (min, max)) = (from - self.pos, self.reaches());
        Some(Part { min, max, capped: false }.hit(from, direction)?.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use crate::torus::AROUND;

    #[test]
    fn what_always_stops_is_the_same_as_in_the_world() {
        let mut world = made::world(1, 1);
        let top = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        let mut known = 0;
        for &block in Block::ALL.iter() {
            let Some(always) = always_stops(block) else { continue };
            world.set(top, block);
            if world.at(top) != Some(block) {
                continue;
            }
            for sinks in [0, 5] {
                let body = Body { pos: top.as_vec3().into(), width: 0.8, height: 1.5, sinks, fits_flaps: sinks > 0 };
                assert_eq!(world.find_obstacles(top, &body), [always, None, None], "{block:?}");
            }
            known += 1;
        }
        assert!(known > 100 && always_stops(Block::Air) == Some(None), "{known}");
        assert!(always_stops(Block::Stone).is_some() && always_stops(Block::Snow1).is_none());
    }

    #[test]
    fn it_steps_up_only_as_high_as_there_is_room() {
        // A step of 0.375, and a ceiling over that which leaves room only for something that's no higher than that.
        let free = |pos: Point, axis: usize, wanted: f32| match axis {
            1 => wanted.clamp(if pos.x.raw() > 0.0 { 0.376 - pos.y } else { -pos.y }, 1.0 - pos.y),
            _ if (0.375..0.4).contains(&pos.y) => wanted,
            _ => 0.0,
        };
        let mut pos = Point::from(Vec3::ZERO);
        assert_eq!(step_up(&mut pos, (0, 0.1), 0.0, free), 0.1);
        assert!((pos.y - 0.376).abs() < 0.001, "{}", pos.y);
        // Nothing gets over what's higher.
        let wall = |_: Point, axis: usize, wanted: f32| if axis == 1 { wanted } else { 0.0 };
        assert_eq!(step_up(&mut pos, (0, 0.1), 0.0, wall), 0.0);
    }

    #[test]
    fn it_is_in_both_cells_across_the_seam() {
        for x in [0.1, AROUND as f32 / 2.0 + 0.1] {
            let body =
                Body { pos: Vec3::new(x, 60.0, 5.5).into(), width: 0.8, height: 1.5, sinks: 0, fits_flaps: false };
            let (lo, hi) = body.cells();
            assert_eq!(hi - lo, IVec3::new(1, 1, 0), "at {x}");
            assert!((lo.x..=hi.x).all(|x| body.overlaps(IVec3::new(x, 60, 5))) && !body.overlaps(hi + IVec3::X));
        }
    }
}
