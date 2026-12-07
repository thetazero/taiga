//! The taiga: forest, bogs, lakes, rivers, and mountains with snow on top.
//! A chunk depends only on the seed and its position.

use crate::Block;
use crate::caves;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::noise::{fractal, hash, hash01, noise, smoothstep};
use glam::IVec3;

/// The y of the highest water block.
pub const WATER_LEVEL: i32 = 48;
/// Trees are kept apart by standing at most one per square cell this wide.
pub const TREE_CELL: i32 = 4;
/// How far leaves reach sideways from a trunk.
const TREE_REACH: i32 = 3;

/// How much of the ground under trees has sticks on it.
const STICKS: f32 = 0.05;

/// Above this much over the water, steep ground is bare rock.
pub(crate) const ROCKY: i32 = 14;
/// Roughly how far over the water it's too high for trees.
const TREE_LINE: f32 = 78.0;

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The y of the highest ground block in a column.
pub fn ground(seed: u32, x: i32, z: i32) -> i32 {
    height(seed, x, z) as i32 + salt(seed, x, z)
}

/// Outcrops of rock salt are kept apart by having at most one per square cell this wide.
const SALT_CELL: i32 = 72;
/// How far one reaches from its middle.
const SALT_REACH: i32 = 3;

/// How far rock salt sticks out of the ground in a column: 0 if there's none.
fn salt(seed: u32, x: i32, z: i32) -> i32 {
    let (cell_x, cell_z) = (x.div_euclid(SALT_CELL), z.div_euclid(SALT_CELL));
    let h = hash(seed ^ 0x5A17, cell_x, cell_z);
    let spread = (SALT_CELL - 2 * SALT_REACH) as u32;
    let (middle_x, middle_z) = (
        cell_x * SALT_CELL + SALT_REACH + (h % spread) as i32,
        cell_z * SALT_CELL + SALT_REACH + (h / 1024 % spread) as i32,
    );
    let distance = ((x - middle_x) as f32).hypot((z - middle_z) as f32);
    let ragged = hash01(seed ^ 0x5A18, x, z);
    if distance + ragged > SALT_REACH as f32 {
        return 0;
    }
    // Neither in water or bogs, nor up on mountains.
    let up = height(seed, middle_x, middle_z) as i32 - WATER_LEVEL;
    if !(4..40).contains(&up) || height(seed, x, z) as i32 - WATER_LEVEL < 3 {
        return 0;
    }
    // Sheer, so that snow doesn't hide it.
    if distance < 1.5 { 3 + (ragged * 2.0) as i32 } else { 2 + (ragged * 2.0) as i32 }
}

fn height(seed: u32, x: i32, z: i32) -> f32 {
    let (x, z) = (x as f32, z as f32);
    // All relative to the water.
    let mut height = 9.0 + fractal(seed, x / 130.0, z / 130.0, 4) * 14.0;

    // With ridges along them.
    let range = range(seed, x, z);
    if range > 0.0 {
        let ridge = 1.0 - (fractal(seed ^ 0x52, x / 480.0, z / 480.0, 4).abs() * 2.2).min(1.0);
        height += range * (25.0 + 150.0 * ridge * ridge);
    }

    let bog = bog(seed, x, z);
    if bog > 0.0 {
        // Pools in the middle of it, and away from those, so that they're easy to get out of, hummocks.
        let wet = noise(seed ^ 0xB07, x / 17.0, z / 17.0);
        let pool = smoothstep(0.22, 0.4, wet) * smoothstep(POOLS, 1.0, bog);
        let hummock = smoothstep(0.1, -0.1, wet) * noise(seed ^ 0xB08, x / 9.0, z / 9.0).max(0.0);
        let flat = mix(0.6 + 1.2 * hummock, -3.5, pool);
        height = mix(height, flat, bog);
    }

    let lake = smoothstep(0.22, 0.42, lake(seed, x, z)) * (1.0 - range);
    height = mix(height, -10.0, lake);

    // Rivers run level with the lakes, so they cut valleys through the ranges.
    let valley = 32.0 + 150.0 * range;
    height = mix(-5.0, height, smoothstep(0.0, valley, river_distance(seed, x, z)));

    (WATER_LEVEL as f32 + height).clamp(8.0, HEIGHT as f32 - 24.0)
}

