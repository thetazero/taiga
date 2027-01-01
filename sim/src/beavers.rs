//! Beavers: they live at lakes and rivers, go in and out of the water, and flee into it.

use crate::animals::{Animal, Kind};
use crate::heading::ahead;
use crate::noise::Random;
use crate::paths::{self, Aim};
use crate::{Block, Flat, Point, World};
use glam::{IVec3, Vec3};
use std::f32::consts::TAU;

/// How far their feet are above the bottom of the topmost block of water while they swim: their back is out of it.
const FLOATS: f32 = 0.54;
/// How far from water they eat.
const EATS: f32 = 10.0;
/// How far ahead they look for water and land, in blocks.
const LOOKS: [f32; 4] = [2.0, 5.0, 10.0, 20.0];
/// In how many directions.
const WAYS: usize = 16;
/// Seconds until they go another way while they flee.
const FLEEING_TURNS: f32 = 0.6;

/// How much one that's going somewhere likes the way there, of how it likes a bit of water.
const GOES_ON: f32 = 6.0;
/// Every way, as a heading.
fn ways() -> impl Iterator<Item = f32> {
    (0..WAYS).map(|i| i as f32 / WAYS as f32 * TAU)
}

impl World {
    /// Whether there's a lake or river in a column, also if it's frozen.
    fn is_lake(&self, p: Point) -> bool {
        let p = p.floor().as_ivec3();
        self.is_wet_at(self.surface_in(p.x, p.z))
    }

    /// Whether beavers get as far as this from water.
    pub(crate) fn is_by_water(&self, p: IVec3) -> bool {
        let p = p.as_vec3() + 0.5;
        ways().any(|way| [0.25, 0.5, 1.0].iter().any(|far| self.is_lake(Point::from(p + ahead(way) * EATS * far))))
    }

    /// Somewhere for a beaver or a goose to swim, in a column.
    pub fn place_to_float(&self, at: Flat) -> Option<Point> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        // Not under a block that's in the water, which may be in ice.
        let p = self.surface_in(x, z);
        let wet = self.at(p).is_some_and(Block::is_water);
        wet.then(|| p.as_vec3() + Vec3::new(0.5, FLOATS, 0.5)).map(Point::from)
    }
}

impl Animal {
    /// How fast it goes up in water, where it's in this cell.
    pub(crate) fn float(&self, world: &World, cell: IVec3) -> f32 {
        let under = world.has_water(cell + IVec3::Y);
        let level = if under { f32::INFINITY } else { cell.y as f32 + world.fill(cell) - crate::water::FULL + FLOATS };
        ((level - self.pos.y) * 5.0).clamp(-1.5, 1.5)
    }

    /// The way that scores the most.
    fn best_way(score: impl Fn(f32) -> f32, random: &mut Random) -> Option<f32> {
        let scored = ways().map(|way| (score(way) + random.next(), way));
        scored.max_by(|a, b| a.0.total_cmp(&b.0)).map(|best| best.1)
    }

    /// Go in and out of the water.
    pub(crate) fn wander_by_water(&mut self, world: &World, ticks: u32, speed: f32, random: &mut Random) -> Vec3 {
        if self.sets_off(ticks) {
            let on = self.bound.map(|_| ahead(self.way_on(0.0, random)));
            let here = world.is_lake(self.pos);
            let near = |far: f32| ways().any(|way| world.is_lake(self.pos + ahead(way) * far) != here);
            // Where it's far from the shore, it goes back there.
            let strayed = !LOOKS[..3].iter().any(|&far| near(far));
            // Geese are mostly on the water.
            let wet = if self.kind == Kind::Goose { 0.85 } else { 0.5 };
            let to_water = if strayed { !here || self.kind == Kind::Goose } else { random.next() < wet };
            let score = |way: f32| {
                let there = LOOKS.iter().filter(|&&far| world.is_lake(self.pos + ahead(way) * far) == to_water);
                2.0 * there.count() as f32
                    + 0.5 * ahead(way).dot(ahead(self.heading))
                    + on.map_or(0.0, |on| GOES_ON * ahead(way).dot(on))
            };
            self.heading = Self::best_way(score, random).unwrap_or(self.heading);
            self.stroll(world, ticks, random);
        }
        self.walk(world, speed)
    }

