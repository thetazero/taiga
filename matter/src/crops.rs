//! Crops that are sown, and berries: which block is which.

use crate::{Block, Item};
use serde::{Deserialize, Serialize};

/// How much hay a grown clover gives each time that it's cut. If that's once a day, it's still more fodder than from any other
/// crop, even cabbage in the best soil: `sim` tests that.
const CLOVER_HAY: u32 = 18;

/// How many blocks there are of each crop that's sown: its stages, and frozen.
pub const STATES: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Berry {
    Blueberry,
    Lingonberry,
    Raspberry,
}

impl Berry {
    pub const ALL: [Self; 3] = [Berry::Blueberry, Berry::Lingonberry, Berry::Raspberry];

    /// Which grow wild on some ground, if any do.
    pub fn on(ground: Block) -> Option<Self> {
        match ground {
            Block::Moss => Some(Berry::Blueberry),
            Block::Lichen | Block::SandyLichen => Some(Berry::Lingonberry),
            Block::Grass | Block::LushGrass => Some(Berry::Raspberry),
            _ => None,
        }
    }

    /// Its bush, in some state.
    pub fn bush(self, bush: Bush) -> Block {
        Block::ALL[Block::YoungBlueberryBush as usize + Bush::ALL.len() * self as usize + bush as usize]
    }
}

/// What a bush is like.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bush {
    /// It just came up, or was planted.
    Young,
    /// Without berries, as when they're picked or in winter.
    Bare,
    Ripe,
    /// It's in deep shade. It has no berries.
    Unhealthy,
    Dead,
}

impl Bush {
    pub const ALL: [Self; 5] = [Bush::Young, Bush::Bare, Bush::Ripe, Bush::Unhealthy, Bush::Dead];
}

/// What the player sows on tilled soil.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub enum Sown {
    #[default]
    Barley,
    Turnip,
    Cabbage,
    Flax,
}

impl Sown {
    pub const FIELD: [Self; 4] = [Sown::Barley, Sown::Turnip, Sown::Cabbage, Sown::Flax];

    /// What it's called in saves.
    pub fn name(self) -> &'static str {
        match self {
            Sown::Barley => "barley",
            Sown::Turnip => "turnip",
            Sown::Cabbage => "cabbage",
            Sown::Flax => "flax",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::FIELD.into_iter().find(|s| s.name() == name)
    }

    /// What it looks like, from 0 for just sown to 3 for ripe.
    pub fn stage(self, stage: usize) -> Block {
        self.state(stage.min(3))
    }

    /// At a stage, or frozen.
    pub fn state(self, state: usize) -> Block {
        let i = Self::FIELD.iter().position(|&s| s == self).unwrap_or(0);
        Block::ALL[Block::Barley1 as usize + STATES * i + state]
    }

    /// Whether a block is this, in any state.
    pub fn is(self, block: Block) -> bool {
        block.crop() == Some(self)
    }

    /// What's sown to get it.
    pub fn seed(self) -> Item {
        match self {
            Sown::Barley => Item::Grain,
            Sown::Turnip => Item::TurnipSeeds,
            Sown::Cabbage => Item::CabbageSeeds,
            Sown::Flax => Item::FlaxSeeds,
        }
    }

    /// What's harvested of it: enough seeds to sow more than there was.
    fn harvest(self) -> Vec<(Item, u32)> {
        match self {
            // And its straw.
            Sown::Barley => vec![(Item::Grain, 3), (Item::Fiber, 2)],
            Sown::Turnip => vec![(Item::Turnip, 1), (Item::TurnipSeeds, 2)],
            Sown::Cabbage => vec![(Item::Cabbage, 1), (Item::CabbageSeeds, 2)],
            Sown::Flax => vec![(Item::Flax, 2), (Item::FlaxSeeds, 2)],
        }
    }
}

impl Item {
    /// What grows if it's sown on tilled soil.
    pub fn sows(self) -> Option<Sown> {
        match self {
            Item::DriedGrain => Some(Sown::Barley),
            _ => Sown::FIELD.into_iter().find(|s| s.seed() == self),
        }
    }
}

impl Block {
    /// Which crop that's sown it is, in any state, and which state.
    fn crop_state(self) -> Option<(Sown, usize)> {
        let i = (self as usize).checked_sub(Block::Barley1 as usize)?;
        Some((*Sown::FIELD.get(i / STATES)?, i % STATES))
    }

    /// Which crop that's sown it is, in any state.
    pub fn crop(self) -> Option<Sown> {
        self.crop_state().map(|c| c.0)
    }

    pub fn is_crop(self) -> bool {
        self.crop().is_some()
    }

    pub fn is_ripe_crop(self) -> bool {
        self.crop_state().is_some_and(|c| c.1 == STATES - 2)
    }

