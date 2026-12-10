//! The world is a torus: past any side of it is the opposite one.
//!
//! Nearly everything is in coordinates that know nothing of that, and never jump: someone who walks all the way around
//! is at an x of 32,000, not back at 0. So there's no seam that anything could go wrong at. Two things make it one
//! place all the same:
//!
//! - Land is the same wherever it's asked for: what makes it, and what keeps it once it's made, `wrap` first.
//! - Everything else is where it's the closest to the player. When they've gone far enough, `Sim::turn` moves what's
//!   on the other side of the world a lap over, long before they could get there.
//!
//! `Sim::turn` goes by the types of things: all that's in a `Sim` is `Turn`, which is derived, and moves every place that
//! it finds. So what's new comes along by itself, or else doesn't compile until it's `Turn` too. What isn't a place,
//! but looks like one, has to say so:
//!
//! - `#[still]`: a direction, a speed, or where something is in a boat, or numbers that aren't anywhere.
//! - `#[squares(width)]`: places that are counted in squares that wide, not in blocks.
//!
//! What's random, but always the same in a place, uses `place_hash` and `noise_over`.

use crate::hash::{HashMap, HashSet};
use crate::{Chunk, ChunkPos, Land, Sim};
use glam::{IVec2, IVec3, Vec2, Vec3};
use std::collections::BTreeMap;
use std::hash::Hash;
use std::sync::Arc;
pub(crate) use taiga_sim_derive::Turn;

/// How far it is around the world, along x and z, in blocks.
pub const AROUND: i32 = 32_000;
/// How far the player goes before what's on the other side of the world is moved.
const FAR: f32 = 4000.0;
/// What's in such a square stays together, in blocks.
const TOGETHER: i32 = 64;
const _: () = assert!(AROUND % (2 * TOGETHER) == 0 && AROUND % crate::chunk::SIZE == 0);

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

/// Half of the world each way from a point: where things have the coordinates that are the closest to it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Window {
    /// A whole number of `TOGETHER`.
    middle: IVec2,
}

impl Default for Window {
    fn default() -> Self {
        Self { middle: IVec2::ZERO }
    }
}

impl Window {
    fn around(p: Vec3) -> Self {
        let round = |v: f32| (v / TOGETHER as f32).round() as i32 * TOGETHER;
        Self { middle: IVec2::new(round(p.x), round(p.z)) }
    }

    /// Where the middle of the world is.
    pub(crate) fn start(self) -> IVec2 {
        IVec2::ZERO.moved(self)
    }

    /// How far what's in a column has to be moved, in blocks.
    fn shift(self, x: i32, z: i32) -> IVec2 {
        let to = |v: i32, middle: i32| wrap(v - middle) + middle - v;
        IVec2::new(to(x, self.middle.x), to(z, self.middle.y))
    }
}

trait Place: Copy + PartialEq {
    fn moved(self, window: Window) -> Self;
}

impl Place for IVec3 {
    fn moved(self, window: Window) -> Self {
        let by = window.shift(self.x, self.z);
        self + IVec3::new(by.x, 0, by.y)
    }
}

/// Along x and z.
impl Place for IVec2 {
    fn moved(self, window: Window) -> Self {
        self + window.shift(self.x, self.y)
    }
}

impl Place for Vec2 {
    fn moved(self, window: Window) -> Self {
        let p = self.floor().as_ivec2();
        self + window.shift(p.x, p.y).as_vec2()
    }
}

impl Place for Vec3 {
    fn moved(self, window: Window) -> Self {
        let p = self.floor().as_ivec3();
        self + (p.moved(window) - p).as_vec3()
    }
}

impl Place for ChunkPos {
    fn moved(self, window: Window) -> Self {
        let size = crate::chunk::SIZE;
        let by = window.shift(self.x * size, self.z * size) / size;
        Self::new(self.x + by.x, self.z + by.y)
    }
}

/// What can be moved to where it's the closest to the player, with everything in it.
pub(crate) trait Turn {
    fn turn(&mut self, window: Window);
}

macro_rules! places {
    ($($place:ty)*) => {$(
        impl Turn for $place {
            fn turn(&mut self, window: Window) {
                *self = self.moved(window);
            }
        }
    )*};
}
places!(IVec2 IVec3 Vec2 Vec3 ChunkPos);

