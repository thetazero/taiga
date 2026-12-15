//! The world is a torus: past any side of it is the opposite one.
//!
//! Places have as many coordinates as there are ways around the world to them, and all of those are the same place. Someone
//! who walks all the way around is at an x of 32,000, not back at 0, so coordinates never jump. Nothing is ever moved to
//! be near anyone either:
//!
//! - Land is the same wherever it's asked for: what makes it, and what keeps it once it's made, `wrap` first.
//! - A `ChunkPos` equals any other of the same chunk, and `Places` and `PlaceSet` find what's in a place by any of its
//!   coordinates. So what's kept by those is there however the player comes.
//! - What moves about is at a `Point`. How far one is from another is always the short way around.
//!
//! So what's new only has to keep to these types. What they can't do is tell how far two blocks are from each other: if
//! those may be known from different ways around, use `off`, or `near` to have one next to the other, and `same` rather
//! than `==`. What's to be random but always the same in a place uses `place_hash` and `noise_over`.

use crate::ChunkPos;
use crate::Point;
use glam::{IVec2, IVec3};

/// How far it is around the world, along x and z, in blocks.
pub const AROUND: i32 = 32_000;
const _: () = assert!(AROUND % crate::chunk::SIZE == 0);

/// The one of the coordinates of a place that's in the middle of the world: from -16,000 up to 16,000.
pub fn wrap(v: i32) -> i32 {
    (v + AROUND / 2).rem_euclid(AROUND) - AROUND / 2
}

/// How far `wrap` moves a column back, in blocks: add it to what was found there.
pub(crate) fn laps(x: i32, z: i32) -> IVec2 {
    IVec2::new(x - wrap(x), z - wrap(z))
}

