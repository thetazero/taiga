//! What becomes of small things when something takes their place. They're of two kinds. Junk is replaced, and gone.
//! What's worth having isn't built over, and breaks into items when anything else takes its place. Something new
//! that's small only has to be put in one of them: what `is_plant` is worth having, unless it's in `is_junk`.

use crate::bees::out_of_combs;
use crate::food::Batch;
use crate::hands::all_drops;
use crate::{Block, Sim, World};
use glam::IVec3;

impl Block {
    /// Whether it's small, and nobody minds if it's gone.
    pub(crate) fn is_junk(self) -> bool {
        let is_grass = (self.is_tall_grass() && !self.is_wild_crop()) || self.snowy_grass().is_some();
        // Sticks are all over the forest, and reeds along the water.
        let is_common =
            is_grass || matches!(self, Block::Shrub | Block::Sedge | Block::Reeds | Block::ReedsTop | Block::Sticks);
        is_common || self.is_thin_snow() || self == Block::LooseDirt
    }

    /// Whether it's small, but nobody would want to lose it.
    pub(crate) fn is_worth_having(self) -> bool {
        self.is_plant() && !self.is_junk()
    }

    /// Whether something can be built here, or grow without breaking anything.
    pub(crate) fn has_room(self) -> bool {
        self == Block::Air || self.is_junk()
    }

    /// Whether what isn't built, like what falls, can take its place.
    pub(crate) fn can_be_crushed(self) -> bool {
        self.has_room() || self.is_worth_having()
    }
}

impl World {
    /// Something takes away the block that was here, or its place. If that was worth having, it breaks into items.
    pub(crate) fn break_up(&mut self, p: IVec3, before: Block) {
        if before.is_worth_having() {
            self.broken.push((p, before));
        }
    }

    /// A block changed. If something else took the place of what was here, that isn't lost.
    pub(crate) fn crush(&mut self, p: IVec3, before: Block, after: Block) {
        if after.is_water() && before.holds_water() {
            // It was taken out of the water around it, which didn't break it.
            return;
        }
        let washes = after.is_water() && before.needs_floor();
        let grew = before.is_sapling() && after.is_log();
        if washes {
            self.broken.push((p, before));
        } else if after.is_water() || (after.is_solid() && !after.is_snow() && !grew) {
            self.break_up(p, before);
        }
    }

    /// What was under a cell is gone. What needs a floor breaks then, as do rocks, and what was put on it.
    pub(crate) fn loosen(&mut self, p: IVec3) {
        if let Some(block) = self.at(p).filter(|b| b.needs_floor() || (b.lies_on_snow() && b.is_worth_having())) {
            self.set(p, Block::Air);
            self.broken.push((p, block));
        }
    }
}

impl Sim {
    /// What broke because something took its place lies there as items.
    pub(crate) fn drop_broken(&mut self) {
        for (p, block) in std::mem::take(&mut self.world.broken) {
            // More combs than it looks like.
            let combs = if block.is_hive() { self.break_hive(p) } else { None };
            if block.is_small_bed() {
                self.lose_eggs(p);
            }
            let given = combs.map_or_else(|| all_drops(block, p, self.ticks), |combs| out_of_combs(combs).into());
            for (item, count) in given {
                self.drop_item(item, Batch { rot: 0.0, count }, p.as_vec3() + 0.5);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, Metal, made};

    #[test]
    fn small_things_are_junk_or_worth_having() {
        use Block::*;
        for block in
            [TallGrass1, TallGrass5, TallGrassTop5, Fireweed, SnowyGrass3, Shrub, Sedge, Reeds, ReedsTop, Sticks, Snow3]
        {
            assert!(block.is_junk() && !block.is_worth_having(), "{block:?}");
        }
        for block in [
            CopperNugget,
            IronNugget,
            Pebbles,
            LoneRock,
            LoneStick,
            Mushroom,
            CaveFungus,
            Cones1,
            Cones4,
            BlueberryBush,
            RipeBlueberryBush,
            SpruceSapling,
            Barley1,
            RipeTurnip,
            WildFlax,
            Nest,
            DragonNest,
            Hive,
            Web,
        ] {
            assert!(!block.is_junk() && block.is_worth_having(), "{block:?}");
        }
        assert!(!Stone.can_be_crushed() && !Snow.can_be_crushed());
    }

    #[test]
    fn what_is_worth_having_breaks_when_something_takes_its_place() {
        use Block::*;
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        let mut broken = |before: Block, after: Block| {
            world.set(p, before);
            world.set(p, after);
            world.set(p, Air);
            std::mem::take(&mut world.broken).into_iter().map(|b| b.1).collect::<Vec<_>>()
        };
        for after in [Stone, SpruceLog, Water, IceBlock, Lodge] {
            assert_eq!(broken(CopperNugget, after), [CopperNugget], "{after:?}");
            assert_eq!(broken(Shrub, after), [], "{after:?}");
        }
        // It's picked, snowed on, or grows.
        for (before, after) in
            [(CopperNugget, Air), (Mushroom, Snow3), (RipeBlueberryBush, BlueberryBush), (SpruceSapling, SpruceLog)]
        {
            assert_eq!(broken(before, after), [], "{before:?}");
        }
        let fire = Block::of_fire(100.0);
        for built in [SteelRails, fire, Rug] {
            assert_eq!(broken(built, Water), [built]);
        }
    }

    #[test]
    fn what_needs_a_floor_does_not_stay_over_open_water() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        let fire = Block::of_fire(100.0);
        for block in [Block::SteelRailsX, fire, Block::Rug, Block::Planks] {
            world.set(p, block);
            world.drop_into_water(p - IVec3::Y);
        }
        assert_eq!(world.broken, [Block::SteelRailsX, fire, Block::Rug].map(|b| (p, b)));
        assert_eq!(world.at(p), Some(Block::Planks));
    }

    #[test]
    fn what_broke_lies_there_as_items() {
        let mut sim = made::sim(1, 1);
        let p = IVec3::Y * (made::GROUND + 20);
        sim.world.broken =
            [Block::CopperNugget, Block::RipeBlueberryBush, Block::of_fire(100.0)].map(|b| (p, b)).into();
        sim.drop_broken();
        let bush = Block::BlueberryBush.harvest().expect("it's a bush")[0].0;
        for item in [Item::Nugget(Metal::Copper), bush, Item::Block(Block::Campfire)] {
            assert_eq!(sim.drops.iter().filter(|d| d.item == item).count(), 1, "{item:?}");
        }
        assert!(sim.drops.len() > 3, "the berries too");
    }
}
