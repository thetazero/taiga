//! Meat and fish: animals are cut up into pieces of one of four sizes, by how many calories are in them.

use crate::{Item, Keeps};
use serde::{Deserialize, Serialize};

/// How much of its kcal a player gets from raw meat, and from what's salted, roast or dried. Smoked, it's all of them. The more
/// work it is, the more: roasting takes a moment, drying half a day, and smoking a fire that's kept going. Salting is quick and
/// keeps it the longest, but is mostly for making something better of it later.
pub(crate) const RAW: f32 = 0.4;
const SALTED: f32 = 0.5;
const ROAST: f32 = 0.7;
pub(crate) const DRIED: f32 = 0.85;

/// What a piece of meat is of, and how big it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Meat {
    /// Of all animals but fish.
    Game(Piece),
    Fish(Piece),
}

/// How big a piece is. Each is ten times as much as the one before.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Piece {
    Tiny,
    Small,
    Medium,
    Large,
}

/// How meat is prepared.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Cure {
    Raw,
    Roast,
    Smoked,
    Dried,
    Salted,
}

impl Cure {
    pub const ALL: [Self; 5] = [Cure::Raw, Cure::Roast, Cure::Smoked, Cure::Dried, Cure::Salted];

    /// How long meat keeps that's prepared like this.
    pub(crate) fn keeps(self) -> Keeps {
        Keeps::Days(match self {
            Cure::Raw => 1.0,
            Cure::Roast => 2.0,
            Cure::Smoked | Cure::Dried => 12.0,
            // Longer than a winter.
            Cure::Salted => 15.0,
        })
    }
}

impl Piece {
    pub const ALL: [Self; 4] = [Piece::Tiny, Piece::Small, Piece::Medium, Piece::Large];

    /// How many kcal are in one.
    fn kcal(self) -> f32 {
        match self {
            Piece::Tiny => 1.1,
            Piece::Small => 11.0,
            Piece::Medium => 110.0,
            Piece::Large => 1100.0,
        }
    }

    /// The pieces that something with so many kcal is cut up into, and how many: the biggest that there's a whole one of.
    pub fn cut_from(kcal: f32) -> (Self, u32) {
        let piece = Self::ALL.into_iter().rev().find(|piece| kcal >= piece.kcal()).unwrap_or(Piece::Tiny);
        (piece, (kcal / piece.kcal()).round() as u32)
    }
}

macro_rules! names {
    ($meat:expr, $cure:expr, $($piece:ident $size:literal),*) => {
        match ($meat, $cure) {
            $(
                (Meat::Game(Piece::$piece), Cure::Raw) => concat!($size, " raw meat"),
                (Meat::Game(Piece::$piece), Cure::Roast) => concat!($size, " roast meat"),
                (Meat::Game(Piece::$piece), Cure::Smoked) => concat!($size, " smoked meat"),
                (Meat::Game(Piece::$piece), Cure::Dried) => concat!($size, " dried meat"),
                (Meat::Game(Piece::$piece), Cure::Salted) => concat!($size, " salted meat"),
                (Meat::Fish(Piece::$piece), Cure::Raw) => concat!($size, " raw fish"),
                (Meat::Fish(Piece::$piece), Cure::Roast) => concat!($size, " roast fish"),
                (Meat::Fish(Piece::$piece), Cure::Smoked) => concat!($size, " smoked fish"),
                (Meat::Fish(Piece::$piece), Cure::Dried) => concat!($size, " dried fish"),
                (Meat::Fish(Piece::$piece), Cure::Salted) => concat!($size, " salted fish"),
            )*
        }
    };
}

impl Meat {
    pub const ALL: [Self; 8] = {
        let [tiny, small, medium, large] = Piece::ALL;
        [
            Meat::Game(tiny),
            Meat::Game(small),
            Meat::Game(medium),
            Meat::Game(large),
            Meat::Fish(tiny),
            Meat::Fish(small),
            Meat::Fish(medium),
            Meat::Fish(large),
        ]
    };

