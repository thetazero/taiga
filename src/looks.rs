//! What each kind of animal looks like: one file per kind, as named values. What they mean is here, and `animals` draws them
//! all by these. What an animal is stands in `species` in `sim`.
//!
//! Ice dragons, cave spiders and frost walkers are made of parts that bend, and each have a file that draws them: `dragons`,
//! `spiders` and `walker`.

use crate::textures::FUR;
use taiga_sim::animals::Kind;
use taiga_sim::species::{Eggs, Site, Species};

mod bat;
mod bear;
mod beaver;
mod beetle;
mod chaffinch;
mod chipmunk;
mod deer;
mod eagle;
mod goose;
mod great_tit;
mod grouse;
mod hare;
mod jay;
mod moose;
mod owl;
mod perch;
mod pike;
mod rat;
mod robin;
mod salamander;
mod salmon;
mod sheep;
mod squirrel;
mod warbler;
mod wolf;

const HARE: u16 = FUR[0];
const DEER: u16 = FUR[1];
const WOLF: u16 = FUR[2];
const PALE: u16 = FUR[3];
pub const DARK: u16 = FUR[4];
const RAT: u16 = FUR[5];
const SKIN: u16 = FUR[6];
const PLUMAGE: u16 = FUR[7];
const RUST: u16 = FUR[8];
const BEAR: u16 = FUR[9];
const SCALES: u16 = FUR[10];
const FIN: u16 = FUR[11];
const BEAVER: u16 = FUR[12];
const PADDLE: u16 = FUR[13];
const OWL: u16 = FUR[14];
const EAGLE: u16 = FUR[15];
const BEAK: u16 = FUR[16];
const YELLOW: u16 = FUR[17];
const OLIVE: u16 = FUR[18];
const PIKE: u16 = FUR[19];
const SALMON: u16 = FUR[20];
const BEETLE: u16 = FUR[21];
const SALAMANDER: u16 = FUR[22];
const SQUIRREL: u16 = FUR[23];
const WOOL: u16 = FUR[24];
const MOOSE: u16 = FUR[25];
const ANTLER: u16 = FUR[26];

/// Each kind that's made of boxes, and the file that it's in. One that's missing doesn't compile.
macro_rules! looks {
    ($($kind:ident = $file:ident;)*) => {
        $(const _: () = $file::LOOK.check(Kind::$kind.species());)*

        pub const fn look(kind: Kind) -> &'static Look {
            match kind {
                $(Kind::$kind => &$file::LOOK,)*
                Kind::IceDragon | Kind::CaveSpider | Kind::FrostWalker => &Look::ELSEWHERE,
            }
        }
    };
}

looks! {
    Hare = hare;
    Rat = rat;
    Deer = deer;
    Wolf = wolf;
    Chipmunk = chipmunk;
    Grouse = grouse;
    Jay = jay;
    Bear = bear;
    Perch = perch;
    Beaver = beaver;
    Owl = owl;
    Eagle = eagle;
    GreatTit = great_tit;
    Goose = goose;
    Pike = pike;
    Salmon = salmon;
    Warbler = warbler;
    Chaffinch = chaffinch;
    Robin = robin;
    Bat = bat;
    Beetle = beetle;
    Salamander = salamander;
    Squirrel = squirrel;
    Sheep = sheep;
    Moose = moose;
}

/// A box of an animal that looks along -z, in sixteenths of a block.
pub struct Part {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub layer: u16,
}

pub const fn part(min: [f32; 3], max: [f32; 3], layer: u16) -> Part {
    Part { min, max, layer }
}

/// How long and thick the legs are, and how far from the middle, sideways and lengthwise.
#[derive(Clone, Copy)]
pub struct Legs {
    pub long: f32,
    pub thick: f32,
    pub aside: f32,
    pub along: f32,
    pub layer: u16,
}

impl Legs {
    /// Those of fish.
    const NONE: Legs = Legs { long: 0.0, thick: 0.0, aside: 0.0, along: 0.0, layer: PALE };
}