/// Ranges of mountains, 0 (lowland) to 1 (the middle of one).
fn range(seed: u32, x: f32, z: f32) -> f32 {
    smoothstep(0.02, 0.42, fractal(seed ^ 0x51, x / 1000.0, z / 1000.0, 2))
}

/// How much of a lake there'd be in lowland: there is one from 0.22.
fn lake(seed: u32, x: f32, z: f32) -> f32 {
    fractal(seed ^ 0x1A, x / 380.0, z / 380.0, 2)
}

/// How boggy it is, 0 to 1: in lowland that's hardly hilly, away from rivers and lakes.
fn bog(seed: u32, x: f32, z: f32) -> f32 {
    let mut bog = smoothstep(0.0, 0.22, fractal(seed ^ 0xB06, x / 260.0, z / 260.0, 2));
    if bog > 0.0 {
        bog *= smoothstep(0.1, 0.0, range(seed, x, z));
        bog *= smoothstep(0.2, 0.05, lake(seed, x, z));
        // The hills there'd be.
        bog *= smoothstep(0.45, 0.15, noise(seed, x / 130.0, z / 130.0));
    }
    if bog > 0.0 {
        bog *= smoothstep(40.0, 90.0, river_distance(seed, x, z));
    }
    bog
}

/// From how boggy on it's a bog, and from where on that has pools. In between, it keeps them from other water.
const BOG: f32 = 0.9;
const POOLS: f32 = 0.96;

/// About how far it is to the middle of the nearest river, for those nearby.
fn river_distance(seed: u32, x: f32, z: f32) -> f32 {
    // Bend space, so that rivers wind.
    let bend = |salt| fractal(seed ^ salt, x / 120.0, z / 120.0, 2) * 30.0;
    let (x, z) = (x + bend(0x2B), z + bend(0x2C));
    // A river follows a contour of smooth noise; how fast the noise changes tells how far that is.
    let level = |x: f32, z: f32| noise(seed ^ 0x21, x / 700.0, z / 700.0) - 0.12;
    let here = level(x, z);
    let slope = (level(x + 4.0, z) - here).hypot(level(x, z + 4.0) - here) / 4.0;
    here.abs() / slope.max(0.001)
}

/// How much the ground rises over four blocks.
fn steepness(seed: u32, x: i32, z: i32) -> f32 {
    let dx = height(seed, x + 2, z) - height(seed, x - 2, z);
    let dz = height(seed, x, z + 2) - height(seed, x, z - 2);
    dx.abs().max(dz.abs())
}

/// The top block of a column, and the block just under it.
fn surface(seed: u32, x: i32, z: i32, y: i32) -> (Block, Block) {
    if salt(seed, x, z) > 0 {
        return (Block::RockSalt, Block::RockSalt);
    }
    let (fx, fz) = (x as f32, z as f32);
    let patch = fractal(seed ^ 0xA7, fx / 24.0, fz / 24.0, 2);
    let above_water = y - WATER_LEVEL;
    let bog = if above_water <= 1 { bog(seed, fx, fz) } else { 0.0 };
    let boggy = bog > if above_water < 0 { POOLS } else { BOG };
    if boggy {
        return if above_water < 0 { (Block::Peat, Block::Peat) } else { (Block::BogMoss, Block::Peat) };
    }
    if above_water < 0 {
        match patch {
            p if p > 0.1 => (Block::Clay, Block::Clay),
            p if p < -0.25 => (Block::Gravel, Block::Gravel),
            _ => (Block::Mud, Block::Mud),
        }
    } else if above_water <= 1 && patch < 0.25 {
        // Banks: mostly mud, with clay and gravel showing through.
        match patch {
            p if p > 0.1 => (Block::Clay, Block::Clay),
            p if p < -0.3 => (Block::Gravel, Block::Gravel),
            _ => (Block::Mud, Block::Dirt),
        }
    } else if above_water > ROCKY && steepness(seed, x, z) + patch * 5.0 > 7.5 {
        (Block::Stone, Block::Stone)
    } else if above_water as f32 + patch * 30.0 > TREE_LINE - 10.0 {
        (if patch > 0.2 { Block::Gravel } else { Block::Stone }, Block::Stone)
    } else {
        let forest = forest(seed, x, z, y);
        // Drier higher up.
        let dry = fractal(seed ^ 0xD7, fx / 60.0, fz / 60.0, 2) + above_water as f32 / 200.0;
        // They blend into each other.
        let blend = hash01(seed ^ 0xB1E, x, z) - 0.5;
        let top = match () {
            _ if forest + patch * 0.15 + blend * 0.1 < 0.04 => Block::Grass,
            _ if above_water > 3 && dry + patch * 0.3 + blend * 0.12 > 0.34 => Block::Lichen,
            _ if patch + blend * 0.12 < -0.22 => Block::Needles,
            _ => Block::Moss,
        };
        (top, Block::Dirt)
    }
}

