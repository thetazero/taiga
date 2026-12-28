//! What becomes of small things when something takes their place. They're of two kinds. Junk is replaced, and gone.
//! What's worth having isn't built over, and breaks into items when anything else takes its place. Something new
//! that's small only has to be put in one of them: what `is_plant` is worth having, unless it's in `is_junk`.

use crate::Block;

impl Block {
    /// Whether it's small, and nobody minds if it's gone.
    pub fn is_junk(self) -> bool {
        let is_grass = (self.is_tall_grass() && !self.is_wild_crop()) || self.snowy_grass().is_some();
        // Sticks are all over the forest, and reeds along the water.
        let is_common =
            is_grass || matches!(self, Block::Shrub | Block::Sedge | Block::Reeds | Block::ReedsTop | Block::Sticks);
        is_common || self.is_thin_snow() || self == Block::LooseDirt
    }

    /// Whether it's small, but nobody would want to lose it.
    pub fn is_worth_having(self) -> bool {
        self.is_plant() && !self.is_junk()
    }

    /// Whether something can be built here, or grow without breaking anything.
    pub fn has_room(self) -> bool {
        self == Block::Air || self.is_junk()
    }

    /// Whether what isn't built, like what falls, can take its place.
    pub fn can_be_crushed(self) -> bool {
        self.has_room() || self.is_worth_having()
    }
}

impl Block {
    /// Whether sticks can lie on it.
    pub fn holds_sticks(self) -> bool {
        self.is_solid() || self.is_thin_snow()
    }

    /// Whether a rock or stick can be put on it.
    pub fn holds_lone(self) -> bool {
        self.is_level() || self.is_thin_snow()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
