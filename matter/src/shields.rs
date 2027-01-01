//! Shields: of wood, or with a rim of metal. How they're raised, and what they stop, is in `sim`.

use crate::{Item, Metal};

/// How much damage one of wood takes, in tenths, until it's worn out: 300 bites of a wolf.
const LASTS: u32 = 48_000;
/// How many seconds one of wood stays down after it took a hit.
const RESTS: f32 = 2.5;

/// How much damage one takes, in tenths, until it's worn out: one of wood, or with a rim of metal.
pub(crate) fn lasts(rim: Option<Metal>) -> u32 {
    LASTS << rim.map_or(0, Metal::tier)
}

impl Item {
    pub fn is_shield(self) -> bool {
        matches!(self, Item::Shield | Item::RimmedShield(_))
    }

    /// How many seconds a shield stays down after it took a hit.
    pub fn shield_rests(self) -> f32 {
        RESTS / self.speed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_better_shield_lasts_longer_and_is_ready_sooner() {
        let all: Vec<_> = [Item::Shield].into_iter().chain(Metal::ALL.map(Item::RimmedShield)).collect();
        assert!(all.iter().all(|shield| shield.is_shield() && shield.is_single()));
        for pair in all.windows(2) {
            assert!(pair[1].durability() > pair[0].durability(), "{pair:?}");
            assert!(pair[1].shield_rests() < pair[0].shield_rests(), "{pair:?}");
        }
    }
}
