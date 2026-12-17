//! How warm water is. Every column of it has a temperature at its top, and one below that, and ice that's some thickness.
//! Water is the heaviest at 4 degrees. While its top gets heavier than what's below, as when it cools in autumn, all of it
//! mixes, so deep water freezes last. Once it's colder than that, what's cold stays on top and freezes, and it's still 4
//! degrees below. In summer, it's what's warm that stays on top. The thicker ice is, and the more snow lies on it, the
//! slower it gets thicker. What blocks that makes of it is up to `ice.rs`.

use super::Heat;
use super::passing::{
    AIR_RESISTANCE, ICE_CONDUCTIVITY, SIDES, SNOW_RESISTANCE, TOUCHING, WATER_MASS, lets_air_by, passes, under_snow,
};
use crate::chunk::{ChunkPos, SIZE, nth_column};
use crate::generate::WATER_LEVEL;
use crate::ice::CARRIES;
use crate::places::Places;
use crate::rivers::Tier;
use crate::snow::{MAX_COVER, Past, rate};
use crate::torus::off;
use crate::{Block, Sim, Weather, World, sun};
use glam::{IVec2, IVec3, Vec3};

/// Only this many blocks of water mix.
pub const DEEPEST: i32 = 8;
/// The ground under water holds heat like this many more.
const BED: f32 = 2.0;
/// The heat it takes to melt a block of ice, which really is as much as it takes to warm it by 80 degrees.
pub(crate) const MELTING: f32 = 80.0 * WATER_MASS;
/// How much faster heat from over it gets at ice that's melting in the open, be it from the air or the sun: puddles soak it up.
/// Besides, a year only has 24 days, so it'd still be there in autumn otherwise.
const THAW: f32 = 10.0;
/// How many blocks above or below a spring water may be that doesn't freeze because of that.
const BY_SPRING: i32 = 4;
/// The temperature at which water is the heaviest.
pub(crate) const HEAVIEST: f32 = 4.0;
/// The heat that passes between the top of water and what's below per degree of difference, if what's on top is lighter:
/// wind stirs it, unless there's ice.
const STIRRED: f32 = 1.0;
const UNDER_ICE: f32 = 0.05;
/// How warm the top of water is that doesn't freeze anywhere.
pub(crate) const UNFROZEN: f32 = 0.5;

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
    /// How much warmer than that all of it is, because it came from a hot spring. The flow carries that along, and what it
    /// loses to the air is up to that too: see `crate::water`.
    pub warm: f32,
}

/// How much is kept in by what's between the air and ice that's melting in the open, with layers of snow on it.
fn thawing(snow: f32) -> f32 {
    AIR_RESISTANCE / THAW + SNOW_RESISTANCE * snow
}

/// The heat that a block of warm water loses per second and degree, under the air or under ice.
pub(crate) fn loses(iced: bool) -> f32 {
    if iced { STIRRED } else { passes(AIR_RESISTANCE, 0.0) }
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
                if over > 0.0 { (thawing(snow), 0.0) } else { (under_snow(snow), self.ice / ICE_CONDUCTIVITY) };
            self.ice -= over * passes(face, ice) * seconds / MELTING;
        } else {
            self.top += (over - self.top) * passes(AIR_RESISTANCE, 0.0) * seconds / WATER_MASS;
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
    /// It was always this warm there, with no weather.
    fn steady(temperature: f32, past: &Past) -> Self {
        Self { steps: vec![(temperature, 0.0, 0.0); past.weather.len()], seconds: past.step, keep: 1.0 }
    }

    /// All the heat that went into something, by how much the air and the sun's heat there pass to it per second.
    pub(crate) fn heat(&self, into: impl Fn(f32, f32) -> f32) -> f32 {
        self.steps.iter().map(|&(air, sun, _)| into(air, sun) * self.seconds).sum()
    }

    /// What becomes of water this many blocks deep, and of the layers of snow on it, if it's this open to the sun, 0 to 1.
    pub fn over(&self, mut water: Water, depth: i32, mut snow: f32, open: f32) -> (Water, f32) {
        for &(air, sun, fell) in &self.steps {
            water.pass(air, sun * open, depth, snow, self.seconds);
            snow = if water.ice >= CARRIES { (snow * self.keep + fell).clamp(0.0, MAX_COVER) } else { 0.0 };
        }
        (water, snow)
    }
}

impl World {
    /// Whether a place is in a cave, or the like: there's land over it.
    fn is_underground(&self, p: IVec3) -> bool {
        self.ground(p.x, p.z).is_some_and(|ground| ground > p.y)
    }

    /// The column of water at a place. Where it isn't known, it's as water is at first.
    pub(crate) fn water_in(&self, p: IVec3) -> Water {
        let waters = self.waters.get(&ChunkPos::of_block(p.x, p.z));
        waters.and_then(|w| w.get(nth_column(p.x, p.z))).copied().unwrap_or_default()
    }

    /// How much warmer water is than other water there, because it came from a hot spring.
    pub(super) fn warm_at(&self, p: IVec3) -> f32 {
        self.flow.warm(p).unwrap_or_else(|| self.water_in(p).warm)
    }

    /// The same, also where nothing is known of it yet.
    pub(super) fn usually_warm(&self, p: IVec3) -> f32 {
        self.flow.warm(p).unwrap_or_else(|| self.warm_beyond(IVec2::new(p.x, p.z)))
    }

