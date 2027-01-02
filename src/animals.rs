//! What animals look like: boxes.

use crate::light::{Level, Lights};
use crate::looks::{CHICK_WIDE, DARK, Legs, Look, Part, Tails, look, part};
use crate::mesh::{Lit, Vertex, add_box, add_log, wave};
use crate::textures::{self, COLLAR, CONE};
use crate::thermal;
use crate::{dragons, spiders, walker};
use glam::{IVec3, Mat3, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};
use taiga_sim::animals::Kind;
use taiga_sim::dragons::Strike;
use taiga_sim::shape::Flap;
use taiga_sim::sleds::Puller;
use taiga_sim::{Animal, Point, Sim, TICK};

/// How much higher than where it is a goose on the water is drawn, in sixteenths of a block.
const AFLOAT: f32 = 0.5;
/// How deep a grown one's feet then are. Goslings are as deep for their size.
const DRAFT: f32 = 4.9;

/// The log that a beaver has in its mouth, across: how long it is; the middle of it, up and lengthwise; and how thick
/// full and thin ones are, in sixteenths of a block.
const LOG_LONG: f32 = 14.0;
const LOG_AT: (f32, f32) = (3.3, -11.6);
const LOG_THICK: (f32, f32) = (4.2, 3.2);

/// How far forward an owl leans as it flies, in radians.
const OWL_LEANS: f32 = 0.8;

/// How far straps around an animal stick out, in sixteenths of a block.
const STRAP_THICK: f32 = 0.35;

/// The strap around one that pulls a sled: from where to where along it, and how high the sled is tied to it, in
/// sixteenths of a block.
fn harness(kind: Kind) -> ((f32, f32), f32) {
    match kind {
        Kind::Moose => ((-9.3, -7.0), 23.8),
        Kind::Deer => ((-5.6, -4.2), 14.0),
        // Behind the forelegs of any other, and a bit over the middle of its body.
        _ => {
            let body = &look(kind).parts[0];
            let (from, to) = (body.min[2], body.max[2]);
            let along = from + (to - from) * 0.3;
            ((along, along + 1.2), look(kind).middle + 1.0)
        }
    }
}

/// The collar of a tame animal: from where to where along its neck, 0 to 1, and how far it sticks out, in sixteenths of a
/// block. A chick has it under its head.
const COLLAR_ALONG: (f32, f32) = (0.42, 0.62);
const HARE_COLLAR_ALONG: (f32, f32) = (0.24, 0.4);
const WOLF_COLLAR_ALONG: (f32, f32) = (0.66, 0.86);
const COLLAR_THICK: f32 = 0.45;
const CHICK_COLLAR: ([f32; 3], [f32; 3]) = ([-1.75, 2.9, -3.25], [1.75, 3.6, 0.05]);

/// How far a hare turns aside in a leap, in radians, for how many seconds, and how much it tilts, of that.
const TWISTS: (f32, f32) = (0.8, 0.42);
const TILTS: f32 = 0.5;

/// Seconds that all of an animal is red after a hit, fading.
const FLASH: f32 = 0.3;
/// How much of it is bloody when it's nearly dead, 0 to 1.
const BLOODY: f32 = 0.2;
/// And once it's about to be cut up.
const CUT: f32 = 0.6;
/// Seconds that a dead animal takes to get as cold as what's around it, to fall over, and to shrink away in the end.
const COOLS: f32 = 240.0;
const FALLS: f32 = 0.5;
const SHRINKS: f32 = 0.4;

/// How far from where it is an animal is drawn, in blocks: this, and for its size, this again, or that for a dragon.
const REACHES: f32 = 1.0;
const STRETCHES: f32 = 3.5;
const DRAGON_STRETCHES: f32 = 8.0;

/// Which side of the body each leg is on, and which end.
const LEGS: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];

/// Those of a beetle. Its legs, and those of a salamander, go out to the sides: by how much, in radians.
const SIX_LEGS: [(f32, f32); 6] = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (1.0, 1.0)];
const SPRAWLS: f32 = 0.75;

/// How far apart the sides of boxes are, at least, in sixteenths of a block, or they'd flicker.
const APART: f32 = 0.04;

/// The boxes of an animal so far, and what each turns with.
#[derive(Default)]
struct Boxes(Vec<(Vec3, Vec3, Joint)>);

#[derive(Clone, Copy, PartialEq)]
enum Joint {
    Body,
    Tail,
    Wing,
}

impl Boxes {
    /// Add one, but first make it a bit bigger wherever its sides are in the same place as those of another. That can't
    /// be seen to in `parts`, because it depends on how fat the animal is and what it's doing.
    fn add(&mut self, min: [f32; 3], max: [f32; 3], joint: Joint) -> (Vec3, Vec3) {
        let (mut min, mut max) = (Vec3::from(min), Vec3::from(max));
        // Moving a side can bring it to yet another.
        for _ in 0..4 {
            let before = (min, max);
            for &(other_min, other_max, _) in self.0.iter().filter(|b| b.2 == joint) {
                let meet = max.min(other_max) - min.max(other_min);
                for axis in 0..3 {
                    if (0..3).any(|i| i != axis && meet[i] <= 0.0) {
                        continue;
                    }
                    if (max[axis] - other_max[axis]).abs() < APART * 0.99 {
                        max[axis] = other_max[axis] + APART;
                    }
                    if (min[axis] - other_min[axis]).abs() < APART * 0.99 {
                        min[axis] = other_min[axis] - APART;
                    }
                }
            }
            if (min, max) == before {
                break;
            }
        }
        self.0.push((min, max, joint));
        (min, max)
    }
}

/// How far from where an animal is any of it is drawn, at most, in blocks. That includes how far it goes in a tick, and
/// how far snow lifts it.
pub fn reach(animal: &Animal) -> f32 {
    let stretches = if animal.kind == Kind::IceDragon { DRAGON_STRETCHES } else { STRETCHES };
    REACHES + stretches * animal.life.size(animal.kind)
}

/// Where the animals are that may be seen, `t` (0 to 1) of the way from the last tick to this one.
/// `pixel` is how much of something one block ahead of the eye, the way it looks, is in a pixel, in blocks.
pub fn paint(
    out: &mut Vec<Vertex>,
    sim: &Sim,
    lights: &Lights,
    (eye, direction): (Point, Vec3),
    pixel: f32,
    t: f32,
    is_seen: impl Fn(&Animal) -> bool,
) {
    let flying = sim.animals.flocks.iter().flat_map(|f| &f.geese);
    let all = sim.entities.animals.iter().chain(flying);
    for animal in all.filter(|a| is_seen(a) && !sim.world.is_under_snow(a)) {
        // Things look as big as they're far ahead, not as they're far away. The nearest of it counts.
        let ahead = (animal.pos - eye).dot(direction) - reach(animal);
        paint_one(out, sim, lights, animal, pixel * ahead.max(0.0), t);
    }
}

/// Whether a box is too small to be seen, where a pixel is so many blocks: all of it is in one, or it's a line far thinner
/// than that. Legs and antlers still show when they're a bit thinner, as edges are smoothed.
fn is_too_small(size: Vec3, pixel: f32) -> bool {
    let thinner_than = |much: f32| size.cmplt(Vec3::splat(much)).bitmask().count_ones();
    thinner_than(pixel) == 3 || thinner_than(pixel / 4.0) >= 2
}

