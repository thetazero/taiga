//! What each block weighs, and how much it carries.

use crate::Block;
use crate::block::Table;
use crate::item::Item;
use std::sync::LazyLock;
/// The weight of a layer of snow. That of planks is 1.
pub(crate) const LAYER: f32 = 0.1;

impl Block {
    /// Its weight and strength, if it holds and has to be held.
    #[inline]
    pub(crate) fn bearing(self) -> Option<(f32, f32)> {
        // It's asked all the time.
        static BEARINGS: LazyLock<Table<Option<(f32, f32)>>> = LazyLock::new(|| Block::table(Block::find_bearing));
        BEARINGS[self as usize]
    }

    /// Whether a run of blocks goes on past it.
    pub(super) fn goes_on(self) -> bool {
        // It's asked all the time.
        static GOES: LazyLock<Table<bool>> =
            LazyLock::new(|| Block::table(|b| b.bearing().is_some() && b != Block::Stump));
        GOES[self as usize]
    }

    fn find_bearing(self) -> Option<(f32, f32)> {
        self.stands().then(|| {
            let Some(strength) = self.made_strength() else { return self.own_bearing() };
            // Each half of those.
            let blocks = if self.is_door() || self.bed().is_some() { 2.0 } else { 1.0 };
            (Item::Block(self).weight() / blocks, strength)
        })
    }

    fn stands(self) -> bool {
        (self.is_solid() && self != Block::Mound) || self.is_opened() || self.in_fence()
    }

    /// The strength of what's made of other things, and weighs what those do.
    fn made_strength(self) -> Option<f32> {
        use Block::*;
        Some(match self.in_spruce() {
            // Light, but not as strong as planks.
            _ if self.is_slab() && self.is_thatch() => 10.0,
            _ if self.is_thatch() => 15.0,
            // As the whole block.
            _ if self.is_stairs() => self.whole().own_bearing().1,
            Slab | TopSlab | ShingleSlab | ShingleTopSlab => 15.0,
            StoneSlab | StoneTopSlab => 68.0,
            ClaySlab | ClayTopSlab => 27.0,
            StoneWall => 45.0,
            ClayWall => 18.0,
            PackedSnow => 8.0,
            Cast | Pot | Mill => 15.0,
            _ if self.turner().is_some() || self.engine().is_some() => 40.0,
            Window | Crate | Chest | Bellows | Rack | OpenGate => 10.0,
            _ if self.is_chair() || self.has_slots() => 10.0,
            _ if self.is_fence() || self.is_door() || self.trapdoor().is_some() => 10.0,
            _ if self.bed().is_some() || self.is_beehive() => 10.0,
            _ => return None,
        })
    }

    /// The weight and strength of anything else.
    fn own_bearing(self) -> (f32, f32) {
        use Block::*;
        match self {
            _ if self.is_stone() => (2.6, 100.0),
            SmallSpring | Spring | LargeSpring | HotSpring | Crack => (2.6, 100.0),
            _ if self.is_ore() => (2.6, 100.0),
            StoneBricks => (2.6, 100.0),
            ClayBricks => (1.8, 40.0),
            RockSalt => (2.2, 60.0),
            CoalSeam => (1.3, 60.0),
            Gravel => (1.8, 5.0),
            Sand | SandyLichen => (1.6, 5.0),
            Mud | Clay => (1.6, 15.0),
            _ if self.is_planks() || self.is_shingles() => (1.0, 22.0),
            Snow => (8.0 * LAYER, 3.0),
            _ if self.is_any_ice() => (0.9 * f32::from(self.ice_layers().unwrap_or(8)) / 8.0, 8.0),
            Lodge | Branches => (0.6, 22.0),
            Stump => (0.4, 15.0),
            // Thinner than a block of stone.
            Stalagmite | Stalactite => (1.2, 40.0),
            // As much as the planks that they're cut up into.
            _ if self.is_thin_log() => (2.0, 75.0),
            _ if self.is_log() => (4.0, 133.0),
            _ if self.is_leaves() => (0.05, 2.7),
            Glass => (0.5, 10.0),
            // All of what an engine weighs is in the block with its axle.
            EnginePart => (0.1, 40.0),
            // Dirt, and what grows on it.
            _ => (1.6, 7.0),
        }
    }

    /// The weight of a block that isn't made of other things. It's 0 for what doesn't have to be held.
    pub(crate) fn own_weight(self) -> f32 {
        if self.stands() { self.own_bearing().0 } else { 0.0 }
    }

    pub(crate) fn weight(self) -> f32 {
        self.bearing().map_or(0.0, |b| b.0)
    }

    /// How well it holds on to another that's beside it: as well as the weaker of them does. Nothing else holds on to
    /// leaves and loose snow, and dripstone is too thin to touch what's beside it.
    pub(super) fn grip(self, other: Block) -> f32 {
        let slips = |is: fn(Block) -> bool| is(other) && !is(self);
        let strength = |b: Block| b.bearing().map_or(0.0, |b| b.1);
        let is_thin = self.is_dripstone() || other.is_dripstone();
        if is_thin || slips(Block::is_leaves) || slips(|b| b == Block::Snow) {
            0.0
        } else {
            strength(self).min(strength(other))
        }
    }

    /// Whether it stops what falls. Only snow doesn't, unless it's been made into a block to build with.
    pub(super) fn stops_falling(self) -> bool {
        self.is_solid() && self != Block::Snow
    }

    /// What it lies there as after it fell, if not as an item.
    pub(super) fn rubble(self) -> Option<Self> {
        use Block::*;
        match self {
            _ if self.earth().is_some() => self.earth(),
            Gravel | Mud | Clay | Peat | BogMoss | RockSalt | CoalSeam => Some(self),
            _ if self.is_stone() || self.is_spring() || self.is_ore() || self == Crack => Some(self),
            _ => None,
        }
    }
}
