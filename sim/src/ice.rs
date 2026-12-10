//! Ice: how water freezes over, and thaws. Every column of water has a temperature at its top, and one below that, and
//! ice that's some thickness. Water is the heaviest at 4 degrees. While its top gets heavier than what's below, as when
//! it cools in autumn, all of it mixes, so deep water freezes last. Once it's colder than that, what's cold stays on
//! top and freezes, and it's still 4 degrees below. In summer, it's what's warm that stays on top. The thicker ice is,
//! and the more snow lies on it, the slower it gets thicker.
//!
//! Ice isn't saved as blocks: to the rest of the world it's still water, and it's put back by how thick it is.

use crate::body::Body;
use crate::chunk::{ChunkPos, SIZE};
use crate::generate::WATER_LEVEL;
use crate::hash::HashMap;
use crate::heat::{AIR_RESISTANCE, ICE_CONDUCTIVITY, SNOW_RESISTANCE, WATER_MASS, lets_air_by};
use crate::noise::noise;
use crate::rivers::Tier;
use crate::snow::{MAX_COVER, Past, rate};
use crate::water::FLOODS;
use crate::{Block, Player, Sim, Sled, Sound, World};
use glam::{IVec3, Vec3};
use std::sync::Arc;

/// Only this many blocks of water mix.
pub const DEEPEST: i32 = 8;
/// The ground under water holds heat like this many more.
const BED: f32 = 2.0;
/// How much faster air warms open water than it cools it: there's sun when it's warm.
const SUN: f32 = 4.0;
/// The heat it takes to melt a block of ice, which really is as much as it takes to warm it by 80 degrees.
const MELTING: f32 = 80.0 * WATER_MASS;
/// How much faster air gets at ice that's melting: there's sun when it's warm, and puddles soak it up.
const THAW: f32 = 20.0;
/// The temperature at which water is the heaviest.
const HEAVIEST: f32 = 4.0;
/// The heat that passes between the top of water and what's below per degree of difference, if what's on top is lighter:
/// wind stirs it, unless there's ice.
const STIRRED: f32 = 1.0;
const UNDER_ICE: f32 = 0.05;
/// How thick ice has to be to be seen, to carry something, and to be white, in blocks.
const THIN: f32 = 0.02;
pub const CARRIES: f32 = 0.25;
const THICK: f32 = 0.7;
/// By how much of that it differs from place to place.
const PATCHY: f32 = 0.35;
/// And by how many blocks besides.
const EARLY: f32 = 0.06;
/// How warm the top of water is that doesn't freeze anywhere.
const UNFROZEN: f32 = 0.5;
/// How much thicker it has to be for each weight that the player carries, or that's on a sled. White ice carries
/// anything.
const CARRIES_LOAD: f32 = 0.004;
/// How much thicker than it has to be it creaks, in blocks.
const CREAKS: f32 = 0.08;

impl Block {
    /// Water, even if there's ice on it that's too thin to carry anything.
    pub fn is_water(self) -> bool {
        matches!(self, Block::Water | Block::ThinIce)
    }

    /// Ice that carries what's on it.
    pub fn is_ice(self) -> bool {
        matches!(self, Block::Ice | Block::ThickIce)
    }
}

/// A column of water.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Water {
    /// How warm its topmost block is, and the rest with the ground under it.
    pub top: f32,
    pub bottom: f32,
    /// How thick the ice on it is, in blocks.
    pub ice: f32,
}

impl Default for Water {
    fn default() -> Self {
        Self { top: HEAVIEST, bottom: HEAVIEST, ice: 0.0 }
    }
}