/// One that stands still, from its feet up, for a picture. A young one is this big, next to a grown one.
pub fn standing(kind: Kind, young: Option<f32>) -> Vec<Vertex> {
    let Look { parts, legs: Legs { long: length, thick, aside, along, layer: fur }, .. } = *look(kind);
    let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
    let size = young.unwrap_or(1.0) / 16.0;
    let (mut out, mut boxes) = (Vec::new(), Boxes::default());
    let mut add = |min: [f32; 3], max: [f32; 3], layer| {
        let (min, max) = boxes.add(min, max, Joint::Body);
        add_box(&mut out, min / 16.0, max / 16.0, layer, lit, |p| p * size * 16.0);
    };
    let has_udder = kind == Kind::Deer && young.is_none();
    // Fawns have no antlers, and lambs no horns.
    let shown = |i: usize| match i {
        _ if antlers(kind).contains(&i) => young.is_none(),
        _ if kind == Kind::Sheep && HORNS.contains(&i) => young.is_none(),
        UDDER => kind != Kind::Deer || has_udder,
        _ => true,
    };
    for (_, part) in parts.iter().enumerate().filter(|(i, _)| shown(*i)) {
        add(part.min, part.max, part.layer);
    }
    for (side, end) in LEGS {
        let (x, z, half) = (side * aside, end * along, thick / 2.0);
        add([x - half, 0.0, z - half], [x + half, length + 0.5, z + half], fur);
    }
    out
}

/// Where an animal's feet are drawn, and whether it's a goose that floats there, `t` (0 to 1) of the way from the last tick to
/// this one.
fn stands_at(sim: &Sim, animal: &Animal, t: f32) -> (Vec3, bool) {
    let mut pos = animal.drawn_at(t).raw();
    // Snow would hide it, and it's light enough to stay on top.
    let stays_on_top =
        matches!(animal.kind, Kind::Rat | Kind::Chipmunk | Kind::Squirrel | Kind::Beaver) || animal.kind.flies();
    if animal.is_on_trunk() && !animal.is_dead() {
        // Its feet are on the bark.
        let half = animal.size().1 / 2.0;
        pos += (Vec3::Y - animal.crawl.up) * half;
    } else if (stays_on_top || animal.asleep) && !animal.is_flying() {
        pos.y = sim.world.on_snow(pos.into());
    }
    let floats = animal.kind == Kind::Goose && !animal.is_dead() && sim.world.is_in_water(pos + Vec3::Y * 0.3);
    if floats {
        pos.y += (AFLOAT + DRAFT * (1.0 - animal.life.size(animal.kind))) / 16.0;
    }
    (pos, floats)
}

/// How far out a moose's leg is while it kicks, in radians, and after how many seconds it's out the farthest.
const KICKS: f32 = 1.4;
const KICKS_OUT: f32 = 0.12;

/// How far one of its legs is out to kick, in radians, forward if that's more than 0: on its left (-1) or right, and in front (-1)
/// or behind. It kicks with a leg at the end that's nearer to whom it kicks, and on the side that they're on.
fn kicks(animal: &Animal, (side, end): (f32, f32), t: f32) -> f32 {
    let Some(attack) = animal.attack.filter(|a| a.strike == Strike::Kick && !animal.is_dead()) else { return 0.0 };
    let is_it = (end > 0.0) == (attack.way.z > 0.0) && (side > 0.0) == (attack.way.x > 0.0);
    let time = (attack.time - TICK * (1.0 - t)).max(0.0);
    let (lasts, ..) = Strike::Kick.times();
    let out = if time < KICKS_OUT { time / KICKS_OUT } else { (lasts - time) / (lasts - KICKS_OUT) };
    if is_it { -end * KICKS * out.clamp(0.0, 1.0) } else { 0.0 }
}

/// Which of `parts` are antlers, which the young don't have.
fn antlers(kind: Kind) -> std::ops::Range<usize> {
    match kind {
        Kind::Deer => 7..13,
        Kind::Moose => 7..23,
        _ => 0..0,
    }
}

/// Whether a part of `parts` is there: fawns have no antlers, lambs no horns, and the udder only shows with milk in it.
fn is_shown(animal: &Animal, i: usize) -> bool {
    match (animal.kind, i) {
        (kind, i) if antlers(kind).contains(&i) => !animal.is_young(),
        (Kind::Deer, UDDER) => animal.life.milk > 0.0,
        (Kind::Sheep, i) if HORNS.contains(&i) => !animal.is_young(),
        (Kind::Sheep, FLEECE..) => has_fleece(animal),
        _ => true,
    }
}

/// Where that part is, as the animal lies, flies or stands, if it's seen.
fn placed(animal: &Animal, i: usize, parts: &[Part]) -> Option<([f32; 3], [f32; 3])> {
    let (kind, part) = (animal.kind, &parts[i]);
    let (lying, flying) = (animal.asleep && !animal.is_dead(), animal.is_flying());
    let place = match lying {
        true => asleep(kind, i, part)?,
        false if flying => in_flight(kind, i, part),
        false => (part.min, part.max),
    };
    if kind == Kind::Sheep && i >= FLEECE {
        return Some(fleece(placed(animal, i - FLEECE, parts)?, place, animal.life.shorn));
    }
    // A goose's is elsewhere in flight.
    let stretched = flying && kind == Kind::Goose;
    let head = head(kind);
    if !head.contains(&i) || lying || stretched {
        return Some(place);
    }
    let young = if animal.is_young() { (1.0 - animal.life.size(kind)) / 0.55 } else { 0.0 };
    Some(enlarge(&parts[*head.start()], place, 1.0 + (YOUNG_HEAD - 1.0) * young))
}

/// How much lower than standing an animal's body is, in blocks as big as it.
fn lowered(animal: &Animal, floats: bool) -> f32 {
    let sits = animal.asleep && !animal.is_dead() || animal.in_nest;
    if sits && !floats { look(animal.kind).lies / 16.0 } else { 0.0 }
}

/// How far a chick's body is over the ground, in sixteenths of a block as big as it.
fn chick_up(animal: &Animal, floats: bool) -> f32 {
    let sits = animal.asleep && !animal.is_dead() || animal.in_nest;
    if sits || floats { 0.0 } else { look(animal.kind).legs.long * 0.7 }
}

/// The corners of the parts of an animal that can be tame, with its ears, antlers or collar, and how high the highest is, over the
/// middle of it. Leaping doesn't tilt that, nor do wings that beat move it.
pub fn outline(sim: &Sim, animal: &Animal, t: f32) -> (Point, Vec<Point>) {
    let (pos, floats) = stands_at(sim, animal, t);
    let (places, up): (Vec<_>, _) = if animal.is_chick() {
        (look(animal.kind).chick_parts().map(|part| (part.min, part.max)).collect(), chick_up(animal, floats) / 16.0)
    } else {
        let parts = look(animal.kind).parts;
        let shown = (0..parts.len()).filter(|i| is_shown(animal, *i));
        let mut places: Vec<_> = shown.filter_map(|i| placed(animal, i, parts)).collect();
        if let Some((i, along)) = neck(animal).filter(|_| animal.life.tame) {
            let around = placed(animal, i, parts).map(|(min, max)| collar(animal.kind, min.into(), max.into(), along));
            places.extend(around.map(|(min, max)| (min.into(), max.into())));
        }
        (places, -lowered(animal, floats))
    };
    let (turn, size) = (Mat3::from_rotation_y(-animal.yaw), animal.life.size(animal.kind));
    let corners = places.into_iter().flat_map(|(min, max)| {
        (0..8).map(move |i| {
            Vec3::from(std::array::from_fn(|axis| if i >> axis & 1 == 0 { min[axis] } else { max[axis] }))
        })
    });
    let corners: Vec<_> = corners.map(|p| turn * (p / 16.0 + Vec3::Y * up) * size).collect();
    let highest = corners.iter().map(|p| p.y).fold(0.0, f32::max);
    ((pos + Vec3::Y * highest).into(), corners.into_iter().map(|p| (pos + p).into()).collect())
}

