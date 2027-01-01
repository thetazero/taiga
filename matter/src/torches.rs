//! Torches and candles: what they give off, and what they go on.

use crate::{Block, CANDLE, DAY, Item, LIT_CANDLE, LIT_TALLOW_CANDLE, LIT_TORCH, TALLOW_CANDLE, TORCH};
use serde::{Deserialize, Serialize};

/// The heat that a torch gives off, per second.
pub const TORCH_HEAT: f32 = 50.0;
/// How much bark comes off a birch.
pub const BARK: u32 = 3;

/// What burns like a torch.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TorchKind {
    Torch,
    /// Of wax.
    Candle,
    /// A candle of fat.
    Tallow,
}

impl TorchKind {
    pub const ALL: [Self; 3] = [TorchKind::Torch, TorchKind::Candle, TorchKind::Tallow];

    pub fn item(self, lit: bool) -> Item {
        match self {
            TorchKind::Torch => [TORCH, LIT_TORCH][usize::from(lit)],
            TorchKind::Candle => [CANDLE, LIT_CANDLE][usize::from(lit)],
            TorchKind::Tallow => [TALLOW_CANDLE, LIT_TALLOW_CANDLE][usize::from(lit)],
        }
    }

    pub fn name(self) -> &'static str {
        self.item(false).name()
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// How long one burns, in seconds.
    pub fn lasts(self) -> u32 {
        match self {
            TorchKind::Torch => 240,
            TorchKind::Candle => 2 * DAY as u32,
            TorchKind::Tallow => DAY as u32,
        }
    }

    /// How bright one is, next to a torch.
    pub fn brightness(self) -> f32 {
        match self {
            TorchKind::Torch => 1.0,
            TorchKind::Candle | TorchKind::Tallow => 0.5,
        }
    }

    /// The heat one gives off, per second.
    pub fn heat(self) -> f32 {
        match self {
            TorchKind::Torch => TORCH_HEAT,
            TorchKind::Candle | TorchKind::Tallow => TORCH_HEAT / 10.0,
        }
    }

    /// How much smoke one makes, next to a campfire. In a closed room with a high ceiling, one can burn all the way down before
    /// that gets to anyone's head. Several can't, nor can one in a low cabin.
    pub fn smoke(self) -> f32 {
        match self {
            TorchKind::Torch | TorchKind::Candle => 0.0,
            TorchKind::Tallow => 0.05,
        }
    }

    /// How many layers of snow around one put it out.
    pub fn buried(self) -> u8 {
        match self {
            TorchKind::Torch => 6,
            TorchKind::Candle | TorchKind::Tallow => 3,
        }
    }
}

impl Item {
    /// Which it is, if it's one, and whether it burns.
    pub fn torch(self) -> Option<(TorchKind, bool)> {
        let Item::Block(block) = self else { return None };
        block.torch().map(|torch| (torch.kind, torch.lit))
    }

    /// The same, but not burning, as where it's put away.
    pub fn put_out(self) -> Self {
        self.torch().map_or(self, |(kind, _)| kind.item(false))
    }
}

impl Block {
    /// Whether a torch can be on it: on top, or else on a side.
    pub fn holds_torch(self, on_top: bool) -> bool {
        if on_top { self.is_level() } else { self.is_wall() || self.is_leaves() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::Torch;
    use glam::IVec3;

    #[test]
    fn candles_are_dimmer_and_last_longer() {
        let [torch, candle, tallow] = TorchKind::ALL;
        assert!((torch.lasts()..candle.lasts()).contains(&tallow.lasts()) && tallow.lasts() > torch.lasts());
        assert!(f64::from(candle.lasts()) > DAY && candle.lasts() > 5 * torch.lasts());
        assert!(candle.brightness() < torch.brightness() && candle.heat() < torch.heat());
        assert!(Block::LitCandle.glow() > 0.0 && Block::LitCandle.glow() < Block::LitTorch.glow());
    }

    #[test]
    fn torches_and_fires_do_not_float_over_what_is_low() {
        assert!(Block::Campfire.needs_floor(), "which has to be level");
        let low = [Block::IceLayer1, Block::Mill, Block::PaleLantern, Block::PotOfWater].map(|under| (under, false));
        let whole = [Block::IceBlock, Block::Planks].map(|under| (under, true));
        for (under, holds) in low.into_iter().chain(whole) {
            assert_eq!((under.holds_torch(true), under.is_level()), (holds, holds), "{under:?}");
        }
    }

    #[test]
    fn each_goes_on_the_ground_and_on_walls() {
        assert!(Block::Glass.holds_torch(false), "also of glass");
        for (kind, lit) in TorchKind::ALL.into_iter().flat_map(|kind| [(kind, false), (kind, true)]) {
            for on in [IVec3::NEG_Y, IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
                let torch = Torch { kind, lit, on };
                let block = torch.block().expect("it goes there");
                assert_eq!((block.torch(), Block::named(block.name())), (Some(torch), Some(block)));
                assert_eq!(Item::Block(block.as_carried()), kind.item(false));
            }
            assert_eq!(Torch { kind, lit, on: IVec3::Y }.block(), None, "not on ceilings");
        }
        assert_eq!(Block::LitCandleWest.name(), "lit candle on a wall to the west");
        assert_eq!(Block::LitTallowCandleSouth.glow(), Block::LitTallowCandle.glow());
    }
}
