//! What parts of deep caves are like. Each stretch of them has a character of its own: some came down, and are full of rocks;
//! some are narrow clefts; fungi cover others; and where the ground never thaws, some are full of ice. Most are just rock.

use crate::climate::latitude_warmth;
use crate::noise::{mix, noise_over, place_hash01, smoothstep};
use glam::Vec2;
use std::f32::consts::PI;

/// About how wide one is, in blocks, and how far its edges are from where they'd be if they were straight.
const WIDE: i32 = 64;
const RAGGED: f32 = 9.0;
/// How many of them are fallen, clefts, or full of fungi.
const FALLEN: f32 = 0.2;
const CLEFTS: f32 = 0.2;
const FUNGI: f32 = 0.16;
/// How many are full of ice where the ground only just never thaws, and in the far north. `COLD` is how much warmer than
/// where the player starts that is, in degrees.
const ICE: [f32; 2] = [0.1, 0.4];
const COLD: [f32; 2] = [3.0, -12.0];
/// Rocks that came down are kept apart by having at most one per square cell this wide, and how many cells have one.
const ROCKS: i32 = 5;
const ROCKY: f32 = 0.9;
/// How much higher ice is than the floor around it on average, and by how much that differs from place to place, in blocks.
const LIES: f32 = 0.6;
const THICKER: f32 = 0.9;
/// Which of the walls ice runs down: from where on it does, and where it's as high as they are.
const RUNS_DOWN: [f32; 2] = [-0.05, 0.3];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Area {
    Plain,
    Fallen,
    Clefts,
    Fungi,
    Ice,
    /// Only ever one hall: see `depths`.
    Dripstone,
}

/// How likely one is full of ice at a z.
fn icy(z: f32) -> f32 {
    let warmth = latitude_warmth(z);
    if warmth > COLD[0] { 0.0 } else { mix(ICE, smoothstep(COLD[0], COLD[1], warmth)) }
}

/// Which one a column is in.
pub fn at(seed: u32, x: i32, z: i32) -> Area {
    let aside = |salt: u32| RAGGED * noise_over(seed ^ 0xA4EA ^ salt, x as f32, z as f32, 20.0);
    let p = Vec2::new(x as f32 + aside(1), z as f32 + aside(2));
    let cell = (p / WIDE as f32).floor().as_ivec2();
    let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (cell.x + dx, cell.y + dz)));
    let middle = |(cx, cz): (i32, i32)| {
        let random = |salt: u32| place_hash01(seed ^ 0xA4EB ^ salt << 12, cx * WIDE, cz * WIDE);
        Vec2::new(cx as f32 + random(1), cz as f32 + random(2)) * WIDE as f32
    };
    let nearest = around.map(|c| (middle(c).distance_squared(p), c)).min_by(|a, b| a.0.total_cmp(&b.0));
    let (cx, cz) = nearest.map_or((cell.x, cell.y), |n| n.1);
    let ice = icy((cz * WIDE) as f32);
    match place_hash01(seed ^ 0xA4EC, cx * WIDE, cz * WIDE) {
        r if r < ice => Area::Ice,
        r if r < ice + FALLEN => Area::Fallen,
        r if r < ice + FALLEN + CLEFTS => Area::Clefts,
        r if r < ice + FALLEN + CLEFTS + FUNGI => Area::Fungi,
        _ => Area::Plain,
    }
}

