//! How beavers get through the cold, the same near players and far away: when it's too cold, they don't cut trees. Otherwise,
//! a fixed share of what they cut goes to their bank, until that's full, and when they can't cut, they eat from it.
//!
//! On land that isn't loaded, a region has one bank, in kcal. Near players, it's the piles of branches by their lodges, and
//! what a beaver still has to put there: see `lodges`. One without a lodge has all of it with it.

use crate::animals::{Animal, Kind};

/// How cold it has to be outdoors for them not to cut trees, in °C.
const CUTS_ABOVE: f32 = -10.0;
/// Which share of what they cut goes to the bank, while it isn't full.
pub(crate) const BANKED: f32 = 0.5;
/// How many blocks of branches are in a full bank for each beaver: as much as it needs in one usual winter. And how many kcal
/// are in one. A log makes one.
pub(crate) const STORES: f32 = 2.3;
pub(crate) const BRANCHES_FEED: f32 = 14600.0;

impl Kind {
    /// Whether it doesn't cut trees, as it's this warm outdoors, and lives on what it banked.
    pub(crate) fn lives_on_bank(self, outdoors: f32) -> bool {
        self.has_lodge() && outdoors < CUTS_ABOVE
    }
}

impl Animal {
    /// Whether it looks for no food now, as it's too cold, and only eats what it banked, as those far away do. Tame ones still
    /// eat what else there is.
    pub(crate) fn eats_only_from_bank(&self) -> bool {
        self.holes_up && !self.life.tame
    }
}

/// How many kcal a block of branches is in a bank, and how many are in a full one for each beaver: see `Kind::counted`.
pub(crate) fn block_kcal() -> f32 {
    Kind::Beaver.counted(BRANCHES_FEED)
}

pub(crate) fn full_for_one() -> f32 {
    STORES * block_kcal()
}

/// How much goes to the bank for each that they eat, while it isn't full.
pub(crate) fn banked_per_eaten() -> f32 {
    BANKED / (1.0 - BANKED)
}

/// How likely one goes and gets a log for the pile after it ate so many kcal.
pub(crate) fn fetches_after(feeds: f32) -> f32 {
    feeds * banked_per_eaten() / BRANCHES_FEED
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;
    use crate::climate::{SPRING, WINTER};

    #[test]
    fn a_full_bank_lasts_a_beaver_through_a_usual_winter() {
        let days = ((SPRING - WINTER) / DAY) as f32;
        let needs = Kind::Beaver.must_eat() * Kind::Beaver.burns(crate::cold::USUAL_WINTER) * days;
        let stores = STORES * BRANCHES_FEED;
        assert!((needs..needs * 1.1).contains(&stores), "{stores} for {needs}");
    }

    #[test]
    fn only_beavers_live_on_what_they_banked_and_only_in_the_cold() {
        assert!(Kind::Beaver.lives_on_bank(CUTS_ABOVE - 1.0) && !Kind::Beaver.lives_on_bank(CUTS_ABOVE + 1.0));
        assert!(Kind::ALL.into_iter().all(|kind| kind == Kind::Beaver || !kind.lives_on_bank(-60.0)));
    }

    #[test]
    fn only_wild_ones_look_for_nothing_else_and_only_in_the_cold() {
        let mut beaver = Animal::at(Kind::Beaver, glam::Vec3::ZERO);
        assert!(!beaver.eats_only_from_bank());
        beaver.holes_up = true;
        assert!(beaver.eats_only_from_bank());
        beaver.life.tame = true;
        assert!(!beaver.eats_only_from_bank());
    }

    #[test]
    fn logs_fetched_are_the_banked_share_of_all_that_is_cut() {
        let eaten = 1000.0;
        let banked = fetches_after(eaten) * BRANCHES_FEED;
        assert!((banked / (eaten + banked) - BANKED).abs() < 1e-5);
    }
}