impl Water {
    /// Let heat through between the air and water this many blocks deep, with layers of snow on it.
    fn pass(&mut self, air: f32, depth: i32, snow: f32, seconds: f32) {
        if self.ice > 0.0 {
            // It freezes on the underside, but melts on top.
            let (face, ice) =
                if air > 0.0 { (AIR_RESISTANCE / THAW, 0.0) } else { (AIR_RESISTANCE, self.ice / ICE_CONDUCTIVITY) };
            self.ice -= air / (face + SNOW_RESISTANCE * snow + ice) * seconds / MELTING;
        } else {
            let sun = if air > self.top { SUN } else { 1.0 };
            self.top += (air - self.top) * sun / AIR_RESISTANCE * seconds / WATER_MASS;
        }
        self.mix(depth, seconds);
        // Heat that the top has under ice melts that, and what it lacks freezes it.
        if self.ice > 0.0 || self.top < 0.0 {
            self.ice -= self.top * WATER_MASS / MELTING;
            self.top = 0.0;
        }
        self.ice = self.ice.clamp(0.0, 1.0);
    }

    fn mix(&mut self, depth: i32, seconds: f32) {
        let below = WATER_MASS * ((depth.min(DEEPEST) - 1) as f32 + BED);
        let all = WATER_MASS + below;
        let mixed = (self.top * WATER_MASS + self.bottom * below) / all;
        let sinks = (self.top - HEAVIEST).abs() < (self.bottom - HEAVIEST).abs();
        let rate = if self.ice > 0.0 { UNDER_ICE } else { STIRRED };
        let apart = if sinks { 0.0 } else { (-rate * seconds * all / (WATER_MASS * below)).exp() };
        self.top = mixed + (self.top - mixed) * apart;
        self.bottom = mixed + (self.bottom - mixed) * apart;
    }
}

/// The weather over water since some time.
pub struct PastAir {
    /// The temperature in each step, and how many layers of snow fell, or melted if it's negative.
    steps: Vec<(f32, f32)>,
    seconds: f32,
    keep: f32,
}

impl Past {
    /// Over the water in a column.
    pub fn over_water(&self, p: Vec3) -> PastAir {
        let locals = self.weather.iter().map(|w| w.at(p));
        let steps = locals.map(|l| (l.temperature, rate(&l) * self.step)).collect();
        PastAir { steps, seconds: self.step, keep: self.keep() }
    }
}

impl PastAir {
    /// What becomes of water this many blocks deep, and of the layers of snow on it.
    pub fn over(&self, mut water: Water, depth: i32, mut snow: f32) -> (Water, f32) {
        for &(air, fell) in &self.steps {
            water.pass(air, depth, snow, self.seconds);
            snow = if water.ice >= CARRIES { (snow * self.keep + fell).clamp(0.0, MAX_COVER) } else { 0.0 };
        }
        (water, snow)
    }
}

fn index(x: i32, z: i32) -> usize {
    (x.rem_euclid(SIZE) * SIZE + z.rem_euclid(SIZE)) as usize
}

impl World {
    /// The top of every column of water there could be in a chunk.
    fn surface(&self, pos: ChunkPos) -> impl Iterator<Item = IVec3> + use<> {
        let chunk = self.chunks.get(&pos).cloned();
        (0..SIZE * SIZE).map(|i| (i / SIZE, i % SIZE)).map(move |(x, z)| {
            let y = chunk.as_ref().map_or(WATER_LEVEL, |c| c.water_top(x, z));
            IVec3::new(pos.x * SIZE + x, y, pos.z * SIZE + z)
        })
    }

    /// Over the water in a chunk.
    fn over_water(&self, pos: ChunkPos) -> Vec3 {
        let y = self.chunks.get(&pos).map_or(WATER_LEVEL, |c| c.highest_level());
        Vec3::new((pos.x * SIZE + SIZE / 2) as f32, y as f32, (pos.z * SIZE + SIZE / 2) as f32)
    }

    /// How deep the water in a column is, frozen or not, if it's open to the air. Snow doesn't matter.
    fn open_water(&self, p: IVec3) -> Option<i32> {
        self.at(p).filter(|b| b.is_water() || b.is_ice())?;
        // Beavers keep the water in their lodge open.
        if (2..=3).any(|y| self.at(p + IVec3::Y * y) == Some(Block::Lodge)) {
            return None;
        }
        self.at(p + IVec3::Y).filter(|&b| lets_air_by(b) || b.is_snow())?;
        let below = (1..DEEPEST).take_while(|&y| self.at(p - IVec3::Y * y) == Some(Block::Water));
        Some(1 + below.count() as i32)
    }

