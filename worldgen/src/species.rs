//! What the species of trees are called, and what saplings they come from.

use crate::generate::Species;
use taiga_matter::Block;

impl Species {
    /// What they're called in saves. The others are what those look like while they're young, or once they're giants.
    pub const GROWN: [(Species, &'static str); 6] = [
        (Species::Spruce, "spruce"),
        (Species::Birch, "birch"),
        (Species::Pine, "pine"),
        (Species::Larch, "larch"),
        (Species::BogSpruce, "bog"),
        (Species::Dead, "dead"),
    ];
    const LOOKS: [(Species, &'static str); 6] = [
        (Species::YoungSpruce, "young spruce"),
        (Species::YoungBirch, "young birch"),
        (Species::YoungPine, "young pine"),
        (Species::YoungLarch, "young larch"),
        (Species::GiantPine, "giant pine"),
        (Species::GiantLarch, "giant larch"),
    ];

    /// Of any, also of those that will be another.
    pub fn name(self) -> &'static str {
        let all = Self::GROWN.iter().chain(&Self::LOOKS);
        all.clone().find(|s| s.0 == self).expect("all of them have a name").1
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::GROWN.iter().chain(&Self::LOOKS).find(|s| s.1 == name).map(|s| s.0)
    }

    pub fn grown_name(self) -> &'static str {
        Self::GROWN.iter().find(|g| g.0 == self).map_or("spruce", |g| g.1)
    }

    pub fn grown_named(name: &str) -> Option<Self> {
        Self::GROWN.iter().find(|g| g.1 == name).map(|g| g.0)
    }

    /// What a full-grown one's seeds become. The rest have none.
    pub fn sapling(self) -> Option<Block> {
        Some(match self {
            Species::Spruce | Species::BogSpruce => Block::SpruceSapling,
            Species::Birch => Block::BirchSapling,
            Species::Pine => Block::PineSapling,
            Species::Larch => Block::LarchSapling,
            _ => return None,
        })
    }

    /// What a sapling becomes on that ground.
    pub fn of_sapling(sapling: Block, ground: Block) -> Option<Self> {
        Some(match sapling {
            Block::SpruceSapling if matches!(ground, Block::BogMoss | Block::Peat) => Species::BogSpruce,
            Block::SpruceSapling => Species::Spruce,
            Block::BirchSapling => Species::Birch,
            Block::PineSapling => Species::Pine,
            Block::LarchSapling => Species::Larch,
            _ => return None,
        })
    }

    /// What one looks like while it's small.
    pub fn young(self) -> Self {
        match self {
            Species::Spruce => Species::YoungSpruce,
            Species::Birch => Species::YoungBirch,
            Species::Pine => Species::YoungPine,
            Species::Larch => Species::YoungLarch,
            species => species,
        }
    }

    /// How many times as long as most it takes to grow.
    pub fn slowness(self) -> f64 {
        match self {
            Species::Birch => 0.75,
            Species::Spruce | Species::BogSpruce => 1.2,
            _ => 1.0,
        }
    }
}