/// How wide the strap is around one that pulls a sled, from its middle to its side, and from where up to where it goes, in
/// sixteenths of a block: around its fleece, if it has one.
fn strap_around(animal: &Animal) -> (f32, f32, f32) {
    let parts = look(animal.kind).parts;
    let has_wool = animal.kind == Kind::Sheep && has_fleece(animal);
    let wool = has_wool.then(|| placed(animal, FLEECE, parts)).flatten();
    let (min, max) = wool.unwrap_or((parts[0].min, parts[0].max));
    let half = if has_wool { max[0] } else { look(animal.kind).half } * girth(animal.kind, fatness(animal));
    (half + STRAP_THICK, min[1] - STRAP_THICK, max[1] + STRAP_THICK)
}

/// Where a sled is tied to an animal that pulls it, on its left and its right.
pub fn strap(sim: &Sim, deer: &Animal, t: f32) -> [Vec3; 2] {
    let mut pos = deer.drawn_at(t).raw();
    if deer.asleep {
        pos.y = sim.world.on_snow(pos.into()) - look(deer.kind).lies / 16.0;
    }
    let half = strap_around(deer).0;
    let turn = Mat3::from_rotation_y(-deer.yaw);
    let ((from, to), tied) = harness(deer.kind);
    let at = |side: f32| Vec3::new(side * half, tied, (from + to) / 2.0) * deer.life.size(deer.kind) / 16.0;
    [-1.0, 1.0].map(|side| pos + turn * at(side))
}

/// Where a part of `parts` is while it's asleep, besides being lower, if it's seen: the head is down, and the eyes
/// are closed.
fn asleep(kind: Kind, i: usize, part: &Part) -> Option<([f32; 3], [f32; 3])> {
    let ([x, y, z], [x2, y2, z2]) = (part.min, part.max);
    let down = |by: f32| Some(([x, y - by, z], [x2, y2 - by, z2]));
    match (kind, i) {
        (Kind::Hare | Kind::Deer | Kind::Moose | Kind::Sheep, 4)
        | (Kind::Rat, 5)
        | (Kind::Chipmunk, 10)
        | (Kind::Squirrel, 6)
        | (Kind::Grouse, 6)
        | (Kind::Jay | Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin, 5)
        | (Kind::Beaver, 7)
        | (Kind::Owl, 6..=9)
        | (Kind::Eagle, 6)
        | (Kind::Wolf, 7 | 8)
        | (Kind::Salamander, 4 | 5)
        | (Kind::Bear, 10 | 11) => None,
        (Kind::Hare, 1) => down(2.3),
        // The ears are laid back.
        (Kind::Hare, 2 | 3) => Some(([x, 5.7, -4.0], [x2, 6.9, 0.5])),
        (Kind::Rat, 2..=7) => down(0.5),
        (Kind::Chipmunk, 7..=13) => down(1.2),
        // The tail is laid down.
        (Kind::Chipmunk, 15) => Some(([x, 1.6, 4.6], [x2, 3.3, 9.0])),
        (Kind::Chipmunk, 16) => Some(([x, 1.8, 9.0], [x2, 3.1, 9.8])),
        (Kind::Squirrel, 3..=10) => down(1.2),
        (Kind::Grouse, 3..=7) => down(2.0),
        (Kind::Jay, 2..=4) => down(0.8),
        (Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin, 2..=4) => down(0.5),
        (Kind::Goose, 3..=6) => down(4.5),
        (Kind::Deer, 1) => down(6.0),
        (Kind::Deer, 2..=12) => down(10.5),
        (Kind::Sheep, 1 | 15) => down(1.5),
        (Kind::Sheep, 2..=12) => down(4.5),
        (Kind::Moose, 1) => down(3.8),
        (Kind::Moose, 2..=22) => down(5.5),
        (Kind::Moose, 24) => down(1.3),
        (Kind::Wolf, 2..=8) => down(4.0),
        (Kind::Wolf, 9 | 10) => down(2.4),
        (Kind::Bear, 5..=9) => down(5.5),
        (Kind::Owl, 2..=11) => down(0.8),
        (Kind::Eagle, 2..=5) => down(1.6),
        (Kind::Beaver, 3..=9) => down(1.2),
        _ => down(0.0),
    }
}

/// Where a part of `parts` is in flight: a goose stretches out its neck.
fn in_flight(kind: Kind, i: usize, part: &Part) -> ([f32; 3], [f32; 3]) {
    match (kind, i) {
        (Kind::Goose, 3) => ([-1.1, 6.6, -12.0], [1.1, 8.6, -5.0]),
        (Kind::Goose, 4) => ([-1.4, 6.4, -15.2], [1.4, 9.2, -11.6]),
        (Kind::Goose, 5) => ([-0.8, 6.7, -17.2], [0.8, 7.9, -15.2]),
        (Kind::Goose, 6) => ([-1.5, 6.3, -13.8], [1.5, 8.0, -12.4]),
        _ => (part.min, part.max),
    }
}

/// How far a bear's head moves while it eats from a bees' nest, in sixteenths of a block, and its paws, as a part of how far
/// they're up.
const CHEWS: f32 = 0.6;
const PAWS: f32 = 0.3;
/// How high its mouth is when it stands on all fours, and at most on its hind legs, in blocks.
const MOUTH: (f32, f32) = (0.9, 2.9);
/// How steep it stands then, in radians, how much farther up its hips are, in blocks, and its paws, in radians.
const STEEPEST: f32 = 1.4;
const HIPS_UP: f32 = 0.31;
const PAWS_UP: f32 = 1.0;
/// From its hips to its mouth, in blocks: ahead, and up.
const TO_MOUTH: (f32, f32) = (2.06, 0.41);
/// How far its hips are behind the middle of it.
const HIPS_BACK: f32 = 0.59;
/// How far its mouth is from the middle of the nest, in blocks.
const EATS_FROM: f32 = 0.5;

/// How a bear stands to eat from a bees' nest.
#[derive(Debug)]
struct Rears {
    /// How far it's up, 0 to 1.
    up: f32,
    /// In radians.
    pitch: f32,
    /// How far its hips are over where they usually are, and ahead of that, in blocks.
    hips: f32,
    ahead: f32,
    /// How far its paws are up, in radians.
    paws: f32,
    /// How far its head is down, in sixteenths of a block, for a nest near the ground.
    head_down: f32,
}

impl Rears {
    /// Where the nest's middle is from its feet, in blocks as big as it, and how far it's up, 0 to 1.
    fn to(nest: Vec3, up: f32) -> Self {
        let height = nest.y.min(MOUTH.1);
        let steep = ((height - MOUTH.0) / (MOUTH.1 - MOUTH.0)).clamp(0.0, 1.0);
        let pitch = (steep * STEEPEST.sin()).asin();
        // Where its mouth would be if it didn't move ahead.
        let mouth = TO_MOUTH.0 * pitch.cos() - TO_MOUTH.1 * pitch.sin() - HIPS_BACK;
        Self {
            up,
            pitch: pitch * up,
            hips: HIPS_UP * steep * up,
            ahead: (nest.with_y(0.0).length() - EATS_FROM - mouth) * up,
            paws: PAWS_UP * steep * up,
            head_down: ((MOUTH.0 - height).clamp(0.0, 0.5)) * 16.0 * up,
        }
    }
}

