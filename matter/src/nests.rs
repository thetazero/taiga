//! Nests, and the eggs in them.

use crate::{Block, Item};
use serde::{Deserialize, Serialize};

/// How much of its kcal a player gets from a raw egg. Roast, it's all of them.
const RAW: f32 = 0.4;

/// What laid an egg.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum EggOf {
    /// Of any kind.
    Songbird,
    Jay,
    Grouse,
    Goose,
    Owl,
    Eagle,
    Dragon,
}

macro_rules! names {
    ($of:expr, $roast:expr, $($kind:ident $name:literal),*) => {
        match ($of, $roast) {
            $(
                (EggOf::$kind, false) => concat!($name, " egg"),
                (EggOf::$kind, true) => concat!("roast ", $name, " egg"),
            )*
        }
    };
}

impl EggOf {
    pub const ALL: [Self; 7] =
        [EggOf::Songbird, EggOf::Jay, EggOf::Grouse, EggOf::Goose, EggOf::Owl, EggOf::Eagle, EggOf::Dragon];

    pub fn name(self, roast: bool) -> &'static str {
        names!(self, roast, Songbird "songbird", Jay "jay", Grouse "grouse", Goose "goose", Owl "owl", Eagle "eagle", Dragon "dragon")
    }

    /// How many kcal are in one: what its mother put into it, which a test in `sim` checks.
    fn kcal(self) -> f32 {
        match self {
            EggOf::Songbird => 10.6,
            EggOf::Jay => 3.2,
            EggOf::Grouse => 67.0,
            EggOf::Goose => 55.0,
            EggOf::Owl => 109.0,
            EggOf::Eagle => 261.0,
            EggOf::Dragon => 42_200.0,
        }
    }

    /// How many of those a player gets.
    pub fn food(self, roast: bool) -> f32 {
        // Whole, as it's shown, and at least one.
        (self.kcal() * if roast { 1.0 } else { RAW }).round().max(1.0)
    }

    pub fn weight(self) -> f32 {
        match self {
            EggOf::Songbird => 0.005,
            EggOf::Jay => 0.002,
            EggOf::Grouse | EggOf::Goose => 0.02,
            EggOf::Owl => 0.04,
            EggOf::Eagle => 0.1,
            EggOf::Dragon => 3.0,
        }
    }
}

/// What eggs were called before each was of a kind.
pub(crate) fn once_named(name: &str) -> Option<Item> {
    match name {
        "egg" => Some(Item::Egg(EggOf::Goose)),
        "roast egg" => Some(Item::RoastEgg(EggOf::Goose)),
        "small egg" => Some(Item::Egg(EggOf::Songbird)),
        "roast small egg" => Some(Item::RoastEgg(EggOf::Songbird)),
        _ => None,
    }
}

impl Block {
    /// How many eggs are in it, if it's a nest, or the bed of a goose.
    pub fn eggs(self) -> Option<u8> {
        let nest = self.nth(Block::Nest, Block::Nest4).or(self.nth(Block::DragonNest, Block::DragonNest1));
        nest.or(self.nth(Block::SmallBed, Block::SmallBed4))
    }

    pub fn is_dragon_nest(self) -> bool {
        matches!(self, Block::DragonNest | Block::DragonNest1)
    }

    /// What's in it, if there can be eggs in it. Nests of all birds look the same: `sim` knows whose each is.
    pub fn laid(self) -> Option<Item> {
        let of = match self {
            _ if self.is_dragon_nest() => EggOf::Dragon,
            _ if self.is_small_bed() => EggOf::Goose,
            _ => EggOf::Grouse,
        };
        self.eggs().map(|_| Item::Egg(of))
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
        match self {
            _ if self.is_dragon_nest() => Block::DragonNest,
            _ if self.is_small_bed() => Block::SmallBed,
            _ => Block::Nest,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eggs_from_before_each_was_of_a_kind_are_still_eggs() {
        assert_eq!(Item::named("egg"), Some(Item::Egg(EggOf::Goose)));
        assert_eq!(Item::named("roast egg"), Some(Item::RoastEgg(EggOf::Goose)));
        assert_eq!(Item::named("dragon egg"), Some(Item::Egg(EggOf::Dragon)));
        assert!(EggOf::ALL.into_iter().all(|of| Item::named(of.name(true)) == Some(Item::RoastEgg(of))));
    }
}