    /// How thick the ice is in one place, on this water.
    fn ice_at(&self, p: IVec3, water: Water) -> f32 {
        let patch = noise(self.seed() ^ 0x1CED, p.x as f32 / 9.0, p.z as f32 / 9.0);
        // Some freezes a bit before the rest, so that chunks' edges don't show.
        (water.ice - water.top * EARLY / UNFROZEN) * (1.0 + PATCHY * patch) + EARLY * patch
    }

    /// What's at the top of this water.
    fn frozen(&self, p: IVec3, water: Water) -> Block {
        match self.ice_at(p, water) {
            t if t >= THICK => Block::ThickIce,
            t if t >= CARRIES => Block::Ice,
            t if t >= THIN => Block::ThinIce,
            _ => Block::Water,
        }
    }

    /// Water in a chunk freezes or thaws, by the air outdoors or in a room over it.
    pub(crate) fn change_ice(&mut self, pos: ChunkPos, air: f32, seconds: f32) {
        self.change_water(pos, |world, p, depth, mut water, snow| {
            let above = p + IVec3::Y;
            water.pass(world.air_over_water.get(&above).copied().unwrap_or(air), depth, snow, seconds);
            water
        });
    }

    /// The water in a chunk gets as frozen as it should be: since some time, or in all of the past if it isn't known.
    pub(crate) fn catch_up_ice(&mut self, pos: ChunkPos, past: &Past, from: Option<f64>) {
        let over = self.over_water(pos);
        if let Some(from) = from.filter(|_| self.waters.contains_key(&pos)) {
            let air = Past::since(self.seed(), from, self.time).over_water(over);
            self.change_water(pos, |_, _, depth, water, snow| air.over(water, depth, snow).0);
        } else {
            let air = past.over_water(over);
            let by_depth: Vec<_> = (1..=DEEPEST).map(|depth| air.over(Water::default(), depth, 0.0).0).collect();
            self.change_water(pos, |_, _, depth, _, _| by_depth[depth as usize - 1]);
        }
    }

    /// How many layers of snow fell on each block of ice in a chunk since it was there.
    pub(crate) fn snow_on_ice(&self, pos: ChunkPos, past: &Past) -> HashMap<IVec3, f32> {
        let ice: Vec<_> = self.surface(pos).filter(|&p| self.at(p).is_some_and(Block::is_ice)).collect();
        if ice.is_empty() {
            return HashMap::default();
        }
        let air = past.over_water(self.over_water(pos));
        let by_depth: Vec<_> = (1..=DEEPEST).map(|depth| air.over(Water::default(), depth, 0.0).1).collect();
        ice.into_iter().map(|p| (p, by_depth[self.open_water(p).unwrap_or(1) as usize - 1])).collect()
    }

    fn change_water(&mut self, pos: ChunkPos, becomes: impl Fn(&World, IVec3, i32, Water, f32) -> Water) {
        let mut waters = self.waters.remove(&pos).unwrap_or_default();
        let mut any = false;
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
        let around: Vec<_> = around.filter_map(|pos| self.land.survey(pos)).collect();
        let springs: Vec<_> = around.iter().flat_map(|s| &s.springs).collect();
        for p in self.surface(pos) {
            let Some(depth) = self.open_water(p) else {
                // Roofed over, it stays as it is. Where there's no water yet, any that comes in is as warm as the rest.
                if let Some(water) = waters.get_mut(index(p.x, p.z))
                    && !self.at(p).is_some_and(|b| b.is_water() || b.is_ice())
                {
                    *water = Water { ice: 0.0, ..becomes(self, p, 1, *water, 0.0) };
                }
                continue;
            };
            any = true;
            waters.resize((SIZE * SIZE) as usize, Water::default());
            let water = &mut waters[index(p.x, p.z)];
            *water = becomes(self, p, depth, *water, self.snow_on(p) as f32);
            // What has just come out of the ground doesn't freeze.
            let from_spring = |(s, block): &&(IVec3, Block)| {
                let away = ((s.x - p.x) as f32).hypot((s.z - p.z) as f32);
                let tier = Tier::ALL.into_iter().find(|t| t.block() == *block);
                tier.is_some_and(|t| away < t.pool() + 2.0) && self.at(*s) == Some(*block)
            };
            if springs.iter().any(from_spring) {
                *water = Water { top: water.top.max(UNFROZEN), ice: 0.0, ..*water };
            }
            let block = self.frozen(p, *water);
            let p = if block.is_frozen() { self.freezes_at(p) } else { p };
            self.freeze(p, block);
        }
        if any || !waters.is_empty() {
            self.waters.insert(pos, waters);
        }
    }

