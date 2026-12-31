//! How warm water is. Every column of it has a temperature at its top, and one below that, and ice that's some thickness.
//! Water is the heaviest at 4 degrees. While its top gets heavier than what's below, as when it cools in autumn, all of it
//! mixes, so deep water freezes last. Once it's colder than that, what's cold stays on top and freezes, and it's still 4
//! degrees below. In summer, it's what's warm that stays on top. The thicker ice is, and the more snow lies on it, the
//! slower it gets thicker. What blocks that makes of it is up to `ice.rs`.

use super::Heat;
use crate::chunk::{ChunkPos, SIZE, nth_column};
use crate::generate::WATER_LEVEL;
use crate::ice::CARRIES;
use crate::places::Places;
use crate::rivers::{STANDS, Tier};
use crate::snow::{MAX_COVER, Past, rate};
use crate::torus::off;
use crate::{Block, Sim, Weather, World, sun};
use glam::{IVec3, Vec3};
use taiga_matter::SIDES;
use taiga_matter::passing::{
    AIR_RESISTANCE, ICE_CONDUCTIVITY, SNOW_RESISTANCE, TOUCHING, WATER_MASS, lets_air_by, passes, under_snow,
};

/// Only this many blocks of water mix.
pub const DEEPEST: i32 = 8;
/// The ground under water holds heat like this many more.
const BED: f32 = 2.0;
/// The heat it takes to melt a block of ice, which really is as much as it takes to warm it by 80 degrees.
pub(crate) const MELTING: f32 = 80.0 * WATER_MASS;
/// How much faster heat from over it gets at ice that's melting in the open, be it from the air or the sun: puddles soak it up.
/// Besides, a year only has 24 days, so it'd still be there in autumn otherwise.
const THAW: f32 = 10.0;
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
    /// How much water there is, frozen or not, in blocks, as ice stays where it froze when that sinks: see `crate::water`.
    /// If it's 0, there's as much as it looks like.
    pub holds: f32,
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
        Self { top: HEAVIEST, bottom: HEAVIEST, ice: 0.0, warm: 0.0, holds: 0.0 }
    }
}

