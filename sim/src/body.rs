//! How the player and animals bump into blocks. A body is a box; its position is the middle of its bottom.

use crate::block::Table;
use crate::rest::{Like, like};
use crate::shape::{self, Part, Steps};
use crate::water::FULL;
use crate::{Block, ChunkPos, Point, World};
use glam::{IVec3, Vec3};
use std::sync::LazyLock;
use taiga_chunks::lookup::Lookup;

/// Kept between a body and what it touches, so rounding never puts it inside.
pub(crate) const GAP: f32 = 0.001;
/// How close to it what something rests on is.
const NEAR: f32 = 0.01;
/// What's walked up without jumping, like snow.
pub(crate) const STEP: f32 = 0.51;

/// How fast whoever wades gets up through loose snow, or down, in blocks per second.
pub(crate) const WADES: f32 = 1.5;
/// How much slower whoever falls into it gets for each block of it that they go through, in blocks per second. After a jump,
/// their head stays out.
const BREAKS_FALLS: f32 = 5.0;
/// The same on skis, which sink more slowly.
const SKIS_BREAK_FALLS: f32 = 20.0;
/// How much of their speed those have who are all in it.
const DEEP: f32 = 0.2;

/// What loose snow is to a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum InSnow {
    /// As solid as anything else: to things, which lie on it.
    Solid,
    /// Like thick water: it goes through, and floats this many layers deeper than usual.
    Wades(u8),
    /// It goes through too, but stays right on top, as on skis, or this many layers under that with a heavy load.
    Skis(u8),
    /// Like those who wade, but it's on its way down.
    Dives,
    /// It goes through, and floats in it with its feet this many blocks under the top, or stands on the ground if that's
    /// higher: as animals do.
    Swims(f32),
}

/// How fast someone goes in loose snow who'd go this fast on top of it, when so much of them is under where they float.
pub(crate) fn slowed(on_top: f32, under: f32) -> f32 {
    on_top + (DEEP - on_top).min(0.0) * under.clamp(0.0, 1.0)
}

/// Whether someone who moves up at this speed goes on down through loose snow: faster than it lifts them.
pub(crate) fn plunges(speed: f32) -> bool {
    speed < -WADES
}

/// How fast someone still falls who got this much deeper into loose snow.
pub(crate) fn broken_fall(speed: f32, deeper: f32, skis: bool) -> f32 {
    let breaks = if skis { SKIS_BREAK_FALLS } else { BREAKS_FALLS };
    (speed + breaks * deeper.max(0.0)).min(0.0)
}

