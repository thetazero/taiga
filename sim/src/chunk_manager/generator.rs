//! Makes the land of a chunk, from the seed and where it is. Only `ChunkManager` can call it, and does once for each.

use super::Stored;
use crate::chunk::{ChunkPos, SIZE};
use crate::land::Made;
use crate::torus::wrap_chunk;
use crate::{Land, grass};
use std::sync::Arc;
use taiga_worldgen::chunks::generate;

/// A chunk that there isn't yet. It's packed if it's not to be loaded.
pub(super) fn make(land: &Land, pos: ChunkPos, packs: bool) -> Made {
    let pos = wrap_chunk(pos);
    let trees = |x: i32, z: i32| land.trees_in_cell(x, z);
    let mut chunk =
        land.terrain.made_up(pos, &trees).unwrap_or_else(|| generate(land.seed(), pos, &trees, &|| land.lairs()));
    chunk.find_lakes();
    let caves = land.terrain.caves(pos.x * SIZE, pos.z * SIZE, SIZE);
    let here = caves.iter().filter(|c| ChunkPos::of_block(c.mouth.x, c.mouth.z) == pos);
    let rivers = land.planned_rivers(pos, &chunk);
    let mut sown = chunk.copy();
    grass::sow(land.seed(), pos, &mut sown);
    let sown = if packs { Stored::packed(&sown) } else { Stored::Whole(Arc::new(sown)) };
    Made::new(pos, chunk, sown, here.filter_map(|c| c.den()).collect(), rivers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{Chunk, all_columns};
    use crate::{Block, Sim, caves, depths, torus};
    use glam::IVec3;
    use std::collections::{HashMap, HashSet};

    const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

    fn generate_new(seed: u32, pos: ChunkPos) -> Chunk {
        make(&Land::new(seed), pos, false).chunk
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
}
