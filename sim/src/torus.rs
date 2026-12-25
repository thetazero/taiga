//! The world is a torus: past any side of it is the opposite one.
//!
//! Every place has one set of coordinates, from -16,000 up to 16,000. Someone who walks across the seam between those is at
//! the other end of them from one step to the next, and nothing else is moved for that:
//!
//! - What moves about is at a `Point`, which wraps by itself. How far one is from another is always the short way around, and
//!   so is how far that is along x or z.
//! - A `ChunkPos` equals any other of the same chunk, and `Places` and `PlaceSet` find what's in a place by any coordinates
//!   that it could have. `settle` gives the ones that it does have.
//! - Land is the same wherever it's asked for: what makes it, and what keeps it once it's made, `wrap` first.
//!
//! A `Vec3` or `IVec3` is for what's local: how far something is from somewhere, or which way. What's counted from a place,
//! like the blocks around it, may be past the seam, and that's fine. What `IVec3`s can't do is tell how far two blocks are
//! from each other: use `off`, or `near` to have one next to the other, and `same` rather than `==`. `raw` is for what does
//! depend on where in the world it is, like climate, and for drawing. Never subtract or compare what it gives. What's to be
//! random but always the same in a place uses `place_hash` and `noise_over`.
//!
//! CI runs the tests again with the seam right where everyone starts, so what doesn't work across it fails.

use crate::ChunkPos;
use crate::chunk::SIZE;
use glam::{IVec2, IVec3};

/// How far it is around the world, along x and z, in blocks.
pub const AROUND: i32 = 32_000;
const _: () = assert!(AROUND % crate::chunk::SIZE == 0);

/// The one of the coordinates of a place that's in the middle of the world: from -16,000 up to 16,000.
pub fn wrap(v: i32) -> i32 {
    (v + AROUND / 2).rem_euclid(AROUND) - AROUND / 2
}

/// Where the coordinates of places start. Tests also run with `TAIGA_SEAM` set, which has the seam go right through where
/// everyone starts, rather than through the other side of the world: then what doesn't work across it fails there.
#[cfg(debug_assertions)]
pub fn start() -> i32 {
    static START: std::sync::LazyLock<i32> =
        std::sync::LazyLock::new(|| if std::env::var_os("TAIGA_SEAM").is_some() { 0 } else { -AROUND / 2 });
    *START
}

#[cfg(not(debug_assertions))]
#[inline]
pub fn start() -> i32 {
    -AROUND / 2
}

/// The coordinate that what's kept at a place has, of all those that it could have. `wrap` is for what's the same wherever
/// the seam is: how far it is to something, and how land is made.
pub fn settle(v: i32) -> i32 {
    let start = start();
    (v - start).rem_euclid(AROUND) + start
}

pub(crate) fn settle_chunk(pos: ChunkPos) -> ChunkPos {
    let settle = |v: i32| settle(v * SIZE).div_euclid(SIZE);
    ChunkPos::new(settle(pos.x), settle(pos.z))
}

/// How far `wrap` moves a column back, in blocks: add it to what was found there.
pub(crate) fn laps(x: i32, z: i32) -> IVec2 {
    IVec2::new(x - wrap(x), z - wrap(z))
}

/// The same as `wrap` for what's in square cells, in cells.
pub fn wrap_cell(v: i32, width: i32) -> i32 {
    debug_assert!(AROUND % width == 0);
    let around = AROUND / width;
    (v + around / 2).rem_euclid(around) - around / 2
}

pub(crate) fn wrap_chunk(pos: ChunkPos) -> ChunkPos {
    let wrap = |v| wrap_cell(v, crate::chunk::SIZE);
    ChunkPos::new(wrap(pos.x), wrap(pos.z))
}

/// The coordinate of a place that's the closest to some other.
pub fn closest(v: f32, to: f32) -> f32 {
    let around = AROUND as f32;
    v - ((v - to) / around).round() * around
}