/// The y and the block of the top of the ground in a column.
pub fn top(seed: u32, x: i32, z: i32) -> (i32, Block) {
    let y = ground(seed, x, z);
    (y, surface(seed, x, z, y).0)
}

/// How wooded a column is, roughly -1 (meadow) to 1 (dense). Thins out up a mountain.
fn forest(seed: u32, x: i32, z: i32, y: i32) -> f32 {
    let thinning = smoothstep(40.0, TREE_LINE, (y - WATER_LEVEL) as f32);
    fractal(seed ^ 0xF0, x as f32 / 70.0, z as f32 / 70.0, 2) + 0.28 - thinning * 0.6
}

pub fn generate(seed: u32, pos: ChunkPos) -> Chunk {
    let mut chunk = Chunk::default();
    let (ox, oz) = (pos.x * SIZE, pos.z * SIZE);
    let mut tops = Vec::with_capacity((SIZE * SIZE) as usize);
    for x in 0..SIZE {
        for z in 0..SIZE {
            let top = ground(seed, ox + x, oz + z);
            tops.push(top);
            let (surface, under) = surface(seed, ox + x, oz + z, top);
            for y in 0..=top {
                let block = match top - y {
                    0 => surface,
                    1..=3 => under,
                    _ => Block::Stone,
                };
                chunk.set(x, y, z, block);
            }
            for y in top + 1..=WATER_LEVEL {
                chunk.set(x, y, z, Block::Water);
            }
        }
    }

    // Before anything grows, so that nothing does where the ground is gone.
    for cave in caves::near(seed, ox, oz, SIZE) {
        for (&(x, z), hollow) in &cave.hollows {
            let (cx, cz) = (x - ox, z - oz);
            if !(0..SIZE).contains(&cx) || !(0..SIZE).contains(&cz) {
                continue;
            }
            let top = &mut tops[(cx * SIZE + cz) as usize];
            for y in hollow.floor..=hollow.ceiling.max(if hollow.open { *top } else { 0 }) {
                chunk.set(cx, y, cz, Block::Air);
            }
            if hollow.open {
                *top = (*top).min(hollow.floor - 1);
                continue;
            }
            let (floor, lying) = caves::floor(seed, x, z);
            chunk.set(cx, hollow.floor - 1, cz, floor);
            let snowy = cave.blown_in.iter().any(|b| b.way.last().is_some_and(|p| (p.x, p.z) == (x, z)));
            if let Some(lying) = lying.filter(|_| !snowy) {
                chunk.set(cx, hollow.floor, cz, lying);
            }
        }
    }

    // Trees rooted outside the chunk can reach into it.
    let cells = |o: i32| (o - TREE_REACH).div_euclid(TREE_CELL)..=(o + SIZE + TREE_REACH).div_euclid(TREE_CELL);
    for cx in cells(ox) {
        for cz in cells(oz) {
            let Some(tree) = tree(seed, cx, cz) else { continue };
            tree.put(seed, &mut |x, y, z, block| {
                let (x, z) = (x - ox, z - oz);
                if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) || !(0..HEIGHT).contains(&y) {
                    return;
                }
                // Leaves never replace anything; trunks replace leaves.
                let old = chunk.get(x, y, z);
                if old == Block::Air || (old.is_leaves() && !block.is_leaves()) {
                    chunk.set(x, y, z, block);
                }
            });
        }
    }

    let cells = |o: i32| (o - LONGEST_LOG).div_euclid(LOG_CELL)..=(o + SIZE).div_euclid(LOG_CELL);
    for (cx, cz) in cells(ox).flat_map(|cx| cells(oz).map(move |cz| (cx, cz))) {
        let Some((cells, block)) = fallen_log(seed, cx, cz) else { continue };
        for IVec3 { x, y, z } in cells.into_iter().map(|p| p - IVec3::new(ox, 0, oz)) {
            if (0..SIZE).contains(&x) && (0..SIZE).contains(&z) && chunk.get(x, y, z) == Block::Air {
                chunk.set(x, y, z, block);
            }
        }
    }

    for x in 0..SIZE {
        for z in 0..SIZE {
            let y = tops[(x * SIZE + z) as usize];
            let beside = |x: i32, z: i32| tops[(x.clamp(0, SIZE - 1) * SIZE + z.clamp(0, SIZE - 1)) as usize];
            let slopes =
                [beside(x - 1, z), beside(x + 1, z), beside(x, z - 1), beside(x, z + 1)].iter().any(|&b| b != y);
            let under_tree = || (y + 2..HEIGHT).any(|y| chunk.get(x, y, z).is_leaves());
            let sticks = || (hash01(seed ^ 0x57C, ox + x, oz + z) < STICKS && under_tree()).then_some(Block::Sticks);
            if let Some(plant) = plant(seed, ox + x, oz + z, (chunk.get(x, y, z), y), slopes).or_else(sticks)
                && chunk.get(x, y + 1, z) == Block::Air
            {
                chunk.set(x, y + 1, z, plant);
            }
        }
    }
    chunk
}