/// Which part of a deer that is.
const UDDER: usize = 14;
/// Which parts of a sheep these are. Of its fleece, the first is on its body, and the other on its neck.
const HORNS: std::ops::RangeInclusive<usize> = 7..=12;
const FLEECE: usize = 14;
/// A fleece that has more than this missing isn't seen.
const BARE: f32 = 0.95;

fn has_fleece(animal: &Animal) -> bool {
    animal.life.shorn < BARE
}

/// How far a part of a sheep's fleece reaches, given how much of that is missing: it grows out from what's under it.
fn fleece(under: ([f32; 3], [f32; 3]), full: ([f32; 3], [f32; 3]), shorn: f32) -> ([f32; 3], [f32; 3]) {
    let out = |skin: [f32; 3], full: [f32; 3]| std::array::from_fn(|i| mix((full[i], skin[i]), shorn));
    (out(under.0, full.0), out(under.1, full.1))
}

/// How wide a bear is, of what's in `parts`: the thinnest, and the fattest.
const BEAR_GIRTH: (f32, f32) = (0.62, 1.4);
/// The same for others.
const GIRTH: (f32, f32) = (0.85, 1.2);
/// How big the head of one that was just born is, for its size.
const YOUNG_HEAD: f32 = 1.3;
/// How many sixteenths of a block a bear's belly hangs down: the thinnest's, and the fattest's.
const BELLY: (f32, f32) = (-3.0, 3.5);
/// How fat the thinnest is.
const THIN: f32 = 0.2;

/// How fat an animal looks, 0 to 1.
fn fatness(animal: &Animal) -> f32 {
    ((animal.food - THIN) / (1.0 - THIN)).clamp(0.0, 1.0)
}

/// The saddle on a moose whose body is this wide, from its middle to its side: a strap around it, a flap over both sides,
/// and the seat between what's in front of it and behind it.
fn saddle(half: f32) -> [Part; 5] {
    let half = half + STRAP_THICK;
    [
        part([-half, 18.2, 2.5], [half, 33.0, 4.5], DARK),
        part([-half - 0.8, 23.8, -0.8], [half + 0.8, 33.5, 9.5], textures::TANNED),
        part([-4.2, 33.2, -0.2], [4.2, 34.4, 9.0], textures::TANNED),
        part([-2.4, 33.2, -2.0], [2.4, 36.8, -0.4], textures::TANNED),
        part([-3.9, 33.2, 8.2], [3.9, 36.2, 10.0], textures::TANNED),
    ]
}

/// How far a hare has turned aside that's been in the air for so many seconds, in radians. It lands as it leapt.
fn twist(airborne: f32) -> f32 {
    TWISTS.0 * (PI * (airborne / TWISTS.1).clamp(0.0, 1.0)).sin()
}

/// How wide an animal is that's this fat, of what's in `parts`.
fn girth(kind: Kind, fat: f32) -> f32 {
    mix(if kind == Kind::Bear { BEAR_GIRTH } else { GIRTH }, fat)
}

/// Which of `parts` are the head. The first is most of it.
fn head(kind: Kind) -> std::ops::RangeInclusive<usize> {
    match kind {
        Kind::Hare => 1..=4,
        Kind::Rat => 2..=7,
        Kind::Deer | Kind::Moose => 2..=6,
        Kind::Sheep => 2..=12,
        Kind::Chipmunk => 7..=13,
        Kind::Squirrel => 3..=10,
        Kind::Grouse => 4..=7,
        Kind::Jay | Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin => 2..=5,
        Kind::Perch => 1..=3,
        Kind::Pike => 2..=5,
        Kind::Salmon => 3..=5,
        Kind::Wolf => 2..=8,
        Kind::Bear => 5..=11,
        Kind::Beaver => 3..=9,
        Kind::Owl => 2..=11,
        Kind::Eagle => 2..=6,
        Kind::Goose => 4..=6,
        Kind::Bat => 2..=5,
        Kind::Beetle => 6..=14,
        Kind::Salamander => 2..=5,
        Kind::IceDragon | Kind::CaveSpider | Kind::FrostWalker => 0..=0,
    }
}

/// Part of a young animal's head, which is bigger for its size.
fn enlarge(main: &Part, (min, max): ([f32; 3], [f32; 3]), by: f32) -> ([f32; 3], [f32; 3]) {
    // From where it joins the body.
    let from = [0.0, main.min[1], main.max[2]];
    let bigger = |p: [f32; 3]| std::array::from_fn(|i| from[i] + (p[i] - from[i]) * by);
    (bigger(min), bigger(max))
}

/// Which part is the neck of one that can be tame, or what comes closest, and from where to where along
/// that its collar is.
fn neck(animal: &Animal) -> Option<(usize, (f32, f32))> {
    match animal.kind {
        Kind::Deer | Kind::Moose => Some((1, COLLAR_ALONG)),
        Kind::Sheep => Some((if has_fleece(animal) { FLEECE + 1 } else { 1 }, COLLAR_ALONG)),
        Kind::Goose => Some((3, COLLAR_ALONG)),
        // Its mane, just behind the head.
        Kind::Wolf => Some((1, WOLF_COLLAR_ALONG)),
        // It's all head, so that's behind the eyes.
        Kind::Hare => Some((1, HARE_COLLAR_ALONG)),
        _ => None,
    }
}

/// The collar around a neck, whichever way that is stretched. The mane of a wolf goes ahead, though it's higher than it's long.
fn collar(kind: Kind, min: Vec3, max: Vec3, (from, to): (f32, f32)) -> (Vec3, Vec3) {
    let along = if kind != Kind::Wolf && max.y - min.y > max.z - min.z { Vec3::Y } else { Vec3::Z };
    // From the shoulders to the head, which is up or ahead.
    let (from, to) = if along == Vec3::Y { (from, to) } else { (1.0 - to, 1.0 - from) };
    let out = (Vec3::ONE - along) * COLLAR_THICK;
    let long = (max - min) * along;
    (min - out + long * from, max + out - long * (1.0 - to))
}

fn mix((from, to): (f32, f32), t: f32) -> f32 {
    from + (to - from) * t
}

/// A part of an animal's trunk, or another, as fat as it is.
fn fatten(kind: Kind, i: usize, (mut min, mut max): ([f32; 3], [f32; 3]), fat: f32) -> ([f32; 3], [f32; 3]) {
    if kind != Kind::Bear {
        let trunk = match kind {
            Kind::Hare | Kind::Deer | Kind::Moose => i == 0,
            Kind::Sheep => matches!(i, 0 | FLEECE),
            Kind::Rat | Kind::Jay | Kind::Owl | Kind::Eagle | Kind::Bat | Kind::Salamander => i <= 1,
            // Its shell doesn't give.
            Kind::Beetle => false,
            kind if kind.is_songbird() => i <= 1,
            Kind::Beaver | Kind::Grouse | Kind::Goose => i <= 2,
            Kind::Chipmunk => i <= 6,
            Kind::Squirrel => i <= 2,
            Kind::Wolf => matches!(i, 0 | 1 | 11),
            Kind::Pike => matches!(i, 0 | 1 | 6..=9),
            Kind::Salmon => matches!(i, 0..=2 | 7 | 8),
            _ => matches!(i, 0 | 4..=6),
        };
        let wider = if trunk { girth(kind, fat) } else { 1.0 };
        (min[0], max[0]) = (min[0] * wider, max[0] * wider);
        return (min, max);
    }
    // The belly the most, and then the rump, the shoulders and the hump.
    let share = match i {
        0 => 1.0,
        3 => 0.8,
        1 => 0.6,
        2 => 0.4,
        _ => return (min, max),
    };
    let wider = 1.0 + (girth(kind, fat) - 1.0) * share;
    (min[0], max[0]) = (min[0] * wider, max[0] * wider);
    if i != 2 {
        min[1] -= mix(BELLY, fat) * share;
    }
    (min, max)
}

