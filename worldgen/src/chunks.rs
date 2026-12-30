//! Makes the land of a chunk, from the seed and where it is. Only `ChunkManager` may have it do that, and does once for each.

use crate::generate::{
    GIANT_REACH, Ground, LOG_CELL, LONGEST_LOG, STICKS, TREE_CELL, Tree, bare_ground, bare_surface, fallen_log, level,
    plant, under_bridge,
};
use crate::lairs::Lairs;
use crate::{boulders, caves, coal, copper, craters, depths, forges, iron, lairs, mines, rock, volcanoes};
use glam::IVec3;
use taiga_matter::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use taiga_matter::noise::place_hash01;
use taiga_matter::shade::{is_deep_shade, open_sky};
use taiga_matter::{Block, dark, torus};

/// The trees in a tree cell.
pub type Trees<'a> = dyn Fn(i32, i32) -> Vec<Tree> + 'a;

/// How high up the highest leaves in a column of a chunk are, or `i32::MIN` if there are none, or it's outside.
fn leaves(chunk: &Chunk, x: i32, z: i32) -> i32 {
    if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
        return i32::MIN;
    }
    chunk.under_sky(x, z).iter().rposition(|b| b.is_leaves()).map_or(i32::MIN, |y| y as i32)
}

// !!! DO NOT ADD CALLERS !!!
// A chunk is generated ONCE. After that, the chunk manager's copy is the only truth.
// Only `taiga-chunks` depends on this crate, so nobody else can call it. Keep it so.
// Need to know what's somewhere? Ask the chunk manager.
// If you want the original to compare with, your design is wrong. See #257 and #465.
//
/// `trees` are those in a tree cell, in or around the chunk: where there's land already, those that stand there now. `lairs` are all of them, as they're known by now.
pub fn generate(seed: u32, pos: ChunkPos, trees: &Trees, lairs: &Lairs) -> Chunk {
    let pos = torus::wrap_chunk(pos);
    let mut chunk = Chunk::default();
    let (ox, oz) = (pos.x * SIZE, pos.z * SIZE);
    let mut tops = Vec::with_capacity((SIZE * SIZE) as usize);
    for x in 0..SIZE {
        for z in 0..SIZE {
            let top = bare_ground(seed, ox + x, oz + z);
            let boulder = boulders::at(seed, ox + x, oz + z);
            tops.push(boulder.map_or(top, |[_, high]| high));
            let ground = bare_surface(seed, ox + x, oz + z, top);
            // Nothing grows right under one.
            let buried = boulder.is_some_and(|[low, _]| low == top + 1);
            let ground = if buried { ground.without_top() } else { ground };
            let bridge = under_bridge(seed, ox + x, oz + z);
            // Dirt wouldn't hold.
            let ground = if bridge.is_some() { Ground::new(ground.top, Block::Stone) } else { ground };
            let under = top - ground.reaches() - 1;
            let is_volcanic = volcanoes::is_by(seed, ox + x, oz + z);
            let rock = if is_volcanic { Block::Basalt } else { Block::Stone };
            chunk.fill((x, z), 0..=under, rock);
            for y in under.max(-1) + 1..=top {
                let block = ground.at(top - y);
                chunk.lay(x, y, z, if block == Block::Stone { rock } else { block });
            }
            let level = level(seed, ox + x, oz + z);
            if let Some([low, high]) = bridge {
                let filled = |y: i32| if y <= level { Block::Water } else { Block::Air };
                (low..=high).for_each(|y| chunk.lay(x, y, z, filled(y)));
            }
            let copper = copper::ore(seed, ox + x, oz + z, top).into_iter().map(|y| (y, Block::CopperOre));
            let iron = iron::ore(seed, ox + x, oz + z, top).into_iter();
            let iron = iron.chain(craters::ore(seed, ox + x, oz + z, top));
            let coal = coal::seams(seed, ox + x, oz + z, top).into_iter().map(|y| (y, Block::CoalSeam));
            for (y, ore) in copper.chain(iron.map(|y| (y, Block::IronOre))).chain(coal) {
                if chunk.get(x, y, z) == Block::Stone {
                    chunk.lay(x, y, z, ore);
                }
            }
            chunk.set_level(x, z, level);
            chunk.fill((x, z), top + 1..=level, Block::Water);
            if let Some(high) = volcanoes::lava(seed, ox + x, oz + z, top) {
                chunk.fill((x, z), top + 1..=high, Block::Lava);
            }
            if let Some([low, high]) = boulder {
                // Ice brought them from where there's more of it.
                chunk.fill((x, z), low..=high, Block::Granite);
            }
        }
    }

    // Before anything grows, so that nothing does where the ground is gone.
    for cave in caves::near(seed, ox, oz, SIZE) {
        // Soil wouldn't hold over it, or look like a cave beside it.
        for (&(x, z), hollow) in &cave.hollows {
            for (cx, cz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (x + dx - ox, z + dz - oz))) {
                if !(0..SIZE).contains(&cx) || !(0..SIZE).contains(&cz) {
                    continue;
                }
                let high = if hollow.open { tops[(cx * SIZE + cz) as usize] } else { hollow.ceiling + 1 };
                for y in hollow.floor - 1..=high.min(hollow.ceiling + 1) {
                    let block = chunk.get(cx, y, cz);
                    if block.is_solid() && !block.is_rock() {
                        chunk.lay(cx, y, cz, Block::Stone);
                    }
                }
            }
        }
        for (&(x, z), hollow) in &cave.hollows {
            let (cx, cz) = (x - ox, z - oz);
            if !(0..SIZE).contains(&cx) || !(0..SIZE).contains(&cz) {
                continue;
            }
            let top = &mut tops[(cx * SIZE + cz) as usize];
            for y in hollow.floor..=hollow.ceiling.max(if hollow.open { *top } else { 0 }) {
                chunk.lay(cx, y, cz, Block::Air);
            }
            if hollow.open {
                *top = (*top).min(hollow.floor - 1);
                continue;
            }
            let (floor, lying) = caves::floor(seed, x, z, false);
            let bears = hollow.dark && dark::bears_fungus(seed, IVec3::new(x, hollow.floor, z));
            let lying = if bears { Some(Block::CaveFungus) } else { lying };
            // Where that's rock, so it was before.
            if floor != Block::Stone || !chunk.get(cx, hollow.floor - 1, cz).is_rock() {
                chunk.lay(cx, hollow.floor - 1, cz, floor);
            }
            if let Some(lying) = lying {
                chunk.lay(cx, hollow.floor, cz, lying);
            }
        }
    }

    for system in depths::near(seed, ox, oz, SIZE) {
        system.carve(seed, &mut chunk, pos);
    }
    let mines = mines::near(seed, ox - GIANT_REACH, oz - GIANT_REACH, SIZE + 2 * GIANT_REACH);
    for mine in &mines {
        mine.lay(&mut chunk, pos, &mut tops);
    }

    let forge = forges::by(seed, ox + SIZE / 2, oz + SIZE / 2);
    let forge = forge.as_ref().map(|(all, i)| &all[*i]);
    if let Some(forge) = forge {
        forge.lay(&mut chunk, pos, &mut tops);
    }

    // Trees rooted outside the chunk can reach into it.
    let cells = |o: i32| (o - GIANT_REACH).div_euclid(TREE_CELL)..=(o + SIZE + GIANT_REACH).div_euclid(TREE_CELL);
    for cx in cells(ox) {
        for cz in cells(oz) {
            let is_free = |tree: &Tree| {
                !mines.iter().any(|mine| mine.has_chimney_at(tree.x, tree.z))
                    && forge.is_none_or(|forge| !forge.has_gate_at(tree.x, tree.z))
            };
            for tree in trees(cx, cz).into_iter().filter(is_free) {
                tree.put_with_cones(seed, &mut |x, y, z, block| {
                    let (x, z) = (x - ox, z - oz);
                    if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) || !(0..HEIGHT).contains(&y) {
                        return;
                    }
                    // Leaves never replace anything; trunks replace leaves.
                    let old = chunk.get(x, y, z);
                    if block.is_roots() && !chunk.get(x, y - 1, z).is_ground() {
                        return;
                    }
                    if old == Block::Air || (old.is_leaves() && !block.is_leaves()) {
                        chunk.lay(x, y, z, block);
                    }
                });
            }
        }
    }

    let cells = |o: i32| (o - LONGEST_LOG).div_euclid(LOG_CELL)..=(o + SIZE).div_euclid(LOG_CELL);
    for (cx, cz) in cells(ox).flat_map(|cx| cells(oz).map(move |cz| (cx, cz))) {
        let Some((cells, block)) = fallen_log(seed, cx, cz) else { continue };
        if cells.iter().any(|p| mines.iter().any(|mine| mine.has_chimney_at(p.x, p.z))) {
            continue;
        }
        for IVec3 { x, y, z } in cells.into_iter().map(|p| p - IVec3::new(ox, 0, oz)) {
            if (0..SIZE).contains(&x) && (0..SIZE).contains(&z) && chunk.get(x, y, z) == Block::Air {
                chunk.lay(x, y, z, block);
            }
        }
    }

    for x in 0..SIZE {
        for z in 0..SIZE {
            let y = tops[(x * SIZE + z) as usize];
            let beside = |x: i32, z: i32| tops[(x.clamp(0, SIZE - 1) * SIZE + z.clamp(0, SIZE - 1)) as usize];
            let slopes =
                [beside(x - 1, z), beside(x + 1, z), beside(x, z - 1), beside(x, z + 1)].iter().any(|&b| b != y);
            let under_tree = || chunk.under_sky(x, z).iter().skip(y as usize + 2).any(|b| b.is_leaves());
            let sticks =
                || (place_hash01(seed ^ 0x57C, ox + x, oz + z) < STICKS && under_tree()).then_some(Block::Sticks);
            // Not where it would die: only trees in this chunk are known here, which is near enough.
            let has_light = |plant: &Block| {
                !plant.is_bush()
                    || !is_deep_shade(Some(open_sky(IVec3::new(x, y + 1, z), &|x, z| leaves(&chunk, x, z))))
            };
            let plant = plant(seed, ox + x, oz + z, (chunk.get(x, y, z), y), slopes).filter(has_light);
            if let Some(plant) = plant.or_else(sticks)
                && chunk.get(x, y + 1, z) == Block::Air
                && (plant != Block::Reeds || chunk.get(x, y + 2, z) == Block::Air)
            {
                chunk.lay(x, y + 1, z, plant);
                if plant == Block::Reeds {
                    chunk.lay(x, y + 2, z, Block::ReedsTop);
                }
            }
        }
    }
    let top = |x: i32, z: i32| tops[((x - ox) * SIZE + z - oz) as usize];
    for (x, z, high) in lairs::ice(seed, lairs, (ox, oz), SIZE, top) {
        (top(x, z) + 1..=top(x, z) + high).for_each(|y| chunk.lay(x - ox, y, z - oz, Block::IceBlock));
    }
    // Last, so that all else only has to know of stone.
    rock::lay(seed, &mut chunk, pos);
    chunk
}