/// What grows or lies in a column, given the top of the ground, and whether that's on a slope.
fn plant(seed: u32, x: i32, z: i32, (ground, y): (Block, i32), slopes: bool) -> Option<Block> {
    let chance = hash01(seed ^ 0xF00D, x, z);
    let wooded = matches!(ground, Block::Needles | Block::Moss | Block::Lichen);
    // Berries grow in patches.
    let berries = || noise(seed ^ 0xBE, x as f32 / 22.0, z as f32 / 22.0) > 0.3;
    let on_shore = (0..=2).contains(&(y - WATER_LEVEL));
    let sedge = || {
        let thick = noise(seed ^ 0x5ED6, x as f32 / 8.0, z as f32 / 8.0);
        match ground {
            Block::BogMoss => chance > 0.35 + 0.5 * smoothstep(-0.2, 0.4, thick),
            Block::Mud | Block::Grass | Block::Moss | Block::Needles => {
                on_shore && chance > 0.4 + 0.5 * smoothstep(0.1, -0.3, thick)
            }
            _ => false,
        }
    };
    // As do low shrubs.
    let shrub = || {
        let share = match ground {
            Block::Moss | Block::Needles => 0.6,
            Block::BogMoss => 0.1,
            Block::Lichen => 0.2,
            // They hide the steps.
            Block::Grass if slopes => 0.3,
            _ => return false,
        };
        let dense = smoothstep(-0.3, 0.4, noise(seed ^ 0x54, x as f32 / 10.0, z as f32 / 10.0));
        (0.1..0.1 + share * dense).contains(&chance)
    };
    match ground {
        Block::Grass | Block::Moss | Block::Lichen if chance < 0.06 && berries() => Some(Block::BerryBush),
        _ if wooded && (0.06..0.068).contains(&chance) => Some(Block::Mushroom),
        Block::Gravel if chance > 0.93 => Some(Block::Pebbles),
        Block::Grass | Block::Needles | Block::Moss | Block::Lichen | Block::Mud | Block::Stone if chance > 0.99 => {
            Some(Block::Pebbles)
        }
        _ if on_shore && slopes && chance > 0.94 => Some(Block::Pebbles),
        _ if sedge() => Some(Block::Sedge),
        _ if shrub() => Some(Block::Shrub),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Species {
    Spruce,
    Birch,
    /// On dry, rocky ground.
    Pine,
    Larch,
    YoungSpruce,
    /// Stunted, in bogs.
    BogSpruce,
    /// Dead: a bare trunk, or a stump.
    Dead,
}

impl Species {
    pub fn log(self) -> Block {
        match self {
            Species::Spruce => Block::SpruceLog,
            Species::Birch => Block::ThinBirchLog,
            Species::Pine => Block::PineLog,
            Species::Larch => Block::LarchLog,
            Species::YoungSpruce | Species::BogSpruce => Block::ThinSpruceLog,
            Species::Dead => Block::DeadLog,
        }
    }

    pub fn leaves(self) -> Option<Block> {
        match self {
            Species::Spruce | Species::YoungSpruce | Species::BogSpruce => Some(Block::SpruceLeaves),
            Species::Birch => Some(Block::BirchLeaves),
            Species::Pine => Some(Block::PineLeaves),
            Species::Larch => Some(Block::LarchLeaves),
            Species::Dead => None,
        }
    }
}

pub struct Tree {
    pub x: i32,
    /// The ground it stands on.
    pub y: i32,
    pub z: i32,
    pub height: i32,
    pub species: Species,
}

/// Whether something here would be in the way of getting out of the water.
fn by_water(seed: u32, x: i32, z: i32) -> bool {
    let near = || -2..=2;
    near().any(|dx| near().any(|dz| ground(seed, x + dx, z + dz) < WATER_LEVEL))
}

/// The tree in a tree cell, if there is one.
pub fn tree(seed: u32, cell_x: i32, cell_z: i32) -> Option<Tree> {
    let h = hash(seed ^ 0x7EE, cell_x, cell_z);
    let place = |cell_x: i32, cell_z: i32| {
        let h = hash(seed ^ 0x7EE, cell_x, cell_z);
        // Not in the last row of a cell, so that trunks never touch.
        let spread = TREE_CELL as u32 - 1;
        (cell_x * TREE_CELL + (h % spread) as i32, cell_z * TREE_CELL + (h / 16 % spread) as i32)
    };
    let (x, z) = place(cell_x, cell_z);
    // Nor do they look like a single one.
    let crowded = [(-1, 0), (0, -1), (-1, -1), (-1, 1)].into_iter().any(|(dx, dz)| {
        let (other_x, other_z) = place(cell_x + dx, cell_z + dz);
        (x - other_x).abs().max((z - other_z).abs()) < 3
    });
    if crowded {
        return None;
    }
    let chance = hash01(seed ^ 0xB1, cell_x, cell_z);
    // Too much for even the densest forest, so don't look further.
    if chance > 0.95 {
        return None;
    }
    let y = ground(seed, x, z);
    let up = (y - WATER_LEVEL) as f32;
    if up > TREE_LINE - 5.0 {
        return None;
    }
    let forest = forest(seed, x, z, y);
    let surface = surface(seed, x, z, y).0;
    let density = match surface {
        Block::Grass | Block::Needles | Block::Moss | Block::Lichen => 0.04 + 0.88 * smoothstep(-0.04, 0.2, forest),
        Block::BogMoss => 0.2,
        // A few find a crack to grow in.
        Block::Stone => 0.1 * smoothstep(0.0, 0.2, forest),
        _ => 0.0,
    };
    if chance >= density {
        return None;
    }
    if surface == Block::BogMoss && by_water(seed, x, z) {
        return None;
    }
    let larches = fractal(seed ^ 0x1A4C, x as f32 / 110.0, z as f32 / 110.0, 2) > 0.2;
    let which = hash01(seed ^ 0xBB, cell_x, cell_z);
    let shares = match surface {
        Block::BogMoss => [(Species::Dead, 0.12), (Species::Larch, 0.04), (Species::BogSpruce, 1.0)],
        Block::Stone => [(Species::Dead, 0.1), (Species::Pine, 0.4), (Species::Spruce, 1.0)],
        Block::Lichen => [(Species::Dead, 0.06), (Species::Pine, 0.55), (Species::Spruce, 1.0)],
        _ if larches => [(Species::Dead, 0.05), (Species::Larch, 0.28), (Species::Spruce, 1.0)],
        _ if forest < 0.2 => [(Species::Dead, 0.06), (Species::Birch, 0.4), (Species::Spruce, 1.0)],
        _ => [(Species::Dead, 0.06), (Species::Birch, 0.08), (Species::Spruce, 1.0)],
    };
    let mut left = which;
    let species = shares.into_iter().find(|&(_, share)| {
        let found = left < share;
        left -= share;
        found
    })?;
    let size = (h >> 12) as i32 & 0xFF;
    let young = species.0 == Species::Spruce && surface != Block::Lichen && size % 16 < 5;
    let species = if young { Species::YoungSpruce } else { species.0 };
    // Its branches would keep swimmers from getting out.
    if young && by_water(seed, x, z) {
        return None;
    }
    let height = match species {
        // A few tower over the rest.
        Species::Spruce => 11 + size % 9 + if size >= 200 { 5 } else { 0 },
        Species::YoungSpruce => 4 + size % 3,
        Species::Birch => 9 + size % 4,
        Species::Pine => 12 + size % 6,
        Species::Larch => 12 + size % 6,
        Species::BogSpruce => 3 + size % 6,
        Species::Dead if size % 5 < 2 => 1,
        Species::Dead => 4 + size % 6,
    };
    // Smaller towards where none grow.
    let height = match species {
        Species::Spruce | Species::Pine | Species::Larch => {
            (height as f32 * (1.0 - 0.45 * smoothstep(TREE_LINE - 35.0, TREE_LINE - 5.0, up))) as i32
        }
        _ => height,
    };
    Some(Tree { x, y, z, height, species })
}

impl Tree {
    /// `height` is where the trunk ends, or what hides its end.
    pub(crate) fn put(&self, seed: u32, put: &mut impl FnMut(i32, i32, i32, Block)) {
        let Self { x, y, z, height, species } = *self;
        let top = y + height;
        // How much of the top is only leaves.
        let mut tip = 0;
        if let Some(leaves) = species.leaves() {
            // A disk of leaves, as squares of the radius: 0 is one block, 1 a plus, 2 a square and so on.
            // Of those at its edge, some are missing.
            let mut disk = |y: i32, squared: i32, missing: f32| {
                let reach = -TREE_REACH..=TREE_REACH;
                for (dx, dz) in reach.clone().flat_map(|dx| reach.clone().map(move |dz| (dx, dz))) {
                    let d = dx * dx + dz * dz;
                    let gone = d > 1 && hash01(seed ^ y as u32, x + dx, z + dz) < missing;
                    if d <= squared && !gone {
                        put(x + dx, y, z + dz, leaves);
                    }
                }
            };
            match species {
                Species::Spruce => {
                    // A spire of tiers that droop: each widens downwards, then starts over.
                    tip = 2;
                    let bulk = hash(seed ^ 0xB01, x, z);
                    // In among others, the lower branches die.
                    let skirt = 2 + (bulk >> 8) as i32 % 4;
                    let tier: &[i32] = match bulk % 4 {
                        0 => &[1, 2, 2],
                        1 | 2 => &[2, 2, 4],
                        _ => &[2, 4, 5],
                    };
                    let crown = height - skirt;
                    for down in -1..crown {
                        let squared = match down {
                            ..=0 => 0,
                            _ if down * 3 < crown => [1, 1, 2][down as usize % 3],
                            _ => tier[down as usize % tier.len()],
                        };
                        disk(top - down, squared, 0.1);
                    }
                }
                Species::Birch => {
                    tip = 1;
                    for (down, squared) in [(-1, 0), (0, 1), (1, 2), (2, 1), (3, 2), (4, 1)] {
                        disk(top - down, squared, 0.5);
                    }
                }
                Species::Pine => {
                    // A bare trunk, with clumps of needles at the ends of a few branches.
                    for (down, squared) in [(-2, 0), (-1, 2), (0, 4), (1, 5), (2, 2)] {
                        disk(top - down, squared, 0.3);
                    }
                    let turn = hash(seed ^ 0x9134, x, z) as usize;
                    for (i, down) in [4, 5, 7, 8].into_iter().enumerate() {
                        let (dx, dz) = [(1, 0), (0, 1), (-1, 0), (0, -1)][(turn + i * 3) % 4];
                        for (ax, ay, az) in [(0, 0, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0)] {
                            put(x + dx * 2 + ax, top - down + ay, z + dz * 2 + az, leaves);
                        }
                    }
                }
                Species::Larch => {
                    // Ragged branches, with the trunk showing in between.
                    tip = 1;
                    disk(top + 1, 0, 0.0);
                    disk(top, 0, 0.0);
                    for down in 1..height - 4 {
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let random = hash01(seed ^ (down as u32) << 8, x + dx, z + dz);
                            if random < 0.55 {
                                put(x + dx, top - down, z + dz, leaves);
                            }
                            if random < 0.2 && down * 5 > height * 2 {
                                put(x + dx * 2, top - down, z + dz * 2, leaves);
                            }
                        }
                    }
                }
                Species::YoungSpruce => {
                    // A cone, down to the ground.
                    tip = 1;
                    for down in -1..height {
                        let squared = match down {
                            ..=0 => 0,
                            _ if down == height - 1 => 2,
                            _ => down % 2,
                        };
                        disk(top - down, squared, 0.4);
                    }
                }
                Species::BogSpruce => {
                    // A scrawny, ragged spike.
                    tip = 1;
                    disk(top + 1, 0, 0.0);
                    disk(top, 0, 0.0);
                    for y in y + 2..top {
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            if hash01(seed ^ y as u32, x + dx, z + dz) < 0.4 {
                                put(x + dx, y, z + dz, leaves);
                            }
                        }
                    }
                }
                Species::Dead => {}
            }
        }
        for dy in 1..=height - tip {
            put(x, y + dy, z, species.log());
        }
    }
}

