//! What makes mountains more than high hills: cliffs with ledges between them, level tops, gullies, towers of rock, and
//! clefts that go right through, with bridges of rock over them.
//!
//! Rivers find their way over land without any of this, and it keeps away from them.

use crate::noise::{fractal_over, hash01, mix, noise_over, place_hash, place_hash01, smoothstep};
use crate::torus::AROUND;
use crate::variety::Form;
use glam::Vec2;

/// How high ridges are over the foot of a range, and how much higher their tops are, where land is as steep as usual.
const FOOT: f32 = 25.0;
const RIDGE: f32 = 150.0;
/// How much of a ridge is its top, where that's sharpest and broadest: 1 is as far as the foot.
const TOPS: [f32; 2] = [0.04, 0.26];
/// How far down passes between peaks go.
const PASS: f32 = 60.0;
/// How high it is from one ledge to the next, and how far up and down ledges go along a mountain.
const STEP: f32 = 24.0;
const TILT: f32 = 17.0;
/// How much of the way from one ledge to the next is cliff.
const SHEER: f32 = 0.1;
/// How much ledges rise towards the cliff behind them, of all that it's up to the next.
const LEDGE: f32 = 0.16;
/// Towers are kept apart by having at most one per square cell this wide.
const TOWER_CELL: i32 = 25;
/// The same for the pillars that they're made of.
const PILLAR: i32 = 4;
/// Half of how wide clefts are, give or take.
const NARROW: f32 = 4.5;
/// Bridges are kept apart by having at most one per square cell this wide.
const BRIDGE_CELL: i32 = 64;
// So that they're whole where the world starts over.
const _: () = assert!(AROUND % TOWER_CELL == 0 && AROUND % PILLAR == 0 && AROUND % BRIDGE_CELL == 0);
/// How thick a bridge is in the middle.
pub(crate) const THIN: f32 = 4.0;
/// The same, and how much thicker it is at its ends.
const BRIDGE: [f32; 2] = [THIN, 6.0];
/// How high one is over the bottom, at least.
const CLEAR: f32 = 16.0;

/// The land of a range, over the lowland that's around it.
#[derive(Clone, Copy)]
pub(crate) struct Mountain {
    pub rise: f32,
    /// Under a bridge, the heights between which it's open.
    pub open: Option<[f32; 2]>,
}

/// How far from the top of a ridge it is, from 0 to 1 at its foot.
fn away(seed: u32, x: f32, z: f32, form: &Form) -> f32 {
    (form.noise(seed ^ 0x52, 480.0, |seed, across| fractal_over(seed, x, z, across, 4)).abs() * 2.2).min(1.0)
}

/// How high it'd be without any of the rest. `range` is from 0, lowland, to 1, the middle of a range.
pub(crate) fn plain(seed: u32, x: f32, z: f32, range: f32, form: &Form) -> f32 {
    plain_at(range, away(seed, x, z, form), form)
}

/// The same, this far from the top of a ridge.
fn plain_at(range: f32, away: f32, form: &Form) -> f32 {
    range * form.tall * (FOOT + RIDGE * (1.0 - away).powi(2))
}

/// `lies` is for any column: `range` as in `plain`, and the form of the land.
pub(crate) fn shape(seed: u32, x: f32, z: f32, lies: impl Fn(f32, f32) -> (f32, Form)) -> Mountain {
    let here = lies(x, z);
    let (plain, rise) = whole(seed, x, z, here);
    let floor = floor(plain, &here.1);
    if rise <= floor + 6.0 {
        return Mountain { rise, open: None };
    }
    let Some(off) = cleft(seed, x, z) else { return Mountain { rise, open: None } };
    let Some(top) = bridge(seed, x, z, lies) else { return Mountain { rise: floor, open: None } };
    let ceiling = top - BRIDGE[0] - BRIDGE[1] * off * off;
    Mountain { rise: top.max(floor), open: (ceiling > floor + 1.0).then_some([floor, ceiling]) }
}

/// The bottom of clefts. It's level where they get into the mountain, and gentle ones have none.
fn floor(plain: f32, form: &Form) -> f32 {
    plain * (1.0 - 0.55 * smoothstep(45.0, 95.0, plain) * form.rugged())
}