    /// Where the ice on a column of water forms, by the topmost block of that: level with ice beside it, or else in
    /// the block that ends the closest to the surface.
    fn freezes_at(&self, p: IVec3) -> IVec3 {
        let below = p - IVec3::Y;
        if self.at(p) != Some(Block::Water) || self.at(below) != Some(Block::Water) {
            return p;
        }
        let beside = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
        let is_beside = |p: IVec3| beside.iter().any(|&side| self.at(p + side).is_some_and(Block::is_frozen));
        let fill = self.fill(p);
        let sinks = match (is_beside(p), is_beside(below)) {
            (false, true) => fill < FLOODS,
            (true, false) => fill < 1.0 - FLOODS,
            _ => fill < 0.5,
        };
        if sinks { below } else { p }
    }

    /// Put ice on water, or take it away.
    pub(crate) fn freeze(&mut self, p: IVec3, block: Block) {
        let pos = ChunkPos::of_block(p.x, p.z);
        let before = self.at(p);
        let set = |world: &mut Self, p: IVec3, block: Block| {
            if let Some(chunk) = world.chunks.get_mut(&pos) {
                Arc::make_mut(chunk).set(p.x.rem_euclid(SIZE), p.y, p.z.rem_euclid(SIZE), block);
                // It may be at the edge of the chunk, where it hides what's in the next one.
                world.log_change(p, false);
            }
        };
        if before != Some(block) {
            set(self, p, block);
            self.flow.frozen.push(p);
            // What's left of the water over it doesn't show.
            let above = p + IVec3::Y;
            if block.is_frozen() && self.at(above) == Some(Block::Water) {
                set(self, above, Block::Air);
            } else if block == Block::Water && self.has_fill(above) && self.at(above) == Some(Block::Air) {
                set(self, above, Block::Water);
            }
        }
        if !block.is_ice() {
            self.drop_into_water(p);
        }
        // The water that it was ice on has sunk.
        if block == Block::Water && before.is_some() && !self.flow.busy && self.is_over_water(p) {
            self.set_fill(p, None);
            self.set(p, Block::Air);
        }
    }

    /// What lies on water falls in, but for what's been built of snow.
    pub(crate) fn drop_into_water(&mut self, p: IVec3) {
        let above = p + IVec3::Y;
        let mut lying = above;
        while self.snow_at(lying).is_some_and(|snow| snow != (8, true)) {
            if self.at(lying).is_some_and(Block::stands_in_snow) {
                self.bury(lying, 0);
            } else {
                self.set_snow(lying, Block::Air);
            }
            lying.y += 1;
        }
        if self.at(above) == Some(Block::Sticks) {
            self.set_snow(above, Block::Air);
        }
    }

    /// Make a hole in the ice.
    pub(crate) fn break_ice(&mut self, p: IVec3) {
        if let Some(waters) = self.waters.get_mut(&ChunkPos::of_block(p.x, p.z)).filter(|w| !w.is_empty()) {
            let water = &mut waters[index(p.x, p.z)];
            *water = Water { top: 0.0, ice: 0.0, ..*water };
        }
        self.set(p, Block::Water);
        self.flow.frozen.push(p);
        self.freeze(p, Block::Water);
    }
}