impl Water {
    /// Let heat through between the air and water this many blocks deep, with layers of snow on it. `sun` is the heat that
    /// shines on it, per second. The ice gets up to `most` thick.
    pub(crate) fn pass(&mut self, air: f32, sun: f32, depth: i32, most: f32, snow: f32, seconds: f32) {
        let takes = match () {
            _ if self.ice == 0.0 => 1.0,
            _ if snow > 0.0 => sun::SNOW_TAKES,
            _ => sun::ICE_TAKES,
        };
        let over = air + sun::feels_like(sun * takes);
        // It's only thicker if the player made it that.
        let most = self.ice.max(most);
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

/// Layers of snow on the ice on water, after some of what was there settled and this much fell.
pub(crate) fn snow_on_ice(water: &Water, snow: f32, keep: f32, fell: f32) -> f32 {
    if water.ice >= CARRIES { (snow * keep + fell).clamp(0.0, MAX_COVER) } else { 0.0 }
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
    /// All the heat that went into something, by how much the air and the sun's heat there pass to it per second.
    pub(crate) fn heat(&self, into: impl Fn(f32, f32) -> f32) -> f32 {
        self.steps.iter().map(|&(air, sun, _)| into(air, sun) * self.seconds).sum()
    }

    /// What becomes of water this many blocks deep, and of the layers of snow on it, if it's this open to the sun, 0 to 1.
    /// Its ice gets up to `most` thick.
    pub fn over(&self, mut water: Water, depth: i32, most: f32, mut snow: f32, open: f32) -> (Water, f32) {
        for &(air, sun, fell) in &self.steps {
            water.pass(air, sun * open, depth, most, snow, self.seconds);
            snow = snow_on_ice(&water, snow, self.keep, fell);
        }
        (water, snow)
    }

    /// The same for water that has been there all along, open to the sun, by how much warmer it is, how deep, and how thick
    /// its ice gets at most. It's worked out once for what most water is like.
    fn over_all(&self) -> impl Fn(f32, i32, f32) -> (Water, f32) {
        let of = |warm, depth, most| self.over(Water { warm, ..Water::default() }, depth, most, 0.0, 1.0);
        let by_depth: Vec<_> = (1..=DEEPEST).map(|depth| of(0.0, depth, 1.0)).collect();
        let shallow = of(0.0, 1, STANDS);
        move |warm, depth, most| match () {
            _ if (warm, most) == (0.0, 1.0) => by_depth[depth as usize - 1],
            _ if (warm, depth, most) == (0.0, 1, STANDS) => shallow,
            _ => of(warm, depth, most),
        }
    }
}

impl World {
    /// The column of water at a place. Where it isn't known, it's as water is at first.
    pub(crate) fn water_in(&self, p: IVec3) -> Water {
        let waters = self.waters.get(&ChunkPos::of_block(p.x, p.z));
        waters.and_then(|w| w.get(nth_column(p.x, p.z))).copied().unwrap_or_default()
    }

    /// How much warmer water is than other water there, because it came from a hot spring.
    pub(super) fn warm_at(&self, p: IVec3) -> f32 {
        self.flow.warm(p).unwrap_or_else(|| self.water_in(p).warm)
    }

    /// The column of water at a place, to change it, if it's known.
    pub(crate) fn water_at(&mut self, p: IVec3) -> Option<&mut Water> {
        self.waters.get_mut(&ChunkPos::of_block(p.x, p.z))?.get_mut(nth_column(p.x, p.z))
    }

    /// The top of every column of water there could be in a chunk, also if there's a block in that.
    fn surface(&self, pos: ChunkPos) -> impl Iterator<Item = IVec3> + use<> {
        let chunk = self.chunks.get(&pos).cloned();
        let mut soaked = [None; (SIZE * SIZE) as usize];
        for ((x, z), (y, _)) in self.soaked_tops(pos) {
            soaked[nth_column(x, z)] = Some(y);
        }
        (0..SIZE * SIZE).map(|i| (i / SIZE, i % SIZE)).map(move |(x, z)| {
            let y = chunk.as_ref().map_or(WATER_LEVEL, |c| c.water_top_with(x, z, soaked[nth_column(x, z)]));
            IVec3::new(pos.x * SIZE + x, y, pos.z * SIZE + z)
        })
    }

    /// Over the water in a chunk.
    fn over_water(&self, pos: ChunkPos) -> Vec3 {
        let y = self.chunks.get(&pos).map_or(WATER_LEVEL, |c| c.highest_level());
        Vec3::new((pos.x * SIZE + SIZE / 2) as f32, y as f32, (pos.z * SIZE + SIZE / 2) as f32)
    }

    /// Whether there's air over a cell of water, or snow, and no more water.
    pub(crate) fn has_air_over(&self, p: IVec3) -> bool {
        let above = p + IVec3::Y;
        self.at(above).is_some_and(|b| (lets_air_by(b) || b.is_snow()) && !self.is_soaked_with(above, b))
    }

    /// How deep the water in a column is, frozen or not, if it's open to the air. Snow doesn't matter.
    pub(crate) fn open_water(&self, p: IVec3) -> Option<i32> {
        self.at(p).filter(|_| self.is_wet_at(p) && self.has_air_over(p))?;
        let below = (1..DEEPEST).take_while(|&y| self.is_wet_at(p - IVec3::Y * y));
        Some(1 + below.count() as i32)
    }

    /// Water in a chunk freezes or thaws, by the air outdoors or in a room over it, the sun, and the flames in sight of it.
    pub(super) fn change_ice(&mut self, pos: ChunkPos, weather: &Weather, heat: &Heat, seconds: f32) {
        let here = weather.at(self.over_water(pos));
        self.change_water(pos, |world, p, depth, mut water, snow| {
            let above = p + IVec3::Y;
            let room = world.air_over_water.get(&above).copied();
            let air = room.or_else(|| world.air_underground(above)).unwrap_or(here.temperature);
            let sun = if here.sun > 0.0 && !world.has_roof(p) { here.sun } else { 0.0 };
            water.pass(air, sun, depth, world.most_ice(p), snow, seconds);
            water.soak(heat.caught(p) * seconds);
            water
        });
    }

    /// The water in a chunk gets as frozen as it should be: since some time, or in all of the past if it isn't known.
    pub(super) fn catch_up_ice(&mut self, pos: ChunkPos, past: &Past, from: Option<f64>) {
        let over = self.over_water(pos);
        if let Some(from) = from.filter(|_| self.waters.contains_key(&pos)) {
            let air = self.past_since(from).over_water(over);
            self.change_water(pos, |world, p, depth, water, snow| {
                air.over(water, depth, world.most_ice(p), snow, f32::from(!world.has_roof(p))).0
            });
        } else {
            let air = past.over_water(over);
            let all = air.over_all();
            self.change_water(pos, |world, p, depth, Water { warm, .. }, _| all(warm, depth, world.most_ice(p)).0);
        }
    }

    /// How many layers of snow fell on each block of ice in a chunk since it was there.
    pub(crate) fn snow_on_ice(&self, pos: ChunkPos, past: &Past) -> Places<IVec3, f32> {
        let ice: Vec<_> = self.surface(pos).filter(|&p| self.ice_in(p).is_some_and(Block::is_ice)).collect();
        if ice.is_empty() {
            return Places::default();
        }
        let air = past.over_water(self.over_water(pos));
        let all = air.over_all();
        let snow = |p: IVec3| all(self.water_in(p).warm, self.open_water(p).unwrap_or(1), self.most_ice(p)).1;
        ice.into_iter().map(|p| (p, snow(p))).collect()
    }

    /// Keep how the water in a chunk is from now on.
    pub(crate) fn know_water(&mut self, pos: ChunkPos) {
        self.waters.or_default(pos).resize((SIZE * SIZE) as usize, Water::default());
    }

    fn change_water(&mut self, pos: ChunkPos, becomes: impl Fn(&World, IVec3, i32, Water, f32) -> Water) {
        let mut is_known = self.waters.get(&pos).is_some_and(|w| !w.is_empty());
        if !is_known {
            self.waters.remove(&pos);
        }
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
        let springs: Vec<_> = around.flat_map(|pos| self.land.springs(pos)).collect();
        for p in self.surface(pos) {
            let warm = self.flow.warm(p);
            let Some(depth) = self.open_water(p) else {
                // Roofed over, it stays as it is. Where there's no water yet, any that comes in is as warm as the rest.
                if is_known {
                    let mut water = self.water_in(p);
                    water.warm = warm.unwrap_or(water.warm);
                    if !self.is_wet_at(p) {
                        water = Water { ice: 0.0, warm: 0.0, ..becomes(self, p, 1, water, 0.0) };
                        water = Water { holds: 0.0, ..self.trade_ice(p, water, 0.0).water };
                    }
                    *self.water_at(p).expect("it's known") = water;
                }
                continue;
            };
            if !is_known {
                self.know_water(pos);
                is_known = true;
            }
            let mut water = self.water_in(p);
            water.warm = warm.unwrap_or(water.warm);
            water = becomes(self, p, depth, water, self.snow_on(p) as f32);
            // What has just come out of the ground doesn't freeze.
            let from_spring = |(s, block): &(IVec3, Block)| {
                let away = off(*s, p).with_y(0).as_vec3().length();
                let tier = Tier::of_block(*block);
                tier.is_some_and(|t| away < t.pool() + 2.0) && self.at(*s) == Some(*block)
            };
            if springs.iter().any(from_spring) {
                water = Water { top: water.top.max(UNFROZEN), ice: 0.0, ..water };
            }
            self.set_ice(p, water, 0.0);
        }
    }
}

impl Sim {
    /// The heat that goes into ice of 0 degrees from what's around it, per second. `then` is how warm the air outdoors
    /// was, and the sun's heat that got there, if it isn't about now.
    pub(crate) fn heat_into_ice(&self, p: IVec3, then: Option<(f32, f32)>) -> f32 {
        let outdoors = then.map(|t| t.0);
        let inside = 0.5 / ICE_CONDUCTIVITY;
        let sun_now = || self.weather().at(p.as_vec3()).sun * f32::from(!self.world.has_roof(p));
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
                let thaws = !indoors && over > 0.0 && *side == IVec3::Y && !self.world.has_roof(p);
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
        let over = over.filter(|(p, _)| world.is_wet_at(p - IVec3::Y)).collect();
        self.world.air_over_water = over;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;
    use crate::ice::frozen;
    use crate::skies::Skies;
    use crate::water::Kind;

    /// Staying there as it freezes goes through the same stages, in order, as coming back later does.
    #[test]
    fn it_freezes_in_stages_whether_or_not_anyone_is_there() {
        let p = Vec3::new(0.0, WATER_LEVEL as f32, 0.0);
        let come_back = |day: f64| Past::new(1, day * DAY).over_water(p).over(Water::default(), 1, 1.0, 0.0, 1.0);
        let (mut water, mut snow) = come_back(7.0);
        let mut stages = vec![frozen(water.ice)];
        let days = Past::since(&Skies::Usual(1), 7.0 * DAY, 14.5 * DAY).over_water(p);
        let mut passed = 0.0;
        for step in &days.steps {
            (water, snow) = PastAir { steps: vec![*step], ..days }.over(water, 1, 1.0, snow, 1.0);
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

    /// A cell of water on stone, with a block in it, and what makes the water there this warm and its ice this thick.
    fn around(block: Block) -> (crate::Sim, IVec3, impl Fn(&mut World, f32, f32)) {
        let mut sim = crate::made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        sim.world.set(p - IVec3::Y, Block::Stone);
        sim.world.set(p, Block::Water);
        sim.world.set(p, block);
        let becomes = |world: &mut World, top: f32, ice: f32| {
            world.change_water(ChunkPos::new(0, 0), |_, _, _, water, _| Water { top, ice, ..water });
        };
        (sim, p, becomes)
    }

    /// Two columns of water side by side in stone, two blocks deep, and the top of the first.
    fn pit() -> (Sim, IVec3) {
        let mut sim = crate::made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::new(8, crate::made::GROUND + 22, 8);
        for (x, y, z) in (-1..=2).flat_map(|x| (-3..=0).flat_map(move |y| (-1..=1).map(move |z| (x, y, z)))) {
            sim.world.set(p + IVec3::new(x, y, z), Block::Stone);
        }
        let cells = [0, 1].map(|x| [1, 0].map(|y| p + IVec3::new(x, -y, 0)));
        cells.as_flattened().iter().for_each(|&p| sim.world.set(p, Block::Air));
        cells.as_flattened().iter().for_each(|&p| sim.world.set(p, Block::Water));
        flow(&mut sim);
        (sim, p)
    }

    fn flow(sim: &mut Sim) {
        (0..300).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
    }

    fn freeze_to(sim: &mut Sim, ice: f32) {
        sim.world.change_water(ChunkPos::new(0, 0), |_, _, _, water, _| Water { top: 0.0, ice, ..water });
    }

    /// All that's in the pit, and how much of that is frozen.
    fn held(sim: &Sim, p: IVec3) -> (f32, f32) {
        let pools = [p, p + IVec3::X].map(|p| &sim.world.flow.pools[sim.world.flow.pool_at(p).unwrap() as usize]);
        let frozen: f32 = pools.iter().map(|p| p.frozen).sum();
        (pools.iter().map(|p| p.water).sum::<f32>() + frozen, frozen)
    }

    #[test]
    fn freezing_uses_up_water_and_melting_gives_it_back() {
        let (mut sim, p) = pit();
        let (before, _) = held(&sim, p);
        assert!(before > 3.0, "{before}");
        freeze_to(&mut sim, 0.75);
        flow(&mut sim);
        let (all, frozen) = held(&sim, p);
        assert!((all - before).abs() < 0.01 && (frozen - 1.5).abs() < 0.01, "{all}, {frozen}");
        freeze_to(&mut sim, 0.0);
        flow(&mut sim);
        let (all, frozen) = held(&sim, p);
        assert!((all - before).abs() < 0.01 && frozen == 0.0, "{all}, {frozen}");
        assert!([p, p + IVec3::X].iter().all(|&p| sim.world.at(p) == Some(Block::Water)));
    }

    #[test]
    fn mined_ice_is_gone_from_the_water_also_once_that_was_away() {
        let (mut sim, p) = pit();
        let (before, _) = held(&sim, p);
        freeze_to(&mut sim, 0.75);
        flow(&mut sim);
        assert_eq!(sim.world.mine_ice(p), 6);
        flow(&mut sim);
        let (all, _) = held(&sim, p);
        assert!((before - all - 0.75).abs() < 0.01, "{before}, {all}");
        assert!(sim.world.ice_in(p + IVec3::X).is_some(), "the rest stays where it froze");
        reload(&mut sim);
        flow(&mut sim);
        let (after, _) = held(&sim, p);
        assert!((after - all).abs() < 0.15, "{all}, {after}");
        freeze_to(&mut sim, 0.0);
        flow(&mut sim);
        let (after, _) = held(&sim, p);
        assert!((before - after - 0.75).abs() < 0.15, "{before}, {after}");
    }

    #[test]
    fn however_far_water_sank_under_ice_it_is_as_much_once_it_was_away() {
        for sunk in [0.2, 0.5, 0.7, 1.0, 1.1] {
            let (mut sim, p) = pit();
            freeze_to(&mut sim, 0.75);
            flow(&mut sim);
            for p in [p, p + IVec3::X] {
                let i = sim.world.flow.pool_at(p).unwrap();
                sim.world.flow.pools[i as usize].water -= sunk;
            }
            flow(&mut sim);
            let (before, _) = held(&sim, p);
            for ice in [0.75, 0.0] {
                reload(&mut sim);
                // It melts while nothing moves.
                freeze_to(&mut sim, ice);
                flow(&mut sim);
                let (after, _) = held(&sim, p);
                assert!((after - before).abs() < 0.15, "{sunk}, {ice}: {before}, {after}");
            }
        }
    }

    #[test]
    fn ice_in_the_cell_under_the_surface_goes_on_getting_thicker_once_it_was_away() {
        for moves in [true, false] {
            let (mut sim, p) = pit();
            for p in [p, p + IVec3::X] {
                let i = sim.world.flow.pool_at(p).unwrap();
                sim.world.flow.pools[i as usize].water = 1.3;
                // As in a river that nothing was poured into.
                sim.world.set_fill(p - IVec3::Y, None);
            }
            flow(&mut sim);
            freeze_to(&mut sim, 0.1);
            flow(&mut sim);
            assert!(sim.world.ice_in(p - IVec3::Y).is_some());
            reload(&mut sim);
            if moves {
                flow(&mut sim);
            }
            freeze_to(&mut sim, 0.75);
            assert_eq!(sim.world.water_in(p).ice, 0.75, "{moves}");
        }
    }

    #[test]
    fn ice_that_forms_under_the_surface_before_anything_moves_uses_up_no_more_than_it_is() {
        // It may be beside a chunk where water moves already.
        for at_edge in [false, true] {
            let (mut sim, p) = pit();
            for p in [p, p + IVec3::X] {
                let i = sim.world.flow.pool_at(p).unwrap();
                sim.world.flow.pools[i as usize].water = 1.3;
                sim.world.set_fill(p - IVec3::Y, None);
            }
            flow(&mut sim);
            let (before, _) = held(&sim, p);
            if at_edge {
                sim.world.flow.pools.iter_mut().for_each(|pool| pool.kind = Kind::Edge);
            } else {
                reload(&mut sim);
            }
            freeze_to(&mut sim, 0.75);
            assert!(sim.world.ice_in(p - IVec3::Y).is_some());
            reload(&mut sim);
            flow(&mut sim);
            freeze_to(&mut sim, 0.75);
            let (after, frozen) = held(&sim, p);
            assert!((before - after).abs() < 0.15 && frozen == 1.5, "{at_edge}: {before}, {after}, {frozen}");
        }
    }

    #[test]
    fn ice_from_before_it_used_up_water_gets_as_thin_as_there_is_water_for() {
        let (mut sim, p) = pit();
        for p in [p, p + IVec3::X] {
            sim.world.set(p, Block::Air);
            sim.world.set_fill(p - IVec3::Y, None);
        }
        freeze_to(&mut sim, 0.0);
        reload(&mut sim);
        sim.world.water_at(p).unwrap().ice = 1.0;
        sim.world.freeze(p - IVec3::Y, Block::ThickIce);
        flow(&mut sim);
        freeze_to(&mut sim, 1.0);
        let ice = sim.world.water_in(p).ice;
        assert!((0.1..STANDS + 0.01).contains(&ice), "{ice}");
    }

    #[test]
    fn ice_mined_or_broken_where_nothing_moves_counts_once_it_does() {
        for (mines, taken) in [(true, 0.75), (false, 0.0)] {
            let (mut sim, p) = pit();
            freeze_to(&mut sim, 0.75);
            flow(&mut sim);
            let (before, _) = held(&sim, p);
            reload(&mut sim);
            if mines {
                drop(sim.world.mine_ice(p))
            } else {
                sim.world.break_ice(p)
            }
            flow(&mut sim);
            let (after, _) = held(&sim, p);
            assert!((before - after - taken).abs() < 0.15, "{mines}: {before}, {after}");
        }
    }

    #[test]
    fn ice_thicker_than_a_block_mined_where_nothing_moves_is_gone_from_the_water() {
        let (mut sim, p) = pit();
        // Ice that was put there, which adds to the water.
        [p, p + IVec3::X].iter().for_each(|&p| sim.world.float_ice(p, 8));
        freeze_to(&mut sim, 1.5);
        flow(&mut sim);
        let (before, _) = held(&sim, p);
        reload(&mut sim);
        assert_eq!((sim.world.mine_ice(p), sim.world.water_in(p).ice), (8, 0.5));
        flow(&mut sim);
        let (after, _) = held(&sim, p);
        assert!((before - after - 1.0).abs() < 0.15, "{before}, {after}");
    }

    #[test]
    fn a_dragon_uses_up_no_more_than_it_freezes_where_nothing_moves() {
        let (mut sim, p) = pit();
        for p in [p, p + IVec3::X] {
            let i = sim.world.flow.pool_at(p).unwrap();
            sim.world.flow.pools[i as usize].water = 1.3;
            sim.world.set_fill(p - IVec3::Y, None);
        }
        flow(&mut sim);
        let (before, _) = held(&sim, p);
        reload(&mut sim);
        [p, p + IVec3::X].iter().for_each(|&p| sim.world.freeze_over(p));
        assert!(sim.world.ice_in(p - IVec3::Y).is_some());
        flow(&mut sim);
        let (after, frozen) = held(&sim, p);
        assert!((before - after).abs() < 0.15 && frozen == 2.0, "{before}, {after}, {frozen}");
    }

    #[test]
    fn a_shallow_river_thaws_at_the_same_time_whether_or_not_anyone_was_there() {
        let mut steps = vec![(-20.0, 0.0, 0.0); 3000];
        steps.extend([(5.0, 0.0, 0.0); 3000]);
        let air = PastAir { steps, seconds: 60.0, keep: 1.0 };
        let thaws = |most: f32| {
            let mut water = Water::default();
            let thick = |&(air, sun, _): &(f32, f32, f32)| {
                water.pass(air, sun, 1, 1.0, 0.0, 60.0);
                water.ice = water.ice.min(most);
                water.ice
            };
            let ice: Vec<_> = air.steps.iter().map(thick).collect();
            ice.iter().rposition(|&ice| ice > 0.0).unwrap()
        };
        let (shallow, deep) = (thaws(STANDS), thaws(1.0));
        assert!(shallow < deep, "{shallow}, {deep}");
        let until = |step: usize| PastAir { steps: air.steps[..step].to_vec(), ..air };
        let ice = |step| until(step).over_all()(0.0, 1, STANDS).0.ice;
        assert!(ice(shallow) > 0.0 && ice(shallow + 2) == 0.0);
    }

    #[test]
    fn water_that_sank_from_the_ice_and_came_back_is_as_much_once_it_was_away() {
        let (mut sim, p) = pit();
        freeze_to(&mut sim, 0.5);
        flow(&mut sim);
        let (before, _) = held(&sim, p);
        let change = |sim: &mut Sim, by: f32| {
            for p in [p, p + IVec3::X] {
                let i = sim.world.flow.pool_at(p).unwrap();
                sim.world.flow.pools[i as usize].water += by;
            }
            flow(sim);
        };
        change(&mut sim, -1.0);
        assert!(sim.world.is_over_water(p));
        change(&mut sim, 1.0);
        assert!(!sim.world.is_over_water(p));
        reload(&mut sim);
        flow(&mut sim);
        let (after, _) = held(&sim, p);
        assert!((after - before).abs() < 0.15, "{before}, {after}");
    }

    /// As when its chunk is let go of, and comes back.
    fn reload(sim: &mut Sim) {
        sim.world.flow = Default::default();
    }

    #[test]
    fn thin_ice_that_is_built_over_is_water_again() {
        let (mut sim, p) = pit();
        freeze_to(&mut sim, 0.1);
        flow(&mut sim);
        assert_eq!(sim.world.at(p), Some(Block::ThinIce));
        [p, p + IVec3::X].iter().for_each(|&p| sim.world.set(p, Block::Planks));
        flow(&mut sim);
        let (all, frozen) = held(&sim, p - IVec3::Y);
        assert!(all > 1.9 && frozen == 0.0 && sim.world.water_in(p).ice == 0.0, "{all}, {frozen}");
    }

    #[test]
    fn ice_gets_no_thicker_than_the_water_there_was_where_nothing_moves() {
        let (mut sim, p) = pit();
        sim.world.flow = Default::default();
        freeze_to(&mut sim, 0.0);
        [p, p + IVec3::X].iter().for_each(|&p| sim.world.water_at(p).unwrap().holds = 0.625);
        freeze_to(&mut sim, 1.0);
        assert_eq!(sim.world.water_in(p).ice, 0.625);
    }

    #[test]
    fn water_that_sank_under_ice_with_a_block_on_it_stays_away() {
        let (mut sim, p) = pit();
        freeze_to(&mut sim, 0.75);
        flow(&mut sim);
        sim.world.set(p + IVec3::new(1, 1, 0), Block::Planks);
        sim.world.mine_ice(p);
        flow(&mut sim);
        let (before, _) = held(&sim, p);
        reload(&mut sim);
        flow(&mut sim);
        let (after, _) = held(&sim, p);
        assert!((after - before).abs() < 0.15, "{before}, {after}");
    }

    #[test]
    fn ice_that_thaws_over_sunk_water_leaves_as_much_once_it_was_away() {
        let (mut sim, p) = pit();
        freeze_to(&mut sim, 0.75);
        flow(&mut sim);
        sim.world.mine_ice(p);
        flow(&mut sim);
        let (before, _) = held(&sim, p);
        assert!(sim.world.water_in(p + IVec3::X).holds > 0.0);
        freeze_to(&mut sim, 0.0);
        flow(&mut sim);
        reload(&mut sim);
        flow(&mut sim);
        let (after, _) = held(&sim, p);
        assert!((after - before).abs() < 0.15, "{before}, {after}");
    }

    #[test]
    fn a_block_put_into_water_moves_it_to_beside_that_also_under_ice() {
        let (mut sim, p) = pit();
        freeze_to(&mut sim, 1.0);
        flow(&mut sim);
        let beside = p + IVec3::X;
        let i = sim.world.flow.pool_at(beside).unwrap() as usize;
        sim.world.flow.pools[i].water = 0.0;
        sim.world.break_ice(p);
        let (before, _) = held(&sim, p);
        sim.world.set(p - IVec3::Y, Block::Planks);
        sim.world.set(p, Block::Planks);
        sim.world.tick_water(&[ChunkPos::new(0, 0)], 1);
        let pool = &sim.world.flow.pools[sim.world.flow.pool_at(beside).unwrap() as usize];
        // A bit of it runs over the edge already.
        assert!(pool.water + pool.frozen > before - 0.1, "{before}, {}", pool.water + pool.frozen);
    }

    #[test]
    fn thin_ice_that_a_fence_is_put_into_is_water_again() {
        let (mut sim, p) = pit();
        freeze_to(&mut sim, 0.1);
        flow(&mut sim);
        let (before, _) = held(&sim, p);
        [p, p + IVec3::X].iter().for_each(|&p| sim.world.set(p, Block::Fence));
        flow(&mut sim);
        let (all, frozen) = held(&sim, p);
        assert!((all - before).abs() < 0.01 && frozen == 0.0, "{all}, {frozen}");
    }

    #[test]
    fn what_a_dragon_freezes_is_out_of_the_open_water() {
        let (mut sim, p) = pit();
        let (before, _) = held(&sim, p);
        freeze_to(&mut sim, 0.25);
        flow(&mut sim);
        // From under the ice that's there.
        sim.world.freeze_over(p - IVec3::Y);
        assert_eq!((sim.world.water_in(p).ice, sim.world.at(p)), (1.25, Some(Block::ThickIce)));
        flow(&mut sim);
        assert!((held(&sim, p).0 - before).abs() < 0.01);
        // It doesn't get at what's under a dock.
        let (mut sim, p) = pit();
        sim.world.set(p + IVec3::Y, Block::Planks);
        sim.world.freeze_over(p);
        assert_eq!((sim.world.at(p), sim.world.water_in(p).ice), (Some(Block::Water), 0.0));
    }

    #[test]
    fn a_pit_is_empty_once_all_of_it_was_mined_as_ice() {
        let (mut sim, p) = pit();
        let (before, _) = held(&sim, p);
        let mut mined = 0;
        for _ in 0..12 {
            freeze_to(&mut sim, 1.0);
            flow(&mut sim);
            for p in [p, p - IVec3::Y].into_iter().flat_map(|p| [p, p + IVec3::X]) {
                if sim.world.ice_in(p).is_some_and(Block::is_ice) {
                    mined += u32::from(sim.world.mine_ice(p));
                }
            }
            flow(&mut sim);
        }
        let mined = mined as f32 / 8.0;
        assert!((before - mined).abs() < 0.3, "{mined} of {before}");
    }

    #[test]
    fn ice_that_hung_over_sunk_water_falls_in_as_it_melts_where_nothing_moves() {
        let (mut sim, p) = pit();
        freeze_to(&mut sim, 0.5);
        flow(&mut sim);
        sim.world.flow = Default::default();
        for p in [p - IVec3::Y, p + IVec3::new(1, -1, 0)] {
            sim.world.empty(p);
        }
        freeze_to(&mut sim, 0.0);
        assert_eq!([p, p - IVec3::Y].map(|p| sim.world.at(p)), [Some(Block::Air), Some(Block::Water)]);
        assert_eq!(sim.world.fill(p - IVec3::Y), 0.5);
    }

    #[test]
    fn water_around_a_block_freezes_and_thaws() {
        for block in [Block::Fence, Block::Slab, Block::Ladder] {
            let (mut sim, p, becomes) = around(block);
            let world = &mut sim.world;
            becomes(world, 5.0, 0.0);
            assert!(world.water_in(p).top == 5.0 && world.has_water(p) && world.ice_in(p).is_none());
            becomes(world, 0.0, 0.1);
            assert!(world.has_water(p) && world.ice_in(p) == Some(Block::ThinIce), "{block:?}");
            becomes(world, 0.0, 1.5);
            assert!(!world.has_water(p) && world.ice_in(p).is_some_and(Block::is_ice), "{block:?}");
            assert!(world.at(p) == Some(block) && world.standing_height(p.x, p.y, p.z) >= crate::water::FULL);
            let on_top = world.top_of_item_holder(p.as_vec3().into()).map(|top| top - p.y as f32);
            assert!(on_top.is_some_and(|up| up >= crate::water::FULL), "{block:?}: what lies there is on it");
            // Snow lies on it, and not in it.
            world.pile(p, 3);
            assert_eq!((world.buried(p), world.snow_on(p)), (0, 3), "{block:?}");
            becomes(world, 5.0, 0.0);
            assert!(world.at(p) == Some(block) && world.has_water(p) && world.snow_on(p) == 0, "{block:?}");
        }
    }

    #[test]
    fn ice_around_a_block_carries_who_stands_on_it_until_it_is_too_thin() {
        [Block::Slab, Block::Ladder].map(carries_until_it_is_too_thin);
    }

    fn carries_until_it_is_too_thin(block: Block) {
        let (mut sim, p, becomes) = around(Block::Fence);
        sim.world.set(p, block);
        sim.inventory.add(crate::Item::Block(Block::SpruceLog), 30);
        sim.player = crate::Player::at(p.as_vec3() + Vec3::new(0.5, crate::water::FULL, 0.5));
        let mut step = |ice: f32| {
            becomes(&mut sim.world, 0.0, ice);
            sim.fall_through_ice();
            let loads = sim.loads_that_strain();
            sim.strain_ice(&loads);
            sim.world.ice_in(p).is_some()
        };
        assert!(step(1.5), "{block:?} carries");
        assert!(!step(CARRIES), "it doesn't carry someone with a load");
    }

    #[test]
    fn ice_around_a_post_does_not_bear_who_stands_on_top_of_that() {
        let (mut sim, p, becomes) = around(Block::Fence);
        sim.inventory.add(crate::Item::Block(Block::SpruceLog), 30);
        let top = Block::Fence.standing_height();
        sim.player = crate::Player::at(p.as_vec3() + Vec3::new(0.5, top, 0.5));
        becomes(&mut sim.world, 0.0, CARRIES);
        let loads = sim.loads_that_strain();
        sim.strain_ice(&loads);
        assert_eq!(sim.world.ice_in(p), Some(Block::Ice));
    }

    #[test]
    fn a_train_on_posts_in_ice_does_not_strain_that() {
        let (mut sim, p, becomes) = around(Block::ThinSpruceLog);
        sim.world.set(p + IVec3::Y, Block::Rails);
        becomes(&mut sim.world, 0.0, CARRIES);
        assert_eq!(sim.world.ice_in(p), Some(Block::Ice));
        sim.player.pos = (p.as_vec3() + Vec3::Y * 9.0).into();
        let on_rails = Vec3::new(0.5, 1.0 + crate::rails::RAIL + crate::body::GAP, 0.5);
        sim.sleds.push(crate::Sled::cart_at(p.as_vec3() + on_rails, 0.0));
        let loads = sim.loads_that_strain();
        assert!(!loads.is_empty() && loads.iter().all(|load| load.blocks.is_empty() && !load.rails.is_empty()));
    }

    #[test]
    fn ice_around_a_ladder_bears_as_much_of_a_sled_as_other_ice() {
        let (mut sim, p, becomes) = around(Block::Ladder);
        becomes(&mut sim.world, 0.0, 1.5);
        sim.world.set(p + IVec3::X, Block::Planks);
        let on = |x: f32, y: f32| {
            let pos = p.as_vec3() + Vec3::new(x, y + crate::body::GAP, 0.5);
            crate::Sled::at(pos, 0.0).body().rests_on(&sim.world).into_iter().map(|on| on.1).sum::<f32>()
        };
        let (ice, planks) = (on(0.5, crate::water::FULL), on(1.5, 1.0));
        assert!(ice > 0.0 && (ice - planks).abs() < 0.01, "{ice}, {planks}");
    }

    #[test]
    fn a_heavy_sled_breaks_thin_ice_and_is_hauled_out_once_it_is_empty() {
        use crate::food::{Batch, Stored};
        use crate::sleds::{Loaded, Puller};
        let (mut sim, corner, becomes) = around(Block::Air);
        let p = corner + IVec3::new(8, 0, 8);
        for (x, z) in (-5..=5).flat_map(|x| (-8..=5).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::Stone);
            let is_edge = i32::max(x.abs(), z.abs()) >= 5;
            sim.world.set(p + IVec3::new(x, 0, z), if is_edge { Block::Stone } else { Block::Water });
        }
        becomes(&mut sim.world, 0.0, 0.4);
        let top = p.y as f32 + crate::water::FULL;
        let mut sled = crate::Sled::at(p.as_vec3() + Vec3::new(0.5, crate::water::FULL + crate::body::GAP, 0.5), 0.0);
        sled.ropes = vec![Puller::Player(sim.id)];
        sim.sleds = vec![sled];
        // Out of the way, and near enough to keep the rope.
        sim.player.pos = (p.as_vec3() + Vec3::new(0.5, 1.0, -1.5)).into();
        let step = |sim: &mut crate::Sim| {
            sim.tick_sleds();
            sim.fall_through_ice();
            let loads = sim.loads_that_strain();
            sim.strain_ice(&loads);
        };
        let holes = |sim: &crate::Sim| (-1..=1).filter(|&z| sim.world.at(p + IVec3::Z * z).unwrap().is_water()).count();
        (0..60).for_each(|_| step(&mut sim));
        assert_eq!((holes(&sim), sim.sleds[0].pos.y >= top), (0, true), "it holds an empty one");
        let mut logs = Stored::new(crate::Item::Block(Block::SpruceLog));
        logs.pile.add(Batch { rot: 0.0, count: 60 });
        sim.sleds[0].crates[..4].fill(Some(Loaded { stored: Some(logs), ..Default::default() }));
        (0..60).for_each(|_| step(&mut sim));
        assert!(holes(&sim) > 0 && sim.sleds[0].pos.y < top - 0.5, "it sinks: {} of {top}", sim.sleds[0].pos.y);
        sim.sleds[0].crates = Default::default();
        (0..120).for_each(|_| step(&mut sim));
        // Onto the stone, as ice breaks where it moves.
        for _ in 0..240 {
            sim.player.previous_pos = sim.player.pos;
            sim.player.pos += Vec3::NEG_Z * 0.03;
            step(&mut sim);
        }
        let sled = &sim.sleds[0];
        assert!(sled.ropes.len() == 1 && sled.pos.z - p.z < -4.0 && sled.pos.y >= top, "{} of {top}", sled.pos);
    }

    #[test]
    fn nothing_is_put_or_hunted_under_ice_around_a_block() {
        let (mut sim, p, becomes) = around(Block::Fence);
        let under = p - IVec3::Y;
        sim.world.set(under, Block::Water);
        let fish = crate::Point::from(under.as_vec3() + Vec3::new(0.5, 0.9, 0.5));
        becomes(&mut sim.world, 5.0, 0.0);
        assert!(sim.world.is_in_shallows(fish));
        becomes(&mut sim.world, 0.0, 1.5);
        assert!(!sim.world.is_in_shallows(fish) && sim.world.place_to_float(fish.xz()).is_none());
        // Without that, there's open water.
        sim.world.break_ice(p);
        sim.world.set(p, Block::Air);
        assert!(sim.world.place_to_float(fish.xz()).is_some());
    }

    #[test]
    fn snow_lies_as_high_on_ice_around_a_slab_as_on_other_ice() {
        let (mut sim, p, becomes) = around(Block::Slab);
        let on = |world: &World| (world.ground_layers(p), world.room_for_snow(p));
        becomes(&mut sim.world, 0.0, 1.5);
        assert!(sim.world.ice_in(p).is_some());
        let iced = on(&sim.world);
        sim.world.set(p, Block::Air);
        assert_eq!((sim.world.at(p).map(Block::is_ice), on(&sim.world)), (Some(true), iced));
    }

    #[test]
    fn water_is_under_the_ice_around_the_topmost_of_ladders_in_it() {
        let (mut sim, p, becomes) = around(Block::Ladder);
        let [below, bottom] = [1, 2].map(|y| p - IVec3::Y * y);
        for p in [below, bottom] {
            sim.world.set(p, Block::Water);
        }
        sim.world.set(below, Block::Ladder);
        becomes(&mut sim.world, 5.0, 0.0);
        assert!(sim.world.has_water(below) && !sim.world.is_under_ice(bottom));
        becomes(&mut sim.world, 0.0, 0.5);
        assert!(sim.world.has_water(below) && sim.world.is_under_ice(bottom) && !sim.world.is_under_ice(p));
    }

    #[test]
    fn nothing_hits_through_ice_around_a_ladder_but_over_it() {
        let (mut sim, p, becomes) = around(Block::Ladder);
        let at = |x: f32, y: f32| crate::Point::from(p.as_vec3() + Vec3::new(x, y, 0.5));
        sim.world.set(p - IVec3::Y, Block::Water);
        // From over it to below it, and to the feet of someone who stands on it.
        let clear =
            |world: &World| [at(0.5, -0.5), at(0.5, 0.9)].map(|to| crate::animals::is_clear(world, at(1.5, 1.8), to));
        becomes(&mut sim.world, 5.0, 0.0);
        assert_eq!(clear(&sim.world), [true, true]);
        becomes(&mut sim.world, 0.0, 1.5);
        assert_eq!(clear(&sim.world), [false, true]);
        // From right over it, in the same cell, it's as far as to the ice itself.
        let (far, cell) = sim.world.ice_between(at(0.5, 0.95), at(0.5, 0.5)).unwrap();
        assert!(cell == p && (far - (0.95 - crate::water::FULL)).abs() < 1e-3, "{far}");
        assert_eq!(sim.world.ice_between(at(0.2, 0.95), at(0.8, 0.9)), None);
    }

    #[test]
    fn ice_around_a_ladder_holds_what_is_built_on_it_and_stops_what_falls() {
        let (mut sim, p, becomes) = around(Block::Ladder);
        let mut on_it = |top: f32, ice: f32| {
            becomes(&mut sim.world, top, ice);
            (sim.world.stress_with(&[(p + IVec3::Y, Block::Planks)]) < 1.0, sim.world.stops_falling(p))
        };
        assert_eq!((on_it(5.0, 0.0), on_it(0.0, 1.5)), ((false, false), (true, true)));
        // Nor does a wheel turn through it.
        assert!(sim.world.is_firm(p) && !sim.world.lets_turn(p + IVec3::Y, Block::WaterWheel));
        // Once that thaws, it's to be looked at again.
        sim.world.set(p + IVec3::Y, Block::Planks);
        sim.world.disturbed.clear();
        sim.world.open_ice(p);
        assert!(!sim.world.disturbed.is_empty());
    }

    #[test]
    fn ice_around_a_block_stops_snow_and_the_camera() {
        for block in [Block::Fence, Block::Ladder] {
            let (mut sim, p, becomes) = around(block);
            let beside = p + IVec3::X;
            sim.world.set(beside, Block::Stone);
            let above = p + IVec3::Y * 3;
            // Not right over the post.
            let from = above.as_vec3() + Vec3::new(0.15, 0.0, 0.15);
            becomes(&mut sim.world, 5.0, 0.0);
            assert_ne!(sim.world.floor_under(above), p, "{block:?}");
            becomes(&mut sim.world, 0.0, 1.5);
            assert_eq!(sim.world.floor_under(above), p, "{block:?}");
            assert_eq!(sim.world.floor_beside(beside, IVec3::NEG_X), Some((p, false)), "{block:?}");
            let far = sim.room_toward(from.into(), Vec3::NEG_Y, 9.0, 0.01);
            assert!((far - 2.0 - (1.0 - crate::water::FULL)).abs() < 0.05, "{block:?}: {far}");
        }
    }

    #[test]
    fn ice_stays_in_the_cell_it_formed_in_with_blocks_in_the_water() {
        for (lower, upper) in [(Block::Fence, None), (Block::Air, Some(Block::Fence))] {
            let (mut sim, p, becomes) = around(Block::Fence);
            let (world, top) = (&mut sim.world, p + IVec3::Y);
            world.set(p, lower);
            world.set(top, Block::Water);
            world.set_fill(top, Some(5));
            if let Some(block) = upper {
                world.set_soaked(top, block, Some(5));
            }
            for _ in 0..3 {
                becomes(world, 0.0, 0.5);
                let ice = [p, top].map(|p| world.ice_in(p));
                assert_eq!(ice, [Some(Block::Ice), None], "{lower:?}, {upper:?}");
            }
            assert_eq!(world.has_water(top), upper.is_some());
            becomes(world, 5.0, 0.0);
            assert!(world.has_water(p) && world.has_water(top) && world.fill(top) < 0.5);
        }
    }

    #[test]
    fn what_a_block_in_water_bears_stays_when_that_changes() {
        let (mut sim, p, becomes) = around(Block::TopSlab);
        let world = &mut sim.world;
        world.pile(p, 3);
        becomes(world, 5.0, 0.0);
        assert_eq!(world.snow_on(p), 3);
        // So does what was put on something that snow lies around.
        let (mut sim, p, becomes) = around(Block::ThinSpruceLog);
        let (world, above) = (&mut sim.world, p + IVec3::Y);
        world.set(above, Block::Rug);
        becomes(world, 0.0, 1.5);
        becomes(world, 5.0, 0.0);
        assert_eq!(world.at(above), Some(Block::Rug));
    }

    #[test]
    fn a_block_taken_out_of_ice_leaves_it_and_ice_that_breaks_leaves_the_block() {
        let (mut sim, p, becomes) = around(Block::Fence);
        becomes(&mut sim.world, 0.0, 1.5);
        sim.world.break_ice(p);
        assert!(sim.world.at(p) == Some(Block::Fence) && sim.world.has_water(p));
        becomes(&mut sim.world, 0.0, 1.5);
        sim.world.set(p, Block::Gate);
        assert!(sim.world.ice_in(p).is_some_and(Block::is_ice), "it's still in it");
        sim.world.set(p, Block::Air);
        assert!(sim.world.at(p).is_some_and(Block::is_ice));
        // One that's put there again is in water at first.
        sim.world.break_ice(p);
        sim.world.set(p, Block::Fence);
        assert!(sim.world.has_water(p) && sim.world.ice_in(p).is_none());
    }

    #[test]
    fn a_block_of_ice_thaws_within_a_summers_day() {
        let mut water = Water { top: 0.0, ice: 1.0, ..Water::default() };
        for second in 0..900 {
            let here = Weather::new(1, 1.5 * DAY + f64::from(second)).at(Vec3::new(0.0, WATER_LEVEL as f32, 0.0));
            water.pass(here.temperature, here.sun, 3, 1.0, 0.0, 1.0);
        }
        assert_eq!(frozen(water.ice), Block::Water, "{water:?}");
    }
}
