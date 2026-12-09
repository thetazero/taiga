//! Beavers: they live at lakes and rivers, go in and out of the water, and flee into it.

use crate::animals::{Animal, Kind, Random};
use crate::fish;
use crate::{Block, Land, Sim, TICK, World};
use glam::{IVec3, Vec2, Vec3};
use std::f32::consts::TAU;

/// How far their feet are above the bottom of the topmost block of water while they swim: their back is out of it.
const FLOATS: f32 = 0.54;
/// How far from the shore they live, in blocks.
const SHORE: f32 = 8.0;
/// How far from water they eat.
const EATS: f32 = 10.0;
/// How far ahead they look for water and land, in blocks.
const LOOKS: [f32; 4] = [2.0, 5.0, 10.0, 20.0];
/// In how many directions.
const WAYS: usize = 16;
/// Seconds until they go another way: the least and the most, and while they flee.
const TURNS: (f32, f32) = (3.0, 7.0);
const FLEEING_TURNS: f32 = 0.6;

/// How high they jump, in blocks: they push through loose snow that's higher, and take this many ticks for each layer.
const JUMPS: f32 = 1.1;
const PRESS_TICKS: u32 = 24;

/// Land along an area is told apart from water at points this far from each other, in blocks.
const EVERY: i32 = 8;

fn ahead(heading: f32) -> Vec3 {
    Vec3::new(heading.sin(), 0.0, -heading.cos())
}

/// Every way, as a heading.
fn ways() -> impl Iterator<Item = f32> {
    (0..WAYS).map(|i| i as f32 / WAYS as f32 * TAU)
}

/// Whether they live in a column: by water that's deep enough not to freeze to the bottom.
pub(crate) fn is_shore(land: &Land, x: i32, z: i32) -> bool {
    let around = ways().step_by(2).flat_map(|way| [SHORE / 2.0, SHORE].map(|far| (ahead(way) * far).as_ivec3()));
    let (mut wet, mut dry) = (false, false);
    for p in around.chain([IVec3::ZERO]) {
        let (x, z) = (x + p.x, z + p.z);
        wet |= fish::is_deep(land, x, z);
        dry |= !land.is_wet(x, z);
        if wet && dry {
            return true;
        }
    }
    false
}

/// How much shore there is in a square this wide: 1 if it's a lot.
pub(crate) fn shore(land: &Land, x: i32, z: i32, width: i32) -> f32 {
    let count = width / EVERY;
    let wet: Vec<bool> = (0..count * count)
        .map(|i| fish::is_deep(land, x + i / count * EVERY + EVERY / 2, z + i % count * EVERY + EVERY / 2))
        .collect();
    let at = |x: i32, z: i32| wet[(x * count + z) as usize];
    let differ = |x: i32, z: i32| {
        usize::from(x + 1 < count && at(x, z) != at(x + 1, z)) + usize::from(z + 1 < count && at(x, z) != at(x, z + 1))
    };
    let edges: usize = (0..count).flat_map(|x| (0..count).map(move |z| (x, z))).map(|(x, z)| differ(x, z)).sum();
    (edges as f32 / (2 * count) as f32).min(1.0)
}

impl World {
    /// Whether there's a lake or river in a column, also if it's frozen.
    fn is_lake(&self, p: Vec3) -> bool {
        let p = p.floor().as_ivec3();
        let top = p.with_y(self.water_top(p.x, p.z));
        self.at(top).is_some_and(|b| b.is_water() || b.is_ice())
    }

    /// Whether beavers get as far as this from water.
    pub(crate) fn is_by_water(&self, p: IVec3) -> bool {
        let p = p.as_vec3() + 0.5;
        ways().any(|way| [0.25, 0.5, 1.0].iter().any(|far| self.is_lake(p + ahead(way) * EATS * far)))
    }

    /// Somewhere for a beaver or a goose to swim, in a column.
    pub fn place_to_float(&self, at: Vec2) -> Option<Vec3> {
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        let p = IVec3::new(x, self.water_top(x, z), z);
        let wet = self.at(p).is_some_and(Block::is_water);
        wet.then(|| p.as_vec3() + Vec3::new(0.5, FLOATS, 0.5))
    }
}

