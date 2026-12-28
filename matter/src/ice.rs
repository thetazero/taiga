//! Ice, on water and not.

use crate::Block;

/// How thick ice has to be to be seen, to carry something, and to be white, in blocks.
const THIN: f32 = 0.02;
pub const CARRIES: f32 = 0.25;
const THICK: f32 = 0.7;
/// The weight that any of it carries: a player with a bit on them. And how much thicker it has to be for each more than
/// that. White ice carries anything.
pub const UNNOTICED: f32 = 20.0;
const CARRIES_LOAD: f32 = 0.004;

impl Block {
    /// Water, even if there's ice on it that's too thin to carry anything.
    pub fn is_water(self) -> bool {
        matches!(self, Block::Water | Block::ThinIce)
    }

    /// How many layers of ice it is, 1 to 8, if that isn't on water.
    pub fn ice_layers(self) -> Option<u8> {
        Some(self.nth(Block::IceLayer1, Block::IceBlock)? + 1)
    }

    /// The block that's this many layers of ice: none is air.
    pub fn of_ice(layers: u8) -> Self {
        if layers == 0 { Block::Air } else { Block::IceLayer1.plus(layers.min(8) - 1) }
    }

    /// Less than a full block of it.
    pub fn is_low_ice(self) -> bool {
        self.ice_layers().is_some_and(|layers| layers < 8)
    }

    /// Ice that carries what's on it, on water or not.
    pub fn is_any_ice(self) -> bool {
        self.is_ice() || self.ice_layers().is_some()
    }

    /// Ice on water that carries what's on it.
    pub fn is_ice(self) -> bool {
        matches!(self, Block::Ice | Block::ThickIce)
    }
}

/// What ice this thick is.
pub fn frozen(thick: f32) -> Block {
    match thick {
        t if t >= THICK => Block::ThickIce,
        t if t >= CARRIES => Block::Ice,
        t if t >= THIN => Block::ThinIce,
        _ => Block::Water,
    }
}

/// How thick ice has to be to carry a weight.
pub fn carries(weight: f32) -> f32 {
    CARRIES + CARRIES_LOAD * (weight - UNNOTICED).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_to_be_thicker_for_more() {
        assert_eq!(carries(0.0), CARRIES);
        assert_eq!(carries(UNNOTICED), CARRIES);
        assert!(carries(40.0) > carries(30.0) && carries(30.0) > CARRIES);
        // A full sled needs white ice.
        assert!(carries(180.0) > THICK);
    }
}
