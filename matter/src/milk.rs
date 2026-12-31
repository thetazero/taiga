//! What milk is carried in.

use crate::{Block, Item};
use serde::{Deserialize, Serialize};

/// How many kcal are in a potful.
const POTFUL: f32 = 100.0;

/// What milk is carried in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Vessel {
    /// Of fired clay.
    Pot,
    /// Of copper.
    Bucket,
}

impl Vessel {
    pub const ALL: [Self; 2] = [Vessel::Pot, Vessel::Bucket];

    pub fn empty(self) -> Item {
        match self {
            Vessel::Pot => Item::Block(Block::Pot),
            Vessel::Bucket => Item::Bucket,
        }
    }

    /// What it's called with milk in it.
    pub(crate) fn of_milk(self) -> &'static str {
        match self {
            Vessel::Pot => "pot of milk",
            Vessel::Bucket => "bucket of milk",
        }
    }

    /// How many potfuls fit in it. A deer has two at most.
    pub fn potfuls(self) -> u32 {
        match self {
            Vessel::Pot => 1,
            Vessel::Bucket => 2,
        }
    }

    /// How many kcal are in the milk in it.
    pub fn feeds(self) -> f32 {
        POTFUL * self.potfuls() as f32
    }

    /// How much of the milk that a deer has at most fills it.
    pub fn takes(self) -> f32 {
        self.potfuls() as f32 / Vessel::Bucket.potfuls() as f32
    }
}

impl Item {
    /// Which one it is, if milk can go in it.
    pub fn vessel(self) -> Option<Vessel> {
        Vessel::ALL.into_iter().find(|vessel| vessel.empty() == self)
    }

    /// What's left when what's in it is used up.
    pub fn emptied(self) -> Option<Self> {
        match self {
            Item::Milk(vessel) => Some(vessel.empty()),
            _ => None,
        }
    }

    /// What it is once it has gone bad. Milk is poured out.
    pub fn gone_bad(self) -> Self {
        self.emptied().unwrap_or(Item::Rotten)
    }
}
