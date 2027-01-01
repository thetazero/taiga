//! All that moves in a world, apart from what's around it.

use crate::dragons::Bolt;
use crate::{Animal, Boat, Drop, FallingBlock, List, Person, Players, Sled};
use glam::IVec3;

/// All that moves.
pub struct Entities {
    /// The players, read as the one whose turn it is.
    pub me: Players,
    pub animals: List<Animal>,
    /// Those that aren't in there for most of the ticks while everyone sleeps: see `doze`.
    pub(crate) aside: Vec<Animal>,
    /// Ice that dragons threw, while it flies.
    pub bolts: Vec<Bolt>,
    pub sleds: List<Sled>,
    pub boats: List<Boat>,
    /// Items lying in the world.
    pub drops: Vec<Drop>,
    /// Blocks that nothing held up anymore, until they land.
    pub falling_blocks: Vec<FallingBlock>,
}

impl Entities {
    pub(crate) fn only(me: Person) -> Self {
        Self {
            me: Players::only(me),
            animals: List::default(),
            aside: Vec::new(),
            sleds: List::default(),
            boats: List::default(),
            drops: Vec::new(),
            falling_blocks: Vec::new(),
            bolts: Vec::new(),
        }
    }

    pub(crate) fn living(&self) -> impl Iterator<Item = &Animal> {
        self.animals.iter().filter(|a| !a.is_dead())
    }

    /// Whether any part of an animal is in a cell.
    pub(crate) fn animal_overlaps(&self, cell: IVec3) -> bool {
        self.living().any(|a| a.bodies().any(|b| b.overlaps(cell)))
    }

    /// Nothing moves: for drawing while time stands still. Players have more that has to hold still.
    pub(crate) fn hold_still(&mut self) {
        self.animals.iter_mut().for_each(|animal| animal.hold_still());
        self.bolts.iter_mut().for_each(|bolt| bolt.hold_still());
        self.sleds.iter_mut().for_each(Sled::hold_still);
        self.boats.iter_mut().for_each(Boat::hold_still);
        self.drops.iter_mut().for_each(|drop| drop.hold_still());
        self.falling_blocks.iter_mut().for_each(|falling| falling.hold_still());
    }
}