/// The same for a place: which of those it is doesn't matter to anything, but it may to what's counted from there.
pub fn near(p: IVec3, to: IVec3) -> IVec3 {
    to + off(p, to)
}

/// How far it is to a block from another, the short way around.
pub fn off(to: IVec3, from: IVec3) -> IVec3 {
    let by = to - from;
    IVec3::new(wrap(by.x), by.y, wrap(by.z))
}

/// The same along x and z.
pub fn off_flat(to: IVec2, from: IVec2) -> IVec2 {
    let by = to - from;
    IVec2::new(wrap(by.x), wrap(by.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk_manager::generated_for_a_test;
    use crate::generate::{self, TREE_CELL};
    use crate::{Block, Chest, Input, Item, Land, Point, Sim, Weather, caves, made, rivers};
    use glam::Vec3;
    use std::sync::Arc;

    const HALF: i32 = AROUND / 2;

    #[test]
    fn it_wraps() {
        assert_eq!([0, HALF - 1, HALF, -HALF, AROUND + 5].map(wrap), [0, HALF - 1, -HALF, -HALF, 5]);
        assert_eq!(laps(HALF, -HALF - 1), IVec2::new(AROUND, -AROUND));
        assert_eq!(wrap_cell(HALF / 16, 16), -HALF / 16);
        assert_eq!(closest(15_990.0, -15_990.0), -16_010.0);
    }

    #[test]
    fn land_is_the_same_all_the_way_around() {
        for (x, z) in [(-HALF, 40), (300, -HALF), (-HALF, -HALF), (77, 6000)] {
            let pos = ChunkPos::of_block(x, z);
            for (dx, dz) in [(1, 0), (0, -1), (2, 3)] {
                let around = ChunkPos::new(pos.x + dx * AROUND / SIZE, pos.z + dz * AROUND / SIZE);
                let (a, b) = (generated_for_a_test(1, pos), generated_for_a_test(1, around));
                assert!(a.runs() == b.runs() && a.levels() == b.levels());
            }
        }
    }

    #[test]
    fn there_is_no_seam_in_the_land() {
        for seed in 1..3 {
            // How much the ground steps up and down from one row to the next.
            let steps = |at: i32, along_x: bool| {
                let ground = |v: i32, i: i32| {
                    let (x, z) = if along_x { (v, i) } else { (i, v) };
                    (generate::ground(seed, x, z), generate::level(seed, x, z), generate::is_wet(seed, x, z))
                };
                let step = |i: i32| {
                    let (a, b) = (ground(at - 1, i), ground(at, i));
                    // Nor is it where a river stops.
                    if a.2 && b.2 { (a.1 - b.1).abs() } else { (a.0 - b.0).abs() }
                };
                (-1500..1500).map(step).sum::<i32>()
            };
            for along_x in [true, false] {
                let (seam, elsewhere) = (steps(HALF, along_x), [-3, -2, 3, 4].map(|d| steps(HALF + d * 5, along_x)));
                let most = elsewhere.into_iter().max().unwrap_or(0);
                assert!(seam <= most * 5 / 4, "{seam} {elsewhere:?}");
            }
        }
    }

    #[test]
    fn what_is_found_in_the_land_is_where_it_was_asked_for() {
        let land = Land::new(1);
        let near = |p: IVec2, of: IVec2| (p - of).abs().max_element() < 4000;
        for at in [IVec2::new(HALF, 10), IVec2::new(-HALF, 10), IVec2::new(AROUND, -AROUND)] {
            let cell = at / TREE_CELL;
            let trees = (0..40).flat_map(|x| (0..40).map(move |z| (cell.x + x, cell.y + z)));
            let trees: Vec<_> = trees.filter_map(|(x, z)| land.tree(x, z).map(|t| (x, z, t))).collect();
            assert!(!trees.is_empty());
            assert!(trees.iter().all(|(x, z, t)| (t.x.div_euclid(TREE_CELL), t.z.div_euclid(TREE_CELL)) == (*x, *z)));
            let places = rivers::places(1, at.x, at.y);
            assert!(places.springs.iter().all(|s| near(IVec2::new(s.x, s.z), at)) && !places.springs.is_empty());
            for s in places.springs.iter().take(8) {
                assert_eq!(generate::ground(1, s.x, s.z), s.y);
            }
            let caves = caves::near(1, at.x - 600, at.y - 600, 1200);
            assert!(caves.iter().all(|c| near(IVec2::new(c.mouth.x, c.mouth.z), at)));
            let runs = land.terrain.runs_near(at.x, at.y, 400);
            assert!(runs.iter().all(|r| near(r.from.as_ivec2(), at)) && !runs.is_empty());
            // Lakes are the same ones, wherever they're seen from.
            let [lakes, around] = [0, AROUND].map(|by| rivers::places(1, at.x + by, at.y).lakes);
            assert!(!lakes.is_empty() && lakes.len() == around.len());
            let is_same = |(a, b): (&(i32, i32), &(i32, i32))| {
                off_flat(IVec2::from(*a), IVec2::from(*b)).abs().max_element() <= 1
            };
            assert!(lakes.iter().zip(&around).all(is_same));
        }
        // Once there's a chunk too.
        let mut world = crate::World::new(1, 1);
        let (pos, land) = (ChunkPos::of_block(HALF + 3, 10), world.land.clone());
        world.make_chunk(pos);
        assert!(land.has(wrap_chunk(pos)) && world.chunks.in_memory().count() == 1);
        assert!(world.trees_in_chunk(pos).iter().all(|t| ChunkPos::of_block(t.x, t.z) == pos));
        assert_eq!(land.top(HALF + 5, 12), land.top(5 - HALF, 12));
    }

    #[test]
    fn weather_is_the_same_all_the_way_around() {
        for hour in 0..200 {
            let weather = Weather::new(3, f64::from(hour) * 500.0);
            for p in [Vec3::new(-16_000.0, 60.0, 5.0), Vec3::new(700.0, 60.0, -16_000.0)] {
                let around = p + Vec3::new(AROUND as f32, 0.0, -AROUND as f32);
                let (a, b) = (weather.at(p), weather.at(around));
                assert!(
                    (a.temperature - b.temperature).abs() < 0.01 && (a.precipitation - b.precipitation).abs() < 0.01
                );
            }
        }
    }

    /// With a house, and a chest with something in it.
    fn lived_in() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        let home = sim.player.pos.floor().as_ivec3() + IVec3::new(4, 0, 2);
        sim.world.set(home, Block::Planks);
        sim.world.set(home + IVec3::X, Block::of_fire(3000.0));
        sim.fires.insert(home + IVec3::X, 3000.0);
        sim.world.set(home + IVec3::Z, Block::Chest);
        sim.chests.insert(home + IVec3::Z, filled());
        sim.sleds.push(crate::Sled::at(home.as_vec3() + Vec3::new(0.5, 0.0, 3.5), 0.0));
        (sim, home)
    }

    fn filled() -> Chest {
        let mut chest = Chest::default();
        chest.items.add(Item::Block(Block::Planks), 7);
        chest
    }

    /// Wherever someone is who comes to a house, also after loading it.
    fn assert_is_home(sim: &Sim, home: IVec3) {
        let by = (sim.player.pos - Point::from(home.as_vec3())).length();
        assert!(by < 20.0, "{by} away");
        // As it's seen from where they are.
        let home = near(home, sim.player.pos.floor().as_ivec3());
        assert_eq!(
            [0, 1].map(|x| sim.world.at(home + IVec3::X * x)),
            [Some(Block::Planks), Some(Block::of_fire(3000.0))]
        );
        assert!(sim.fires.contains_key(&(home + IVec3::X)), "{:?}", sim.fires);
        assert_eq!(sim.world.at(home + IVec3::Z), Some(Block::Chest));
        assert_eq!(sim.chests.get(&(home + IVec3::Z)).map(|c| &c.items), Some(&filled().items));
        assert!(sim.sleds[0].pos.distance(sim.player.pos) < 20.0);
        assert_eq!((sim.chests.len(), sim.fires.len(), sim.sleds.len()), (1, 1, 1));
    }

    #[test]
    fn everything_is_where_it_was_all_the_way_around_the_world() {
        let (mut sim, home) = lived_in();
        let start = sim.player.pos;
        for by in [IVec3::X, IVec3::NEG_Z, IVec3::new(-2, 0, 1)].map(|by| (by * AROUND).as_vec3()) {
            // Land isn't loaded anew either: it's still there.
            let loaded = sim.world.chunks.count();
            (sim.player.pos, sim.player.previous_pos) = (start + by, start + by);
            assert_is_home(&sim, home);
            (0..20).for_each(|_| sim.tick(&Input::default()));
            assert_is_home(&sim, home);
            assert_eq!(sim.world.chunks.count(), loaded);
            assert!(sim.player.pos.distance(start) < 1.0 && sim.player.pos.x == start.x + by.x);
            let loaded = made::load(&sim.save(), 2).expect("it can be loaded");
            assert_is_home(&loaded, home);
        }
    }

    #[test]
    fn a_house_is_still_there_after_going_around_the_world() {
        let mut sim = Sim::on_land(Arc::new(Land::new(1)), 1);
        (sim.animals.spawning, sim.flows, sim.collapses) = (false, false, false);
        // Right by where coordinates wrap.
        let home = IVec3::new(-HALF, 200, 8);
        for x in [-1, 0] {
            sim.world.set(home + IVec3::X * x, Block::Chest);
            sim.chests.insert(home + IVec3::X * x, filled());
        }
        let there = |sim: &mut Sim, x: i32| {
            sim.player.pos = Vec3::new(x as f32, 220.0, 8.0).into();
            sim.tick(&Input::default());
        };
        let is_there = |sim: &mut Sim| {
            let here = near(home, sim.player.pos.floor().as_ivec3());
            sim.world.prepare(here.x, here.z);
            sim.world.prepare(here.x - 1, here.z);
            let is_there = |p: IVec3| {
                sim.world.at(p) == Some(Block::Chest) && sim.chests.get(&p).is_some_and(|c| c.items == filled().items)
            };
            is_there(here) && is_there(here - IVec3::X) && sim.chests.len() == 2
        };
        // Westward, as if they ran, and on past it.
        for x in (-HALF - AROUND - 40..=-HALF + 40).rev().step_by(1000) {
            there(&mut sim, x);
        }
        there(&mut sim, home.x - AROUND + 5);
        assert!(is_there(&mut sim));
        // Saving and loading far from it makes no difference.
        there(&mut sim, -2 * AROUND);
        let mut sim = Sim::load(&sim.save(), 1).expect("it can be loaded");
        assert!((sim.player.pos.x - 0).abs() < 100.0);
        there(&mut sim, HALF - 5);
        assert!(is_there(&mut sim));
    }

    #[test]
    fn it_gets_colder_to_the_north_and_warmer_to_the_south() {
        let at = |z: i32| crate::climate::latitude(z as f32);
        assert!((at(-8000) + 1.0).abs() < 1e-3 && (at(8000) - 1.0).abs() < 1e-3);
        assert!(at(0).abs() < 1e-3 && at(HALF).abs() < 1e-3);
        assert!((-8000..8000).step_by(100).all(|z| at(z) < at(z + 100)));
        // The shore is about 6000 blocks south of the start. There are islands past it, and then open sea.
        let check = |seed: u32| {
            let land = |z: i32| {
                let all = (0..200).map(|i| (i * 160 - HALF, z + i % 7 * 20));
                1.0 - all.filter(|&(x, z)| generate::glimpse(seed, x, z).is_wet()).count() as f32 / 200.0
            };
            let (near, far, islands, sea) = (land(5000), land(6700), land(7500), land(9500));
            assert!(near > 0.5 && far < 0.4, "{near} {far}");
            assert!((0.01..0.3).contains(&islands) && sea < 0.02, "{islands} {sea}");
        };
        check(1);
    }
}