/// What isn't anywhere. `i32` isn't among them, since it may be a coordinate.
macro_rules! nowhere {
    ($($t:ty)*) => {$(
        impl Turn for $t {
            fn turn(&mut self, _: Window) {}
        }
    )*};
}
// Land is the same all the way around, and chunks don't know where they are.
nowhere!(bool u8 u32 usize i64 f32 f64 String &'static str Arc<Land> Arc<Chunk>);

impl<T: Turn> Turn for Option<T> {
    fn turn(&mut self, window: Window) {
        self.iter_mut().for_each(|v| v.turn(window));
    }
}

impl<T: Turn> Turn for Vec<T> {
    fn turn(&mut self, window: Window) {
        self.iter_mut().for_each(|v| v.turn(window));
    }
}

impl<T: Turn, const N: usize> Turn for [T; N] {
    fn turn(&mut self, window: Window) {
        self.iter_mut().for_each(|v| v.turn(window));
    }
}

impl<A: Turn, B: Turn> Turn for (A, B) {
    fn turn(&mut self, window: Window) {
        self.0.turn(window);
        self.1.turn(window);
    }
}

fn turned<T: Turn>(mut v: T, window: Window) -> T {
    v.turn(window);
    v
}

impl<K: Turn + Eq + Hash, V: Turn> Turn for HashMap<K, V> {
    fn turn(&mut self, window: Window) {
        *self = std::mem::take(self).into_iter().map(|kv| turned(kv, window)).collect();
    }
}

impl<K: Turn + Eq + Hash> Turn for HashSet<K> {
    fn turn(&mut self, window: Window) {
        *self = std::mem::take(self).into_iter().map(|k| turned(k, window)).collect();
    }
}

/// The same for what's kept by the square that it's in, in squares.
pub(crate) trait Squares {
    fn turn_squares(&mut self, width: i32, window: Window);
}

trait Square {
    fn moved_square(self, width: i32, window: Window) -> Self;
}

impl Square for (i32, i32) {
    fn moved_square(self, width: i32, window: Window) -> Self {
        debug_assert!(TOGETHER % width == 0);
        let by = window.shift(self.0 * width, self.1 * width) / width;
        (self.0 + by.x, self.1 + by.y)
    }
}

/// Cubes, rather.
impl Square for IVec3 {
    fn moved_square(self, width: i32, window: Window) -> Self {
        let (x, z) = (self.x, self.z).moved_square(width, window);
        IVec3::new(x, self.y, z)
    }
}

impl<K: Square + Eq + Hash, V: Turn> Squares for HashMap<K, V> {
    fn turn_squares(&mut self, width: i32, window: Window) {
        let all = std::mem::take(self).into_iter();
        *self = all.map(|(k, v)| (k.moved_square(width, window), turned(v, window))).collect();
    }
}

impl<K: Square + Ord, V: Turn> Squares for BTreeMap<K, V> {
    fn turn_squares(&mut self, width: i32, window: Window) {
        let all = std::mem::take(self).into_iter();
        *self = all.map(|(k, v)| (k.moved_square(width, window), turned(v, window))).collect();
    }
}

impl<K: Square + Eq + Hash> Squares for HashSet<K> {
    fn turn_squares(&mut self, width: i32, window: Window) {
        *self = std::mem::take(self).into_iter().map(|k| k.moved_square(width, window)).collect();
    }
}

impl Sim {
    /// If the player has gone far, move what's on the other side of the world to where it's the closest to them.
    pub(crate) fn turn(&mut self) {
        let middle = self.window.middle.as_vec2();
        let p = self.player.pos;
        if (Vec2::new(p.x, p.z) - middle).abs().max_element() > FAR {
            self.turn_to(Window::around(p));
        }
    }

    /// For loading: start in the middle of the world, with everything around the player.
    pub(crate) fn turn_to_player(&mut self) {
        let moved = self.player.pos.moved(Window::default());
        self.player.previous_pos += moved - self.player.pos;
        self.player.pos = moved;
        self.turn_to(Window::around(moved));
    }

    fn turn_to(&mut self, window: Window) {
        self.window = window;
        self.world.unload_far(self.player.pos);
        Turn::turn(self, window);
        self.keep_crops_loaded();
    }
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
                assert!(a.blocks() == b.blocks() && a.levels() == b.levels());
            }
        }
    }

    #[test]
    fn there_is_no_seam_in_the_land() {
        for seed in 1..4 {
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
        assert!(land.has(wrap_chunk(pos)) && land.to_write(None).2.0 == 1);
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
        sim.world.set(p + IVec3::Z, Block::Chest);
        assert!(sim.chests.entry(p + IVec3::Z).or_default().items.put(0, crate::Item::Stick, 3));
        sim.bed = Some(p);
        sim.waypoints.push(Waypoint::new(IVec2::new(p.x, p.z)));
        sim.deaths.push(IVec2::new(p.x, p.z));
        sim.sleds.push(crate::Sled::at(p.as_vec3(), 0.0));
        sim.world.courses.alter(IVec2::new(p.x, p.z), sim.time);
        sim
    }

    /// A save, in no order.
    fn lines(sim: &Sim) -> Vec<String> {
        // What isn't anywhere.
        let mut lines: Vec<_> = sim.save().lines().filter(|l| !l.starts_with("player")).map(String::from).collect();
        lines.sort();
        lines
    }

    /// What a save has that isn't in any place.
    const NOWHERE: [&str; 9] = ["ecology", "end", "grass", "seed", "selected", "taiga", "time", "vitals", "winters"];

    #[test]
    fn everything_comes_along_around_the_world() {
        let mut sim = lived_in();
        // Only what stays when the player is gone.
        sim.world.unload_far(Vec3::splat(1e5));
        let kinds = |sim: &Sim| {
            let mut kinds: Vec<_> = lines(sim).iter().map(|l| l.split(' ').next().unwrap_or("").to_string()).collect();
            kinds.dedup();
            kinds
        };
        for kind in
            ["area", "roamer", "block", "fire", "chest_slot", "bed", "waypoint", "died", "sled", "altered", "caught_up"]
        {
            assert!(kinds(&sim).contains(&kind.to_string()), "{kind}");
        }
        sim.player.velocity = Vec3::X;
        let before = lines(&sim);
        let start = sim.player.pos;
        for by in [Vec3::X * AROUND as f32, Vec3::NEG_Z * AROUND as f32] {
            let moved = |sim: &mut Sim, by: Vec3| {
                sim.player.pos += by;
                sim.turn_to(Window::around(sim.player.pos));
            };
            moved(&mut sim, by);
            let p = sim.player.pos;
            for pos in sim.world.changes.keys() {
                assert!(pos.distance_squared(ChunkPos::containing(p)) < 100);
            }
            assert!(sim.world.changes().all(|(q, _)| q.as_vec3().distance(p) < 1500.0));
            assert!(sim.animals.ecology.roamers.iter().all(|r| r.pos.distance(Vec2::new(p.x, p.z)) < 2000.0));
            assert!(sim.bed.is_some_and(|b| b.as_vec3().distance(p) < 50.0));
            assert!(sim.sleds[0].pos.distance(p) < 50.0 && sim.fires.keys().all(|f| f.as_vec3().distance(p) < 50.0));
            assert_eq!(sim.player.velocity, Vec3::X);
            // Whatever is saved, unless it isn't anywhere.
            let far: Vec<_> = lines(&sim).into_iter().filter(|l| before.contains(l)).collect();
            let nowhere = |l: &String| NOWHERE.contains(&l.split(' ').next().unwrap_or(""));
            let stayed: Vec<_> = far.iter().filter(|l| !nowhere(l)).collect();
            assert!(stayed.is_empty(), "{stayed:?}");
            moved(&mut sim, -by);
        }
        assert_eq!(sim.player.pos, start);
        // And nothing is lost on the way. Where animals are is rounded.
        assert_eq!(before.len(), lines(&sim).len());
        let same = |l: &&String| !l.starts_with("roamer") && !l.starts_with("animal") && !l.starts_with("nest");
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
                let all = (0..400).map(|i| (i * 80 - HALF, z + i % 7 * 20));
                1.0 - all.filter(|&(x, z)| generate::is_wet(seed, x, z)).count() as f32 / 400.0
            };
            let (near, far, islands, sea) = (land(5000), land(6700), land(7500), land(9500));
            assert!(near > 0.5 && far < 0.4, "{near} {far}");
            assert!((0.01..0.2).contains(&islands) && sea < 0.01, "{islands} {sea}");
        };
        std::thread::scope(|scope| {
            for seed in 1..4 {
                scope.spawn(move || check(seed));
            }
        });
    }
}