/// Fallen logs are kept apart by having at most one per square cell this wide.
const LOG_CELL: i32 = 12;
const LONGEST_LOG: i32 = 6;

/// The cells of the fallen log in a log cell, and which block it's made of, if there is one.
fn fallen_log(seed: u32, cell_x: i32, cell_z: i32) -> Option<(Vec<IVec3>, Block)> {
    let h = hash(seed ^ 0xFA11, cell_x, cell_z);
    if h % 100 >= 75 {
        return None;
    }
    let spread = (LOG_CELL - LONGEST_LOG) as u32;
    let (x, z) = (cell_x * LOG_CELL + (h / 128 % spread) as i32, cell_z * LOG_CELL + (h / 1024 % spread) as i32);
    let length = 3 + (h >> 16) as i32 % (LONGEST_LOG - 2);
    let (dx, dz, block) = if h >> 31 == 0 { (1, 0, Block::DeadLogX) } else { (0, 1, Block::DeadLogZ) };
    let y = ground(seed, x, z);
    if forest(seed, x, z, y) < 0.05 {
        return None;
    }
    let cells: Vec<_> = (0..length).map(|i| IVec3::new(x + dx * i, y + 1, z + dz * i)).collect();
    // Only where it lies flat.
    let lies = |&IVec3 { x, z, .. }: &IVec3| {
        let (top, block) = top(seed, x, z);
        let soft = matches!(block, Block::Grass | Block::Needles | Block::Moss | Block::Lichen);
        top == y && soft && !by_water(seed, x, z)
    };
    let blocked = |&IVec3 { x, z, .. }: &IVec3| {
        tree(seed, x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL)).is_some_and(|t| (t.x, t.z) == (x, z))
    };
    (cells.iter().all(lies) && !cells.iter().any(blocked)).then_some((cells, block))
}