    /// Get into water, or farther out, and away from something.
    pub(crate) fn flee_to_water(&mut self, world: &World, away: Vec3, speed: f32, random: &mut Random) -> Vec3 {
        self.until_turn -= self.since_it_decided();
        if !self.is_under_way(Aim::Away) || self.until_turn <= 0.0 {
            let way_off = away.with_y(0.0).normalize_or_zero();
            let score = |way: f32| {
                let wet = LOOKS.iter().filter(|&&far| world.is_lake(self.pos + ahead(way) * far)).count();
                wet as f32 + 2.5 * ahead(way).dot(way_off)
            };
            self.heading = Self::best_way(score, random).unwrap_or(self.heading);
            let (pos, way) = (self.pos, ahead(self.heading));
            let gait = self.gait().fleeing(Point::from(pos - away.into()), pos);
            self.pick(world, &gait, Aim::Away, u32::MAX, |p, far| (paths::center(p) - pos).dot(way) - 0.3 * far);
            self.until_turn = FLEEING_TURNS;
        }
        self.walk(world, speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::PlaceSet;
    use crate::{Sim, made};

    /// How many ticks it takes a beaver to get out of a pool, with this many layers of snow on its banks. Only the beaver moves, so nothing depends on what else happens in a world.
    fn gets_out(sim: &mut Sim, layers: i32, packed: bool, way: Vec3) -> Option<u32> {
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
                _ if packed && layers >= y * 8 => Block::PackedSnow,
                _ => Block::of_snow((layers - (y - 1) * 8).clamp(0, 8) as u8),
            };
            sim.world.set(surface + column + IVec3::Y * y, block);
        }
        let mut beaver = Animal::at(Kind::Beaver, surface.as_vec3() + Vec3::new(0.5, FLOATS, 0.5));
        (1..60 * 60).find(|_| {
            sim.ticks += 1;
            beaver.step(&sim.world, way * 1.5, true);
            (beaver.pos - surface.as_vec3().into() - 0.5).dot(way) > 4.0
        })
    }