impl Animal {
    /// How fast it goes up in water, where it's in this cell.
    pub(crate) fn float(&self, world: &World, cell: IVec3) -> f32 {
        let under = world.at(cell + IVec3::Y).is_some_and(Block::is_water);
        let level = if under { f32::INFINITY } else { cell.y as f32 + world.fill(cell) - crate::water::FULL + FLOATS };
        ((level - self.pos.y) * 5.0).clamp(-1.5, 1.5)
    }

    /// The tops of the loose snow right in front of it that it can't jump onto, but could if there was less.
    fn deep_snow_ahead(&self, world: &World) -> Vec<IVec3> {
        let (body, facing) = (self.body(), ahead(self.yaw));
        let mut deep = Vec::new();
        for axis in [0, 2].into_iter().filter(|&axis| facing[axis].abs() > 0.4) {
            let reach = 0.1 * facing[axis].signum();
            if body.free_distance(world, axis, reach) == reach {
                continue;
            }
            let (mut lo, mut hi) = (body.min(), body.max());
            let edge = if reach > 0.0 { hi[axis] } else { lo[axis] } + reach;
            (lo[axis], hi[axis]) = (edge, edge);
            let (lo, hi) = (lo.floor().as_ivec3(), hi.floor().as_ivec3());
            let columns = (lo.x..=hi.x).flat_map(|x| (lo.z..=hi.z).map(move |z| (x, z)));
            deep.extend(columns.filter_map(|(x, z)| {
                let height = |y: i32| world.standing_height(x, y, z);
                let is_loose = |y: i32| world.snow_at(IVec3::new(x, y, z)).is_some_and(|(_, packed)| !packed);
                let top = (lo.y..lo.y + 6).take_while(|&y| height(y) > 0.0).last()?;
                // All of it may be snow, down to below its feet.
                let under = (lo.y..=top).rev().find(|&y| !is_loose(y)).unwrap_or(lo.y - 1);
                let rise = |y: i32| y as f32 + height(y) - self.pos.y;
                (under < top && rise(top) > JUMPS && rise(under) <= JUMPS).then_some(IVec3::new(x, top, z))
            }));
        }
        deep
    }

    /// The way that scores the most, if it isn't the one that's blocked.
    fn best_way(&self, score: impl Fn(f32) -> f32, random: &mut Random) -> f32 {
        let score = |way: f32| {
            let blocked = self.blocked && ahead(way).dot(ahead(self.heading)) > 0.3;
            score(way) + if blocked { -10.0 } else { 0.0 }
        };
        let scored = ways().map(|way| (score(way) + random.next(), way));
        scored.max_by(|a, b| a.0.total_cmp(&b.0)).map_or(self.heading, |best| best.1)
    }

    /// Whether it's time to go another way.
    fn turns(&mut self, least: f32) -> bool {
        self.until_turn -= TICK;
        self.until_turn <= 0.0 || (self.blocked && self.until_turn < least)
    }

    /// Go in and out of the water.
    pub(crate) fn wander_by_water(&mut self, world: &World, speed: f32, random: &mut Random) -> Vec3 {
        if self.turns(TURNS.0 - 1.0) {
            let here = world.is_lake(self.pos);
            let near = |far: f32| ways().any(|way| world.is_lake(self.pos + ahead(way) * far) != here);
            // Where it's far from the shore, it goes back there.
            let strayed = !LOOKS[..3].iter().any(|&far| near(far));
            // Geese are mostly on the water.
            let wet = if self.kind == Kind::Goose { 0.85 } else { 0.5 };
            let to_water = if strayed { !here || self.kind == Kind::Goose } else { random.next() < wet };
            let score = |way: f32| {
                let there = LOOKS.iter().filter(|&&far| world.is_lake(self.pos + ahead(way) * far) == to_water);
                there.count() as f32 + 0.5 * ahead(way).dot(ahead(self.heading))
            };
            self.heading = self.best_way(score, random);
            self.until_turn = random.between(TURNS.0, TURNS.1);
        }
        ahead(self.heading) * speed
    }