    pub fn piece(self) -> Piece {
        let (Meat::Game(piece) | Meat::Fish(piece)) = self;
        piece
    }

    pub fn name(self, cure: Cure) -> &'static str {
        names!(self, cure, Tiny "tiny", Small "small", Medium "medium", Large "large")
    }

    /// How many kcal a player gets from it.
    pub fn food(self, cure: Cure) -> f32 {
        let share = match cure {
            Cure::Raw => RAW,
            Cure::Salted => SALTED,
            Cure::Roast => ROAST,
            Cure::Dried => DRIED,
            Cure::Smoked => 1.0,
        };
        // To a tenth, as it's shown. Whole, ten tiny pieces would come to more than a small one.
        (self.piece().kcal() * share * 10.0).round() / 10.0
    }

    /// Smoked and dried, it has lost its water.
    pub fn weight(self, cure: Cure) -> f32 {
        let per_kcal = if matches!(cure, Cure::Smoked | Cure::Dried) { 0.025 } else { 0.05 } / Piece::Medium.kcal();
        self.piece().kcal() * per_kcal
    }
}

/// What meat is now that worlds were saved with before it came in sizes, like "raw meat" or "roast rat".
pub fn once_named(name: &str) -> Option<Item> {
    let (first, last) = name.split_once(' ')?;
    let (cure, of) = match Cure::named(first) {
        Some(cure) => (cure, last),
        // Like "rat meat".
        None if last == "meat" => (Cure::Raw, first),
        None => return None,
    };
    let meat = match of {
        "meat" => Meat::Game(Piece::Medium),
        "fish" => Meat::Fish(Piece::Medium),
        "rat" | "chipmunk" | "squirrel" | "bat" => Meat::Game(Piece::Small),
        _ => return None,
    };
    Some(Item::Meat(meat, cure))
}

impl Cure {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "raw" => Cure::Raw,
            "roast" => Cure::Roast,
            "smoked" => Cure::Smoked,
            "dried" => Cure::Dried,
            "salted" => Cure::Salted,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_as_big_as_they_can_be_and_have_about_all_the_calories() {
        let cuts = [0.4, 2.89, 43.3, 400.0, 15_600.0].map(Piece::cut_from);
        let expected = [(Piece::Tiny, 0), (Piece::Tiny, 3), (Piece::Small, 4), (Piece::Medium, 4), (Piece::Large, 14)];
        assert_eq!(cuts, expected);
    }

    #[test]
    fn ten_pieces_feed_no_more_than_one_of_the_next_size() {
        for cure in Cure::ALL {
            let feeds = Piece::ALL.map(|piece| Meat::Game(piece).food(cure));
            assert!(feeds.windows(2).all(|two| two[0] * 10.0 <= two[1] * 1.1), "{cure:?} {feeds:?}");
        }
    }

    #[test]
    fn meat_of_older_worlds_becomes_pieces() {
        let now = |name| once_named(name).map(Item::name);
        assert_eq!(now("raw meat"), Some("medium raw meat"));
        assert_eq!(now("smoked fish"), Some("medium smoked fish"));
        assert_eq!(now("bat meat"), Some("small raw meat"));
        assert_eq!(now("salted chipmunk"), Some("small salted meat"));
        assert_eq!([now("roast egg"), now("clay pot"), now("tiny raw meat")], [None; 3]);
    }

    #[test]
    fn the_more_work_goes_into_meat_the_more_it_feeds() {
        for meat in Meat::ALL {
            let feeds = [Cure::Raw, Cure::Salted, Cure::Roast, Cure::Dried, Cure::Smoked].map(|cure| meat.food(cure));
            assert!(feeds[0] > 0.0 && feeds.is_sorted_by(|a, b| a < b), "{meat:?} {feeds:?}");
        }
    }
}
