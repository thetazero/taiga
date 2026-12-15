//! Ice: how water freezes over, and thaws. Every column of water has a temperature at its top, and one below that, and
//! ice that's some thickness. Water is the heaviest at 4 degrees. While its top gets heavier than what's below, as when
//! it cools in autumn, all of it mixes, so deep water freezes last. Once it's colder than that, what's cold stays on
//! top and freezes, and it's still 4 degrees below. In summer, it's what's warm that stays on top. The thicker ice is,
//! and the more snow lies on it, the slower it gets thicker.
//! Heat also passes sideways between columns, and to and from the ground beside them (`ground/sideways.rs`).
//!
//! Ice isn't saved as blocks: to the rest of the world it's still water, and it's put back by how thick it is.

use crate::body::Body;
use crate::chunk::{ChunkPos, SIZE};
use crate::climate::Local;
use crate::generate::WATER_LEVEL;
use crate::hash::HashMap;
use crate::heat::{AIR_RESISTANCE, Heat, ICE_CONDUCTIVITY, SIDES, SNOW_RESISTANCE, WATER_MASS, lets_air_by};
use crate::noise::noise_over;
use crate::places::Places;
use crate::rivers::Tier;
use crate::snow::{MAX_COVER, Past, rate};
use crate::torus::off;
use crate::water::FLOODS;
use crate::{Block, Player, Point, Sim, Sled, Sound, World, sun};
use glam::{IVec3, Vec3};
use std::sync::Arc;

/// Only this many blocks of water mix.
pub const DEEPEST: i32 = 8;
/// The ground under water holds heat like this many more.
const BED: f32 = 2.0;
/// The heat it takes to melt a block of ice, which really is as much as it takes to warm it by 80 degrees.
const MELTING: f32 = 80.0 * WATER_MASS;
/// How much faster heat from over it gets at ice that's melting in the open, be it from the air or the sun: puddles soak it up.
/// Besides, a year only has 24 days, so it'd still be there in autumn otherwise.
const THAW: f32 = 10.0;
/// The temperature at which water is the heaviest.
pub(crate) const HEAVIEST: f32 = 4.0;
/// The heat that passes between the top of water and what's below per degree of difference, if what's on top is lighter:
/// wind stirs it, unless there's ice.
pub(crate) const STIRRED: f32 = 1.0;
const UNDER_ICE: f32 = 0.05;
/// Seconds between turns of ice that isn't on water to melt, and after how many it's only known what the weather was.
const MELT_EVERY: f64 = 1.0;
const AWAY: f64 = 60.0;
/// What half a block of most things, or of water, keeps in.
pub(crate) const TOUCHING: f32 = 1.0;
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

    /// How many layers of ice it is, 1 to 8, if that isn't on water.
    pub fn ice_layers(self) -> Option<u8> {
        let (first, last) = (Block::IceLayer1 as u8, Block::IceBlock as u8);
        (first..=last).contains(&(self as u8)).then(|| self as u8 - first + 1)
    }

    /// The block that's this many layers of ice: none is air.
    pub fn of_ice(layers: u8) -> Self {
        if layers == 0 { Block::Air } else { Self::ALL[(Block::IceLayer1 as u8 + layers.min(8) - 1) as usize] }
    }

    /// Less than a full block of it.
    pub fn is_low_ice(self) -> bool {
        self.ice_layers().is_some_and(|layers| layers < 8)
    }

    /// Ice that carries what's on it, on water or not.
    pub fn is_any_ice(self) -> bool {
        self.is_ice() || self.ice_layers().is_some()
    }

    /// Ice on water that carries what's on it.
    pub fn is_ice(self) -> bool {
        matches!(self, Block::Ice | Block::ThickIce)
    }
}

/// Heat it takes to warm all but the top of water this many blocks deep by a degree, with the ground under it.
pub(crate) fn mass_below(depth: i32) -> f32 {
    WATER_MASS * ((depth.min(DEEPEST) - 1) as f32 + BED)
}

/// A column of water.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Water {
    /// How warm its topmost block is, and the rest with the ground under it.
    pub top: f32,
    pub bottom: f32,
    /// How thick the ice on it is, in blocks.
    pub ice: f32,
    /// How much warmer than that all of it is, because it came from a hot spring. `water.rs` carries that along, and what
    /// it loses to the air is up to that too.
    pub warm: f32,
}