    /// Get into water, or farther out, and away from something.
    pub(crate) fn flee_to_water(&mut self, world: &World, away: Vec3, speed: f32, random: &mut Random) -> Vec3 {
        if self.until_turn > FLEEING_TURNS || self.turns(FLEEING_TURNS - 0.2) {
            let away = away.with_y(0.0).normalize_or_zero();
            let score = |way: f32| {
                let wet = LOOKS.iter().filter(|&&far| world.is_lake(self.pos + ahead(way) * far)).count();
                wet as f32 + 2.5 * ahead(way).dot(away)
            };
            self.heading = self.best_way(score, random);
            self.until_turn = FLEEING_TURNS;
        }
        ahead(self.heading) * speed
    }
}

impl Sim {
    /// A beaver presses down loose snow that's too deep to jump onto, and packs what it walks over.
    pub(crate) fn push_through_snow(&mut self, beaver: &mut Animal) {
        let on = if beaver.on_ground { self.world.snow_underfoot(beaver.pos).map(|s| s.0) } else { None };
        if let Some(p) = beaver.treading
            && beaver.treading != on
        {
            self.world.pack_snow(p, 0);
        }
        beaver.treading = on;
        let swims = self.world.is_in_water(beaver.pos + Vec3::Y * 0.3);
        if !beaver.blocked || beaver.den.is_some() || !(beaver.on_ground || swims) {
            return;
        }
        let deep = beaver.deep_snow_ahead(&self.world);
        if deep.is_empty() {
            return;
        }
        // It neither jumps at it nor turns away.
        beaver.blocked = false;
        if self.ticks.is_multiple_of(PRESS_TICKS) {
            deep.into_iter().for_each(|p| self.world.press_snow(p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    /// How many ticks it takes a beaver to get out of a pool, with this many layers of snow on its banks, and how many
    /// columns of packed snow it leaves. Only the beaver moves, so nothing depends on what else happens in a world.
    fn gets_out(sim: &mut Sim, layers: i32, packed: bool, way: Vec3) -> Option<(u32, usize)> {
        // In the clearing.
        let surface = IVec3::Y * made::GROUND;
        let columns = || (-6..=6).flat_map(|x| (-6..=6).map(move |z| IVec3::new(x, 0, z)));
        for (column, y) in columns().flat_map(|c| (-3..=6).map(move |y| (c, y))) {
            let is_pool = column.abs().max_element() <= 1;
            let block = match y {
                -3 => Block::Stone,
                _ if is_pool && y <= 0 => Block::Water,
                _ if is_pool => Block::Air,
                _ if y <= 0 => Block::Stone,
                _ => Block::of_snow((layers - (y - 1) * 8).clamp(0, 8) as u8, packed),
            };
            sim.world.set(surface + column + IVec3::Y * y, block);
        }
        let mut beaver = Animal::at(Kind::Beaver, surface.as_vec3() + Vec3::new(0.5, FLOATS, 0.5));
        let ticks = (1..60 * 60).find(|_| {
            sim.ticks += 1;
            beaver.step(&sim.world, way * 1.5, true);
            sim.push_through_snow(&mut beaver);
            (beaver.pos - surface.as_vec3() - 0.5).dot(way) > 4.0
        })?;
        let is_packed = |p: IVec3| sim.world.snow_at(p).is_some_and(|s| s.1);
        let trail = columns().filter(|c| (1..=6).any(|y| is_packed(surface + *c + IVec3::Y * y))).count();
        Some((ticks, trail))
    }

    #[test]
    fn beavers_push_through_snow_on_the_bank() {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        for way in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let (bare, _) = gets_out(&mut sim, 0, false, way).expect("nothing is in the way");
            for layers in 1..=32 {
                let out = gets_out(&mut sim, layers, false, way);
                let (ticks, trail) = out.unwrap_or_else(|| panic!("{layers} layers stop it, {way}"));
                assert!(layers < 8 || ticks > bare, "{layers} layers: {ticks} ticks, and {bare} without");
                assert!(trail >= 2, "{layers} layers: {trail}");
            }
            assert!(gets_out(&mut sim, 24, true, way).is_none(), "it's not loose");
        }
    }
}