/// Its wings: how long and thick each is, from where to where along the body, how high, and what it's like.
pub struct Wings {
    pub span: f32,
    pub thick: f32,
    pub along: (f32, f32),
    pub height: f32,
    pub layer: u16,
    pub tip: u16,
    /// How fast they beat.
    pub beats: f32,
}

/// A tail that moves: all that's at least so far back. It turns around where that starts, so high up.
pub struct Tail {
    pub up: f32,
    pub back: f32,
    pub moves: Tails,
}

pub enum Tails {
    /// From side to side, as a fish's.
    Wags,
    /// The same, but only as it walks.
    Follows,
    /// Up and down as it walks or swims, as a beaver's.
    Flaps,
    /// A squirrel's lies flatter on a trunk, and flicks while it's afraid there.
    Brushes,
}

/// What color its chicks are, and on the back.
pub struct Chick {
    pub down: u16,
    pub back: u16,
}

/// All of how a kind looks, in sixteenths of a block.
pub struct Look {
    /// All but the legs and the wings. The body comes first.
    pub parts: &'static [Part],
    pub legs: Legs,
    /// From the middle of its body to its side, and from its feet up to its middle.
    pub half: f32,
    pub middle: f32,
    /// How much lower it is when it lies down.
    pub lies: f32,
    pub wings: Option<Wings>,
    pub tail: Option<Tail>,
    /// If it hatches in a nest.
    pub chick: Option<Chick>,
}

impl Look {
    /// What's usual. What nothing is usual for isn't really in here: without that, a file doesn't compile, see `check`.
    const DEFAULT: Look = Look {
        parts: &[],
        legs: Legs { long: f32::NAN, ..Legs::NONE },
        half: f32::NAN,
        middle: f32::NAN,
        lies: f32::NAN,
        wings: None,
        tail: None,
        chick: None,
    };

    /// Of one that another file draws.
    const ELSEWHERE: Look = Look { legs: Legs::NONE, half: 0.0, middle: 0.0, lies: 0.0, ..Look::DEFAULT };

    /// Fails to compile if a file leaves out what nothing is usual for.
    const fn check(&self, species: &Species) {
        assert!(!self.parts.is_empty(), "it has no `parts`");
        assert!(!self.legs.long.is_nan(), "it has no `legs`");
        assert!(!self.half.is_nan(), "it isn't said how wide `half` of it is");
        assert!(!self.middle.is_nan(), "it isn't said how high its `middle` is");
        assert!(!self.lies.is_nan(), "it isn't said how much lower it `lies`");
        let hatches =
            matches!(species.young.eggs, Eggs::Nest(Site::Ground | Site::Shore | Site::Branch | Site::Treetop, _));
        assert!(
            !hatches || self.chick.is_some(),
            "it hatches in a nest, but it isn't said what its `chick` looks like"
        );
    }

    /// A chick, all but its legs: a ball of down, with the bottom of its body at y 0.
    pub fn chick_parts(&self) -> impl Iterator<Item = Part> {
        self.chick.iter().flat_map(|&Chick { down, back }| {
            let parts = [
                part([-2.0, 0.0, -1.8], [2.0, 3.4, 2.2], down),
                part([-1.6, 3.0, -1.2], [1.6, 3.7, 2.0], back),
                part([-2.3, 1.2, -0.8], [2.3, 2.6, 1.4], back),
                // The head.
                part([-1.5, 2.8, -3.0], [1.5, 5.6, -0.2], down),
                part([-1.2, 5.3, -2.6], [1.2, 5.9, -0.4], back),
                part([-1.6, 4.0, -2.3], [1.6, 4.6, -1.7], DARK),
                part([-0.45, 3.4, -4.0], [0.45, 4.2, -3.0], BEAK),
            ];
            // Wider for its size, so that it's seen.
            let by = self.half * CHICK_WIDE;
            parts.map(|p| Part { min: p.min.map(|v| v * by), max: p.max.map(|v| v * by), layer: p.layer })
        })
    }
}

/// How wide a chick is, of the trunk of a grown one, for its size.
pub const CHICK_WIDE: f32 = 0.7;