    /// Whether animals eat it.
    pub fn is_edible_crop(self) -> bool {
        self.is_crop() && !self.is_frozen_crop()
    }

    pub fn is_frozen_crop(self) -> bool {
        self.crop_state().is_some_and(|c| c.1 == STATES - 1)
    }

    pub fn is_frozen_soil(self) -> bool {
        use Block::*;
        matches!(self, FrozenSoil | FrozenDarkSoil | FrozenFertileSoil | FrozenFertileDarkSoil)
    }

    /// Whether it's tilled soil that a bone was used on.
    pub fn is_fertilized(self) -> bool {
        use Block::*;
        matches!(self, FertileSoil | FertileDarkSoil | FrozenFertileSoil | FrozenFertileDarkSoil)
    }

    /// Tilled soil once it's frozen, or thawed. Anything else stays what it is.
    pub fn frozen_soil(self, is_frozen: bool) -> Self {
        use Block::*;
        const PAIRS: [[Block; 2]; 4] = [
            [Soil, FrozenSoil],
            [DarkSoil, FrozenDarkSoil],
            [FertileSoil, FrozenFertileSoil],
            [FertileDarkSoil, FrozenFertileDarkSoil],
        ];
        self.of_pair(&PAIRS, is_frozen)
    }

    /// Tilled soil with a bone in it, or without. Anything else stays what it is.
    pub fn fertilized(self, is_fertilized: bool) -> Self {
        use Block::*;
        const PAIRS: [[Block; 2]; 4] = [
            [Soil, FertileSoil],
            [DarkSoil, FertileDarkSoil],
            [FrozenSoil, FrozenFertileSoil],
            [FrozenDarkSoil, FrozenFertileDarkSoil],
        ];
        self.of_pair(&PAIRS, is_fertilized)
    }

    /// The first or second of the pair that it's in.
    fn of_pair(self, pairs: &[[Block; 2]], second: bool) -> Self {
        pairs.iter().find(|pair| pair.contains(&self)).map_or(self, |pair| pair[usize::from(second)])
    }

    /// Which berries grow on it, and what it's like, if it's a bush.
    pub fn bush(self) -> Option<(Berry, Bush)> {
        let i = (self as usize).checked_sub(Block::YoungBlueberryBush as usize)?;
        Some((*Berry::ALL.get(i / Bush::ALL.len())?, Bush::ALL[i % Bush::ALL.len()]))
    }

    pub fn is_bush(self) -> bool {
        self.bush().is_some()
    }

    pub fn is_clover(self) -> bool {
        matches!(self, Block::SmallClover | Block::Clover)
    }

    /// Whether it stays when it's picked, eaten or frozen, and bears again: a bush, or clover.
    pub fn regrows(self) -> bool {
        self.is_bush() || self.is_clover()
    }

    /// Whether it's such a plant, and there's something on it.
    pub fn is_ripe_again(self) -> bool {
        self.is_ripe_bush() || self == Block::Clover
    }

    /// Whether it's a bush or a shrub that's so thick that its leaves are seen from above, too.
    pub fn is_leafy(self) -> bool {
        self == Block::Shrub || matches!(self.bush(), Some((_, Bush::Bare | Bush::Ripe)))
    }

    pub fn is_ripe_bush(self) -> bool {
        self.bush().is_some_and(|b| b.1 == Bush::Ripe)
    }

    /// What it gives when it's harvested, or dug up before that, if it's a crop, a bush or clover.
    pub fn harvest(self) -> Option<Vec<(Item, u32)>> {
        if let Some((berry, bush)) = self.bush() {
            return Some(vec![match bush {
                Bush::Ripe => (Item::Berries(berry), 3),
                Bush::Dead => (Item::Stick, 1),
                _ => (Item::Block(berry.bush(Bush::Young)), 1),
            }]);
        }
        match self {
            Block::SmallClover => return Some(vec![(Item::Block(self), 1)]),
            Block::Clover => return Some(vec![(Item::Fiber, CLOVER_HAY)]),
            _ => {}
        }
        let sown = self.crop()?;
        Some(if self.is_ripe_crop() { sown.harvest() } else { vec![(sown.seed(), 1)] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilled_soil_freezes_and_is_fertilized_each_on_its_own() {
        for &block in Block::ALL {
            for is_so in [false, true] {
                let (frozen, fertile) = (block.frozen_soil(is_so), block.fertilized(is_so));
                if block.is_tilled() {
                    assert_eq!((frozen.is_frozen_soil(), frozen.is_fertilized()), (is_so, block.is_fertilized()));
                    assert_eq!((fertile.is_frozen_soil(), fertile.is_fertilized()), (block.is_frozen_soil(), is_so));
                    assert_eq!([frozen.earth(), fertile.earth()], [block.earth(); 2], "{block:?}");
                } else {
                    assert_eq!([frozen, fertile], [block; 2]);
                }
            }
        }
    }
}