/// The same for what's in square cells, in cells.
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
    use crate::chunk::SIZE;
    use crate::generate::{self, TREE_CELL};
    use crate::{Block, Input, Land, Waypoint, Weather, caves, made, rivers};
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
                let (a, b) = (generate::generate(1, pos), generate::generate(1, around));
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
            let id = land.terrain.basin(at.x, at.y);
            assert!(near(IVec2::from(id), at));
            assert!(land.terrain.stretches(id).iter().all(|s| near(s.from.as_ivec2(), at)));
            // It's a basin that's kept once, wherever it's seen from.
            let around = land.terrain.basin(at.x + AROUND, at.y);
            assert_eq!(around, (id.0 + AROUND, id.1));
        }
        // Once it's been made too.
        let pos = ChunkPos::of_block(HALF + 3, 10);
        land.make(pos);
        assert!(land.has(wrap_chunk(pos)) && land.take_unsaved(true).len() == 1);
        assert!(land.generated_trees(pos).iter().all(|t| ChunkPos::of_block(t.x, t.z) == pos));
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

    /// With all kinds of things in it.
    fn lived_in() -> Sim {
        let mut sim = made::sim(1, 2);
        (0..200).for_each(|_| sim.tick(&Input::default()));
        let p = sim.player.pos.floor().as_ivec3() + IVec3::new(4, 0, 2);
        sim.world.set(p, Block::Planks);
        sim.world.set(p + IVec3::X, Block::Campfire);
        sim.fires.insert(p + IVec3::X, 300.0);
        sim.bed = Some(p);
        sim.waypoints.push(Waypoint::new(IVec2::new(p.x, p.z)));
        sim.deaths.push(IVec2::new(p.x, p.z));
        sim.sleds.push(crate::Sled::at(p.as_vec3(), 0.0));
        sim.walkers.push(crate::Walker { formed: 1.0, ..crate::Walker::at(p.as_vec3()) });
        sim.world.courses.alter(IVec2::new(p.x, p.z), sim.time);
        sim
    }

    /// A save, in no order.
    fn lines(sim: &Sim) -> Vec<String> {
        let mut save = sim.save();
        // What isn't anywhere.
        (save.state.pos, save.state.bed) = (Vec3::ZERO, None);
        save.lines()
    }

    #[test]
    fn everything_comes_along_around_the_world() {
        let mut sim = lived_in();
        // Only what stays when the player is gone.
        sim.world.unload_far(&[ChunkPos::containing(Vec3::splat(1e5))]);
        let kinds = |sim: &Sim| {
            let mut kinds: Vec<_> = lines(sim).iter().map(|l| l.split(' ').next().unwrap_or("").to_string()).collect();
            kinds.dedup();
            kinds
        };
        for kind in ["areas", "roamers", "chunk", "fires", "waypoints", "deaths", "sleds", "walkers", "altered"] {
            assert!(kinds(&sim).contains(&kind.to_string()), "{kind}");
        }
        let before = lines(&sim);
        let start = sim.player.pos;
        for by in [Vec3::X * AROUND as f32, Vec3::NEG_Z * AROUND as f32] {
            let moved = |sim: &mut Sim, by: Vec3| {
                sim.player.pos += by;
                sim.turn_to(Window::around(sim.player.pos));
            };
            moved(&mut sim, by);
            let p = sim.player.pos;
            for pos in sim.world.changed.keys() {
                assert!(pos.distance_squared(ChunkPos::containing(p)) < 100);
            }
            assert!(sim.world.changes().all(|(q, _)| q.as_vec3().distance(p) < 1500.0));
            assert!(sim.animals.ecology.roamers.iter().all(|r| r.pos.distance(Vec2::new(p.x, p.z)) < 2000.0));
            assert!(sim.bed.is_some_and(|b| b.as_vec3().distance(p) < 50.0));
            assert!(sim.sleds[0].pos.distance(p) < 50.0 && sim.fires.keys().all(|f| f.as_vec3().distance(p) < 50.0));
            let far: Vec<_> = lines(&sim).into_iter().filter(|l| before.contains(l)).collect();
            for kind in ["areas", "waypoints", "deaths", "sleds", "walkers", "fires", "altered", "burrows"] {
                assert!(!far.iter().any(|l| l.split(' ').next() == Some(kind)), "{kind} stayed: {far:?}");
            }
            moved(&mut sim, -by);
        }
        assert_eq!(sim.player.pos, start);
        // And nothing is lost on the way. Where animals are is rounded.
        assert_eq!(before.len(), lines(&sim).len());
        let same = |l: &&String| !["roamers", "animals", "nests"].iter().any(|kind| l.starts_with(kind));
        assert!(before.iter().filter(same).eq(lines(&sim).iter().filter(same)));
    }

    #[test]
    fn a_house_is_still_there_after_walking_around_the_world() {
        let mut sim = Sim::on_land(Arc::new(Land::new(1)), 1);
        (sim.animals.spawning, sim.flows, sim.collapses) = (false, false, false);
        let home = IVec3::new(8 - HALF, 200, 8);
        sim.world.set(home, Block::Planks);
        // Westward: in steps, as if they ran.
        let mut seen = false;
        for x in (-HALF - 400..=HALF + 400).rev().step_by(1000) {
            sim.player.pos = Vec3::new(x as f32, 220.0, 8.0);
            sim.turn();
        }
        for by in [0, -AROUND, AROUND] {
            let at = home + IVec3::X * by;
            if sim.player.pos.distance(at.as_vec3()) < 2000.0 {
                sim.world.prepare(at.x, at.z);
                seen = sim.world.at(at) == Some(Block::Planks);
            }
        }
        assert!(seen);
        // It's the same after loading, in the middle of the world.
        let loaded = Sim::load(&sim.save(), 1).expect("it can be loaded");
        assert!(loaded.player.pos.x.abs() <= HALF as f32);
        let near = |(p, b): (IVec3, Block)| b == Block::Planks && p.as_vec3().distance(loaded.player.pos) < 2000.0;
        assert!(loaded.world.changes().any(near));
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
                1.0 - all.filter(|&(x, z)| generate::is_wet(seed, x, z)).count() as f32 / 200.0
            };
            let (near, far, islands, sea) = (land(5000), land(6700), land(7500), land(9500));
            assert!(near > 0.5 && far < 0.4, "{near} {far}");
            assert!((0.01..0.2).contains(&islands) && sea < 0.01, "{islands} {sea}");
        };
        check(1);
    }
}