impl Default for Water {
    fn default() -> Self {
        Self { top: HEAVIEST, bottom: HEAVIEST, ice: 0.0, warm: 0.0 }
    }
}

impl Water {
    /// Let heat through between the air and water this many blocks deep, with layers of snow on it. `sun` is the heat that
    /// shines on it, per second.
    pub(crate) fn pass(&mut self, air: f32, sun: f32, depth: i32, snow: f32, seconds: f32) {
        let takes = match () {
            _ if self.ice == 0.0 => 1.0,
            _ if snow > 0.0 => sun::SNOW_TAKES,
            _ => sun::ICE_TAKES,
        };
        let over = air + sun::feels_like(sun * takes);
        // It's only thicker than a block if the player made it that.
        let most = self.ice.max(1.0);
        if self.ice > 0.0 {
            // It freezes on the underside, but melts on top.
            let (face, ice) =
                if over > 0.0 { (AIR_RESISTANCE / THAW, 0.0) } else { (AIR_RESISTANCE, self.ice / ICE_CONDUCTIVITY) };
            self.ice -= over / (face + SNOW_RESISTANCE * snow + ice) * seconds / MELTING;
        } else {
            self.top += (over - self.top) / AIR_RESISTANCE * seconds / WATER_MASS;
        }
        self.mix(depth, seconds);
        // Heat that the top has under ice melts that, and what it lacks freezes it.
        if self.ice > 0.0 || self.top < 0.0 {
            self.ice -= self.top * WATER_MASS / MELTING;
            self.top = 0.0;
        }
        // Warm water that comes by melts it from below.
        self.ice -= self.warm * STIRRED * seconds / MELTING;
        self.ice = self.ice.clamp(0.0, most);
    }

    /// Take in heat from above, or lose it if that's less than 0.
    pub(crate) fn soak(&mut self, heat: f32) {
        if self.ice > 0.0 {
            self.ice = (self.ice - heat / MELTING).clamp(0.0, self.ice.max(1.0));
        } else {
            self.top += heat / WATER_MASS;
        }
    }

