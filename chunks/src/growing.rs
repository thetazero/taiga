//! Trees as they grow, by themselves: how old and how high each is. What's around them is up to the world.

use crate::generate::{Species, Tree, size_in};
use crate::giants::{self, LEAST_GIANT};
use crate::noise::place_hash01;
use crate::places::Places;
use crate::{Block, DAY};
use glam::IVec3;

/// How many days it takes a tree to grow, at its best.
pub const TREE_DAYS: f32 = 24.0;

/// For how much of the time it takes to be as high as a generated young tree one is still a sapling.
pub(crate) const IS_SAPLING: f64 = 0.5;
/// Up to how high ones that still grow are slim, in blocks. Full-grown shapes look odd on lower ones.
pub(crate) const SLIM: i32 = 7;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Stage {
    Sapling,
    Young,
    Full,
    /// Only pines and larches with lots of room and good soil get there: see `giants`.
    Giant,
}

/// A tree, or a sapling.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Growing {
    /// The ground it stands on.
    pub ground: IVec3,
    /// What it'll be when it's full-grown.
    pub species: Species,
    pub stage: Stage,
    /// For how long it has grown, in seconds, as if it always had all it needs.
    pub age: f64,
    /// How high it got so far, in blocks. 0 if it's a sapling.
    pub height: i32,
    /// How high it'll be where it has all it needs. 0 if that's just as usual.
    pub most: i32,
}

impl Growing {
    /// Where it comes out of the ground.
    pub fn foot(&self) -> IVec3 {
        self.ground + IVec3::Y
    }

    pub fn column(&self) -> (i32, i32) {
        (self.ground.x, self.ground.z)
    }

    /// A tree that was just generated.
    pub fn generated(seed: u32, tree: &Tree) -> Self {
        let (species, stage) = match tree.species {
            Species::YoungSpruce => (Species::Spruce, Stage::Young),
            Species::GiantPine => (Species::Pine, Stage::Giant),
            Species::GiantLarch => (Species::Larch, Stage::Giant),
            species => (species, Stage::Full),
        };
        // Those that are full-grown are as high as they get.
        let most = if stage == Stage::Full { tree.height } else { 0 };
        let ground = tree.foot() - IVec3::Y;
        let growing = Self { ground, species, stage, age: 0.0, height: tree.height, most };
        let age = if stage == Stage::Giant {
            // Some still get higher.
            let (starts, highest) = (growing.age_at(seed, stage), growing.highest(seed));
            let part = f64::from(tree.height - LEAST_GIANT) / f64::from((highest - LEAST_GIANT).max(1));
            starts + (giants::DONE * growing.age_at(seed, Stage::Full) - starts) * part.clamp(0.0, 1.0)
        } else {
            growing.age_at(seed, stage)
        };
        Self { age, ..growing }
    }

    pub fn sapling(ground: IVec3, species: Species) -> Self {
        Self { ground, species, stage: Stage::Sapling, age: 0.0, height: 0, most: 0 }
    }

    /// The tree that it is, unless it's a sapling.
    pub fn tree(&self) -> Option<Tree> {
        if self.stage == Stage::Sapling {
            return None;
        }
        let IVec3 { x, y, z } = self.ground;
        let looks_young = self.stage == Stage::Young && self.height <= SLIM;
        let species = if looks_young { self.species.young() } else { self.grown() };
        Some(Tree { x, y, z, height: self.height, species })
    }

    /// What it is once it's as high as it gets at this stage.
    pub fn grown(&self) -> Species {
        self.species.giant().filter(|_| self.stage == Stage::Giant).unwrap_or(self.species)
    }

    /// How high it is halfway to being full-grown, like young trees that were generated.
    pub fn young_height(&self, seed: u32) -> i32 {
        let size = size_in(seed, self.ground.x, self.ground.z);
        match self.species {
            Species::BogSpruce => 3,
            Species::Larch => 5 + size % 2,
            _ => 4 + size % 3,
        }
    }

    /// How high it should be by now, if it's to be this high in the end. 0 is a sapling.
    pub(crate) fn height_by_now(&self, seed: u32, highest: i32) -> i32 {
        if self.stage == Stage::Giant {
            let (starts, full) = (self.age_at(seed, Stage::Giant), self.age_at(seed, Stage::Full));
            let part = ((self.age - starts) / (giants::DONE * full - starts)).clamp(0.0, 1.0);
            return LEAST_GIANT + (f64::from(highest - LEAST_GIANT) * part) as i32;
        }
        let young = self.young_height(seed).min(highest);
        let years = self.age / self.age_at(seed, Stage::Young);
        if years < IS_SAPLING {
            0
        } else if years < 1.0 {
            1 + (f64::from(young - 1) * (years - IS_SAPLING) / (1.0 - IS_SAPLING)) as i32
        } else {
            young + (f64::from(highest - young) * (years - 1.0).min(1.0)) as i32
        }
    }

    /// What it grows into next, if it's `now` blocks high and to be this high in the end. It gets higher by one at most,
    /// even when it's behind, and never lower.
    pub fn next(&self, seed: u32, now: i32, highest: i32) -> Option<Growing> {
        let height = self.height_by_now(seed, highest).clamp(now, now + 1);
        let is_full = self.stage == Stage::Full || (self.age >= self.age_at(seed, Stage::Full) && height >= highest);
        let stage = match height {
            0 => Stage::Sapling,
            _ if self.stage == Stage::Giant => Stage::Giant,
            _ if is_full => Stage::Full,
            _ => Stage::Young,
        };
        (height > now || stage != self.stage).then_some(Growing { stage, height, ..*self })
    }

    /// The giant that it is from now on, if it's old enough. It's a bit higher at once.
    pub fn as_giant(&self, seed: u32) -> Option<Growing> {
        let is_old = self.stage == Stage::Full && self.age >= self.age_at(seed, Stage::Giant);
        is_old.then_some(Growing { stage: Stage::Giant, height: self.height + 1, most: 0, ..*self })
    }

    /// How high it would get if it had all it needs.
    pub fn highest(&self, seed: u32) -> i32 {
        if self.most > 0 {
            return self.most;
        }
        let IVec3 { x, y, z } = self.ground;
        self.grown().height(seed, size_in(seed, x, z), (x, y, z)).max(4)
    }

    /// All of its blocks.
    pub fn blocks(&self, seed: u32) -> Places<IVec3, Block> {
        match self.tree() {
            Some(tree) => blocks_of(seed, &tree),
            None => self.species.sapling().into_iter().map(|block| (self.foot(), block)).collect(),
        }
    }

    /// How old it is when it gets to a stage, in seconds. Each grows at its own pace.
    pub fn age_at(&self, seed: u32, stage: Stage) -> f64 {
        let pace = 0.9 + 0.2 * f64::from(place_hash01(seed ^ 0x9121, self.ground.x, self.ground.z));
        f64::from(stage as u8) / 2.0 * self.species.slowness() * f64::from(TREE_DAYS) * DAY * pace
    }
}

/// All the blocks of a tree.
pub fn blocks_of(seed: u32, tree: &Tree) -> Places<IVec3, Block> {
    let mut blocks = Places::default();
    tree.put(seed, &mut |x, y, z, block| {
        let old = blocks.entry(IVec3::new(x, y, z)).or_insert(block);
        if old.is_leaves() {
            *old = block;
        }
    });
    blocks
}