/// How high rocks lie that came down, in a column with this much room. One can always get by over them.
pub(crate) fn rocks(seed: u32, (x, z): (i32, i32), room: i32) -> i32 {
    let (cell_x, cell_z) = (x.div_euclid(ROCKS), z.div_euclid(ROCKS));
    let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (cell_x + dx, cell_z + dz)));
    let high = around.map(|(cx, cz)| {
        let random = |salt: u32| place_hash01(seed ^ 0xA4ED ^ salt << 12, cx * ROCKS, cz * ROCKS);
        if random(0) > ROCKY {
            return 0.0;
        }
        // A slab that lies at an angle.
        let middle = Vec2::new(cx as f32 + random(1), cz as f32 + random(2)) * ROCKS as f32;
        let off = Vec2::from_angle(PI * random(3)).rotate(Vec2::new(x as f32, z as f32) + 0.5 - middle);
        let half = mix([0.9, 3.8], random(4).powf(1.5));
        if off.x.abs() > half || off.y.abs() > half * mix([0.5, 0.9], random(5)) {
            return 0.0;
        }
        half * mix([0.6, 1.1], random(6)) + off.x * mix([-0.6, 0.6], random(7))
    });
    (high.fold(0.0, f32::max).round() as i32).min(room - 3).max(0)
}

/// How high ice is in a column with this much room, in layers of an eighth of a block. `lower` is how far its floor is under
/// that of what's around, on average, and `walls` how much of what's around is rock. Where one walks through, `walks`, it
/// doesn't run down walls.
pub(crate) fn ice(seed: u32, (x, z): (i32, i32), room: i32, walks: bool, (lower, walls): (f32, f32)) -> i32 {
    let (fx, fz) = (x as f32, z as f32);
    // It ran down and levelled out, so it's smoother than the rock under it.
    let deep = lower + LIES + THICKER * noise_over(seed ^ 0xA4EE, fx, fz, 13.0);
    let lies = deep.clamp(0.0, (room - 3).max(0) as f32);
    // Where water came down a wall, it froze. It doesn't touch the ceiling: that would rest on it.
    let runs = smoothstep(RUNS_DOWN[0], RUNS_DOWN[1], noise_over(seed ^ 0xA4EF, fx, fz, 8.0));
    let falls = if walks { 0.0 } else { runs * smoothstep(0.2, 0.5, walls) * (room - 1) as f32 };
    (8.0 * lies.max(falls)) as i32
}

/// How far out the walls of a hall in a cleft are, given how far off its middle a place is.
pub(crate) fn squeezed(seed: u32, middle: Vec2, p: Vec2) -> Vec2 {
    let way = cleft(seed, middle);
    let off = p - middle;
    let ahead = off.dot(way);
    middle + way * ahead * 0.75 + way.perp() * off.dot(way.perp()) * 2.4
}

/// Which way clefts go there.
fn cleft(seed: u32, middle: Vec2) -> Vec2 {
    Vec2::from_angle(PI * place_hash01(seed ^ 0xA4F0, middle.x as i32, middle.y as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Area; 5] = [Area::Plain, Area::Fallen, Area::Clefts, Area::Fungi, Area::Ice];

    fn shares(z: i32) -> [f32; 5] {
        let columns = (0..120).flat_map(|i| (0..20).map(move |j| (i * 97, z + j * 41)));
        let all: Vec<_> = columns.map(|(x, z)| at(1, x, z)).collect();
        ALL.map(|area| all.iter().filter(|&&a| a == area).count() as f32 / all.len() as f32)
    }

    #[test]
    fn there_is_some_of_each_but_ice_only_where_it_never_thaws() {
        let [start, north, south] = [0, -7000, 5000].map(shares);
        assert!(start.iter().all(|&s| s > 0.05) && start[0] < 0.6, "{start:?}");
        assert!(north[4] > 1.5 * start[4], "{north:?}");
        assert_eq!(south[4], 0.0, "{south:?}");
    }

    #[test]
    fn one_gets_by_over_rocks_and_ice() {
        for (x, z) in (0..80).flat_map(|x| (0..80).map(move |z| (x, z))) {
            let room = 2 + (x + z) % 14;
            let rocks = rocks(1, (x, z), room);
            assert!(rocks == 0 || room - rocks >= 3);
            let iced = |walks: bool| ice(1, (x, z), room, walks, ((x % 5) as f32 - 2.0, 1.0));
            assert!(iced(true) <= 8 * (room - 3).max(0));
            // Not even where it runs down a wall does it hold up the ceiling.
            assert!(iced(false) <= 8 * (room - 1));
        }
    }
}