/// How much of an animal is red, 0 to 1.
pub fn redness(animal: &Animal) -> f32 {
    let hurt = (1.0 - animal.health / animal.life.health(animal.kind)).clamp(0.0, 1.0);
    (hurt * BLOODY).max(1.0 - animal.since_hit / FLASH).max(CUT * animal.cut)
}

/// The light that an animal is in. There's none in the cell of a flap, so it goes from that on one side to that on the
/// other as one walks through.
fn level_at(sim: &Sim, lights: &Lights, at: Vec3) -> Level {
    let below = at.floor().as_ivec3();
    let cell = sim.world.over_loose_snow(below);
    let at = at + (cell - below).as_vec3();
    let block = |p: IVec3| sim.world.at(p).unwrap_or_default();
    if !block(cell).is_flap() {
        return lights.at(at);
    }
    let out = Flap::new(|to| block(cell + to)).out().as_vec3();
    let (from, to) = (lights.at(at - out), lights.at(at + out));
    let far = (at - at.floor()).dot(out);
    from.towards(to, far)
}

/// Where the light on an animal is looked up, if that's not in the cell that its feet are in, even if they've sunk a bit. On a
/// trunk, they may be in the wood for a moment as it goes around a corner, where it's dark. Its middle never is.
fn lit_at(animal: &Animal, pos: Vec3) -> Option<Vec3> {
    (animal.is_on_trunk() && !animal.is_dead()).then(|| pos + Vec3::Y * animal.size().1 / 2.0)
}

