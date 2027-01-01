//! What things in hand are placed as, and what they do to a block.

use crate::{Block, Item};

/// What something in hand does to the block that's looked at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tending {
    /// In a fire, it becomes this.
    Roast(Item),
    Grind,
    /// An engine.
    Stoke,
    /// Of flour, with the water in a pot.
    MakeDough,
    /// A pot, with snow, which melts in it if it's over a fire.
    FillPot,
    /// It burns in a campfire for so many seconds.
    Fuel(f32),
    /// It's lit there.
    Light,
    /// It lights the torch there.
    LightBlock,
}

impl Block {
    /// What something in hand is for here, if it's not to be placed.
    pub fn tended_with(self, item: Item) -> Option<Tending> {
        let burns = self.fire() > 0.0;
        let torch = self.torch();
        match item.torch() {
            _ if let Some(roast) = item.roasted().filter(|_| burns) => Some(Tending::Roast(roast)),
            _ if self == Block::Pot && item == Item::Block(Block::Snow1) => Some(Tending::FillPot),
            _ if self == Block::Mill && item.is_grain() => Some(Tending::Grind),
            _ if self.in_engine() && item.engine_fuel().is_some() => Some(Tending::Stoke),
            _ if self == Block::PotOfWater && item == Item::Flour => Some(Tending::MakeDough),
            _ if let Some(fuel) = item.fuel().filter(|_| self.is_campfire()) => Some(Tending::Fuel(fuel)),
            Some((_, false)) if burns || torch.is_some_and(|t| t.lit) => Some(Tending::Light),
            Some((_, true)) if torch.is_some_and(|t| !t.lit) => Some(Tending::LightBlock),
            _ => None,
        }
    }

    /// Whether it takes a press of the button for each: what was just pulled up, or made in a fire, shouldn't be placed
    /// right away.
    pub fn is_put_singly(self) -> bool {
        self.has_to_root() || self.is_pot() || self.lone().is_some() || self.is_sign() || self.is_trophy()
    }

    /// What's taken from the inventory to place it.
    pub fn placed_from(self) -> Item {
        let ingot = self.ingots().map(|(metal, _)| Item::Ingot(metal));
        self.lone().or(ingot).unwrap_or(Item::Block(self))
    }
}

impl Item {
    /// What it's placed as, if it can be.
    pub fn places(self) -> Option<Block> {
        match self {
            Item::Block(block) => Some(block),
            Item::Rock => Some(Block::LoneRock),
            Item::Stick => Some(Block::LoneStick),
            Item::Ingot(metal) => Block::of_ingots(metal, 1),
            _ => None,
        }
    }
}
