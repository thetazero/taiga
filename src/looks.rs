//! What each kind of animal looks like: one file per kind, as named values. What they mean is here, and `animals` draws them
//! all by these. What an animal is stands in `species` in `sim`.
//!
//! Ice dragons, cave spiders and frost walkers are made of parts that bend, and their own files draw them: `dragons`, `spiders`
//! and `walker`.

use crate::light::Lights;
use crate::mesh::Vertex;
use crate::textures::FUR;
use crate::{dragons, spiders, walker};
use taiga_sim::animals::Kind;
use taiga_sim::species::{Eggs, Site, Species};
use taiga_sim::{Animal, Sim};

mod bat;
mod bear;
mod beaver;
mod beetle;
mod chaffinch;
mod chipmunk;
mod deer;
mod eagle;
mod gloson;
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

pub use bear::Rears;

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
pub const WOOL: u16 = FUR[24];
const MOOSE: u16 = FUR[25];
const ANTLER: u16 = FUR[26];

/// Each kind, and the file that it's in. One that's missing doesn't compile.
macro_rules! looks {
    ($($kind:ident = $file:ident;)*) => {
        $(const _: () = $file::LOOK.check(Kind::$kind.species());)*

        pub const fn look(kind: Kind) -> &'static Look {
            match kind {
                $(Kind::$kind => &$file::LOOK,)*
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
    Gloson = gloson;
    IceDragon = dragons;
    CaveSpider = spiders;
    FrostWalker = walker;
}

/// Two opposite corners of a box.
pub type Place = ([f32; 3], [f32; 3]);

/// A box of an animal that looks along -z, in sixteenths of a block. `part` makes one that's always there and never moves by
/// itself, and the rest is added to that.
#[derive(Clone, Copy)]
pub struct Part {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub layer: u16,
    pub shows: Shows,
    /// Whether it's of the head, which is bigger on the young. The first that is is most of it.
    pub head: bool,
    pub asleep: Asleep,
    /// Where it is in flight, if that's elsewhere.
    pub flies: Option<Place>,
    /// How much wider it gets with fat on it, of what `girth` says.
    pub fat: f32,
    /// Whether it hangs down with fat on it, as much as `belly` and `fat` say.
    pub sags: bool,
    /// If the collar of a tame one is around it.
    pub collar: Option<Collar>,
    /// Where the fleece that grows out of it reaches.
    pub wool: Option<Place>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Shows {
    Always,
    /// Antlers and horns, which the young don't have.
    Grown,
    /// An udder, which hangs lower the fuller it is.
    WithMilk,
    /// What a gloson has in her mouth, until it's snatched.
    WithStick,
}

/// Where a part is while it's asleep, besides being lower like all of it.
#[derive(Clone, Copy)]
pub enum Asleep {
    Down(f32),
    At(Place),
    /// Eyes, which aren't seen then.
    Shut,
}

#[derive(Clone, Copy)]
pub struct Collar {
    /// From where to where it is along the neck, from the shoulders (0) to the head (1).
    pub along: (f32, f32),
    /// Whether the neck goes ahead even if it's higher than it's long.
    pub ahead: bool,
}

pub const fn part(min: [f32; 3], max: [f32; 3], layer: u16) -> Part {
    Part {
        min,
        max,
        layer,
        shows: Shows::Always,
        head: false,
        asleep: Asleep::Down(0.0),
        flies: None,
        fat: 0.0,
        sags: false,
        collar: None,
        wool: None,
    }
}

/// These say more about a part: see the fields of the same names.
impl Part {
    const fn head(self) -> Part {
        Part { head: true, ..self }
    }

    const fn grown(self) -> Part {
        Part { shows: Shows::Grown, ..self }
    }

    const fn milk(self) -> Part {
        Part { shows: Shows::WithMilk, ..self }
    }

    const fn stick(self) -> Part {
        Part { shows: Shows::WithStick, ..self }
    }

    /// It's so much lower asleep.
    const fn down(self, by: f32) -> Part {
        Part { asleep: Asleep::Down(by), ..self }
    }

    /// It's there asleep.
    const fn lies(self, min: [f32; 3], max: [f32; 3]) -> Part {
        Part { asleep: Asleep::At((min, max)), ..self }
    }

    const fn shut(self) -> Part {
        Part { asleep: Asleep::Shut, ..self }
    }

    const fn flies(self, min: [f32; 3], max: [f32; 3]) -> Part {
        Part { flies: Some((min, max)), ..self }
    }

    const fn fat(self, fat: f32) -> Part {
        Part { fat, ..self }
    }

    const fn sags(self) -> Part {
        Part { sags: true, ..self }
    }

    const fn collar(self, from: f32, to: f32) -> Part {
        Part { collar: Some(Collar { along: (from, to), ahead: false }), ..self }
    }

    const fn collar_ahead(self, from: f32, to: f32) -> Part {
        Part { collar: Some(Collar { along: (from, to), ahead: true }), ..self }
    }

    const fn wool(self, min: [f32; 3], max: [f32; 3]) -> Part {
        Part { wool: Some((min, max)), ..self }
    }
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
    /// How fast they beat, and how far up and down, in radians.
    pub beats: f32,
    pub swings: f32,
    /// How far forward it leans as it flies, in radians.
    pub leans: f32,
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

/// How it floats: how much higher than where it is it's drawn, and how deep a grown one's feet then are. The young are as deep
/// for their size.
pub struct Floats {
    pub up: f32,
    pub draft: f32,
}

/// The strap around one that pulls a sled: from where to where along it, and how high the sled is tied to it.
#[derive(Clone, Copy)]
pub struct Harness {
    pub along: (f32, f32),
    pub tied: f32,
}

/// What it may have in its mouth.
pub enum Holds {
    Nothing,
    Cone(Place),
    /// Across: how long it is; the middle of it, up and lengthwise; and how thick full and thin ones are.
    Log {
        long: f32,
        at: (f32, f32),
        thick: (f32, f32),
    },
}

/// Which side of the body each leg is on, and which end.
pub const FOUR: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
pub const SIX: [(f32, f32); 6] = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (1.0, 1.0)];

/// What draws one that isn't made of `parts`.
type Paints = fn(&mut Vec<Vertex>, &Sim, &Lights, &Animal, f32);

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
    /// Where those are: `FOUR` or `SIX`. Birds only have the first two, and fish none.
    pub hips: &'static [(f32, f32)],
    /// How far its legs go out to the sides, in radians.
    pub sprawls: f32,
    /// How thick its legs are, and how far apart, of what's in `legs`: the thinnest's, and the fattest's.
    pub leg_girth: (f32, f32),
    pub stance: (f32, f32),
    /// From the middle of its body to its side, and from its feet up to its middle.
    pub half: f32,
    pub middle: f32,
    /// How much lower it is when it lies down.
    pub lies: f32,
    /// How wide it is, of what's in `parts`: the thinnest, and the fattest.
    pub girth: (f32, f32),
    /// How far its belly hangs down: the thinnest's, and the fattest's.
    pub belly: (f32, f32),
    pub wings: Option<Wings>,
    pub tail: Option<Tail>,
    /// If it hatches in a nest.
    pub chick: Option<Chick>,
    /// Whether it's light enough to stay on top of snow, which would hide it. Those that fly are.
    pub on_snow: bool,
    /// If it floats on water.
    pub floats: Option<Floats>,
    /// If that isn't where it is on most.
    pub harness: Option<Harness>,
    /// If it can be ridden: the saddle on one that's this wide, from its middle to its side.
    pub saddle: Option<fn(f32) -> [Part; 5]>,
    pub holds: Holds,
    /// How far from where it is it's drawn at most, in blocks.
    pub stretches: f32,
    pub paints: Option<Paints>,
}

impl Look {
    /// What's usual. What nothing is usual for isn't really in here: without that, a file doesn't compile, see `check`.
    const DEFAULT: Look = Look {
        parts: &[],
        legs: Legs { long: f32::NAN, ..Legs::NONE },
        half: f32::NAN,
        middle: f32::NAN,
        lies: f32::NAN,
        girth: (0.85, 1.2),
        belly: (0.0, 0.0),
        wings: None,
        tail: None,
        chick: None,
        hips: &FOUR,
        sprawls: 0.0,
        leg_girth: (1.0, 1.0),
        stance: (1.0, 1.0),
        on_snow: false,
        floats: None,
        harness: None,
        saddle: None,
        holds: Holds::Nothing,
        stretches: 3.5,
        paints: None,
    };

    /// Of one that isn't made of `parts`, but has its own way to draw it.
    pub const fn painted(paints: Paints) -> Look {
        Look { paints: Some(paints), ..Look::BENDS }
    }

    const BENDS: Look = Look { legs: Legs::NONE, half: 0.0, middle: 0.0, lies: 0.0, ..Look::DEFAULT };

    /// Fails to compile if a file leaves out what nothing is usual for.
    const fn check(&self, species: &Species) {
        assert!(!self.parts.is_empty() || self.paints.is_some(), "it has no `parts`");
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

    /// Most of its head.
    pub fn head(&self) -> Option<&Part> {
        self.parts.iter().find(|part| part.head)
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
            parts.map(|p| Part { min: p.min.map(|v| v * by), max: p.max.map(|v| v * by), ..p })
        })
    }
}

/// How wide a chick is, of the trunk of a grown one, for its size.
pub const CHICK_WIDE: f32 = 0.7;