    fn mix(&mut self, depth: i32, seconds: f32) {
        let below = mass_below(depth);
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
    /// The temperature in each step, the sun's heat, and how many layers of snow fell, or melted if it's negative.
    steps: Vec<(f32, f32, f32)>,
    seconds: f32,
    keep: f32,
}

impl Past {
    /// Over the water in a column.
    pub fn over_water(&self, p: Vec3) -> PastAir {
        let locals = self.weather.iter().map(|w| w.at(p));
        let steps = locals.map(|l| (l.temperature, l.sun, rate(&l) * self.step)).collect();
        PastAir { steps, seconds: self.step, keep: self.keep() }
    }
}

impl PastAir {
    /// What becomes of water this many blocks deep, and of the layers of snow on it, if it's this open to the sun, 0 to 1.
    pub fn over(&self, mut water: Water, depth: i32, mut snow: f32, open: f32) -> (Water, f32) {
        for &(air, sun, fell) in &self.steps {
            water.pass(air, sun * open, depth, snow, self.seconds);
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
    pub(crate) fn open_water(&self, p: IVec3) -> Option<i32> {
        self.at(p).filter(|b| b.is_water() || b.is_ice())?;
        // Beavers keep the water in their lodge open.
        if (2..=3).any(|y| self.at(p + IVec3::Y * y) == Some(Block::Lodge)) {
            return None;
        }
        self.at(p + IVec3::Y).filter(|&b| lets_air_by(b) || b.is_snow())?;
        let below = (1..DEEPEST).take_while(|&y| self.at(p - IVec3::Y * y).is_some_and(Block::is_wet));
        Some(1 + below.count() as i32)
    }

    /// How thick the ice is in one place, on this water.
    fn ice_at(&self, p: IVec3, water: Water) -> f32 {
        let patch = noise_over(self.seed() ^ 0x1CED, p.x as f32, p.z as f32, 9.0);
        // Some freezes a bit before the rest, so that chunks' edges don't show.
        let first =
            (water.ice.min(1.0) - (water.top + water.warm) * EARLY / UNFROZEN) * (1.0 + PATCHY * patch) + EARLY * patch;
        first.min(1.0) + (water.ice - 1.0).max(0.0)
    }

    /// Put the ice there is on this water, by its topmost block.
    fn show_ice(&mut self, p: IVec3, water: Water) {
        let thick = self.ice_at(p, water);
        let block = frozen(thick);
        let top = if block.is_frozen() { self.freezes_at(p) } else { p };
        self.freeze(top, block);
        // Below that, if it's thicker than a block, or was.
        for y in 1..DEEPEST {
            let p = top - IVec3::Y * y;
            let block = frozen(thick - y as f32);
            let Some(before) = self.at(p).filter(|b| b.is_wet()) else { break };
            if !block.is_frozen() && !before.is_frozen() {
                break;
            }
            self.freeze(p, block);
        }
    }

    /// Water in a chunk freezes or thaws, by the air outdoors or in a room over it, the sun, and the flames in sight of it.
    pub(crate) fn change_ice(&mut self, pos: ChunkPos, here: &Local, heat: &Heat, seconds: f32) {
        self.change_water(pos, |world, p, depth, mut water, snow| {
            let above = p + IVec3::Y;
            let room = world.air_over_water.get(&above).copied();
            let air = room.or_else(|| world.air_underground(above)).unwrap_or(here.temperature);
            let sun = if here.sun > 0.0 { here.sun * world.open_to_sun(p) } else { 0.0 };
            water.pass(air, sun, depth, snow, seconds);
            water.soak(heat.caught(p) * seconds);
            water
        });
    }

    /// The water in a chunk gets as frozen as it should be: since some time, or in all of the past if it isn't known.
    pub(crate) fn catch_up_ice(&mut self, pos: ChunkPos, past: &Past, from: Option<f64>) {
        let over = self.over_water(pos);
        if let Some(from) = from.filter(|_| self.waters.contains_key(&pos)) {
            let air = Past::since(self.seed(), from, self.time).over_water(over);
            self.change_water(pos, |world, p, depth, water, snow| air.over(water, depth, snow, world.open_to_sun(p)).0);
        } else {
            let air = past.over_water(over);
            let by_depth: Vec<_> = (1..=DEEPEST).map(|depth| air.over(Water::default(), depth, 0.0, 1.0).0).collect();
            self.change_water(pos, |_, _, depth, Water { warm, .. }, _| match warm {
                0.0 => by_depth[depth as usize - 1],
                _ => air.over(Water { warm, ..Water::default() }, depth, 0.0, 1.0).0,
            });
        }
    }

    /// How many layers of snow fell on each block of ice in a chunk since it was there.
    pub(crate) fn snow_on_ice(&self, pos: ChunkPos, past: &Past) -> Places<IVec3, f32> {
        let ice: Vec<_> = self.surface(pos).filter(|&p| self.at(p).is_some_and(Block::is_ice)).collect();
        if ice.is_empty() {
            return Places::default();
        }
        let air = past.over_water(self.over_water(pos));
        let by_depth: Vec<_> = (1..=DEEPEST).map(|depth| air.over(Water::default(), depth, 0.0, 1.0).1).collect();
        let snow = |p: IVec3| {
            let (depth, warm) = (self.open_water(p).unwrap_or(1), self.water_in(p).warm);
            let of_warm = || air.over(Water { warm, ..Water::default() }, depth, 0.0, 1.0).1;
            if warm == 0.0 { by_depth[depth as usize - 1] } else { of_warm() }
        };
        ice.into_iter().map(|p| (p, snow(p))).collect()
    }

    fn change_water(&mut self, pos: ChunkPos, becomes: impl Fn(&World, IVec3, i32, Water, f32) -> Water) {
        let mut waters = self.waters.remove(&pos).unwrap_or_default();
        // Where nothing is known of it, it's as warm as it usually is there.
        let usual = if waters.is_empty() { self.land.warm_in((pos.x * SIZE, pos.z * SIZE), SIZE) } else { Vec::new() };
        let mut any = false;
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
        let springs: Vec<_> = around.flat_map(|pos| self.land.springs(pos)).collect();
        for p in self.surface(pos) {
            let warm = self.flow.warm(p).or(usual.get(index(p.x, p.z)).copied());
            let Some(depth) = self.open_water(p) else {
                // Roofed over, it stays as it is. Where there's no water yet, any that comes in is as warm as the rest.
                if let Some(water) = waters.get_mut(index(p.x, p.z)) {
                    water.warm = warm.unwrap_or(water.warm);
                    if !self.at(p).is_some_and(|b| b.is_water() || b.is_ice()) {
                        *water = Water { ice: 0.0, warm: 0.0, ..becomes(self, p, 1, *water, 0.0) };
                    }
                }
                continue;
            };
            any = true;
            waters.resize((SIZE * SIZE) as usize, Water::default());
            let water = &mut waters[index(p.x, p.z)];
            water.warm = warm.unwrap_or(water.warm);
            *water = becomes(self, p, depth, *water, self.snow_on(p) as f32);
            // What has just come out of the ground doesn't freeze.
            let from_spring = |(s, block): &(IVec3, Block)| {
                let away = off(*s, p).with_y(0).as_vec3().length();
                let tier = Tier::ALL.into_iter().find(|t| t.block() == *block);
                tier.is_some_and(|t| away < t.pool() + 2.0) && self.at(*s) == Some(*block)
            };
            if springs.iter().any(from_spring) {
                *water = Water { top: water.top.max(UNFROZEN), ice: 0.0, ..*water };
            }
            let water = *water;
            self.show_ice(p, water);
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
    pub fn break_ice(&mut self, p: IVec3) {
        if let Some(waters) = self.waters.get_mut(&ChunkPos::of_block(p.x, p.z)).filter(|w| !w.is_empty()) {
            let water = &mut waters[index(p.x, p.z)];
            *water = Water { top: 0.0, ice: 0.0, ..*water };
        }
        self.set(p, Block::Water);
        self.flow.frozen.push(p);
        self.freeze(p, Block::Water);
        let mut below = p - IVec3::Y;
        while self.at(below).is_some_and(Block::is_frozen) {
            self.freeze(below, Block::Water);
            below.y -= 1;
        }
    }

    fn water_at(&mut self, p: IVec3) -> Option<&mut Water> {
        self.waters.get_mut(&ChunkPos::of_block(p.x, p.z))?.get_mut(index(p.x, p.z))
    }

    /// Take a block of ice off water, or what there is of one. If there's more, that floats up. Returns how many layers
    /// it is.
    pub fn mine_ice(&mut self, p: IVec3) -> u8 {
        let Some(&mut water) = self.water_at(p) else {
            self.break_ice(p);
            return 8;
        };
        // Not by how patchy it looks, or else putting it back and mining it again would make more.
        let layers = (water.ice * 8.0).round().clamp(1.0, 8.0) as u8;
        if water.ice <= 1.0 {
            self.break_ice(p);
            return layers;
        }
        let water = Water { ice: water.ice - 1.0, ..water };
        *self.water_at(p).expect("it was just there") = water;
        self.show_ice(p.with_y(self.water_top(p.x, p.z)), water);
        layers
    }

    /// Where ice that's put in water floats up to, and whether it's part of the ice on that then. Otherwise it's stopped
    /// by something.
    pub(crate) fn floats_to(&self, p: IVec3) -> (IVec3, bool) {
        let above = |p: &IVec3| Some(*p + IVec3::Y).filter(|&p| self.at(p).is_some_and(Block::is_wet));
        let column: Vec<_> = std::iter::successors(Some(p), above).collect();
        let top = column[column.len() - 1];
        if self.open_water(top).is_some() {
            return (top, true);
        }
        (column.into_iter().rev().find(|&p| !self.at(p).is_some_and(Block::is_ice)).unwrap_or(p), false)
    }

    /// Let ice float up in water.
    pub fn float_ice(&mut self, p: IVec3, layers: u8) {
        let (to, joins) = self.floats_to(p);
        if !joins {
            return self.set(to, Block::of_ice(layers));
        }
        let pos = ChunkPos::of_block(to.x, to.z);
        self.keep_changes(pos);
        self.waters.or_default(pos).resize((SIZE * SIZE) as usize, Water::default());
        let Some(water) = self.water_at(to) else { return };
        *water = Water { top: 0.0, ice: water.ice + f32::from(layers) / 8.0, ..*water };
        let water = *water;
        self.show_ice(to, water);
    }
}

/// What ice this thick is.
fn frozen(thick: f32) -> Block {
    match thick {
        t if t >= THICK => Block::ThickIce,
        t if t >= CARRIES => Block::Ice,
        t if t >= THIN => Block::ThinIce,
        _ => Block::Water,
    }
}

/// Ice that isn't on water.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Melting {
    /// The heat that has gone into it since its last layer melted.
    pub heat: f32,
    /// Until when that's known.
    pub until: f64,
}

/// Where the surface of water would be under a body.
fn surface_under(world: &World, body: &Body) -> Vec<IVec3> {
    let (lo, hi) = body.cells();
    let columns = (lo.x..=hi.x).flat_map(|x| (lo.z..=hi.z).map(move |z| (x, z)));
    columns.map(|(x, z)| IVec3::new(x, world.water_top(x, z), z)).collect()
}

impl Sim {
    /// Players fall through thin ice, and none forms around them. Nor is any left where sleds move through it.
    pub(crate) fn fall_through_ice(&mut self) {
        let moves = |s: &&Sled| s.falling > 1.0 || (s.pos - s.previous_pos).with_y(0.0) != Vec3::ZERO;
        let sleds = self.sleds.iter().filter(moves).map(Sled::body);
        let players = self.those_up().map(|p| p.player).filter(|p| !p.seated && !p.aboard);
        let bodies: Vec<_> = sleds.chain(players.map(Player::body)).collect();
        for body in bodies {
            let (lo, hi) = body.cells();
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

    /// Ice that isn't thick creaks and then breaks under what players carry, and under sleds. Call it after they
    /// moved.
    pub(crate) fn strain_ice(&mut self) {
        let sleds = self.sleds.iter().filter(|s| s.on_ground).map(|s| (s.body(), s.previous_pos, s.load()));
        let players = self.those_up().map(|p| p.player).filter(|p| p.on_ground && !p.aboard);
        let resting: Vec<_> = sleds.chain(players.map(|p| (p.body(), p.previous_pos, p.load))).collect();
        for (body, previous_pos, load) in resting {
            self.strain_under(&body, previous_pos, load);
        }
    }

    fn strain_under(&mut self, body: &Body, previous_pos: Point, load: f32) {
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

    /// Ice that isn't on water melts when it's warm, and floats up once it's in water. It has no heat of its own to lose
    /// before that: `heat.rs` keeps it from getting warmer than 0 degrees.
    pub(crate) fn melt_ice(&mut self) {
        let due = |(p, ice): (&IVec3, &Melting)| {
            (self.time - ice.until >= MELT_EVERY && self.world.at(*p).is_some()).then_some((*p, *ice))
        };
        let all: Vec<_> = self.world.melting.iter().filter_map(due).collect();
        // What was left behind at once has missed the same weather.
        let mut pasts: HashMap<u64, Past> = HashMap::default();
        for (p, Melting { mut heat, until }) in all {
            let Some(layers) = self.world.at(p).and_then(Block::ice_layers) else { continue };
            if self.world.at(p + IVec3::Y).is_some_and(Block::is_water) {
                self.world.set(p, Block::Air);
                self.world.float_ice(p + IVec3::Y, layers);
                continue;
            }
            let seconds = self.time - until;
            heat += if seconds < AWAY {
                let cold = self.temperature(p) < -0.05;
                let into = || self.heat_into_ice(p, None) + self.heat.caught(p);
                if cold { 0.0 } else { into().max(0.0) * seconds as f32 }
            } else {
                let seed = self.world.seed();
                let past = pasts.entry(until.to_bits()).or_insert_with(|| Past::since(seed, until, self.time));
                let air = past.over_water(p.as_vec3());
                let open = self.world.open_to_sun(p);
                let into = |s: &(f32, f32, f32)| self.heat_into_ice(p, Some((s.0, s.1 * open)));
                air.steps.iter().map(|s| into(s).max(0.0) * air.seconds).sum()
            };
            let heat = self.melt_layers(p, heat);
            if let Some(ice) = self.world.melting.get_mut(&p) {
                *ice = Melting { heat, until: self.time };
            }
        }
    }

    /// Melt ice by some heat that went into it, from the top of what's stacked there. Returns what's left of that.
    fn melt_layers(&mut self, p: IVec3, mut heat: f32) -> f32 {
        const LAYER: f32 = MELTING / 8.0;
        while let Some(block) = self.world.at(p).filter(|b| b.ice_layers().is_some()) {
            let is_ice = |p: IVec3| self.world.at(p).is_some_and(|b| b.ice_layers().is_some());
            let (mut top, mut block) = (p, block);
            while is_ice(top + IVec3::Y) {
                top.y += 1;
                block = self.world.at(top).unwrap_or(block);
            }
            let layers = block.ice_layers().unwrap_or(1);
            // Snow would be left floating, and water doesn't get into a part of a cell.
            let snowy = self.world.at(top + IVec3::Y).is_some_and(|b| b.lying_snow().is_some());
            let wet = SIDES.iter().any(|&side| self.world.at(top + side).is_some_and(Block::is_wet));
            let melts = if snowy || wet { layers } else { 1 };
            if heat < LAYER * f32::from(melts) {
                break;
            }
            heat -= LAYER * f32::from(melts);
            if melts == layers {
                self.gather(top, block);
                self.world.drop_snow(top);
            } else {
                self.world.set(top, Block::of_ice(layers - melts));
            }
        }
        heat
    }

    /// The heat that goes into ice of 0 degrees from what's around it, per second. `then` is how warm the air outdoors
    /// was, and the sun's heat that got there, if it isn't about now.
    fn heat_into_ice(&self, p: IVec3, then: Option<(f32, f32)>) -> f32 {
        let outdoors = then.map(|t| t.0);
        let inside = 0.5 / ICE_CONDUCTIVITY;
        let sun_now = || self.weather().at(p.as_vec3()).sun * self.world.open_to_sun(p);
        let from = |side: &IVec3| {
            let q = p + side;
            let Some(block) = self.world.at(q) else { return 0.0 };
            // Rooms may have been any temperature by then.
            let now = || match outdoors {
                Some(_) => self.world.unheated(&self.weather(), q),
                None => self.temperature(q),
            };
            if block.is_any_ice() {
                0.0
            } else if lets_air_by(block) {
                let in_room = outdoors.is_none() && self.heat.room_at(q).is_some();
                let indoors = in_room || self.world.air_underground(q).is_some();
                let air = outdoors.filter(|_| !indoors).unwrap_or_else(now);
                let snow = block.lying_snow().map_or(0.0, |s| f32::from(s.0));
                let sun = if *side == IVec3::Y { then.map_or_else(sun_now, |t| t.1) } else { 0.0 };
                let over = air + sun::feels_like(sun * if snow > 0.0 { sun::SNOW_TAKES } else { sun::ICE_TAKES });
                let thaws = !indoors && over > 0.0 && *side == IVec3::Y && self.world.open_to_sun(p) > 0.0;
                over / (inside + AIR_RESISTANCE / if thaws { THAW } else { 1.0 } + SNOW_RESISTANCE * snow)
            } else {
                now() / (inside + TOUCHING)
            }
        };
        SIDES.iter().map(from).sum()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;

    /// Staying there as it freezes goes through the same stages, in order, as coming back later does.
    #[test]
    fn it_freezes_in_stages_whether_or_not_anyone_is_there() {
        let p = Vec3::new(0.0, WATER_LEVEL as f32, 0.0);
        let come_back = |day: f64| Past::new(1, day * DAY).over_water(p).over(Water::default(), 1, 0.0, 1.0);
        let (mut water, mut snow) = come_back(8.5);
        let mut stages = vec![frozen(water.ice)];
        let days = Past::since(1, 8.5 * DAY, 14.5 * DAY).over_water(p);
        let mut passed = 0.0;
        for step in &days.steps {
            (water, snow) = PastAir { steps: vec![*step], ..days }.over(water, 1, snow, 1.0);
            passed += f64::from(days.seconds);
            if stages.last() != Some(&frozen(water.ice)) {
                stages.push(frozen(water.ice));
            }
            if water.ice >= CARRIES {
                break;
            }
        }
        assert_eq!(stages, [Block::Water, Block::ThinIce, Block::Ice]);
        assert!(frozen(come_back(8.5 + passed / DAY + 1.0).0.ice).is_ice());
    }
}
