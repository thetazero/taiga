//! Giants in the world: see `taiga_chunks::giants`.

pub(crate) use taiga_chunks::giants::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{GIANT_REACH, Species, Tree};
    use crate::saplings::{Growing, Stage};
    use crate::{Block, ChunkPos, Sim, World, made};
    use glam::IVec3;
    use taiga_matter::grid::grid;

    /// Flat ground of deep earth without trees, and its middle.
    fn field() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        let ground = IVec3::new(8, 80, 8);
        ChunkPos::new(0, 0).within(1).into_iter().for_each(|pos| _ = sim.world.prepare(pos.x * 16, pos.z * 16));
        sim.clear_trees(ground.x, ground.z, 48);
        for pos in ChunkPos::new(0, 0).within(2) {
            for (x, z) in pos.columns() {
                for y in -7..60 {
                    let block = if y > 0 { Block::Air } else { Block::Dirt };
                    sim.world.set(ground.with_y(ground.y + y) + IVec3::new(x - ground.x, 0, z - ground.z), block);
                }
            }
        }
        (sim, ground)
    }

    /// Of a tree that has all the warmth it needs for some years.
    fn after_years(world: &mut World, ground: IVec3, years: i32) -> Tree {
        for _ in 0..years * 48 {
            let growing = *world.growing_in(ground.x, ground.z).expect("it stands");
            world.grow_tree(growing, 1.0);
        }
        world.tree_in(ground.x, ground.z).expect("it's a tree")
    }

    #[test]
    fn a_planted_tree_with_room_becomes_a_giant_and_a_crowded_one_does_not() {
        for (sapling, giant) in [(Block::PineSapling, Species::GiantPine), (Block::LarchSapling, Species::GiantLarch)] {
            for (away, is_giant) in [(ROOM, true), (ROOM - 1, false)] {
                let (mut sim, ground) = field();
                assert!(sim.grow_at(ground, sapling, Stage::Sapling));
                assert!(sim.grow_at(ground + IVec3::X * away, Block::BirchSapling, Stage::Full));
                assert!(!after_years(&mut sim.world, ground, 1).species.is_giant(), "it's slow");
                let tree = after_years(&mut sim.world, ground, 3);
                assert_eq!(tree.species == giant, is_giant, "{tree:?} {away}");
                assert!(!is_giant || gets_big(tree.height) && sim.world.stands(&tree), "{tree:?}");
            }
        }
    }

    #[test]
    fn a_planted_one_that_the_soil_keeps_a_bit_lower_becomes_a_giant_too() {
        let (mut sim, ground) = field();
        assert!(sim.grow_at(ground, Block::PineSapling, Stage::Full));
        let world = &mut sim.world;
        let usual = world.tree_in(ground.x, ground.z).unwrap();
        world.take_away(&usual);
        assert!(sim.grow_to(ground, Block::PineSapling, Stage::Full, usual.height - 1));
        // Some of what its roots reach is too wet.
        let mut columns = (-4..=4).map(|x| ground + IVec3::new(x, 0, 4));
        let most = loop {
            let p = columns.next().expect("so many are enough");
            (0..5).for_each(|down| _ = sim.world.set(p - IVec3::Y * down, Block::Peat));
            let fit = Species::Pine.fit(sim.world.soil_for(Species::Pine, ground, usual.height));
            let most = Species::Pine.grown(usual.height, fit);
            if most < usual.height {
                break most;
            }
        };
        assert!(most >= usual.height - 2, "{most}");
        assert!(Species::GiantPine.fit(sim.world.soil_for(Species::GiantPine, ground, 25)) >= GOOD_SOIL);
        assert!(after_years(&mut sim.world, ground, 3).species.is_giant());
    }

    #[test]
    fn it_does_not_grow_into_anyone_or_what_was_built_in_its_crown() {
        let grows = |body: Option<i32>, builds: bool| {
            let (mut sim, ground) = field();
            assert!(sim.grow_to(ground, Block::PineSapling, Stage::Giant, 18));
            let seed = sim.world.land.tree_seed();
            let blocks = |height| {
                let tree = Tree { x: ground.x, y: ground.y, z: ground.z, height, species: Species::GiantPine };
                crate::saplings::blocks_of(seed, &tree)
            };
            let (old, new) = (blocks(18), blocks(19));
            let mut moves = new.iter().filter(|(p, b)| b.is_log() && old.get(p).is_some_and(|b| b.is_leaves()));
            let built = *moves.next().expect("a limb moves to where leaves were").0;
            if builds {
                sim.world.set(built, Block::Planks);
            }
            sim.world.bodies = body.map(|x| (ground + IVec3::new(x, 10, 0)).as_vec3().into()).into_iter().collect();
            let growing = *sim.world.growing_in(ground.x, ground.z).unwrap();
            for _ in 0..200 {
                let age = sim.world.growing_in(ground.x, ground.z).unwrap().age;
                sim.world.grow_tree(Growing { age, ..growing }, 1.0);
                if sim.world.tree_in(ground.x, ground.z).unwrap().height > 18 {
                    return true;
                }
            }
            assert!(!builds || sim.world.at(built) == Some(Block::Planks));
            false
        };
        assert!(grows(None, false) && grows(Some(12), false));
        assert!(!grows(Some(6), false) && !grows(None, true));
    }

    #[test]
    fn roots_lie_on_the_ground_around_the_trunk() {
        let (mut sim, ground) = field();
        // It's lower on one side.
        let low = ground + IVec3::new(-1, 0, 0);
        sim.world.set(low, Block::Air);
        assert!(sim.grow_at(ground, Block::LarchSapling, Stage::Giant));
        let tree = sim.world.tree_in(ground.x, ground.z).unwrap();
        let there: Vec<_> = roots(&tree).filter(|(p, b)| sim.world.at(*p) == Some(*b)).map(|(p, _)| p).collect();
        assert_eq!((roots(&tree).count(), there.len()), (8, 7));
        assert!(!there.contains(&(low + IVec3::Y)));
        let beside = |p: &IVec3| tree.stems().any(|(x, z, _)| (p.x - x).abs() + (p.z - z).abs() == 1);
        assert!(there.iter().all(beside) && !there.iter().any(|p| tree.is_at(p.x, p.z)));
        sim.world.take_away(&tree);
        assert!(there.iter().all(|p| !sim.world.at(*p).is_some_and(Block::is_roots)));
    }

    #[test]
    fn no_sticks_lie_over_roots_and_limbs_are_no_roof() {
        let (mut sim, ground) = field();
        assert!(sim.grow_to(ground, Block::PineSapling, Stage::Giant, 26));
        let tree = sim.world.tree_in(ground.x, ground.z).unwrap();
        assert!(roots(&tree).all(|(p, _)| sim.world.under_tree(p.x, p.z).is_none()));
        let blocks = crate::saplings::blocks_of(sim.world.land.tree_seed(), &tree);
        let limbs: Vec<_> = blocks.iter().filter(|(_, b)| b.is_thin_log()).map(|(p, _)| *p).collect();
        let on_ground = |p: &&IVec3| !roots(&tree).any(|(root, _)| (root.x, root.z) == (p.x, p.z));
        let limbs: Vec<_> = limbs.iter().filter(on_ground).map(|p| p.with_y(ground.y + 1)).collect();
        assert!(!limbs.is_empty() && !limbs.iter().any(|&p| sim.world.is_under_any_roof(p)));
    }

    #[test]
    fn one_gets_higher_once_those_around_it_are_gone() {
        let (mut sim, ground) = field();
        let by = ground + IVec3::X * 3;
        assert!(sim.grow_at(ground, Block::PineSapling, Stage::Full));
        assert!(sim.grow_at(by, Block::PineSapling, Stage::Full));
        // Not as far as a giant needs it.
        assert!(sim.grow_at(ground - IVec3::X * 10, Block::PineSapling, Stage::Full));
        let before = sim.world.tree_in(ground.x, ground.z).unwrap().height;
        assert_eq!(after_years(&mut sim.world, ground, 1).height, before);
        let other = sim.world.tree_in(by.x, by.z).unwrap();
        sim.world.take_away(&other);
        let after = after_years(&mut sim.world, ground, 1);
        assert_eq!((after.height, after.species), (before + extra(10, 1.0), Species::Pine));
    }

    /// Wherever it is in its tree cell, all of it holds, and all columns of its trunk are known to be its.
    #[test]
    fn giants_hold_together() {
        for i in 0..2 {
            for sapling in [Block::PineSapling, Block::LarchSapling] {
                let (mut sim, ground) = field();
                let ground = ground + IVec3::new(i, 0, 3 - i);
                assert!(sim.grow_to(ground, sapling, Stage::Giant, 15 + 6 * i));
                let tree = sim.world.tree_in(ground.x, ground.z).unwrap();
                assert!(tree.trunk().all(|p| sim.world.tree_at(p) == Some(tree)) && tree.stems().count() == 4);
                for pos in ChunkPos::new(0, 0).within(1) {
                    let failing = sim.world.failing(pos);
                    let falls: Vec<_> =
                        failing.floating.iter().chain(&failing.too_far).filter(|p| p.y > ground.y).collect();
                    assert!(falls.is_empty(), "{tree:?} {falls:?}");
                }
                let reach = |p: &IVec3| (p.x - tree.x).abs().max((p.z - tree.z).abs());
                let farthest = crate::saplings::blocks_of(1, &tree).keys().map(reach).max();
                assert!(farthest <= Some(GIANT_REACH), "{farthest:?}");
            }
        }
    }

    #[test]
    fn trees_in_new_land_are_as_high_as_they_get_there() {
        // As many as there are around one place with some that have room.
        let mut world = World::new(3, 1);
        let middle = ChunkPos::of_block(16850, 5200);
        middle.within(3).into_iter().for_each(|pos| _ = world.prepare(pos.x * 16, pos.z * 16));
        let all: Vec<_> = middle.within(2).into_iter().flat_map(|pos| world.trees_in_chunk(pos)).collect();
        // Those that are higher because of their room.
        let has_extra = |t: &Tree| world.growing_in(t.x, t.z).is_some_and(|growing| world.extra(growing) > 0);
        let all: Vec<_> = all.into_iter().filter(has_extra).collect();
        for _ in 0..8 {
            for tree in &all {
                if let Some(growing) = world.growing_in(tree.x, tree.z).copied() {
                    world.grow_tree(growing, 1.0);
                }
            }
        }
        let grew = |t: &&Tree| world.tree_in(t.x, t.z).is_some_and(|now| now.height > t.height + 1);
        let grew: Vec<_> = all.iter().filter(grew).collect();
        assert!(all.len() > 5 && grew.len() * 10 <= all.len(), "{} of {}: {grew:?}", grew.len(), all.len());
    }

    #[test]
    fn new_land_has_a_few_and_their_blocks_tell_which() {
        let near = |cell: i32| cell..cell + 75;
        let cells = || grid(near(4050), near(1250));
        let trees: Vec<_> = cells().filter_map(|(x, z)| crate::generate::tree(3, x, z)).collect();
        let giants: Vec<_> = trees.iter().filter(|t| t.species.is_giant()).collect();
        assert!((1..trees.len() / 200).contains(&giants.len()), "{} of {}", giants.len(), trees.len());
        let mut world = World::new(3, 1);
        for tree in giants {
            world.make_chunk(ChunkPos::of_block(tree.x, tree.z));
            assert_eq!(world.land.tree_in(tree.x, tree.z), Some(*tree));
        }
    }
}
