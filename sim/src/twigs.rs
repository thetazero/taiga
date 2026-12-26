//! Birches and larches drop their leaves in autumn, and are twigs until spring. Each block of leaves turns into one of twigs at
//! its own time, and back. That goes only by where it is and the date, so it's the same whether or not anyone was there.

use crate::climate::bareness;
use crate::noise::place_hash01;
use crate::{Block, ChunkPos, World, chunk::Chunk};
use glam::IVec3;

/// Leaves, and the twigs that they are in winter.
const SHED: [(Block, Block); 3] = [
    (Block::BirchLeaves, Block::BirchTwigs),
    (Block::LarchLeaves, Block::LarchTwigs),
    (Block::LarchCones, Block::LarchTwigCones),
];

impl Block {
    /// Leaves that are gone in winter, but for the twigs, or those twigs.
    pub fn is_shed(self) -> bool {
        SHED.iter().any(|(leaves, twigs)| self == *leaves || self == *twigs)
    }

    /// Whether it's what's left of leaves in winter. Rain and snow fall through.
    pub fn is_twigs(self) -> bool {
        SHED.iter().any(|(_, twigs)| self == *twigs)
    }

    /// The leaves that twigs have in summer. Anything else is as it is.
    pub fn in_leaf(self) -> Self {
        SHED.iter().find(|(_, twigs)| self == *twigs).map_or(self, |(leaves, _)| *leaves)
    }

    /// The other way around.
    fn without_leaves(self) -> Self {
        SHED.iter().find(|(leaves, _)| self == *leaves).map_or(self, |(_, twigs)| *twigs)
    }
}

/// Whether leaves in a place are twigs, when that share of all are.
fn is_bare(seed: u32, p: IVec3, share: f32) -> bool {
    place_hash01(seed ^ 0x7716 ^ (p.y as u32) << 16, p.x, p.z) < share
}

impl World {
    /// What a block is in a place at this time of the year.
    pub(crate) fn in_season(&self, p: IVec3, block: Block) -> Block {
        if !block.is_shed() {
            return block;
        }
        let bare = is_bare(self.seed(), p, bareness(self.time, p.z as f32));
        if bare { block.without_leaves() } else { block.in_leaf() }
    }

    /// Have the leaves in a chunk be twigs or not, as they are at this time of the year. Snow falls off those that turn into twigs.
    pub(crate) fn turn_leaves(&mut self, pos: ChunkPos) {
        let shed = self.chunks[&pos].filled().filter(|(_, block)| block.is_shed());
        let shed = shed.map(|(i, block)| (Chunk::cell(pos, i), block));
        let turned = shed.map(|(p, block)| (p, block, self.in_season(p, block))).filter(|(_, was, is)| was != is);
        let turned: Vec<_> = turned.map(|(p, _, is)| (p, is)).collect();
        if turned.is_empty() {
            return;
        }
        self.note_before_snow(pos);
        for (p, block) in turned {
            self.put(p, block);
            if block.is_twigs() {
                self.drop_snow(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::{WINTER, YEAR};
    use crate::snow::lets_snow_by;
    use crate::{DAY, made};

    const SUMMER: f64 = 2.0 * DAY;
    const MIDWINTER: f64 = WINTER + 4.0 * DAY;

    #[test]
    fn only_twigs_let_rain_and_snow_by() {
        for (leaves, twigs) in SHED {
            assert!(!lets_snow_by(leaves) && leaves.stops_rain(), "{leaves:?}");
            assert!(lets_snow_by(twigs) && !twigs.stops_rain(), "{twigs:?}");
            assert_eq!((leaves.without_leaves(), twigs.in_leaf()), (twigs, leaves));
        }
    }

    #[test]
    fn each_turns_once_in_autumn_and_once_in_spring() {
        for p in (0..50).map(|i| IVec3::new(i, 70 + i % 7, -3 * i)) {
            let bare = |step: i32| is_bare(1, p, bareness(f64::from(step) * YEAR / 240.0, 0.0));
            let turns = (0..240).filter(|&step| bare(step) != bare(step + 1)).count();
            assert_eq!((turns, bare(20), bare(130)), (2, false, true), "{p}");
        }
    }

    #[test]
    fn snow_that_falls_through_twigs_gets_past_the_leaves_right_under_them() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let ground = IVec3::new(5, world.highest(5, 5), 5);
        let twigs = ground + IVec3::Y * 10;
        world.set(twigs, Block::BirchTwigs);
        [1, 2].into_iter().for_each(|down| world.set(twigs - IVec3::Y * down, Block::BirchLeaves));
        assert_eq!(world.highest(5, 5), ground.y);
        world.put(twigs + IVec3::Y, Block::Snow3);
        world.drop_snow(twigs);
        assert_eq!((world.at(twigs + IVec3::Y), world.snow_on(ground)), (Some(Block::Air), 3));
        // On leaves with room over them, it stays.
        world.set(ground + IVec3::Y * 5, Block::BirchLeaves);
        assert_eq!(world.highest(5, 5), ground.y + 5);
    }

    #[test]
    fn snow_on_the_top_of_a_tree_gets_past_its_trunk() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let ground = IVec3::new(7, world.highest(7, 7), 7);
        (1..=8).for_each(|up| world.set(ground + IVec3::Y * up, Block::ThinBirchLog));
        let around = (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z)));
        for (x, z) in around.clone() {
            (5..=10).map(|up| ground + IVec3::new(x, up, z)).for_each(|p| {
                if world.at(p) == Some(Block::Air) {
                    world.set(p, Block::BirchLeaves);
                }
            });
        }
        let top = ground + IVec3::Y * 10;
        world.set(top, Block::BirchTwigs);
        world.put(top + IVec3::Y, Block::Snow3);
        world.drop_snow(top);
        let lies: i32 = around.map(|(x, z)| world.snow_on(ground + IVec3::new(x, 0, z))).sum();
        assert_eq!((world.at(top + IVec3::Y), lies), (Some(Block::Air), 3));
    }

    #[test]
    fn leaves_turn_into_twigs_and_back_but_not_where_a_branch_was_cut_off() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let pos = ChunkPos::new(0, 0);
        let high = made::GROUND + 30;
        let [birch, larch, cut, spruce] = [2, 5, 8, 11].map(|x| IVec3::new(x, high, 5));
        for (p, block) in [
            (birch, Block::BirchLeaves),
            (larch, Block::LarchLeaves),
            (cut, Block::BirchLeaves),
            (spruce, Block::SpruceLeaves),
        ] {
            world.set(p, block);
        }
        world.set(birch + IVec3::Y, Block::Snow3);
        let now = |world: &World| [birch, larch, cut, spruce].map(|p| world.at(p).unwrap());
        world.time = MIDWINTER;
        world.turn_leaves(pos);
        assert_eq!(now(&world), [Block::BirchTwigs, Block::LarchTwigs, Block::BirchTwigs, Block::SpruceLeaves]);
        assert_eq!(world.at(birch + IVec3::Y), Some(Block::Air), "its snow fell");
        world.set(cut, Block::Air);
        world.time = YEAR + SUMMER;
        world.turn_leaves(pos);
        assert_eq!(now(&world), [Block::BirchLeaves, Block::LarchLeaves, Block::Air, Block::SpruceLeaves]);
    }
}