#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub pos: Point,
    pub width: f32,
    pub height: f32,
    pub in_snow: InSnow,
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
    /// What stops a body like this one in a cell with this block, whose corner is at `at` for whoever asks. Loose snow
    /// only `holds` up those who wade, and doesn't stop them otherwise.
    fn obstacles(
        &self,
        block: Option<Block>,
        p: IVec3,
        at: Vec3,
        body: &Body,
        holds: bool,
    ) -> impl Iterator<Item = Part> + use<> {
        // Every animal asks this about all that's around it, in every tick.
        let (parts, snow) = match (block.filter(|_| p.y >= 0).and_then(always_stops), body.in_snow) {
            (Some(part), _) => ([part, None, None], None),
            (None, InSnow::Solid) => (self.find_obstacles(p, body), None),
            (None, InSnow::Wades(_) | InSnow::Skis(_)) if holds => {
                (self.all_but_loose_snow(block, p, body), self.holds_up(p, body.in_snow))
            }
            (None, _) => (self.all_but_loose_snow(block, p, body), None),
        };
        let snow = snow.map(|height| Part { min: Vec3::ZERO, max: Vec3::ONE.with_y(height), capped: false });
        let ice = block.is_some_and(|b| self.is_iced_with(p, b));
        let ice = ice.then_some(Part { min: Vec3::ZERO, max: Vec3::ONE.with_y(FULL), capped: false });
        parts.into_iter().chain([snow, ice]).flatten().map(move |part| part.moved(at))
    }

    /// How high in a cell those float who wade through the loose snow in it, if there's any.
    pub(crate) fn floats_at(&self, p: IVec3, sinks: u8) -> Option<f32> {
        let (layers, packed) = self.snow_at(p)?;
        // Feet get through the snow on a step, unless it fills the cell.
        if packed || layers < 8 && self.at(p).is_some_and(Block::has_step) {
            return None;
        }
        // Only into the topmost.
        let sinks = if sinks > 0 && self.snow_at(p + IVec3::Y).is_some() { 0 } else { sinks };
        Some(Block::of_snow(layers).standing_height_with(sinks))
    }

    /// How high in a cell the loose snow in it holds a body up that's like this in it, if there's any.
    fn holds_up(&self, p: IVec3, in_snow: InSnow) -> Option<f32> {
        match in_snow {
            InSnow::Wades(sinks) => self.floats_at(p, sinks),
            InSnow::Skis(sinks) => {
                let (layers, _) = self.floats_at(p, 0).and(self.snow_at(p))?;
                // Only into the topmost.
                let sinks = if self.snow_at(p + IVec3::Y).is_some() { 0 } else { sinks };
                Some(f32::from(layers.saturating_sub(sinks)) / 8.0)
            }
            _ => self.floats_at(p, 0),
        }
    }

    /// What of a cell stops those who wade through loose snow.
    fn all_but_loose_snow(&self, block: Option<Block>, p: IVec3, body: &Body) -> [Option<Part>; 3] {
        let Some(block) = block.filter(|_| p.y >= 0) else {
            return [Some(Part { min: Vec3::ZERO, max: Vec3::ONE, capped: false }), None, None];
        };
        match block.stairs().and_then(|_| self.steps(p)) {
            _ if body.fits_flaps && block.is_flap() => [None; 3],
            _ if block.lying_snow().is_some_and(|(_, packed)| !packed) => [None; 3],
            Some(steps) => steps.parts(),
            _ if block.is_slab() => [Some(shape::slab(block)), None, None],
            _ if let Some(lid) = block.trapdoor().filter(|t| !t.open) => [Some(lid.part()), None, None],
            _ => {
                let (height, inset) = (block.standing_height(), block.inset().with_y(0.0));
                let part = Part { min: inset, max: (1.0 - inset).with_y(height), capped: false };
                [(height > 0.0).then_some(part), None, None]
            }
        }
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
                // `obstacles` adds the ice.
                let is_iced = self.is_iced_with(p, block);
                let height = if is_iced { block.standing_height() } else { self.standing_height(p.x, p.y, p.z) };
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

/// What's in the cells around a body as it moves for a tick, looked up once, as an animal needs it several times in a tick.
pub(crate) struct Surroundings {
    /// The lowest cell and the highest that were looked at.
    lo: IVec3,
    hi: IVec3,
    /// What stops the body, from the corner of its cell, and which that is from `lo`.
    stops: Vec<(IVec3, Part)>,
    pub has_loose_snow: bool,
    pub has_water: bool,
    pub has_web: bool,
    fits_flaps: bool,
    /// The only chunk that it depends on, and what that was like. None if it takes more to know whether it's still so.
    like: Option<(ChunkPos, Like)>,
}

/// What was around a body when it last moved, for the next time. It's no part of what's known of it.
#[derive(Default)]
pub(crate) struct Kept(Option<Surroundings>);

impl PartialEq for Kept {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Clone for Kept {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Kept {
    /// The same as `Surroundings::new`, which takes several times as long. In most ticks, a body stays in the same cells.
    pub fn take(&mut self, world: &World, body: &Body, low: Vec3, high: Vec3) -> Surroundings {
        let kept = self.0.take().filter(|around| around.is_same(world, body, low, high));
        kept.unwrap_or_else(|| Surroundings::new(world, body, low, high))
    }

    pub fn put(&mut self, around: Surroundings) {
        self.0 = Some(around);
    }
}

impl Surroundings {
    /// Of a body that may go from `low` to `high` from where it is. It mustn't be one that wades, as what stops those depends
    /// on where they go.
    pub fn new(world: &World, body: &Body, low: Vec3, high: Vec3) -> Self {
        debug_assert!(!matches!(body.in_snow, InSnow::Wades(_) | InSnow::Skis(_)));
        let (lo, hi) = Self::cells(body, low, high);
        let blocks = Lookup::new(&world.chunks);
        let mut around = Self {
            lo,
            hi,
            stops: Vec::with_capacity(16),
            has_loose_snow: false,
            has_water: false,
            has_web: false,
            fits_flaps: body.fits_flaps,
            like: None,
        };
        let mut has_stairs = false;
        for p in cells_between(lo, hi) {
            let block = blocks.at(p);
            if block == Some(Block::Air) && p.y >= 0 {
                continue;
            }
            around.has_water |= block.is_some_and(|b| world.has_water_with(p, b));
            around.has_web |= block == Some(Block::Web);
            has_stairs |= block.is_some_and(|b| b.stairs().is_some());
            let may_have_snow = |b: Block| b.stands_in_snow() || b.lying_snow().is_some();
            around.has_loose_snow |= !around.has_loose_snow
                && block.is_some_and(may_have_snow)
                && world.snow_at(p).is_some_and(|(_, packed)| !packed);
            let parts = world.obstacles(block, p, Vec3::ZERO, body, false);
            around.stops.extend(parts.map(|part| (p - lo, part)));
        }
        let chunk = ChunkPos::of_block(lo.x, lo.z);
        // Stairs go by what's beside them, which may be in another.
        if !has_stairs && chunk == ChunkPos::of_block(hi.x, hi.z) {
            around.like = like(world, chunk).map(|like| (chunk, like));
        }
        around
    }

    /// The lowest cell and the highest to look at.
    fn cells(body: &Body, low: Vec3, high: Vec3) -> (IVec3, IVec3) {
        // More than a sweep keeps free, so that rounding never makes it look anywhere else.
        let (lo, hi) = body.cells_within(low - 2.0 * GAP, high + 2.0 * GAP);
        // From one lower, because fences are higher than their block.
        (lo - IVec3::Y, hi)
    }

    /// Whether these are also what's around a body like that one now, if it goes that far.
    fn is_same(&self, world: &World, body: &Body, low: Vec3, high: Vec3) -> bool {
        let (lo, hi) = Self::cells(body, low, high);
        let is_in = lo.cmpge(self.lo).all() && hi.cmple(self.hi).all();
        is_in
            && self.fits_flaps == body.fits_flaps
            && self.like.is_some_and(|(chunk, was)| like(world, chunk) == Some(was))
    }

    /// Whether a body is inside of something solid. None if it's not all in what was looked at.
    pub fn touches(&self, body: &Body) -> Option<bool> {
        let (base, min, max) = body.local();
        let mut parts = self.within(base, min, max)?;
        Some(parts.any(|part| overlap(min, max, &part)))
    }

    /// The same as the body's `free_distance`.
    pub fn free_distance(&self, world: &World, body: &Body, axis: usize, distance: f32) -> f32 {
        if distance == 0.0 {
            return 0.0;
        }
        let (base, min, max) = body.local();
        let (swept_min, swept_max) = swept((min, max), axis, distance);
        match self.within(base, swept_min, swept_max) {
            Some(parts) => free_among(parts, (min, max), axis, distance),
            None => body.free_distance(world, axis, distance),
        }
    }

    /// What stops it, from `base`, if it was looked at everywhere in this box.
    fn within(&self, base: IVec3, min: Vec3, max: Vec3) -> Option<impl Iterator<Item = Part>> {
        // Across the seam of the world, or it'd be a long way.
        let lo = Point::from(self.lo.as_vec3()) - Point::from(base.as_vec3());
        let (lo, size) = (lo.as_ivec3(), self.hi - self.lo);
        let (from, to) = (min.floor().as_ivec3() - IVec3::Y, max.floor().as_ivec3());
        let is_known = from.cmpge(lo).all() && to.cmple(lo + size).all();
        is_known.then(|| self.stops.iter().map(move |(cell, part)| part.moved((lo + cell).as_vec3())))
    }
}

/// The box that something goes through on its way along an axis.
fn swept((mut min, mut max): (Vec3, Vec3), axis: usize, distance: f32) -> (Vec3, Vec3) {
    if distance < 0.0 {
        min[axis] += distance - GAP;
    } else {
        max[axis] += distance + GAP;
    }
    (min, max)
}

/// How much of `distance` a box can go along an axis before it hits one of these.
fn free_among(parts: impl Iterator<Item = Part>, (min, max): (Vec3, Vec3), axis: usize, distance: f32) -> f32 {
    let (swept_min, swept_max) = swept((min, max), axis, distance);
    let mut free = distance;
    for part in parts.filter(|p| overlap(swept_min, swept_max, p)) {
        // Never push backwards out of a block.
        if distance < 0.0 {
            free = free.max((part.max[axis] + GAP - min[axis]).min(0.0));
        } else {
            free = free.min((part.min[axis] - GAP - max[axis]).max(0.0));
        }
    }
    free
}

/// Try to get further along an axis than `moved` by stepping up. `free` is how much of a distance along an axis it can go
/// from somewhere, and `high` how high a step may be. Returns how far it gets then.
pub(crate) fn step_up(
    pos: &mut Point,
    (axis, wanted): (usize, f32),
    moved: f32,
    high: f32,
    free: impl Fn(Point, usize, f32) -> f32,
) -> f32 {
    let start = *pos;
    pos.y += free(*pos, 1, high);
    let further = free(*pos, axis, wanted);
    if further.abs() <= moved.abs() {
        *pos = start;
        return moved;
    }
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
    pub(crate) fn reaches(&self) -> (Vec3, Vec3) {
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
        let (swept_min, swept_max) = swept((min, max), axis, distance);
        // From one lower, because fences are higher than their block.
        let (lo, hi) = (swept_min.floor().as_ivec3() - IVec3::Y, swept_max.floor().as_ivec3());
        let (blocks, holds) = (Lookup::new(&world.chunks), axis == 1 && distance < 0.0);
        let parts = cells_between(lo, hi)
            .flat_map(|cell| world.obstacles(blocks.at(base + cell), base + cell, cell.as_vec3(), self, holds));
        free_among(parts, (min, max), axis, distance)
    }

    /// The cells that what's right under it is in, and how much of it is on each.
    pub fn rests_on(&self, world: &World) -> Vec<(IVec3, f32)> {
        let (base, min, max) = self.local();
        let (lo, hi) = ((min - Vec3::Y * NEAR).floor().as_ivec3(), max.floor().as_ivec3());
        let (mut found, blocks) = (Vec::new(), Lookup::new(&world.chunks));
        // From one lower, because fences are higher than their block.
        for (x, y) in (lo.x..=hi.x).flat_map(|x| (lo.y - 1..=min.y.floor() as i32).map(move |y| (x, y))) {
            for cell in (lo.z..=hi.z).map(|z| IVec3::new(x, y, z)) {
                let parts = world.obstacles(blocks.at(base + cell), base + cell, cell.as_vec3(), self, true);
                let under = |part: &Part| part.min.y < min.y && part.max.y > min.y - NEAR;
                let over = |part: Part| (max.min(part.max) - min.max(part.min)).with_y(0.0).max(Vec3::ZERO);
                let area: f32 = parts.filter(under).map(over).map(|over| over.x * over.z).sum();
                if area > 0.0 {
                    found.push((base + cell, area));
                }
            }
        }
        if found.is_empty() && matches!(self.in_snow, InSnow::Swims(_)) {
            // It floats in the snow that its feet are in.
            for (x, z) in columns_between(lo, hi) {
                let cell = IVec3::new(x, min.y.floor() as i32, z);
                let over = (max.min(cell.as_vec3() + 1.0) - min.max(cell.as_vec3())).max(Vec3::ZERO);
                if over.x * over.z > 0.0 && world.floats_at(base + cell, 0).is_some() {
                    found.push((base + cell, over.x * over.z));
                }
            }
        }
        found
    }

    /// How deep its feet are in loose snow, in blocks.
    pub fn deep_in_snow(&self, world: &World) -> f32 {
        let (lo, hi) = self.cells();
        let tops = columns_between(lo, hi).filter_map(|(x, z)| {
            let mut top = None;
            // No deeper than matters.
            for y in lo.y..=hi.y + 1 {
                let p = IVec3::new(x, y, z);
                if world.floats_at(p, 0).is_none() {
                    break;
                }
                let layers = world.snow_at(p).map_or(0, |s| s.0);
                top = Some(y as f32 + f32::from(layers) / 8.0);
                if layers < 8 {
                    break;
                }
            }
            top
        });
        tops.map(|top| top - self.pos.y).fold(0.0, f32::max)
    }

    /// How far it is under where it floats in the loose snow that its feet are in, if it's one that wades, skis or dives.
    pub fn under_snow(&self, world: &World) -> f32 {
        debug_assert!(!matches!(self.in_snow, InSnow::Swims(_)), "that goes by how deep it is");
        let feet = self.pos.y;
        let (lo, hi) = self.cells();
        let floats = columns_between(lo, hi).filter_map(|(x, z)| {
            let mut top = None;
            // No deeper than matters.
            for y in lo.y..=hi.y + 1 {
                let Some(height) = world.holds_up(IVec3::new(x, y, z), self.in_snow) else { break };
                top = Some(y as f32 + height);
                if height < 1.0 {
                    break;
                }
            }
            top
        });
        floats.map(|top| top + GAP - feet).fold(0.0, f32::max)
    }

    /// The cells with something solid in them that it's inside of.
    pub fn touched(&self, world: &World) -> Vec<IVec3> {
        let (base, min, max) = self.local();
        let (lo, hi) = (min.floor().as_ivec3(), max.floor().as_ivec3());
        let cells = (lo.x..=hi.x).flat_map(|x| (lo.y - 1..=hi.y).map(move |y| (x, y)));
        let cells = cells.flat_map(|(x, y)| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z)));
        let blocks = Lookup::new(&world.chunks);
        let solid = |p: &IVec3| {
            let mut parts = world.obstacles(blocks.at(base + p), base + p, p.as_vec3(), self, false);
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
            for fits_flaps in [false, true] {
                let body =
                    Body { pos: top.as_vec3().into(), width: 0.8, height: 1.5, in_snow: InSnow::Solid, fits_flaps };
                let stops = [world.find_obstacles(top, &body), world.all_but_loose_snow(Some(block), top, &body)];
                assert_eq!(stops, [[always, None, None]; 2], "{block:?}");
            }
            known += 1;
        }
        assert!(known > 100 && always_stops(Block::Air) == Some(None), "{known}");
        assert!(always_stops(Block::Stone).is_some() && always_stops(Block::Snow1).is_none());
    }

    /// Blocks of all shapes around a cell high over the ground, at such an x, with some snow, and that cell.
    fn clutter(x: i32) -> (World, IVec3) {
        let mut world = made::world(1, 1);
        let y = world.prepare(x, 8).floor().as_ivec3().y + 20;
        let p = IVec3::new(x, y, 8);
        let around = [Block::Stone, Block::Fence, Block::Slab, Block::Snow3, Block::Shrub];
        for (i, cell) in cells_between(p - IVec3::new(2, 2, 2), p + IVec3::new(2, 3, 2)).enumerate() {
            // Mostly air, or it'd be stuck everywhere.
            world.set(cell, around.get(i * 7 % 31).copied().unwrap_or(Block::Air));
        }
        (world, p)
    }

    fn animal(pos: Point) -> Body {
        Body { pos, width: 0.8, height: 0.9, in_snow: InSnow::Swims(0.6), fits_flaps: false }
    }

    #[test]
    fn what_is_kept_of_its_surroundings_is_let_go_of_once_that_changes_or_it_goes_elsewhere() {
        let (mut world, p) = clutter(8);
        let at = |x: f32| animal(Point::from(p.as_vec3()) + Vec3::new(x, 0.3, 0.5));
        let near = |x: f32| Surroundings::new(&world, &at(x), Vec3::ZERO, Vec3::ZERO);
        let is_same =
            |around: &Surroundings, world: &World, body: &Body| around.is_same(world, body, Vec3::ZERO, Vec3::ZERO);
        let around = near(0.45);
        assert!(is_same(&around, &world, &at(0.45)) && is_same(&around, &world, &at(0.5)));
        assert!(!is_same(&around, &world, &at(0.7)), "it got to another cell");
        assert!(!is_same(&around, &world, &Body { fits_flaps: true, ..at(0.45) }));
        let by_edge = near(7.9);
        assert!(!is_same(&by_edge, &world, &at(7.9)), "it's in two chunks");
        world.bury(p, 4);
        assert!(!is_same(&around, &world, &at(0.45)));
        let around = Surroundings::new(&world, &at(0.45), Vec3::ZERO, Vec3::ZERO);
        world.set(p, Block::Planks);
        assert!(!is_same(&around, &world, &at(0.45)));
        world.set(p, Block::Stairs);
        let around = Surroundings::new(&world, &at(0.45), Vec3::ZERO, Vec3::ZERO);
        assert!(!is_same(&around, &world, &at(0.45)), "stairs go by more than that");
    }

    #[test]
    fn what_was_looked_up_once_stops_it_as_the_world_does() {
        for x in [8, AROUND / 2] {
            let (world, p) = clutter(x);
            let (mut stopped, mut stuck) = (0, 0);
            for i in 0..200 {
                let part = |by: i32| (i * by % 17) as f32 / 17.0;
                let body = animal(Point::from(p.as_vec3()) + Vec3::new(part(3), part(5), part(7)));
                let around = Surroundings::new(&world, &body, Vec3::splat(-0.2), Vec3::splat(0.2));
                let touches = !body.touched(&world).is_empty();
                assert_eq!(around.touches(&body), Some(touches), "{:?}", body.pos);
                stuck += i32::from(touches);
                // The last is further than was looked at.
                for (axis, distance) in (0..3).flat_map(|axis| [-0.2, 0.0, 0.1, 1.5].map(|d| (axis, d))) {
                    let free = body.free_distance(&world, axis, distance);
                    assert_eq!(around.free_distance(&world, &body, axis, distance), free, "{axis} {distance}");
                    stopped += i32::from(free != distance);
                }
            }
            assert!(stopped > 0 && (1..200).contains(&stuck), "{stopped} {stuck}");
        }
    }

    #[test]
    fn it_notices_snow_water_and_webs_around_it() {
        let mut world = made::world(1, 1);
        let p = world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 20;
        let mut with = |block, layers| {
            world.set(p, block);
            world.bury(p, layers);
            let body = animal(Point::from(p.as_vec3() + 0.5));
            let around = Surroundings::new(&world, &body, Vec3::ZERO, Vec3::ZERO);
            (around.has_loose_snow, around.has_water, around.has_web)
        };
        assert_eq!(with(Block::Air, 0), (false, false, false));
        assert_eq!(with(Block::Snow3, 0), (true, false, false));
        assert_eq!(with(Block::PackedSnow, 0), (false, false, false), "it's as solid as the ground");
        assert_eq!(with(Block::Shrub, 0), (false, false, false));
        assert_eq!(with(Block::Shrub, 3), (true, false, false));
        assert_eq!(with(Block::Water, 0), (false, true, false));
        assert_eq!(with(Block::Web, 0), (false, false, true));
    }

    #[test]
    fn it_is_in_both_cells_across_the_seam() {
        for x in [0.1, AROUND as f32 / 2.0 + 0.1] {
            let body = Body {
                pos: Vec3::new(x, 60.0, 5.5).into(),
                width: 0.8,
                height: 1.5,
                in_snow: InSnow::Solid,
                fits_flaps: false,
            };
            let (lo, hi) = body.cells();
            assert_eq!(hi - lo, IVec3::new(1, 1, 0), "at {x}");
            assert!((lo.x..=hi.x).all(|x| body.overlaps(IVec3::new(x, 60, 5))) && !body.overlaps(hi + IVec3::X));
        }
    }
}
