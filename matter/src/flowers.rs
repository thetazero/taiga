//! Flowers, and the crops that grow wild.

use crate::Block;

pub const FLOWERS: [Block; 3] = [Block::Fireweed, Block::Buttercup, Block::Harebell];
pub const WILD_CROPS: [Block; 3] = [Block::WildTurnip, Block::WildCabbage, Block::WildFlax];

impl Block {
    pub fn is_flower(self) -> bool {
        FLOWERS.contains(&self) || self.is_wild_crop()
    }

    pub fn is_wild_crop(self) -> bool {
        WILD_CROPS.contains(&self)
    }
}