/// `pixel` is how many blocks a pixel covers there: parts that are thinner are left out.
fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, animal: &Animal, pixel: f32, t: f32) {
    if animal.kind == Kind::IceDragon {
        return dragons::paint_one(out, sim, lights, animal, t);
    }
    if animal.kind == Kind::CaveSpider {
        return spiders::paint_one(out, sim, lights, animal, t);
    }
    if animal.kind == Kind::FrostWalker {
        return walker::paint_one(out, lights, animal, t);
    }
    let look = look(animal.kind);
    let start = out.len();
    let flying = animal.is_flying();
    let on_trunk = animal.is_on_trunk() && !animal.is_dead();
    let lit_at = lit_at(animal, animal.drawn_at(t).raw());
    let (mut pos, floats) = stands_at(sim, animal, t);
    let dead_for = if animal.is_dead() { (animal.dead_for - TICK * (1.0 - t)).max(0.0) } else { 0.0 };
    // It tips over faster and faster.
    let fallen = (dead_for / FALLS).min(1.0).powi(2);
    let side = animal.falls_to();
    let roll = fallen * FRAC_PI_2;
    let fat = fatness(animal);
    let middle = look.middle;
    let half = look.half * girth(animal.kind, fat);
    let size = animal.life.size(animal.kind);
    let turn = if on_trunk { Mat3::from_quat(animal.clings_as()) } else { Mat3::from_rotation_y(-animal.yaw) };
    // Onto its side, with its middle staying over where it stood.
    let aside = turn * Vec3::X * side * roll.sin() * middle / 16.0;
    let lit_at = lit_at.unwrap_or(pos + Vec3::Y * 0.1);
    let shade = if sim.world.sees_sky(sim.world.over_loose_snow(lit_at.floor().as_ivec3())) { 1.0 } else { 0.72 };
    let light = Lit { shade, level: level_at(sim, lights, lit_at) };
    let ground = pos.with_y(sim.world.on_snow(pos.into()));
    pos += aside * size + Vec3::Y * ((ground.y - pos.y) * fallen + roll.sin() * half * size / 16.0);
    let mut level = turn * Mat3::from_rotation_z(roll * side);
    // A bat's feet are at the ceiling.
    let hangs = !flying && animal.hangs_upside_down(&sim.world);
    if hangs {
        level = turn * Mat3::from_rotation_z(PI);
        pos.y += animal.size().1;
    }
    // An owl sits upright, but doesn't fly like that.
    let leans = if flying && animal.kind == Kind::Owl { OWL_LEANS } else { 0.0 };
    let mut turn = level * Mat3::from_rotation_x(-leans);
    if animal.leap.is_some() && !animal.is_dead() {
        // Up, and then down again, around its middle.
        let pitch = animal.velocity.y.atan2(animal.velocity.with_y(0.0).length());
        turn = level * Mat3::from_rotation_x(pitch);
        let middle = Vec3::Y * middle * size / 16.0;
        pos += level * middle - turn * middle;
    }
    if animal.leaps_for_joy() && !animal.is_dead() {
        // It twists in the air.
        let twist = twist(animal.airborne - TICK * (1.0 - t));
        turn = level * Mat3::from_rotation_y(twist) * Mat3::from_rotation_z(twist * TILTS);
    }
    let add_box = |out: &mut Vec<Vertex>, min: Vec3, max: Vec3, layer, light, place: &dyn Fn(Vec3) -> Vec3| {
        if !is_too_small((max - min) * size, pixel) {
            add_box(out, min, max, layer, light, place);
        }
    };
    let Look { parts, legs: Legs { long: length, thick, aside, along, layer: fur }, .. } = *look;
    let rears = animal.reaches(t).map(|(up, to)| Rears::to(to / size, up));
    if let Some(rears) = &rears {
        // Up around its hips, which go up and ahead.
        let hips = Vec3::new(0.0, length, along) / 16.0;
        turn = level * Mat3::from_rotation_x(rears.pitch);
        pos += (level * (hips + Vec3::new(0.0, rears.hips, -rears.ahead)) - turn * hips) * size;
    }
    // It tears at it.
    let chews = rears.as_ref().map_or(0.0, |r| r.up * wave(sim.time + f64::from(t * TICK), 9.0, 0.0));
    // A bear's legs follow, less.
    let (thick, aside) = match animal.kind {
        Kind::Bear => (thick * mix((0.8, 1.1), fat), aside * mix((0.75, 1.2), fat)),
        _ => (thick, aside),
    };
    let lying = animal.asleep && !animal.is_dead();
    let sits = lying || animal.in_nest;
    let lower = Vec3::Y * lowered(animal, floats);
    let time = sim.time + f64::from(t * TICK);
    // What its tail turns around, and how.
    let tail = look.tail.as_ref().map(|tail| {
        // Even at rest, a bit.
        let wags = wave(time, 2.0, animal.walked * 7.0 + animal.pos.x.raw());
        let turned = match tail.moves {
            Tails::Wags => Mat3::from_rotation_y(if animal.is_dead() { 0.0 } else { wags * 0.4 }),
            Tails::Follows => Mat3::from_rotation_y((animal.walked * 3.5).sin() * 0.35),
            Tails::Flaps => Mat3::from_rotation_x((animal.walked * 3.0).sin() * 0.12),
            Tails::Brushes => Mat3::from_rotation_x(match on_trunk {
                true if animal.asleep => 1.2,
                true => 0.9 - wave(time, 11.0, 0.0).max(0.0) * 0.5,
                false => wags * 0.06,
            }),
        };
        (tail.back, Vec3::new(0.0, tail.up, tail.back) / 16.0, turned)
    });
    let head = head(animal.kind);
    let is_chick = animal.is_chick();
    let mut boxes = Boxes::default();
    if is_chick {
        let up = chick_up(animal, floats);
        for part in look.chick_parts() {
            // With its eyes closed.
            if part.layer == DARK && lying {
                continue;
            }
            let (min, max) = boxes.add(part.min, part.max, Joint::Body);
            add_box(out, min / 16.0, max / 16.0, part.layer, light, &|p| pos + turn * (p + Vec3::Y * up / 16.0));
        }
        if animal.life.tame {
            let by = look.half * CHICK_WIDE;
            let (min, max) = (CHICK_COLLAR.0.map(|v| v * by), CHICK_COLLAR.1.map(|v| v * by));
            let (min, max) = boxes.add(min, max, Joint::Body);
            add_box(out, min / 16.0, max / 16.0, COLLAR, light, &|p| pos + turn * (p + Vec3::Y * up / 16.0));
        }
    }
    let parts = if is_chick { &[] } else { parts };
    for (i, part) in parts.iter().enumerate().filter(|(i, _)| is_shown(animal, *i)) {
        let Some(place) = placed(animal, i, parts) else { continue };
        let place = match &rears {
            Some(rears) if head.contains(&i) => {
                let by = Vec3::new(0.0, chews * CHEWS - rears.head_down, 0.0);
                ((Vec3::from(place.0) + by).into(), (Vec3::from(place.1) + by).into())
            }
            _ => place,
        };
        let (mut min, max) = fatten(animal.kind, i, place, fat);
        if (animal.kind, i) == (Kind::Deer, UDDER) {
            // It hangs lower the fuller it is.
            min[1] = max[1] - (max[1] - min[1]) * mix((0.4, 1.0), animal.life.milk);
        }
        let (bend, wag, joint) = match tail {
            Some((back, bend, wag)) if min[2] >= back => (bend, wag, Joint::Tail),
            _ => (Vec3::ZERO, Mat3::IDENTITY, Joint::Body),
        };
        let (min, max) = boxes.add(min, max, joint);
        add_box(out, min / 16.0, max / 16.0, part.layer, light, &|p| pos - lower + turn * (bend + wag * (p - bend)));
        if let Some((_, along)) = neck(animal).filter(|n| animal.life.tame && n.0 == i) {
            let (min, max) = collar(animal.kind, min, max, along);
            let (min, max) = boxes.add(min.into(), max.into(), joint);
            add_box(out, min / 16.0, max / 16.0, COLLAR, light, &|p| pos - lower + turn * p);
        }
    }
    let pulls = |s: &taiga_sim::Sled| s.is_pulled_by(Puller::Animal(animal.life.id));
    if !animal.is_dead() && sim.entities.sleds.iter().any(pulls) {
        let ((half, low, high), (from, to)) = (strap_around(animal), harness(animal.kind).0);
        let (min, max) = boxes.add([-half, low, from], [half, high, to], Joint::Body);
        add_box(out, min / 16.0, max / 16.0, DARK, light, &|p| pos - lower + turn * p);
    }
    if animal.life.saddled && !animal.is_dead() {
        for part in saddle(half) {
            let (min, max) = boxes.add(part.min, part.max, Joint::Body);
            add_box(out, min / 16.0, max / 16.0, part.layer, light, &|p| pos - lower + turn * p);
        }
    }
    let cone = animal.carries.filter(|b| b.cones().is_some());
    if cone.is_some() {
        let (min, max) = boxes.add([-1.7, 2.3, -7.0], [1.7, 3.7, -5.5], Joint::Body);
        add_box(out, min / 16.0, max / 16.0, CONE, light, &|p| pos - lower + turn * p);
    }
    if let Some(log) = animal.carries.filter(|_| cone.is_none()) {
        let half = Vec3::new(LOG_LONG, 0.0, 0.0) / 2.0
            + Vec3::new(0.0, 0.5, 0.5) * if log.is_thin_log() { LOG_THICK.1 } else { LOG_THICK.0 };
        let middle = Vec3::new(0.0, LOG_AT.0, LOG_AT.1);
        let (min, max) = boxes.add((middle - half).into(), (middle + half).into(), Joint::Body);
        // Upright, and then laid on its side.
        let (low, high) = (Vec3::new(min.y, -max.x, min.z), Vec3::new(max.y, -min.x, max.z));
        add_log(out, low / 16.0, high / 16.0, log, light, |p| pos - lower + turn * Vec3::new(-p.y, p.x, p.z));
    }
    if let Some(wing) = look.wings.as_ref().filter(|_| !is_chick) {
        let reach = if animal.kind == Kind::Goose { 0.55 } else { 0.8 };
        let beat = ((animal.airborne + TICK * t) * wing.beats).sin() * reach + 0.15;
        for side in [-1.0, 1.0] {
            let shoulder = Vec3::new(side * (half - 0.4), wing.height, 0.0) / 16.0;
            // Out to the side, or folded.
            let mut add = |(x, x2): (f32, f32), (y, y2): (f32, f32), (z, z2): (f32, f32), layer, angle: f32| {
                let (min, max) = (Vec3::new(x.min(x2), y, z), Vec3::new(x.max(x2), y2, z2));
                let turned = Mat3::from_rotation_z(angle);
                // Folded ones are where the body's boxes are, and those that are spread aren't.
                let (joint, from) = if flying { (Joint::Wing, Vec3::ZERO) } else { (Joint::Body, shoulder * 16.0) };
                let (min, max) = boxes.add((min + from).into(), (max + from).into(), joint);
                add_box(out, (min - from) / 16.0, (max - from) / 16.0, layer, light, &|p| {
                    pos - lower + turn * shoulder + level * (turned * p)
                });
            };
            let (from, to) = wing.along;
            if flying {
                let (inner, thick) = (wing.span * 0.65, (0.0, wing.thick));
                add((0.0, side * inner), thick, (from, to), wing.layer, side * beat);
                add((side * inner, side * wing.span), thick, (from + 0.6, to + 0.4), wing.tip, side * beat);
            } else {
                let tall = (-wing.height * 0.5, 0.0);
                add((0.0, side * (0.4 + wing.thick)), tall, (from, to), wing.layer, 0.0);
                let low = (tall.0 + 0.5, tall.0 * 0.3);
                add((0.0, side * (0.35 + wing.thick)), low, (to, to + 1.4), wing.tip, 0.0);
            }
        }
    }
    let pace = if on_trunk { animal.velocity } else { animal.velocity.with_y(0.0) }.length();
    let swing = (pace * 0.2).min(0.8);
    // Fish have no legs.
    let legs: &[_] = match animal.kind {
        kind if kind.swims() => &[],
        Kind::Beetle => &SIX_LEGS,
        _ => &LEGS,
    };
    let sprawls = if matches!(animal.kind, Kind::Beetle | Kind::Salamander) { SPRAWLS } else { 0.0 };
    for &(side, end) in legs {
        // Birds have two, which they sit on and tuck in.
        if animal.kind.flies() && (end > 0.0 || sits || flying || floats) {
            continue;
        }
        if lying {
            // Folded, along its side.
            let (x, z) = (side * (half - thick * 0.2), end * along - 0.25 * length);
            let min = [x - thick / 2.0, 0.0, z - 0.3 * length];
            let max = [x + thick / 2.0, thick, z + 0.3 * length];
            // It's on the ground, and not lower like the rest.
            let (min, max) = boxes.add(
                (Vec3::from(min) + lower * 16.0).into(),
                (Vec3::from(max) + lower * 16.0).into(),
                Joint::Body,
            );
            add_box(out, min / 16.0, max / 16.0, fur, light, &|p| pos - lower + turn * p);
            continue;
        }
        // The one in the middle of a side goes with the other two across from it.
        let is_first = if animal.kind == Kind::Beetle { (side < 0.0) == (end != 0.0) } else { side == end };
        let angle = (animal.walked * 3.5 + if is_first { 0.0 } else { PI }).sin() * swing;
        let kicks = kicks(animal, (side, end), t);
        let angle = if kicks == 0.0 { angle } else { kicks };
        let hip = Vec3::new(side * aside, length, end * along) / 16.0;
        let swung = Mat3::from_rotation_y(-side * angle * f32::from(u8::from(sprawls > 0.0)))
            * Mat3::from_rotation_z(side * sprawls)
            * Mat3::from_rotation_x(if sprawls > 0.0 { 0.0 } else { angle });
        // One that rears stands on its hind legs, and has its paws on what it eats from.
        let (stands, swung, length) = match &rears {
            Some(rears) if end > 0.0 => (level, swung, length + rears.hips * 16.0),
            Some(rears) => (turn, Mat3::from_rotation_x(rears.paws + rears.paws * chews * side * PAWS), length),
            None => (turn, swung, length),
        };
        let length = length / sprawls.cos();
        let half = Vec3::new(thick / 2.0, 0.0, thick / 2.0);
        let (min, max) = (hip * 16.0 - half - Vec3::Y * length, hip * 16.0 + half + Vec3::Y * 0.5);
        let (min, max) = boxes.add(min.into(), max.into(), Joint::Body);
        add_box(out, min / 16.0 - hip, max / 16.0 - hip, fur, light, &|p| pos + turn * hip + stands * (swung * p));
    }
    // The dead cool down.
    let warmth = (1.0 - dead_for / COOLS).max(0.0);
    let left = (if animal.is_dead() { animal.gone_in() / SHRINKS } else { 1.0 }).clamp(0.0, 1.0);
    let red = (redness(animal).clamp(0.0, 1.0) * 255.0) as u8;
    for vertex in &mut out[start..] {
        vertex.pos = pos.lerp(vertex.pos.into(), size).to_array();
        // Fish are as cold as the water.
        if !animal.kind.swims() {
            vertex.set_heat((f32::from(thermal::BODY) * warmth) as u8);
        }
        vertex.level[2] = red;
        if left < 1.0 {
            vertex.pos = ground.lerp(vertex.pos.into(), left).to_array();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use taiga_sim::Block;

    #[test]
    fn a_squirrel_is_lit_beside_the_trunk_however_it_turns_around_a_corner() {
        // Its middle is just past the corner of a trunk in the cell at 0, 0.
        let mut squirrel = Animal::at(Kind::Squirrel, Vec3::ZERO);
        let half = squirrel.size().1 / 2.0;
        let pos = Vec3::new(1.05, 3.4 - half, 0.95);
        for turned in 0..=8 {
            let angle = turned as f32 / 8.0 * FRAC_PI_2;
            squirrel.crawl.up = Vec3::new(angle.cos(), 0.0, angle.sin());
            assert_eq!(lit_at(&squirrel, pos).unwrap().floor(), Vec3::new(1.0, 3.0, 0.0));
        }
        squirrel.crawl.up = Vec3::Y;
        assert_eq!(lit_at(&squirrel, pos), None);
    }

    #[test]
    fn a_bears_mouth_gets_to_a_nest() {
        for up in 0..=3 {
            let nest = Vec3::new(0.0, up as f32 + 0.5, -1.1);
            let rears = Rears::to(nest, 1.0);
            let hips = Vec3::new(0.0, 0.5 + rears.hips, HIPS_BACK - rears.ahead);
            let to_mouth = Vec3::new(0.0, TO_MOUTH.1 - rears.head_down / 16.0, -TO_MOUTH.0);
            let mouth = hips + Mat3::from_rotation_x(rears.pitch) * to_mouth;
            assert!(mouth.distance(nest) < 0.85, "{up} up: {mouth}, {rears:?}");
        }
    }

    #[test]
    fn what_is_too_small_to_be_seen_is_left_out() {
        let pixel = 0.1;
        assert!(!is_too_small(Vec3::splat(0.2), pixel));
        assert!(!is_too_small(Vec3::new(0.01, 0.2, 1.0), pixel), "a wing is seen from above");
        assert!(!is_too_small(Vec3::new(0.05, 0.7, 0.05), pixel), "a leg is long");
        assert!(is_too_small(Vec3::new(0.02, 0.7, 0.02), pixel));
        assert!(is_too_small(Vec3::splat(0.09), pixel));

        let sim = Sim::new(1, 1);
        let hare = Animal::at(Kind::Hare, Vec3::Y * 100.0);
        let [near, far] = [0.0, 0.3].map(|pixel| {
            let mut out = Vec::new();
            paint_one(&mut out, &sim, &Lights::default(), &hare, pixel, 1.0);
            out.len()
        });
        assert!(0 < far && far < near, "{far} of {near}");
    }

    #[test]
    fn all_of_an_animal_is_within_its_reach() {
        let sim = Sim::new(1, 1);
        for kind in Kind::ALL {
            for (airborne, age, dead) in
                [(0.0, 0.0, false), (0.0, 1000.0, false), (1.0, 1000.0, false), (0.0, 1000.0, true)]
            {
                let mut animal = Animal::at(kind, Vec3::Y * 100.0);
                (animal.airborne, animal.life.age) = (airborne, age);
                if dead {
                    (animal.health, animal.dead_for) = (0.0, 1.0);
                }
                let mut out = Vec::new();
                paint_one(&mut out, &sim, &Lights::default(), &animal, 0.0, 1.0);
                let far = |v: &Vertex| (Vec3::from(v.pos) - animal.pos.raw()).abs().max_element();
                let far = out.iter().map(far).fold(0.0, f32::max);
                assert!(far < reach(&animal) - REACHES, "{kind:?}, {age} days old, reaches {far}");
            }
        }
    }

    #[test]
    fn an_animal_can_be_hit_where_it_is_drawn() {
        let mut sim = Sim::new(1, 1);
        // These have boxes of their own.
        let others = [Kind::Bat, Kind::IceDragon, Kind::CaveSpider, Kind::FrostWalker];
        let kinds = Kind::ALL.into_iter().filter(|kind| !others.contains(kind));
        for (kind, airborne, asleep) in
            kinds.flat_map(|kind| [(kind, 0.0, false), (kind, 1.0, false), (kind, 0.0, true)])
        {
            let mut animal = Animal::at(kind, Vec3::Y * 100.0);
            (animal.life.age, animal.yaw, animal.airborne, animal.asleep) = (1000.0, 0.7, airborne, asleep);
            sim.entities.animals = vec![animal].into();
            let (animal, boxes) = (&sim.entities.animals[0], sim.hitboxes(1.0));
            let turn = Mat3::from_rotation_y(-animal.yaw);
            let parts = look(kind).parts;
            // An owl in flight leans, and has its plain box.
            if kind == Kind::Owl && animal.is_flying() {
                continue;
            }
            let mut tops = vec![0.0_f32; boxes.len()];
            for i in (0..parts.len()).filter(|i| is_shown(animal, *i) && !antlers(kind).contains(i)) {
                // Closed eyes aren't seen.
                let Some(place) = placed(animal, i, parts) else { continue };
                let lower = Vec3::Y * lowered(animal, false) * 16.0;
                let (min, max) = fatten(kind, i, place, fatness(animal));
                let (min, max) = (Vec3::from(min) - lower, Vec3::from(max) - lower);
                for (top, b) in tops.iter_mut().zip(&boxes) {
                    if min[2] / 16.0 < b.max.z && max[2] / 16.0 > b.min.z {
                        *top = top.max(max[1] / 16.0);
                    }
                }
                let middle = animal.pos + turn * (min + max) / 32.0;
                let ends = [min[2], max[2]]
                    .map(|z| animal.pos + turn * Vec3::new((min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0, z) / 16.0);
                for p in ends.into_iter().chain([middle]) {
                    let is_in = |b: &taiga_sim::hitboxes::Hitbox| {
                        let p = b.turn.inverse() * (p - b.at);
                        // By about a third of a pixel.
                        p.cmpge(b.min - 0.02).all() && p.cmple(b.max + 0.02).all()
                    };
                    assert!(boxes.iter().any(is_in), "{kind:?}, asleep: {asleep}: part {i}, {min:?} to {max:?}");
                }
            }
            // No more than a pixel of air over one that lies there, or what a goose is higher on the water.
            let air = if kind == Kind::Goose { (1.0 + look(kind).lies + AFLOAT) / 16.0 } else { 1.0 / 16.0 };
            let is_close = |(b, top): (&taiga_sim::hitboxes::Hitbox, &f32)| b.max.y < top + air;
            assert!(!asleep || boxes.iter().zip(&tops).all(is_close), "{kind:?}: {tops:?}, {boxes:?}");
        }
    }

    #[test]
    fn the_top_of_a_tame_one_is_where_it_is_drawn() {
        let sim = Sim::new(1, 1);
        for kind in Kind::ALL.into_iter().filter(|kind| kind.is_tamable()) {
            for (age, asleep) in [0.0, 10.0, 1000.0].into_iter().flat_map(|age| [(age, false), (age, true)]) {
                let mut animal = Animal::at(kind, Vec3::Y * 100.0);
                (animal.life.age, animal.life.tame, animal.asleep) = (age, true, asleep);
                let mut out = Vec::new();
                paint_one(&mut out, &sim, &Lights::default(), &animal, 0.0, 1.0);
                let drawn = out.iter().map(|v| v.pos[1]).fold(f32::MIN, f32::max);
                let top = outline(&sim, &animal, 1.0).0.raw().y;
                assert!((top - drawn).abs() < 0.02, "{kind:?}, {age} days old, asleep: {asleep}: {top}, not {drawn}");
            }
        }
    }

    #[test]
    fn one_that_comes_for_food_does_not_touch_who_holds_it() {
        let sim = Sim::new(1, 1);
        for kind in Kind::ALL.into_iter().filter(|kind| kind.is_tamable()) {
            for age in [0.0, 10.0, 20.0, 40.0, 1000.0] {
                let mut animal = Animal::at(kind, Vec3::Y * 100.0);
                (animal.life.age, animal.life.tame) = (age, true);
                let ahead = outline(&sim, &animal, 1.0).1.into_iter().map(|p| -(p - animal.pos).z).fold(0.0, f32::max);
                let gap = animal.comes_to() - ahead - taiga_sim::player::WIDTH / 2.0;
                // It slides on by 0.3.
                assert!(gap > 0.5, "{kind:?}, {age} days old, stops {gap} from them");
            }
        }
    }

    #[test]
    fn a_fleece_covers_the_sheep_under_it_however_it_lies_and_however_much_is_shorn() {
        let parts = look(Kind::Sheep).parts;
        for (asleep, shorn) in [false, true].into_iter().flat_map(|a| [0.0, 0.3, 0.7, 0.9].map(|shorn| (a, shorn))) {
            let mut sheep = Animal::at(Kind::Sheep, Vec3::ZERO);
            (sheep.asleep, sheep.life.shorn) = (asleep, shorn);
            for i in FLEECE..parts.len() {
                let [(min, max), (low, high)] = [i - FLEECE, i].map(|i| placed(&sheep, i, parts).unwrap());
                let covers = (0..3).all(|axis| low[axis] <= min[axis] && high[axis] >= max[axis]);
                assert!(covers, "part {i}, asleep: {asleep}, {shorn} shorn: {low:?} to {high:?}");
            }
        }
    }

    #[test]
    fn animals_do_not_flicker() {
        let mut sim = Sim::new(1, 1);
        let mut sled = taiga_sim::Sled::at(Vec3::ZERO, 0.0);
        sled.ropes = vec![Puller::Animal(1)];
        sim.entities.sleds.push(sled);
        let mut found = Vec::new();
        for kind in Kind::ALL {
            let poses = ["standing", "walking", "asleep", "in a nest", "flying", "with a log", "with a thin log"];
            for (pose, age, fed) in poses
                .into_iter()
                .flat_map(|pose| [0.0, 1.0, 10.0, 40.0, 1000.0].map(|age| (pose, age)))
                .flat_map(|(pose, age)| [0.0, 0.2, 0.4, 0.5, 0.6, 0.8, 0.9, 1.0].map(|fed| (pose, age, fed)))
            {
                let mut animal = Animal::at(kind, Vec3::Y * 100.0);
                (animal.food, animal.life.age) = (fed, age);
                animal.life.tame = kind.is_tamable();
                // In harness.
                animal.life.id = u32::from(kind.is_tamable() && !kind.flies() && !animal.is_young());
                animal.life.saddled = kind == Kind::Moose && !animal.is_young();
                match pose {
                    "walking" => (animal.velocity, animal.walked) = (Vec3::NEG_Z * 2.0, 0.3),
                    "asleep" => animal.asleep = true,
                    "flying" if kind == Kind::IceDragon => animal.airborne = 1.0,
                    "in a nest" if kind.flies() => animal.in_nest = true,
                    "flying" if kind.flies() => animal.airborne = 1.0,
                    "with a log" if kind == Kind::Beaver => animal.carries = Some(Block::BirchLog),
                    "with a thin log" if kind == Kind::Beaver => animal.carries = Some(Block::ThinBirchLog),
                    "with a log" if kind == Kind::Squirrel => animal.carries = Some(Block::Cones1),
                    "in a nest" | "flying" | "with a log" | "with a thin log" => continue,
                    _ => {}
                }
                let mut out = Vec::new();
                paint_one(&mut out, &sim, &Lights::default(), &animal, 0.0, 1.0);
                for (at, way, layers) in flicker::find(&out, vec![]) {
                    let at = (at - animal.pos) * 16.0 / animal.life.size(animal.kind);
                    found
                        .push(format!("{kind:?} {pose}, {age} days old, {fed} fed: at {at}, facing {way}, {layers:?}"));
                }
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
