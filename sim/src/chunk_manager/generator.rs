//! Makes the land of a chunk, from the seed and where it is. Only `ChunkManager` can call it, and does once for each.

use super::Stored;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::generate::{
    Ground, LOG_CELL, LONGEST_LOG, STICKS, TREE_CELL, TREE_REACH, Tree, bare_ground, bare_surface, fallen_log, level,
    plant, under_bridge,
};
use crate::land::Made;
use crate::noise::place_hash01;
use crate::plants::{is_deep_shade, open_sky};
use crate::torus::{self, wrap_chunk};
use crate::veins::PATCH;
use crate::{Block, Land, boulders, caves, coal, copper, craters, dark, depths, grass, iron, lairs, rock};
use glam::IVec3;
use std::sync::Arc;

/// The trees in a tree cell.
pub(crate) type Trees<'a> = dyn Fn(i32, i32) -> Vec<Tree> + 'a;

/// A chunk that there isn't yet. It's packed if it's not to be loaded.
pub(super) fn make(land: &Land, pos: ChunkPos, packs: bool) -> Made {
    let pos = wrap_chunk(pos);
    let trees = |x: i32, z: i32| land.trees_in_cell(x, z);
    let mut chunk = land.terrain.made_up(pos, &trees).unwrap_or_else(|| generate(land, pos, &trees));
    chunk.find_lakes();
    let caves = land.terrain.caves(pos.x * SIZE, pos.z * SIZE, SIZE);
    let here = caves.iter().filter(|c| ChunkPos::of_block(c.mouth.x, c.mouth.z) == pos);
    let rivers = land.planned_rivers(pos, &chunk);
    let mut sown = chunk.copy();
    grass::sow(land.seed(), pos, &mut sown);
    let sown = if packs { Stored::packed(&sown) } else { Stored::Whole(Arc::new(sown)) };
    Made::new(pos, chunk, sown, here.filter_map(|c| c.den()).collect(), rivers)
}

/// How high up the highest leaves in a column of a chunk are, or `i32::MIN` if there are none, or it's outside.
fn leaves(chunk: &Chunk, x: i32, z: i32) -> i32 {
    if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
        return i32::MIN;
    }
    chunk.under_sky(x, z).iter().rposition(|b| b.is_leaves()).map_or(i32::MIN, |y| y as i32)
}

