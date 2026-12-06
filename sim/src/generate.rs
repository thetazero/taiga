//! The taiga: forest, lakes, rivers, and mountains with snow on top.
//! A chunk depends only on the seed and its position.

use crate::Block;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::noise::{fractal, hash, hash01, noise, smoothstep};

/// The y of the highest water block.
pub const WATER_LEVEL: i32 = 48;
/// Trees are kept apart by standing at most one per square cell this wide.
pub const TREE_CELL: i32 = 4;
/// How far leaves reach sideways from a trunk.
const TREE_REACH: i32 = 3;

/// How much of the ground under trees has sticks on it.
const STICKS: f32 = 0.05;

/// Above this much over the water, steep ground is bare rock.
const ROCKY: i32 = 14;
/// Roughly how far over the water snow stays all year.
const SNOW_LINE: f32 = 78.0;

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The y of the highest ground block in a column.
pub fn ground(seed: u32, x: i32, z: i32) -> i32 {
    height(seed, x, z) as i32
}

fn height(seed: u32, x: i32, z: i32) -> f32 {
    let (x, z) = (x as f32, z as f32);
    // All relative to the water.
    let mut height = 9.0 + fractal(seed, x / 130.0, z / 130.0, 4) * 14.0;

    // Ranges, 0 (lowland) to 1 (the middle of one), with ridges along them.
    let range = smoothstep(0.02, 0.42, fractal(seed ^ 0x51, x / 1000.0, z / 1000.0, 2));
    if range > 0.0 {
        let ridge = 1.0 - (fractal(seed ^ 0x52, x / 480.0, z / 480.0, 4).abs() * 2.2).min(1.0);
        height += range * (25.0 + 150.0 * ridge * ridge);
    }

    let lake = smoothstep(0.22, 0.42, fractal(seed ^ 0x1A, x / 380.0, z / 380.0, 2)) * (1.0 - range);
    height = mix(height, -10.0, lake);

    // Rivers run level with the lakes, so they cut valleys through the ranges.
    let valley = 32.0 + 150.0 * range;
    height = mix(-5.0, height, smoothstep(0.0, valley, river_distance(seed, x, z)));

    (WATER_LEVEL as f32 + height).clamp(8.0, HEIGHT as f32 - 24.0)
}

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
    let (fx, fz) = (x as f32, z as f32);
    let patch = fractal(seed ^ 0xA7, fx / 24.0, fz / 24.0, 2);
    let above_water = y - WATER_LEVEL;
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
    } else if above_water as f32 + patch * 14.0 > SNOW_LINE {
        (Block::Snow, Block::Snow)
    } else if above_water as f32 + patch * 30.0 > SNOW_LINE - 10.0 {
        (if patch > 0.2 { Block::Gravel } else { Block::Stone }, Block::Stone)
    } else {
        let forest = forest(seed, x, z, y);
        let top = match () {
            _ if forest > 0.05 && patch > 0.25 => Block::Moss,
            _ if forest > 0.15 && patch < 0.1 => Block::Needles,
            _ => Block::Grass,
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
    let thinning = smoothstep(40.0, SNOW_LINE, (y - WATER_LEVEL) as f32);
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

    for x in 0..SIZE {
        for z in 0..SIZE {
            let y = tops[(x * SIZE + z) as usize];
            let under_tree = || (y + 2..HEIGHT).any(|y| chunk.get(x, y, z).is_leaves());
            let sticks = || (hash01(seed ^ 0x57C, ox + x, oz + z) < STICKS && under_tree()).then_some(Block::Sticks);
            if let Some(plant) = plant(seed, ox + x, oz + z, chunk.get(x, y, z)).or_else(sticks)
                && chunk.get(x, y + 1, z) == Block::Air
            {
                chunk.set(x, y + 1, z, plant);
            }
        }
    }
    chunk
}

/// What there is to pick up in a column, given the top of the ground.
fn plant(seed: u32, x: i32, z: i32, ground: Block) -> Option<Block> {
    let chance = hash01(seed ^ 0xF00D, x, z);
    let wooded = matches!(ground, Block::Needles | Block::Moss);
    // Berries grow in patches.
    let berries = || noise(seed ^ 0xBE, x as f32 / 22.0, z as f32 / 22.0) > 0.3;
    match ground {
        Block::Grass | Block::Moss if chance < 0.06 && berries() => Some(Block::BerryBush),
        _ if wooded && (0.06..0.068).contains(&chance) => Some(Block::Mushroom),
        Block::Gravel if chance > 0.93 => Some(Block::Pebbles),
        Block::Grass | Block::Needles | Block::Moss | Block::Mud | Block::Stone if chance > 0.99 => {
            Some(Block::Pebbles)
        }
        _ => None,
    }
}

pub struct Tree {
    pub x: i32,
    /// The ground it stands on.
    pub y: i32,
    pub z: i32,
    pub height: i32,
    pub birch: bool,
    size: i32,
}

/// The tree in a tree cell, if there is one.
pub fn tree(seed: u32, cell_x: i32, cell_z: i32) -> Option<Tree> {
    let h = hash(seed ^ 0x7EE, cell_x, cell_z);
    // Not in the last row of a cell, so that trunks never touch.
    let spread = TREE_CELL as u32 - 1;
    let x = cell_x * TREE_CELL + (h % spread) as i32;
    let z = cell_z * TREE_CELL + (h / 16 % spread) as i32;
    let chance = hash01(seed ^ 0xB1, cell_x, cell_z);
    // Too much for even the densest forest, so don't look further.
    if chance > 0.95 {
        return None;
    }
    let y = ground(seed, x, z);
    let forest = forest(seed, x, z, y);
    if chance > 0.05 + forest.max(0.0) * 0.75 {
        return None;
    }
    if !matches!(surface(seed, x, z, y).0, Block::Grass | Block::Needles | Block::Moss) {
        return None;
    }
    let size = (h >> 12) as i32 & 0xFF;
    let birch = hash01(seed ^ 0xBB, cell_x, cell_z) < if forest < 0.2 { 0.3 } else { 0.05 };
    let height = if birch { 7 + size % 3 } else { 10 + size % 8 };
    Some(Tree { x, y, z, height, birch, size })
}

impl Tree {
    pub(crate) fn put(&self, seed: u32, put: &mut impl FnMut(i32, i32, i32, Block)) {
        let Self { x, y, z, height, birch, size } = *self;
        if birch {
            for dy in -2..=1 {
                let r = if dy < 0 { 2i32 } else { 1 };
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx.abs() + dz.abs() < 2 * r || (dy < 0 && hash(seed, x + dx, z + dz + dy) % 3 == 0) {
                            put(x + dx, y + height + dy, z + dz, Block::BirchLeaves);
                        }
                    }
                }
            }
            for dy in 1..=height {
                put(x, y + dy, z, Block::BirchLog);
            }
        } else {
            // Spruce: a cone of tiers that widen downwards, pulling in between tiers.
            let skirt = 3 + size % 2;
            let top = y + height;
            put(x, top + 1, z, Block::SpruceLeaves);
            for down in 0..height - skirt {
                let widest = (1 + down / 4).min(TREE_REACH);
                let r = if down % 2 == 0 { widest } else { widest - 1 }.max(if down == 0 { 0 } else { 1 });
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx * dx + dz * dz <= r * r + i32::from(r > 1) {
                            put(x + dx, top - down, z + dz, Block::SpruceLeaves);
                        }
                    }
                }
            }
            for dy in 1..height {
                put(x, y + dy, z, Block::SpruceLog);
            }
        }
    }
}