/// Where the surface of water would be under a body.
fn surface_under(world: &World, body: &Body) -> Vec<IVec3> {
    let (lo, hi) = (body.min().floor().as_ivec3(), body.max().floor().as_ivec3());
    let columns = (lo.x..=hi.x).flat_map(|x| (lo.z..=hi.z).map(move |z| (x, z)));
    columns.map(|(x, z)| IVec3::new(x, world.water_top(x, z), z)).collect()
}

impl Sim {
    /// The player falls through thin ice, and none forms around them. Nor is any left where sleds move through it.
    pub(crate) fn fall_through_ice(&mut self) {
        let moves = |s: &&Sled| s.falling > 1.0 || (s.pos - s.previous_pos).with_y(0.0) != Vec3::ZERO;
        let sleds = self.sleds.iter().filter(moves).map(Sled::body);
        let bodies: Vec<_> =
            sleds.chain((!self.player.seated && !self.player.aboard).then(|| self.player.body())).collect();
        for body in bodies {
            let (lo, hi) = (body.min().floor().as_ivec3(), body.max().floor().as_ivec3());
            for p in surface_under(&self.world, &body) {
                if (lo.y..=hi.y).contains(&p.y)
                    && let Some(ice) = self.world.at(p).filter(|&b| b == Block::ThinIce || b.is_ice())
                {
                    self.block_noise(Sound::Break, ice, p);
                    self.world.break_ice(p);
                }
            }
        }
    }

    /// Ice that isn't thick creaks and then breaks under what the player carries, and under sleds. Call it after they
    /// moved.
    pub(crate) fn strain_ice(&mut self) {
        let Player { previous_pos, load, on_ground, .. } = self.player;
        let sleds = self.sleds.iter().filter(|s| s.on_ground).map(|s| (s.body(), s.previous_pos, s.load()));
        let player = (on_ground && !self.player.aboard).then(|| (self.player.body(), previous_pos, load));
        let resting: Vec<_> = sleds.chain(player).collect();
        for (body, previous_pos, load) in resting {
            self.strain_under(&body, previous_pos, load);
        }
    }

    fn strain_under(&mut self, body: &Body, previous_pos: Vec3, load: f32) {
        let pos = body.pos;
        if load <= 0.0 {
            return;
        }
        let needed = CARRIES + CARRIES_LOAD * load;
        let under = (pos.y - 0.1).floor() as i32;
        let mut strained = None;
        for p in surface_under(&self.world, body) {
            // Snow may lie on it, but anything else would spread the load.
            let on_it =
                under >= p.y && (p.y + 1..=under).all(|y| self.world.at(p.with_y(y)).is_some_and(Block::is_snow));
            if !on_it || self.world.at(p) != Some(Block::Ice) {
                continue;
            }
            let waters = self.world.waters.get(&ChunkPos::of_block(p.x, p.z));
            let Some(&water) = waters.and_then(|w| w.get(index(p.x, p.z))) else { continue };
            let thick = self.world.ice_at(p, water);
            if thick < needed {
                self.block_noise(Sound::Break, Block::Ice, p);
                self.world.break_ice(p);
            } else if thick < needed + CREAKS {
                strained = Some(p);
            }
        }
        if let Some(p) = strained.filter(|_| pos.floor() != previous_pos.floor()) {
            self.block_noise(Sound::Creak, Block::Ice, p);
        }
    }

    /// Rooms warm the water in them.
    pub(crate) fn warm_water(&mut self) {
        let rooms = self.heat.rooms().iter();
        let over = rooms.flat_map(|r| r.cells.iter().map(|&p| (p, r.temperature)));
        let world = &self.world;
        let over = over.filter(|(p, _)| world.at(p - IVec3::Y).is_some_and(Block::is_wet)).collect();
        self.world.air_over_water = over;
    }
}
