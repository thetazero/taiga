//! Cutting all that's ripe in front of someone with a scythe.

use crate::food::Batch;
use crate::{Item, Sim};
use glam::IVec3;
use taiga_matter::mowing::in_stroke;

impl Sim {
    /// Cut all that one stroke gets, of a scythe that reaches so far, and leave it in a pile where that was aimed at. What
    /// snow covers stays.
    pub(crate) fn mow(&mut self, pos: IVec3, reach: i32) {
        // From the ground, whichever part of the grass was aimed at.
        let at = if self.under_grass_top(pos).is_some() { pos - IVec3::Y } else { pos };
        let mut pile: Vec<(Item, u32)> = Vec::new();
        for p in in_stroke(self.entities.me.player.pos, self.entities.me.player.yaw, reach, at) {
            // The top of grass comes off with what's under it, unless snow hides that.
            let Some(block) = self.world.outermost(p).filter(|b| b.is_mown()) else { continue };
            if self.under_grass_top(p).is_some() {
                continue;
            }
            self.count_dug(block, p);
            for (item, batch) in self.turn().gather(p, block) {
                match pile.iter_mut().find(|(other, _)| *other == item) {
                    Some((_, count)) => *count += batch.count,
                    None => pile.push((item, batch.count)),
                }
            }
        }
        for (item, count) in pile {
            self.turn().drop_item(item, Batch { rot: 0.0, count }, at.as_vec3() + 0.5);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Block, Item, Metal, Sim, Sown, Tool, made};
    use glam::{IVec3, Vec3};

    /// With a copper scythe in hand, looking north, and where they stand, with bare ground all around.
    fn mower() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        sim.entities.me.inventory = Default::default();
        sim.entities.me.inventory.add(Item::Tool(Tool::Scythe, Metal::Copper), 1);
        let at = sim.entities.me.player.pos.floor().as_ivec3();
        (sim.entities.me.player.pos, sim.entities.me.player.yaw) =
            ((at.as_vec3() + Vec3::new(0.5, 0.0, 0.5)).into(), 0.0);
        for p in (-4..=4).flat_map(|x| (-4..=4).map(move |z| at + IVec3::new(x, 0, z))) {
            sim.world.set(p - IVec3::Y, Block::Soil);
            (0..3).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        }
        sim.entities.drops.clear();
        (sim, at)
    }

    #[test]
    fn a_stroke_cuts_what_is_ripe_in_front_and_wears_the_scythe_once() {
        let (mut sim, at) = mower();
        let [grass, ripe, unripe, clover, small, far, behind] =
            [(0, -2), (2, -2), (1, -2), (-2, -1), (0, -1), (0, -4), (1, 1)].map(|(x, z)| at + IVec3::new(x, 0, z));
        sim.world.set(grass, Block::TallGrass4);
        sim.world.set(grass + IVec3::Y, Block::TallGrassTop4);
        sim.world.set(ripe, Sown::Barley.stage(3));
        sim.world.set(unripe, Sown::Barley.stage(2));
        sim.world.set(clover, Block::Clover);
        sim.world.set(small, Block::SmallClover);
        [far, behind].map(|p| sim.world.set(p, Block::Clover));
        // At its top.
        sim.finish_digging(grass + IVec3::Y);
        let left = [grass, grass + IVec3::Y, ripe, unripe, clover, small, far, behind];
        let (air, little, full) = (Block::Air, Block::SmallClover, Block::Clover);
        let expected = [air, air, air, Sown::Barley.stage(2), little, little, full, full];
        assert_eq!(left.map(|p| sim.world.at(p).unwrap()), expected);
        // The fiber of grass, straw and clover is one pile.
        let given: Vec<_> = sim.entities.drops.iter().map(|d| (d.item, d.batch.count)).collect();
        assert!(given.len() == 2 && given.contains(&(Item::Fiber, 2 + 2 + 18)) && given.contains(&(Item::Grain, 3)));
        let scythe = Item::Tool(Tool::Scythe, Metal::Copper);
        let uses = scythe.durability().unwrap() as f32;
        assert_eq!(sim.entities.me.inventory.condition(scythe), Some(1.0 - 1.0 / uses));
    }

    #[test]
    fn a_stroke_goes_up_and_down_a_step_and_leaves_what_snow_covers() {
        let (mut sim, feet) = mower();
        let at = feet - IVec3::Z * 2;
        let [up, down, covered] = [IVec3::new(1, 1, 0), IVec3::new(-1, -1, 0), IVec3::Z].map(|by| at + by);
        sim.world.set(up - IVec3::Y, Block::Soil);
        sim.world.set(down - IVec3::Y, Block::Soil);
        [at, up, down, covered].map(|p| sim.world.set(p, Sown::Turnip.stage(3)));
        sim.world.bury(covered, 2);
        sim.finish_digging(at);
        assert_eq!([at, up, down].map(|p| sim.world.at(p)), [Some(Block::Air); 3]);
        assert_eq!((sim.world.at(covered), sim.world.buried(covered)), (Some(Sown::Turnip.stage(3)), 2));
    }

    #[test]
    fn tops_of_grass_that_stick_out_of_deep_snow_are_cut() {
        let (mut sim, at) = mower();
        let tops = [IVec3::new(0, 1, -2), IVec3::new(2, 1, -2)].map(|by| at + by);
        for top in tops {
            sim.world.set(top - IVec3::Y, Block::of_snow(8));
            sim.world.set(top, Block::TallGrassTop4);
        }
        sim.finish_digging(tops[0]);
        assert_eq!(tops.map(|p| sim.world.at(p)), [Some(Block::Air); 2]);
        assert_eq!(tops.map(|p| sim.world.at(p - IVec3::Y)), [Some(Block::of_snow(8)); 2]);
    }
}
