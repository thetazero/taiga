//! Egg noodles: they keep for a year once they're dried, and are only worth all that went into them once they're boiled.

use crate::feeding::FLOUR_KCAL;
use crate::meat::{KEPT, RAW};
use crate::{EggOf, Item, Keeps};
use serde::{Deserialize, Serialize};

/// How noodles are prepared.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Noodles {
    Raw,
    Dried,
    Boiled,
}

macro_rules! names {
    ($of:expr, $noodles:expr, $($kind:ident $name:literal),*) => {
        match ($of, $noodles) {
            $(
                (EggOf::$kind, Noodles::Raw) => concat!("raw ", $name, " egg noodles"),
                (EggOf::$kind, Noodles::Dried) => concat!("dried ", $name, " egg noodles"),
                (EggOf::$kind, Noodles::Boiled) => concat!("boiled ", $name, " egg noodles"),
            )*
        }
    };
}

impl Noodles {
    pub const ALL: [Self; 3] = [Noodles::Raw, Noodles::Dried, Noodles::Boiled];

    pub fn name(self, of: EggOf) -> &'static str {
        names!(of, self, Songbird "songbird", Jay "jay", Grouse "grouse", Goose "goose", Owl "owl", Eagle "eagle", Dragon "dragon")
    }

    /// How many kcal a player gets from those made of an egg and flour. As of meat, it's only all of them once they're cooked.
    pub fn food(self, of: EggOf) -> f32 {
        let share = match self {
            Noodles::Raw => RAW,
            Noodles::Dried => KEPT,
            Noodles::Boiled => 1.0,
        };
        // Whole, as it's shown.
        ((of.food(true) + FLOUR_KCAL) * share).round()
    }

    pub(crate) fn keeps(self) -> Keeps {
        Keeps::Days(match self {
            Noodles::Raw => 1.0,
            // A year.
            Noodles::Dried => 24.0,
            Noodles::Boiled => 2.0,
        })
    }

    /// Dried, they have lost their water.
    pub fn weight(self, of: EggOf) -> f32 {
        let fresh = Item::Egg(of).weight() + Item::Flour.weight();
        if self == Noodles::Dried { fresh / 2.0 } else { fresh }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RECIPES;
    use crate::feeding::FLOUR_PER_DOUGH;

    #[test]
    fn noodles_are_worth_what_went_into_them_once_they_are_boiled() {
        let flour = Item::Flatbread.kcal().unwrap() / FLOUR_PER_DOUGH as f32;
        for of in EggOf::ALL {
            let all = Item::RoastEgg(of).kcal().unwrap() + flour;
            let [raw, dried, boiled] = Noodles::ALL.map(|noodles| Item::Noodles(of, noodles).kcal().unwrap());
            assert_eq!(boiled, all);
            assert!((raw - 0.3 * all).abs() <= 0.5 && (dried - 0.6 * all).abs() <= 0.5, "{of:?}: {raw} {dried}");
            assert!(RECIPES.iter().any(|r| r.makes == (Item::Noodles(of, Noodles::Raw), 1)));
        }
    }

    #[test]
    fn only_dried_noodles_keep_for_long_and_only_water_cooks_them() {
        let of = EggOf::Goose;
        let [raw, dried, boiled] = Noodles::ALL.map(|noodles| Item::Noodles(of, noodles));
        assert_eq!([raw, dried, boiled].map(Item::keeps), [1.0, 24.0, 2.0].map(|days| Some(Keeps::Days(days))));
        assert_eq!([raw, dried, boiled].map(Item::dried), [Some(dried), None, None]);
        assert_eq!([raw, dried, boiled].map(Item::boiled), [Some(boiled), Some(boiled), None]);
        assert_eq!([raw, dried, boiled].map(Item::roasted), [None; 3]);
    }
}