/// As in a new world, for tests.
#[cfg(test)]
pub(crate) fn generate_new(seed: u32, pos: ChunkPos) -> Chunk {
    let trees = |x: i32, z: i32| {
        let laps = torus::laps(x * TREE_CELL, z * TREE_CELL);
        let (x, z) = (torus::wrap_cell(x, TREE_CELL), torus::wrap_cell(z, TREE_CELL));
        crate::generate::tree(seed, x, z).map(|t| t.moved(laps)).into_iter().collect()
    };
    generate(seed, pos, &trees, &|| std::sync::Arc::new(lairs::pick(seed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_matter::chunk::all_columns;
    use taiga_matter::ranks::Sorts;

    #[test]
    fn a_bridge_on_the_seabed_has_no_hole_through_the_bottom_of_the_world() {
        // The opening under this one was from -17 to -9.
        let chunk = generate_new(3, ChunkPos::of_block(15_768, 9_812));
        assert!(chunk.get(15_768 % SIZE, 0, 9_812 % SIZE).is_rock());
    }

    #[test]
    fn berries_grow_in_rich_patches() {
        let mut bushes = Vec::new();
        for (seed, x, z) in (1..=2).flat_map(|seed| (-6..6).flat_map(move |x| (-6..6).map(move |z| (seed, x, z)))) {
            let chunk = generate_new(seed, ChunkPos::new(x * 6, z * 6));
            let columns = all_columns();
            let is_bush = |(x, z): &(i32, i32)| (0..HEIGHT).any(|y| chunk.get(*x, y, *z).is_ripe_bush());
            bushes.push(columns.filter(is_bush).count());
        }
        bushes.sort_unstable_by(|a, b| b.cmp(a));
        let all: usize = bushes.iter().sum();
        let richest: usize = bushes[..bushes.len() / 20].iter().sum();
        let share = all as f32 / (bushes.len() as i32 * SIZE * SIZE) as f32;
        assert!((0.0008..0.003).contains(&share), "{share}");
        assert!(richest * 10 > all * 6 && richest < all, "{richest} of {all}");
    }

    /// How much of the rock is copper ore, and how many nuggets there are, in a square of chunks.
    fn copper(seed: u32, from: ChunkPos, width: i32) -> (f32, u32) {
        let (mut rock, mut ore, mut nuggets) = (0, 0, 0);
        for (x, z) in (0..width).flat_map(|x| (0..width).map(move |z| (x, z))) {
            let chunk = generate_new(seed, ChunkPos::new(from.x + x, from.z + z));
            for (x, z) in all_columns() {
                for block in chunk.column(x, z) {
                    rock += u32::from(block.is_stone() || *block == Block::CopperOre);
                    ore += u32::from(*block == Block::CopperOre);
                    nuggets += u32::from(*block == Block::CopperNugget);
                }
            }
        }
        (ore as f32 / rock as f32, nuggets)
    }

    #[test]
    fn copper_is_almost_everywhere_but_more_in_some_regions() {
        let seed = 1;
        let mut squares: Vec<_> = (-8..8)
            .flat_map(|x| (-5..5).map(move |z| (x * 800, z * 800)))
            .map(|(x, z)| (crate::copper::richness(seed, x, z), ChunkPos::of_block(x, z)))
            .collect();
        squares.sort_by_rank(|a| a.0);
        let around = |squares: &[(f32, ChunkPos)]| {
            let all: Vec<_> = squares.iter().map(|s| copper(seed, s.1, 6)).collect();
            (all.iter().map(|c| c.0).sum::<f32>() / all.len() as f32, all.iter().map(|c| c.1).sum::<u32>())
        };
        let (poor, rich) = (around(&squares[..4]), around(&squares[squares.len() - 4..]));
        assert!(poor.0 > 0.0 && rich.0 > 5.0 * poor.0 && (0.006..0.04).contains(&rich.0), "ore: {poor:?}, {rich:?}");
        // Over 35,000 columns each. More of a square is much quicker than more squares.
        assert!((4..40).contains(&poor.1) && (4..60).contains(&rich.1), "nuggets: {poor:?}, {rich:?}");
    }

    #[test]
    fn iron_ore_is_in_the_rock_of_the_north_but_not_of_the_taiga() {
        let iron = |x: i32, z: i32| {
            let chunk = generate_new(1, ChunkPos::of_block(x, z));
            all_columns().flat_map(|(x, z)| chunk.column(x, z).to_vec()).filter(|b| *b == Block::IronOre).count()
        };
        // Where there's a lot.
        let mut north: Vec<_> = (-40..40).map(|x| (x * 400, -11_000)).collect();
        north.sort_by_rank(|a| std::cmp::Reverse(crate::iron::richness(1, a.0, a.1)));
        let found: Vec<_> = north[..4].iter().map(|&(x, z)| iron(x, z)).collect();
        assert!(found.iter().sum::<usize>() > 100, "{found:?}");
        for z in [-1500, 0, 4000] {
            assert_eq!(iron(0, z) + iron(400, z), 0, "{z}");
        }
    }
}
