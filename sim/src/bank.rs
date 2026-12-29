//! What beavers live on when they don't find enough, by the same rules near players and far away, all year:
//!
//! 1. They eat what they find.
//! 2. What they cut beyond what they need goes to their bank, up to a limit.
//! 3. When they can't find enough, they eat from the bank.
//!
//! On land that isn't loaded, a region has one bank, in kcal. Near players, it's the piles of branches by their lodges, and
//! what a beaver still has to put there: see `lodges`. Those without a pile
//! have theirs with them, and share it with all others of their region that have none.

use crate::animals::{Animal, Kind};

/// How many blocks of branches are in a full bank for each beaver: as much as it needs in one usual winter. And how many
/// kcal are in one. A log makes one.
pub(crate) const STORES: f32 = 2.3;
pub(crate) const BRANCHES_FEED: f32 = 14600.0;

/// How many kcal a block of branches is in a bank, and how many are in a full one for each beaver: see `Kind::counted`.
pub(crate) fn block_kcal() -> f32 {
    Kind::Beaver.counted(BRANCHES_FEED)
}

pub(crate) fn full_for_one() -> f32 {
    STORES * block_kcal()
}

/// How much more is in a bank after beavers found so much and needed so much, if it has so much and can have `full`. It's
/// less than 0 if they ate from it.
pub(crate) fn banked(found: f32, needs: f32, (has, full): (f32, f32)) -> f32 {
    let beyond = found - needs;
    if beyond > 0.0 { beyond.min((full - has).max(0.0)) } else { beyond.max(-has) }
}

impl Animal {
    /// Whether a beaver didn't find enough to eat, so that it eats from its bank: it has room for a whole block of branches.
    pub(crate) fn lives_on_bank(&self) -> bool {
        self.kind.has_lodge() && self.food + self.kind.filled_by(BRANCHES_FEED) <= 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;
    use crate::animals::RESTLESS;
    use crate::climate::{SPRING, WINTER};
    use crate::ecology::HUNGRY;

    #[test]
    fn a_full_bank_lasts_a_beaver_through_a_usual_winter() {
        let days = ((SPRING - WINTER) / DAY) as f32;
        let needs = Kind::Beaver.must_eat() * Kind::Beaver.burns(crate::cold::USUAL_WINTER) * days;
        let stores = STORES * BRANCHES_FEED;
        assert!((needs..needs * 1.1).contains(&stores), "{stores} for {needs}");
    }

    #[test]
    fn what_is_beyond_their_need_is_banked_up_to_a_limit() {
        assert_eq!([0.0, 95.0, 100.0, 120.0].map(|has| banked(30.0, 20.0, (has, 100.0))), [10.0, 5.0, 0.0, 0.0]);
    }

    #[test]
    fn what_they_do_not_find_comes_from_the_bank_while_there_is_any() {
        assert_eq!([100.0, 5.0, 0.0].map(|has| banked(10.0, 20.0, (has, 100.0))), [-10.0, -5.0, 0.0]);
    }

    #[test]
    fn beavers_live_on_their_bank_once_they_are_hungry_but_before_they_starve() {
        let lives_on_bank = |kind: Kind, food: f32| {
            let mut animal = Animal::at(kind, glam::Vec3::ZERO);
            animal.food = food;
            animal.lives_on_bank()
        };
        assert!(!lives_on_bank(Kind::Beaver, HUNGRY) && lives_on_bank(Kind::Beaver, RESTLESS));
        assert!(!lives_on_bank(Kind::Hare, 0.0));
    }
}
