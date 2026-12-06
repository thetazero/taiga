//! Simple terrain to walk around in: wooded hills, rocky tops and lakes.
//! A chunk depends only on the seed and its position.

use crate::Block;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::noise::{fractal, hash, hash01};

/// The y of the highest water block.
pub const WATER_LEVEL: i32 = 48;
/// Trees are kept apart by standing at most one per square cell this wide.
const TREE_CELL: i32 = 4;
/// How far leaves reach sideways from a trunk.
const TREE_REACH: i32 = 3;

/// The y of the highest ground block in a column.
pub fn ground(seed: u32, x: i32, z: i32) -> i32 {
    let (fx, fz) = (x as f32, z as f32);
    let rolling = fractal(seed, fx / 110.0, fz / 110.0, 4) * 15.0;
    let hills = (fractal(seed ^ 0x51, fx / 260.0, fz / 260.0, 3) - 0.1).max(0.0) * 75.0;
    (WATER_LEVEL as f32 + 6.0 + rolling + hills).clamp(8.0, HEIGHT as f32 - 24.0) as i32
}

fn steepness(seed: u32, x: i32, z: i32) -> i32 {
    let dx = ground(seed, x + 1, z) - ground(seed, x - 1, z);
    let dz = ground(seed, x, z + 1) - ground(seed, x, z - 1);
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
    } else if steepness(seed, x, z) >= 4 || above_water as f32 + patch * 10.0 > 38.0 {
        (Block::Stone, Block::Stone)
    } else {
        let forest = forest(seed, x, z);
        let top = match () {
            _ if forest > 0.05 && patch > 0.25 => Block::Moss,
            _ if forest > 0.15 && patch < 0.1 => Block::Needles,
            _ => Block::Grass,
        };
        (top, Block::Dirt)
    }
}

/// How wooded a column is, roughly -1 (meadow) to 1 (dense).
fn forest(seed: u32, x: i32, z: i32) -> f32 {
    fractal(seed ^ 0xF0, x as f32 / 70.0, z as f32 / 70.0, 2) + 0.2
}

pub fn generate(seed: u32, pos: ChunkPos) -> Chunk {
    let mut chunk = Chunk::default();
    let (ox, oz) = (pos.x * SIZE, pos.z * SIZE);
    for x in 0..SIZE {
        for z in 0..SIZE {
            let top = ground(seed, ox + x, oz + z);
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
            tree(seed, cx, cz, &mut |x, y, z, block| {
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
    chunk
}

/// Put down the tree in a tree cell, if there is one.
fn tree(seed: u32, cell_x: i32, cell_z: i32, put: &mut impl FnMut(i32, i32, i32, Block)) {
    let h = hash(seed ^ 0x7EE, cell_x, cell_z);
    // Not in the last row of a cell, so that trunks never touch.
    let spread = TREE_CELL as u32 - 1;
    let x = cell_x * TREE_CELL + (h % spread) as i32;
    let z = cell_z * TREE_CELL + (h / 16 % spread) as i32;
    let forest = forest(seed, x, z);
    if hash01(seed ^ 0xB1, cell_x, cell_z) > 0.05 + forest.max(0.0) * 0.75 {
        return;
    }
    let y = ground(seed, x, z);
    if !matches!(surface(seed, x, z, y).0, Block::Grass | Block::Needles | Block::Moss) {
        return;
    }
    let size = (h >> 12) as i32 & 0xFF;
    let birch = hash01(seed ^ 0xBB, cell_x, cell_z) < if forest < 0.2 { 0.3 } else { 0.05 };
    if birch {
        let height = 7 + size % 3;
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
        let height = 10 + size % 8;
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