    /// The column of water at a place, to change it, if it's known.
    pub(crate) fn water_at(&mut self, p: IVec3) -> Option<&mut Water> {
        self.waters.get_mut(&ChunkPos::of_block(p.x, p.z))?.get_mut(nth_column(p.x, p.z))
    }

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
        self.at(p).filter(|b| b.is_wet())?;
        self.at(p + IVec3::Y).filter(|&b| lets_air_by(b) || b.is_snow())?;
        let below = (1..DEEPEST).take_while(|&y| self.at(p - IVec3::Y * y).is_some_and(Block::is_wet));
        Some(1 + below.count() as i32)
    }

    /// Water in a chunk freezes or thaws, by the air outdoors or in a room over it, the sun, and the flames in sight of it.
    pub(super) fn change_ice(&mut self, pos: ChunkPos, weather: &Weather, heat: &Heat, seconds: f32) {
        let here = weather.at(self.over_water(pos));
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
    pub(super) fn catch_up_ice(&mut self, pos: ChunkPos, past: &Past, from: Option<f64>) {
        let over = self.over_water(pos);
        // In a cave, it's as warm as deep in the ground, whatever the weather does.
        let height = self.ground_height(pos);
        let deep = || PastAir::steady(past.ground(height, false).deep(), past);
        let in_caves = std::cell::LazyCell::new(deep);
        if let Some(from) = from.filter(|_| self.waters.contains_key(&pos)) {
            let air = Past::since(self.seed(), from, self.time).over_water(over);
            self.change_water(pos, |world, p, depth, water, snow| {
                if world.is_underground(p) {
                    return in_caves.over(water, depth, 0.0, 0.0).0;
                }
                air.over(water, depth, snow, world.open_to_sun(p)).0
            });
        } else {
            let air = past.over_water(over);
            let by_depth: Vec<_> = (1..=DEEPEST).map(|depth| air.over(Water::default(), depth, 0.0, 1.0).0).collect();
            self.change_water(pos, |world, p, depth, Water { warm, .. }, _| match warm {
                _ if world.is_underground(p) => in_caves.over(Water { warm, ..Water::default() }, depth, 0.0, 0.0).0,
                0.0 => by_depth[depth as usize - 1],
                _ => air.over(Water { warm, ..Water::default() }, depth, 0.0, 1.0).0,
            });
        }
    }

    /// How many layers of snow fell on each block of ice in a chunk since it was there.
    pub(crate) fn snow_on_ice(&self, pos: ChunkPos, past: &Past) -> Places<IVec3, f32> {
        let is_open_ice = |p: &IVec3| self.at(*p).is_some_and(Block::is_ice) && !self.is_underground(*p);
        let ice: Vec<_> = self.surface(pos).filter(is_open_ice).collect();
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
            let warm = self.flow.warm(p).or(usual.get(nth_column(p.x, p.z)).copied());
            let Some(depth) = self.open_water(p) else {
                // Roofed over, it stays as it is. Where there's no water yet, any that comes in is as warm as the rest.
                if let Some(water) = waters.get_mut(nth_column(p.x, p.z)) {
                    water.warm = warm.unwrap_or(water.warm);
                    if !self.at(p).is_some_and(Block::is_wet) {
                        *water = Water { ice: 0.0, warm: 0.0, ..becomes(self, p, 1, *water, 0.0) };
                    }
                }
                continue;
            };
            any = true;
            waters.resize((SIZE * SIZE) as usize, Water::default());
            let water = &mut waters[nth_column(p.x, p.z)];
            water.warm = warm.unwrap_or(water.warm);
            *water = becomes(self, p, depth, *water, self.snow_on(p) as f32);
            // What has just come out of the ground doesn't freeze.
            let from_spring = |(s, block): &(IVec3, Block)| {
                let away = off(*s, p).with_y(0).as_vec3().length();
                let tier = Tier::of_block(*block);
                tier.is_some_and(|t| away < t.pool() + 2.0)
                    && (s.y - p.y).abs() < BY_SPRING
                    && self.at(*s) == Some(*block)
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
}

impl Sim {
    /// The heat that goes into ice of 0 degrees from what's around it, per second. `then` is how warm the air outdoors
    /// was, and the sun's heat that got there, if it isn't about now.
    pub(crate) fn heat_into_ice(&self, p: IVec3, then: Option<(f32, f32)>) -> f32 {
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
                over * passes(inside, if thaws { thawing(snow) } else { under_snow(snow) })
            } else {
                now() * passes(inside, TOUCHING)
            }
        };
        SIDES.iter().map(from).sum()
    }

    /// Rooms warm the water in them.
    pub(super) fn warm_water(&mut self) {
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
    use crate::ice::frozen;

    /// Staying there as it freezes goes through the same stages, in order, as coming back later does.
    #[test]
    fn it_freezes_in_stages_whether_or_not_anyone_is_there() {
        let p = Vec3::new(0.0, WATER_LEVEL as f32, 0.0);
        let come_back = |day: f64| Past::new(1, day * DAY).over_water(p).over(Water::default(), 1, 0.0, 1.0);
        let (mut water, mut snow) = come_back(7.0);
        let mut stages = vec![frozen(water.ice)];
        let days = Past::since(1, 7.0 * DAY, 14.5 * DAY).over_water(p);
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
        assert!(frozen(come_back(7.0 + passed / DAY + 1.0).0.ice).is_ice());
    }
}