    #[test]
    fn beavers_get_through_snow_on_the_bank() {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        for way in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let bare = gets_out(&mut sim, 0, false, way).expect("nothing is in the way");
            for layers in 1..=32 {
                let out = gets_out(&mut sim, layers, false, way);
                let ticks = out.unwrap_or_else(|| panic!("{layers} layers stop it, {way}"));
                assert!(layers < 8 || ticks > bare, "{layers} layers: {ticks} ticks, and {bare} without");
            }
            assert!(gets_out(&mut sim, 24, true, way).is_none(), "it's not loose");
        }
    }

    /// A pool with a bank all around it, made of these blocks from the pool's topmost water up.
    fn pool(sim: &mut Sim, bank: [Block; 3]) -> Point {
        let surface = IVec3::Y * made::GROUND;
        for column in (-6..=6).flat_map(|x| (-6..=6).map(move |z| IVec3::new(x, 0, z))) {
            let is_pool = column.abs().max_element() <= 1;
            for y in -3..=5 {
                let block = match y {
                    -3 => Block::Stone,
                    _ if is_pool && y <= 0 => Block::Water,
                    _ if is_pool => Block::Air,
                    ..=-1 => Block::Stone,
                    _ => bank.get(y as usize).copied().unwrap_or_default(),
                };
                sim.world.set(surface + column + IVec3::Y * y, block);
            }
        }
        Point::from(surface.as_vec3() + Vec3::new(0.5, FLOATS, 0.5))
    }

    /// All that walk.
    fn walkers() -> impl Iterator<Item = Kind> {
        Kind::ALL.into_iter().filter(|kind| !kind.swims() && !kind.flies())
    }

    /// Whether one swims there, sees a way out of the pool, and whether it gets out if it only swims at the bank.
    fn sees_and_gets_out(sim: &Sim, kind: Kind, from: Point, up: i32) -> (bool, bool) {
        let sees = sees_out(sim, kind, from, up);
        (sees, gets_out_by(sim, kind, from, Vec3::X))
    }

    fn sees_out(sim: &Sim, kind: Kind, from: Point, up: i32) -> bool {
        let out = PlaceSet::from_iter([from.floor().as_ivec3() + IVec3::new(4, up, 0)]);
        Animal::at(kind, from).could_reach(&sim.world, &out)
    }

    /// Whether it gets out if it only swims this way, and jumps where it can.
    fn gets_out_by(sim: &Sim, kind: Kind, from: Point, way: Vec3) -> bool {
        let mut animal = Animal::at(kind, from);
        (0..300).any(|_| {
            animal.step(&sim.world, way * 1.5, true);
            (animal.pos - from).with_y(0.0).abs().max_element() > 3.0
        })
    }

    #[test]
    fn all_get_out_of_water_a_block_below_the_land() {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        let from = pool(&mut sim, [Block::Stone, Block::Stone, Block::Air]);
        for kind in walkers() {
            assert_eq!(sees_and_gets_out(&sim, kind, from, 2), (true, true), "{kind:?}");
        }
        // Also as it goes about by itself.
        let (mut beaver, mut random) = (Animal::at(Kind::Beaver, from), Random(1));
        let gets_out = (0..60 * 60).any(|tick| {
            let wanted = beaver.wander(&sim.world, tick, 1.5, &mut random);
            let hops = beaver.hops;
            beaver.step(&sim.world, wanted, hops);
            beaver.on_ground && beaver.pos.y > from.y + 1.0
        });
        assert!(gets_out);
        assert!(Animal::at(Kind::Beaver, from).strolls(&sim.world) > beaver.strolls(&sim.world), "it swims faster");
    }

    #[test]
    fn fences_by_the_water_and_in_it_keep_those_that_they_keep_on_land() {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        let kept = || walkers().filter(|kind| Animal::at(*kind, Vec3::ZERO).leaps() < 1.5);
        let from = pool(&mut sim, [Block::Stone, Block::Fence, Block::Air]);
        for kind in kept() {
            assert_eq!(sees_and_gets_out(&sim, kind, from, 1), (false, false), "{kind:?}");
        }
        // There's land all around the fence, a block lower than its top.
        let from = pool(&mut sim, [Block::Stone, Block::Air, Block::Air]);
        for (x, z) in (-2..=2_i32).flat_map(|x| (-2..=2_i32).map(move |z| (x, z))) {
            if x.abs().max(z.abs()) == 2 {
                sim.world.set(from.floor().as_ivec3() + IVec3::new(x, 0, z), Block::Fence);
            }
        }
        for kind in walkers() {
            let is_kept = kept().any(|k| k == kind);
            assert_eq!(sees_and_gets_out(&sim, kind, from, 1), (!is_kept, !is_kept), "{kind:?}");
        }
    }

    /// Have a pool be one block deep, and this full, in sixteenths. Returns where one stands on the bottom.
    fn make_shallow(sim: &mut Sim, from: Point, fill: u8) -> Point {
        let bed = from.floor().as_ivec3();
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            sim.world.set(bed + IVec3::new(x, -1, z), Block::Stone);
            sim.world.set_fill(bed + IVec3::new(x, 0, z), Some(fill));
        }
        from + Vec3::NEG_Y * (FLOATS - 0.01)
    }

    #[test]
    fn a_fence_keeps_those_that_it_keeps_on_land_however_deep_the_water_beside_it_is() {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        let pool = pool(&mut sim, [Block::Fence, Block::Air, Block::Air]);
        for fill in 1..=14 {
            let from = make_shallow(&mut sim, pool, fill);
            for kind in walkers().filter(|kind| Animal::at(*kind, Vec3::ZERO).leaps() < 1.5) {
                assert!(!sees_out(&sim, kind, from, 1), "{kind:?} sees a way over, {fill}/16 full");
                for way in [Vec3::X, Vec3::new(0.8, 0.0, 0.6), Vec3::new(0.7, 0.0, 0.7)] {
                    assert!(!gets_out_by(&sim, kind, from, way), "{kind:?} gets over, {fill}/16 full, {way}");
                }
            }
        }
    }

    #[test]
    fn from_the_bottom_of_shallow_water_nobody_tries_a_bank_two_blocks_high() {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        let pool = pool(&mut sim, [Block::Stone, Block::Stone, Block::Air]);
        let from = make_shallow(&mut sim, pool, 6);
        assert!(walkers().all(|kind| !sees_out(&sim, kind, from, 2)));
    }
}
