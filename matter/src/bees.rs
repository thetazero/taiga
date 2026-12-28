//! Nests and hives of bees, and the honey in them.

use crate::{Block, Item};

/// The most combs of honey in a hive that someone built, and how many steps nests and hives look fuller in.
pub const COMBS: u8 = 3;

/// What so many combs give.
pub fn out_of_combs(combs: u32) -> [(Item, u32); 2] {
    [(Item::Honey, combs), (Item::Wax, combs)]
}

impl Block {
    /// How full of honey it looks, up to `COMBS`, if it's a nest of bees or a hive for them. In one that was built, that's
    /// how many combs there are.
    pub fn combs(self) -> Option<u8> {
        self.nth(Block::Hive, Block::Hive3).or_else(|| self.nth(Block::Beehive, Block::Beehive3))
    }

    /// Whether it's a nest of wild bees.
    pub fn is_hive(self) -> bool {
        self.nth(Block::Hive, Block::Hive3).is_some()
    }

    /// Whether it's a hive that someone built.
    pub fn is_beehive(self) -> bool {
        self.nth(Block::Beehive, Block::Beehive3).is_some()
    }

    /// The same nest or hive, looking this full.
    pub fn with_combs(self, combs: u8) -> Self {
        let first = if self.is_beehive() { Block::Beehive } else { Block::Hive };
        first.plus(combs.min(COMBS))
    }
}
