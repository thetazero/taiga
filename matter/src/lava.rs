//! What lava is like: it glows, burns whoever is in it, and turns to rock where water gets to it.

use crate::Block;

/// How far lava gets from the heart that it comes from, along x and z, before it's rock.
pub const REACH: f32 = 30.0;

impl Block {
    /// Whether lava runs into it: what's not solid goes, and water turns it to rock there. Campfires hold it back, and are lit and
    /// kept burning by it.
    pub fn lets_lava_in(self) -> bool {
        !self.is_solid() && !self.is_lava() && !self.is_campfire()
    }

    pub fn is_lava(self) -> bool {
        self == Block::Lava
    }

    /// Whether it burns who's in it: a lit fire, or lava.
    pub fn burns_bodies(self) -> bool {
        self.fire() > 0.0 || self.is_lava()
    }

    /// Whether it can be put into this, if that's lava: only what's solid can.
    pub fn fills_in(self, lava: Block) -> bool {
        lava.is_lava() && self.is_solid()
    }

    /// Whether lava that touches it cools at once: water, snow and ice.
    pub fn quenches(self) -> bool {
        self.is_wet() || self.is_any_ice() || self.is_snow()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lava_burns_and_shines_but_is_no_campfire() {
        let lava = Block::Lava;
        assert!(lava.burns_bodies() && lava.glow() == 1.0 && !lava.is_solid());
        assert!(!lava.is_campfire() && !Block::Obsidian.burns_bodies() && Block::LitCampfire.burns_bodies());
    }

    #[test]
    fn it_runs_into_all_but_what_is_solid() {
        for block in [Block::Air, Block::Water, Block::TallGrass1, Block::Torch] {
            assert!(block.lets_lava_in(), "{block:?}");
        }
        for block in [Block::Lava, Block::Basalt, Block::LavaHeart, Block::StoneBricks, Block::Campfire] {
            assert!(!block.lets_lava_in(), "{block:?}");
        }
    }

    #[test]
    fn only_what_is_wet_or_frozen_quenches_it() {
        for block in [Block::Water, Block::ThickIce, Block::IceBlock, Block::Snow3, Block::PackedSnow] {
            assert!(block.quenches(), "{block:?}");
        }
        for block in [Block::Air, Block::Basalt, Block::Lava, Block::BlackSand] {
            assert!(!block.quenches(), "{block:?}");
        }
    }
}