/// How high it is as `plain`, and how high it'd be without clefts.
fn whole(seed: u32, x: f32, z: f32, (range, form): (f32, Form)) -> (f32, f32) {
    let away = away(seed, x, z, &form);
    let plain = plain_at(range, away, &form);
    // It starts gently, so that the foot is where it'd be.
    let rugged = smoothstep(14.0, 45.0, plain) * form.rugged();
    if rugged == 0.0 {
        return (plain, plain);
    }
    let noise = |salt: u32, across: f32| noise_over(seed ^ salt, x, z, across);
    let broad = mix(TOPS, smoothstep(-0.35, 0.35, noise(0x301, 400.0)));
    let ridge = ((1.0 - away) / (1.0 - broad)).min(1.0).powi(2);
    let pass = PASS * smoothstep(0.1, 0.5, noise(0x302, 210.0));
    let gully = 20.0 * smoothstep(0.16, 0.0, noise(0x303, 85.0).abs()) * smoothstep(1.0, 0.7, ridge);
    let smooth = range * form.tall * (FOOT + (RIDGE - pass) * ridge) - gully * range;

    // Not by the top, so that there's room on what's highest.
    let tower = tower(seed, x, z) * smoothstep(45.0, 60.0, smooth) * smoothstep(0.75, 0.55, ridge);
    // No higher than without ledges.
    let rise = (ledges(seed, x, z, smooth, ridge) + tower).min(range * form.tall * (FOOT + RIDGE));
    (plain, mix([plain, rise], rugged))
}

/// Make cliffs and ledges of a slope. Each cliff has gaps, in other places than the next.
fn ledges(seed: u32, x: f32, z: f32, rise: f32, ridge: f32) -> f32 {
    let noise = |salt: u32, across: f32| noise_over(seed ^ salt, x, z, across);
    // Tops are more level.
    let uneven = 1.0 - 0.8 * smoothstep(0.7, 1.0, ridge);
    let tilt = TILT * noise(0x310, 170.0) * uneven;
    // This moves cliffs back and forth, but not ledges up and down.
    let jagged = (9.0 * noise(0x311, 37.0) + 4.0 * noise(0x312, 12.0)) * uneven;
    let up = (rise + tilt + jagged) / STEP;
    let (step, along) = (up.floor(), up - up.floor());
    let salt = step as i32 as u32;
    let start = mix([0.4, 0.8], hash01(seed ^ 0x313, step as i32, 0));
    let cliff = ((along - start) / SHEER).clamp(0.0, 1.0);
    let stepped = LEDGE * along + (1.0 - LEDGE) * cliff;
    let sheer = smoothstep(-0.4, -0.1, noise(0x314 ^ (salt << 12), 110.0));
    (step + mix([along, stepped], sheer)) * STEP - tilt - jagged * (1.0 - sheer)
}

/// How high a tower of rock is here. They stand in groups, and each is a few pillars that broke off at different heights.
fn tower(seed: u32, x: f32, z: f32) -> f32 {
    let (x, z) = (x as i32, z as i32);
    let near = |v: i32, width: i32| (-1..=1).map(move |d| (v.div_euclid(width) + d) * width);
    let middle = |salt: u32, width: i32, (cell_x, cell_z): (i32, i32)| {
        let h = place_hash(seed ^ salt, cell_x, cell_z);
        (cell_x + (h % width as u32) as i32, cell_z + (h / 1024 % width as u32) as i32)
    };
    let apart = |a: (i32, i32), b: (i32, i32)| ((a.0 - b.0) as f32).hypot((a.1 - b.1) as f32);
    if noise_over(seed ^ 0x321, x as f32, z as f32, 150.0) < 0.15 {
        return 0.0;
    }
    // All of a pillar is as high.
    let pillars = near(x, PILLAR).flat_map(|px| near(z, PILLAR).map(move |pz| middle(0x324, PILLAR, (px, pz))));
    let pillar = pillars.min_by(|&a, &b| apart(a, (x, z)).total_cmp(&apart(b, (x, z)))).unwrap_or((x, z));
    let mut highest: f32 = 0.0;
    for cell in near(x, TOWER_CELL).flat_map(|cx| near(z, TOWER_CELL).map(move |cz| (cx, cz))) {
        let tower = middle(0x320, TOWER_CELL, cell);
        if noise_over(seed ^ 0x321, tower.0 as f32, tower.1 as f32, 150.0) < 0.3 {
            continue;
        }
        let size = place_hash01(seed ^ 0x322, cell.0, cell.1);
        let off = apart(tower, pillar) / (3.0 + 3.5 * size);
        if off < 1.0 {
            let broken = place_hash01(seed ^ 0x325, pillar.0, pillar.1);
            highest = highest.max((10.0 + 22.0 * size) * (1.0 - 0.6 * off * broken - 0.25 * off));
        }
    }
    highest
}

