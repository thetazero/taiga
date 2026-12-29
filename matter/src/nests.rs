//! Nests, and the eggs in them.

use crate::{Block, Item};

impl Block {
    /// How many eggs are in it, if it's a nest, or the bed of a goose.
    pub fn eggs(self) -> Option<u8> {
        let nest = self.nth(Block::Nest, Block::Nest4).or(self.nth(Block::DragonNest, Block::DragonNest1));
        nest.or(self.nth(Block::SmallBed, Block::SmallBed4))
    }

    /// What's in it, if there can be eggs in it.
    pub fn laid(self) -> Option<Item> {
        let is_dragons = matches!(self, Block::DragonNest | Block::DragonNest1);
        self.eggs().map(|_| if is_dragons { Item::DragonEgg } else { Item::Egg })
    }

    /// Whether it's one that a bird made.
    pub fn is_nest(self) -> bool {
        self.eggs().is_some() && !self.is_small_bed()
    }

    pub fn holds_eggs(self) -> bool {
        self.eggs().is_some()
    }

    /// The same nest without eggs.
    pub fn emptied(self) -> Self {
        match self.laid() {
            Some(Item::DragonEgg) => Block::DragonNest,
            _ if self.is_small_bed() => Block::SmallBed,
            _ => Block::Nest,
        }
    }
}