// !!! DO NOT MAKE THIS PUBLIC, AND DO NOT ADD CALLERS !!!
// A chunk is generated ONCE. After that, the chunk manager's copy is the only truth.
// Need to know what's somewhere? Ask the chunk manager.
// If you want the original to compare with, your design is wrong. See #257 and #465.
//
/// `trees` are those in a tree cell, in or around the chunk: where there's land already, those that stand there now.
fn generate(land: &Land, pos: ChunkPos, trees: &Trees) -> Chunk {
    let seed = land.seed();
    let pos = torus::wrap_chunk(pos);
    let mut chunk = Chunk::default();
    let (ox, oz) = (pos.x * SIZE, pos.z * SIZE);
    let mut tops = Vec::with_capacity((SIZE * SIZE) as usize);
    // Along x, then z.
    let patches: Vec<_> = (0..SIZE / PATCH)
        .flat_map(|x| (0..SIZE / PATCH).map(move |z| (ox + x * PATCH, oz + z * PATCH)))
        .map(|(x, z)| (copper::near(seed, x, z), iron::near(seed, x, z)))
        .collect();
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
            chunk.fill((x, z), 0..=under, Block::Stone);
            (under.max(-1) + 1..=top).for_each(|y| chunk.lay(x, y, z, ground.at(top - y)));
            let level = level(seed, ox + x, oz + z);
            if let Some([low, high]) = bridge {
                let filled = |y: i32| if y <= level { Block::Water } else { Block::Air };
                (low..=high).for_each(|y| chunk.lay(x, y, z, filled(y)));
            }
            let (near_copper, near_iron) = &patches[(x / PATCH * (SIZE / PATCH) + z / PATCH) as usize];
            let copper = copper::ore(seed, ox + x, oz + z, top, near_copper).into_iter().map(|y| (y, Block::CopperOre));
            let iron = iron::ore(seed, ox + x, oz + z, top, near_iron).into_iter();
            let iron = iron.chain(craters::ore(seed, ox + x, oz + z, top));
            let coal = coal::seams(seed, ox + x, oz + z, top).into_iter().map(|y| (y, Block::CoalSeam));
            for (y, ore) in copper.chain(iron.map(|y| (y, Block::IronOre))).chain(coal) {
                if chunk.get(x, y, z) == Block::Stone {
                    chunk.lay(x, y, z, ore);
                }
            }
            chunk.set_level(x, z, level);
            chunk.fill((x, z), top + 1..=level, Block::Water);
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

    // Trees rooted outside the chunk can reach into it.
    let cells = |o: i32| (o - TREE_REACH).div_euclid(TREE_CELL)..=(o + SIZE + TREE_REACH).div_euclid(TREE_CELL);
    for cx in cells(ox) {
        for cz in cells(oz) {
            for tree in trees(cx, cz) {
                tree.put(seed, &mut |x, y, z, block| {
                    let (x, z) = (x - ox, z - oz);
                    if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) || !(0..HEIGHT).contains(&y) {
                        return;
                    }
                    // Leaves never replace anything; trunks replace leaves.
                    let old = chunk.get(x, y, z);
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
    for (x, z, high) in lairs::ice(land, (ox, oz), SIZE, top) {
        (top(x, z) + 1..=top(x, z) + high).for_each(|y| chunk.lay(x - ox, y, z - oz, Block::IceBlock));
    }
    // Last, so that all else only has to know of stone.
    rock::lay(seed, &mut chunk, pos);
    chunk
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;
    use crate::chunk::all_columns;
    use std::collections::{HashMap, HashSet};

    const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

    fn generate_new(seed: u32, pos: ChunkPos) -> Chunk {
        make(&Land::new(seed), pos, false).chunk
    }

    #[test]
    fn a_bridge_on_the_seabed_has_no_hole_through_the_bottom_of_the_world() {
        // The opening under this one was from -17 to -9.
        let chunk = generate_new(3, ChunkPos::of_block(15_768, 9_812));
        assert!(chunk.get(15_768 % SIZE, 0, 9_812 % SIZE).is_rock());
    }

    #[test]
    fn every_block_is_near_the_start() {
        use Block::*;
        let mut missing = vec![
            Water,
            Stone,
            Gravel,
            Dirt,
            Grass,
            Needles,
            Moss,
            Mud,
            Clay,
            SpruceLog,
            SpruceLeaves,
            ThinBirchLog,
            PineLog,
            PineLeaves,
            LarchLog,
            LarchLeaves,
            Lichen,
            ThinSpruceLog,
            DeadLog,
            DeadLogX,
            DeadLogZ,
            Shrub,
            Sedge,
            Reeds,
            ReedsTop,
            BirchLeaves,
            BogMoss,
            Peat,
            CoalSeam,
        ];
        let start = ChunkPos::containing(Sim::new(1, 4).player.pos);
        for pos in start.within(28) {
            if missing.is_empty() {
                break;
            }
            let chunk = generate_new(1, pos);
            for (x, z) in all_columns() {
                for y in 0..crate::chunk::HEIGHT {
                    let block = chunk.get(x, y, z);
                    missing.retain(|&m| m != block);
                }
            }
        }
        assert!(missing.is_empty(), "missing {missing:?}");
    }

    /// Enough to eat and to make tools of is within a short walk, in any world.
    #[test]
    fn there_is_something_to_forage() {
        for seed in 0..3 {
            let sim = Sim::new(seed, 1);
            let (mut food, mut rocks, mut sticks) = (0.0, 0, 0);
            for pos in ChunkPos::containing(sim.player.pos).within(8) {
                let chunk = generate_new(seed, pos);
                for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
                    for y in 48..160 {
                        match chunk.get(x, y, z) {
                            block if block.is_ripe_bush() => food += block.worth(),
                            Block::Mushroom => food += crate::Item::Mushroom.feeds(),
                            Block::Pebbles => rocks += 2,
                            Block::Sticks => sticks += 2,
                            _ => {}
                        }
                    }
                }
            }
            assert!(
                food > 18_000.0 && rocks > 60 && sticks > 200,
                "seed {seed}: {food} kcal, {rocks} rocks, {sticks} sticks"
            );
        }
    }

    /// In a cave that goes on far down, there's a lot of rock to see, most of it can be walked to from outside, and it stands.
    #[test]
    fn rare_caves_go_deep() {
        // There's one here. To look for it farther around takes seconds.
        let systems = depths::near(1, 1585, 1840, 1);
        let system = systems.first().expect("there's one here");
        let mouth = system.mouth;
        // It's the same from the other way around the world.
        let there = depths::near(1, mouth.x + torus::AROUND, mouth.z, 1);
        assert!(there.iter().any(|s| s.mouth.x == mouth.x + torus::AROUND && s.hollows.len() == system.hollows.len()));

        let mut chunks = HashMap::new();
        let mut at = |p: IVec3| {
            let pos = ChunkPos::of_block(p.x, p.z);
            let chunk = chunks.entry(pos).or_insert_with(|| generate_new(1, pos));
            chunk.at(p)
        };
        let cells = || {
            let spans = system.hollows.iter().flat_map(|(&at, spans)| spans.iter().map(move |&s| (at, s)));
            spans.flat_map(|((x, z), [floor, ceiling])| (floor..=ceiling).map(move |y| IVec3::new(x, y, z)))
        };
        let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
        let mut faces = 0;
        for p in cells() {
            if !at(p).is_solid() {
                faces += sides.iter().filter(|&&side| at(p + side).is_solid()).count();
            }
        }
        assert!(faces > 25_000, "{faces}");

        // Only through the cave, so that it's not by some other way.
        let caves = caves::near(1, mouth.x, mouth.z, 1);
        let cave = caves.iter().find(|c| c.mouth == mouth).expect("it starts in one");
        let mut stands = |p: IVec3| {
            let [under, here, over] = [-1, 0, 1].map(|y| at(p + IVec3::Y * y));
            // In the lower part of a block of ice that's less than a whole one.
            let on_floor = under.is_solid() && !under.is_low_ice() && !here.is_solid();
            (on_floor || here.is_low_ice()) && !over.is_solid()
        };
        let mut seen = HashSet::from([mouth]);
        let mut next = vec![mouth];
        while let Some(from) = next.pop() {
            for p in AROUND.into_iter().flat_map(|(dx, dz)| [-1, 0, 1].map(|dy| from + IVec3::new(dx, dy, dz))) {
                let inside = system.hollows.contains_key(&(p.x, p.z)) || cave.hollows.contains_key(&(p.x, p.z));
                if inside && !seen.contains(&p) && stands(p) {
                    seen.insert(p);
                    next.push(p);
                }
            }
        }
        // On top of rocks and ice, where there are any.
        let spans = system.hollows.iter().flat_map(|(&at, spans)| spans.iter().map(move |&s| (at, s)));
        let floors = spans
            .filter_map(|((x, z), [floor, _])| (floor..floor + 2).map(|y| IVec3::new(x, y, z)).find(|&p| stands(p)));
        let floors: Vec<_> = floors.collect();
        let walked = floors.iter().filter(|p| seen.contains(p)).count();
        assert!(walked * 5 > floors.len() * 4, "{walked} of {}", floors.len());
        assert!(seen.iter().any(|p| p.y < 25), "it goes deep");

        // Where it's the widest.
        let mut sim = Sim::new(1, 3);
        for hall in &system.hall_middles {
            sim.world.prepare(hall.x, hall.z);
            let failing = sim.world.failing(ChunkPos::of_block(hall.x, hall.z));
            assert!(failing.too_far.is_empty() && failing.floating.is_empty(), "{hall}: {failing:?}");
        }
    }

    #[test]
    fn berries_grow_in_rich_patches() {
        let mut bushes = Vec::new();
        for (seed, x, z) in (1..=2).flat_map(|seed| (-6..6).flat_map(move |x| (-6..6).map(move |z| (seed, x, z)))) {
            let chunk = generate_new(seed, ChunkPos::new(x * 6, z * 6));
            let columns = all_columns();
            let is_bush = |(x, z): &(i32, i32)| (0..crate::chunk::HEIGHT).any(|y| chunk.get(*x, y, *z).is_ripe_bush());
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
        squares.sort_by(|a, b| a.0.total_cmp(&b.0));
        let around = |squares: &[(f32, ChunkPos)]| {
            let all: Vec<_> = squares.iter().map(|s| copper(seed, s.1, 6)).collect();
            (all.iter().map(|c| c.0).sum::<f32>() / all.len() as f32, all.iter().map(|c| c.1).sum::<u32>())
        };
        let (poor, rich) = (around(&squares[..4]), around(&squares[squares.len() - 4..]));
        assert!(poor.0 > 0.0 && rich.0 > 5.0 * poor.0 && rich.0 < 0.01, "ore: {poor:?}, {rich:?}");
        // Over 35,000 columns each. More of a square is much quicker than more squares.
        assert!((1..30).contains(&poor.1) && (1..40).contains(&rich.1), "nuggets: {poor:?}, {rich:?}");
    }

    #[test]
    fn iron_ore_is_in_the_rock_of_the_north_but_not_of_the_taiga() {
        let iron = |x: i32, z: i32| {
            let chunk = generate_new(1, ChunkPos::of_block(x, z));
            all_columns().flat_map(|(x, z)| chunk.column(x, z).to_vec()).filter(|b| *b == Block::IronOre).count()
        };
        // Where there's a lot.
        let mut north: Vec<_> = (-40..40).map(|x| (x * 400, -11_000)).collect();
        north.sort_by(|a, b| crate::iron::richness(1, b.0, b.1).total_cmp(&crate::iron::richness(1, a.0, a.1)));
        let found: Vec<_> = north[..4].iter().map(|&(x, z)| iron(x, z)).collect();
        assert!(found.iter().sum::<usize>() > 100, "{found:?}");
        for z in [-1500, 0, 4000] {
            assert_eq!(iron(0, z) + iron(400, z), 0, "{z}");
        }
    }
}