/// What clefts are along, where it's 0, and how much that changes per block.
fn line(seed: u32, x: f32, z: f32) -> (f32, Vec2) {
    let line = |x: f32, z: f32| noise_over(seed ^ 0x304, x, z, 300.0);
    let here = line(x, z);
    (here, Vec2::new(line(x + 2.0, z) - here, line(x, z + 2.0) - here) / 2.0)
}

/// How far from the middle of a cleft it is, where 1 is its wall, if it's in one.
fn cleft(seed: u32, x: f32, z: f32) -> Option<f32> {
    let (here, slope) = line(seed, x, z);
    let half = NARROW + 2.0 * noise_over(seed ^ 0x305, x, z, 28.0);
    Some(here.abs() / slope.length().max(0.002) / half).filter(|&off| off < 1.0)
}

/// How high a bridge over a cleft is, if there's one here. It's level, and as high as the lowest of what it rests on.
fn bridge(seed: u32, x: f32, z: f32, lies: impl Fn(f32, f32) -> (f32, Form)) -> Option<f32> {
    let here = Vec2::new(x, z);
    let cells = |v: f32| (-1..=1).map(move |d| ((v as i32).div_euclid(BRIDGE_CELL) + d) * BRIDGE_CELL);
    let tops =
        cells(x).flat_map(|cell_x| cells(z).map(move |cell_z| (cell_x, cell_z))).filter_map(|(cell_x, cell_z)| {
            let h = place_hash(seed ^ 0x306, cell_x, cell_z);
            let spread = BRIDGE_CELL as u32;
            let start = Vec2::new((cell_x + (h % spread) as i32) as f32, (cell_z + (h / 1024 % spread) as i32) as f32);
            // From there to the middle of the cleft.
            let mut middle = start;
            for _ in 0..4 {
                let (off, slope) = line(seed, middle.x, middle.y);
                middle -= slope * off / slope.length_squared().max(4e-6);
            }
            if middle.distance(start) > BRIDGE_CELL as f32 / 2.0 {
                return None;
            }
            let across = line(seed, middle.x, middle.y).1.normalize_or_zero();
            let wide = 2.5 + 2.0 * place_hash01(seed ^ 0x307, cell_x, cell_z);
            let to = here - middle;
            if across == Vec2::ZERO || to.dot(across.perp()).abs() > wide || to.dot(across).abs() > 2.0 * NARROW {
                return None;
            }
            let rests_on = [-1.0, 1.0].into_iter().flat_map(|side| [-wide, 0.0, wide].map(|along| (side, along)));
            let mut lowest = f32::INFINITY;
            for (side, along) in rests_on {
                let p = middle + across * side * (NARROW + 3.0) + across.perp() * along;
                // Clefts can be wider, as where they meet.
                if cleft(seed, p.x, p.y).is_some() {
                    return None;
                }
                lowest = lowest.min(whole(seed, p.x, p.y, lies(p.x, p.y)).1);
            }
            // High enough over the middle of the cleft to walk under it.
            let there = lies(middle.x, middle.y);
            let (plain, _) = whole(seed, middle.x, middle.y, there);
            Some(lowest).filter(|top| *top > floor(plain, &there.1) + CLEAR)
        });
    tops.max_by(f32::total_cmp)
}
