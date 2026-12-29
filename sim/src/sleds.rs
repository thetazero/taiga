//! Sleds, for moving crates with what's in them. They glide on snow and ice, and hardly move on bare ground. A player
//! pulls one by a rope, or ties that to a tame animal, and then takes another rope for the next one. Someone who sits on
//! a seat at its front drives them: see `teams`.
//!
//! Carts are the same, but on wheels. They roll on `rails`, the most easily of all, and go on by themselves once they're
//! pushed. Anywhere else, they hardly move. A player can sit in one that has no crates on it, and push off from there.
//! Rails break under those that are too heavy for them, with who's in them.
//!
//! `trains` are of engine cars and train cars, which are twice as long and couple. How all of them roll is in there.

use crate::boats::IN_WATER;
use crate::body::{Body, GAP, InSnow, columns_between, risen};
use crate::chests::{Chest, OpenChest};
use crate::food::{Batch, Holder, Stored};
use crate::heading::{self, angle};
use crate::item::Item;
use crate::load;
use crate::paths::center;
use crate::player::GRAVITY;
use crate::players::PlayerId;
use crate::rails::{Rolled, holds, pulls_down};
use crate::shape::Part;
use crate::stress::Load;
use crate::teams::PLAYER_PULLS;
use crate::trains::{Link, Motor};
use crate::wood::Wood;
use crate::{Block, Player, Point, Sim, Sound, Stat, TICK, Target, World, eases};
use glam::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// How many crates or chests fit on the one that the most fit on: see `SledKind::holds`.
pub const CRATES: usize = 8;
/// How big a crate is on it, or in a boat.
pub const CRATE_SIZE: f32 = 0.62;
/// The same on a cart, which fits between walls that are a block apart.
pub const CART_CRATE_SIZE: f32 = 0.44;
/// And in a train car, which is wider than its rails.
pub const CAR_CRATE_SIZE: f32 = 0.82;
/// The frame, around where it stands. Its front is along -z.
pub const FRAME: (Vec3, Vec3) = (Vec3::new(-0.66, 0.0, -1.0), Vec3::new(0.66, 0.3, 0.72));
pub const BIG_FRAME: (Vec3, Vec3) = (Vec3::new(-0.66, 0.0, -1.64), Vec3::new(0.66, 0.3, 1.36));
pub const CART_FRAME: (Vec3, Vec3) = (Vec3::new(-0.48, 0.0, -0.52), Vec3::new(0.48, 0.36, 0.52));
/// Up to the floor of a train car, and the same of an engine car.
pub const CAR_FRAME: (Vec3, Vec3) = (Vec3::new(-0.95, 0.0, -1.75), Vec3::new(0.95, 0.62, 1.75));
/// How high the sides of a train car are.
pub const SIDES: f32 = 1.18;
/// Where the engine in an engine car is.
pub const MOTOR: (Vec3, Vec3) = (Vec3::new(-0.575, 0.62, -1.7), Vec3::new(0.575, 1.77, 0.6));
/// Where the link at an end of a car is clicked, from its middle: how far out that starts and ends, and how high.
const LINK: (f32, f32, f32) = (1.7, 2.3, 0.9);
/// How far it is from the middle of one on rails to where it touches the next: of a cart, and of a car with its couplings.
const HALF_CART: f32 = 0.53;
const HALF_CAR: f32 = 2.0;
/// How fast a cart gets by itself, in blocks per second.
const FASTEST_ROLL: f32 = 12.0;
/// How straight along the rails a cart has to be pushed to move: the cosine of the angle between them.
pub(crate) const ALONG: f32 = 0.3;
/// How quickly a cart turns along with the rails, per second.
const TURNS: f32 = 25.0;
/// How far the wheels of a cart are from its middle, along it.
pub const AXLE: f32 = 0.28;
/// The same of a car's: close enough that those of the next are never on the same rails.
pub const CAR_AXLE: f32 = 1.0;
/// How wide and high it is to what it bumps into: it gets through doors.
const WIDTH: f32 = 0.9;
const HEIGHT: f32 = 0.9;
/// The width of a car that isn't on rails.
const CAR_WIDTH: f32 = 1.9;
/// The same with someone in it, and how wide and high their head is, which has to fit under what's over rails.
const RIDDEN_HEIGHT: f32 = 1.4;
const HEAD: f32 = 0.5;
/// Where someone in a cart is, as if they stood there.
const SEAT: Vec3 = Vec3::new(0.0, 0.05, 0.34);
/// How high the seat on a sled is over its deck, and how far from its middle it reaches, across and along.
pub const BENCH_ON_SLED: Vec3 = Vec3::new(0.62, 0.28, 0.2);
/// How far over the top of that who sits there is.
const OVER_BENCH: f32 = -0.31;
/// How far up or down the front of a sled may point, in radians, and how quickly it turns to the slope that it's on, per
/// second.
const STEEPEST: f32 = 0.7;
const TILTS: f32 = 10.0;
/// The same behind an engine, on a bench that's high enough to look over it, and how high that is over the floor.
const DRIVER_SEAT: Vec3 = Vec3::new(0.0, 0.31 + BENCH, 1.3);
pub const BENCH: f32 = 0.7;
/// And in an empty train car.
const CAR_SEAT: Vec3 = Vec3::new(0.0, 0.31, 0.34);
/// How fast they get a light cart by themselves, in blocks per second, and how much faster in a second.
const RIDES: f32 = 6.0;
pub(crate) const STARTS: f32 = 3.0;
/// How much what they look aside counts at a junction, next to which way they go.
pub(crate) const STEERS: f32 = 2.0;
/// How far behind the player it is when it's pulled, from middle to middle, and how much farther the rope is lost.
const ROPE: f32 = 2.3;
const LOST: f32 = 2.7;
/// Animals pull in pairs, each pair with ropes that are this much longer than those of the one behind it.
const ROW: f32 = 2.4;
/// How close the player gets to it before it's pushed.
const PUSHED: f32 = 0.8;
const CAR_PUSHED: f32 = 1.25;
/// The most it moves in a tick, in blocks.
const FASTEST: f32 = 0.25;
/// The same behind someone who pulls it, who may be on skis.
const FASTEST_PULLED: f32 = 0.6;
/// How much of a rope that's longer than it should be is taken in in a tick, in blocks.
const TAKES_IN: f32 = 0.05;
/// What it's pulled up: what the player can jump onto.
const CLIMBS: f32 = 1.3;
/// How much of its weight is felt when it's moved: on packed snow or ice, on loose snow, and on anything else.
const ON_PACKED: f32 = 0.1;
const ON_LOOSE: f32 = 0.2;
const ON_GROUND: f32 = 1.2;
/// How far it can be from a crate that's loaded onto it.
const LOADS_FROM: f32 = 4.0;
/// Seconds to unload a crate, or to take the sled.
const UNLOADING: f32 = 0.5;
/// How deep it's in the water when it floats, in blocks, and how fast it comes up, in blocks per second.
const UNDER: f32 = 0.06;
const FLOATS: f32 = 1.5;
/// How fast it sinks, in blocks per second.
const SINKS: f32 = 0.8;
/// How many times its weight in water wood pushes aside.
const BUOYANCY: f32 = 2.0;

/// Who one of a sled's ropes is tied to, or held by.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Puller {
    Player(PlayerId),
    /// The `id` of its `Life`.
    Animal(u32),
}

/// What it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum SledKind {
    /// On runners.
    #[default]
    Sled,
    /// The same, but longer.
    BigSled,
    Cart,
    /// Pulls a train, with a steam engine in it.
    EngineCar,
    TrainCar,
}

impl SledKind {
    pub const ALL: [SledKind; 5] =
        [SledKind::Sled, SledKind::BigSled, SledKind::Cart, SledKind::EngineCar, SledKind::TrainCar];

    /// What it's carried as.
    pub fn item(self) -> Item {
        match self {
            SledKind::Sled => Item::Sled,
            SledKind::BigSled => Item::BigSled,
            SledKind::Cart => Item::Cart,
            SledKind::EngineCar => Item::EngineCar,
            SledKind::TrainCar => Item::TrainCar,
        }
    }

    pub fn of(item: Item) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.item() == item)
    }

    pub fn has_wheels(self) -> bool {
        !matches!(self, SledKind::Sled | SledKind::BigSled)
    }

    pub fn is_engine(self) -> bool {
        self == SledKind::EngineCar
    }

    /// Whether it's part of trains.
    pub fn couples(self) -> bool {
        matches!(self, SledKind::EngineCar | SledKind::TrainCar)
    }

    /// Whether who's in it can push it along. Cars are too big for that.
    pub(crate) fn is_pushed_by_rider(self) -> bool {
        self == SledKind::Cart
    }

    /// How many crates or chests fit on it.
    pub fn holds(self) -> usize {
        match self {
            SledKind::Sled | SledKind::Cart => 4,
            SledKind::EngineCar => 0,
            SledKind::BigSled | SledKind::TrainCar => CRATES,
        }
    }
}

/// A crate on a sled, or a chest.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Loaded {
    pub stored: Option<Stored>,
    /// If it's a chest. Then nothing is `stored`.
    pub chest: Option<Box<Chest>>,
    /// What it's made of.
    pub wood: Wood,
}

impl Loaded {
    pub(crate) fn weight(&self) -> f32 {
        let holds = self.stored.as_ref().map_or(0.0, Stored::weight);
        Item::Block(self.block()).weight() + holds + self.chest.as_ref().map_or(0.0, |chest| chest.items.weight())
    }

    /// What it is when it's put down.
    pub fn block(&self) -> Block {
        if self.chest.is_some() { Block::Chest } else { Block::Crate }.of_wood(self.wood)
    }

    /// What's put on a sled as it is in hand, if it's for that.
    pub(crate) fn of(block: Block) -> Option<Self> {
        let chest = match block.in_spruce() {
            Block::Crate => None,
            Block::Chest => Some(Box::default()),
            _ => return None,
        };
        Some(Self { stored: None, chest, wood: block.wood()? })
    }

    fn is_empty(&self) -> bool {
        self.stored.is_none() && self.chest.as_ref().is_none_or(|chest| chest.is_empty())
    }

    /// Some food that's in it.
    pub(crate) fn food(&self) -> Option<Item> {
        let stored = self.stored.as_ref().map(|s| s.item).filter(|item| item.keeps().is_some());
        stored.or_else(|| self.chest.as_ref()?.food())
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Sled {
    /// The middle of its bottom.
    pub pos: Point,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Point,
    /// Which way its front is, like the player's.
    pub yaw: f32,
    pub previous_yaw: f32,
    /// How far up its front points, in radians.
    pub pitch: f32,
    pub previous_pitch: f32,
    pub kind: SledKind,
    /// What its front and its back are coupled to, if it's part of trains.
    pub links: [Link; 2],
    /// The steam engine in it, if it's an engine car and has one.
    pub motor: Option<Motor>,
    /// How fast it rolls along rails by itself, as if they were level.
    pub(crate) rolling: Vec3,
    /// Who has its ropes, one each.
    pub ropes: Vec<Puller>,
    /// Whether there's a seat on it, in place of the first two crates.
    pub seat: bool,
    /// Who sits in it, if it has wheels or a seat, and how much they weigh with what they carry.
    pub rider: Option<PlayerId>,
    pub(crate) bears: f32,
    pub crates: [Option<Loaded>; CRATES],
    pub(crate) falling: f32,
    pub(crate) on_ground: bool,
    /// How far it still has to rise after a step up, to the eye.
    pub(crate) rise: f32,
    /// How far over that the snow holds it, which feet would sink into.
    pub(crate) lift: f32,
    /// How far from there it is to the side, with both its axles on a bend.
    pub(crate) aside: Vec3,
}

/// What of a sled is pointed at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SledPart {
    Frame,
    Crate(usize),
    Seat,
    Motor,
    /// What couples it at its front or its back.
    Link(usize),
}

impl Sled {
    pub fn at(pos: impl Into<Point>, yaw: f32) -> Self {
        let pos = pos.into();
        Self {
            pos,
            previous_pos: pos,
            yaw,
            previous_yaw: yaw,
            pitch: 0.0,
            previous_pitch: 0.0,
            kind: SledKind::Sled,
            links: Default::default(),
            motor: None,
            rolling: Vec3::ZERO,
            ropes: Vec::new(),
            seat: false,
            rider: None,
            bears: 0.0,
            crates: Default::default(),
            falling: 0.0,
            on_ground: false,
            rise: 0.0,
            lift: 0.0,
            aside: Vec3::ZERO,
        }
    }

    /// Where a point on it is in the world, if the sled were at zero.
    pub fn turn(yaw: f32) -> Quat {
        Quat::from_rotation_y(-yaw)
    }

    pub fn cart_at(pos: Vec3, yaw: f32) -> Self {
        Self { kind: SledKind::Cart, ..Self::at(pos, yaw) }
    }

    pub fn item(&self) -> Item {
        self.kind.item()
    }

    pub fn frame(&self) -> (Vec3, Vec3) {
        match self.kind {
            SledKind::Sled => FRAME,
            SledKind::BigSled => BIG_FRAME,
            SledKind::Cart => CART_FRAME,
            SledKind::EngineCar | SledKind::TrainCar => CAR_FRAME,
        }
    }

    pub fn crate_size(&self) -> f32 {
        match self.kind {
            SledKind::Sled | SledKind::BigSled => CRATE_SIZE,
            SledKind::Cart => CART_CRATE_SIZE,
            SledKind::EngineCar | SledKind::TrainCar => CAR_CRATE_SIZE,
        }
    }

    /// How far its axles are from its middle.
    pub fn axle(&self) -> f32 {
        if self.kind.couples() { CAR_AXLE } else { AXLE }
    }

    /// How far it is from its middle to where it touches the next on rails.
    pub(crate) fn half(&self) -> f32 {
        if self.kind.couples() { HALF_CAR } else { HALF_CART }
    }

    /// How much longer than wide it is to either side.
    pub(crate) fn longer(&self) -> f32 {
        match self.kind {
            SledKind::Sled | SledKind::Cart => 0.0,
            SledKind::BigSled => FRAME.0.z - BIG_FRAME.0.z,
            SledKind::EngineCar | SledKind::TrainCar => CAR_FRAME.1.z - CAR_WIDTH / 2.0,
        }
    }

    /// Its body, and those at its ends if it's longer than that.
    pub(crate) fn bodies(&self) -> impl Iterator<Item = Body> {
        let (body, along) = (self.body(), self.facing() * self.longer());
        let by: &[f32] = if self.longer() > 0.0 { &[-1.0, 0.0, 1.0] } else { &[0.0] };
        by.iter().map(move |by| Body { pos: body.pos + along * *by, ..body })
    }

    /// How long the rope is that someone has, from middle to middle. Those of a pair of animals are as long.
    pub(crate) fn rope(&self, who: Puller) -> f32 {
        let animals = self.ropes.iter().filter(|other| matches!(other, Puller::Animal(_)));
        let before = animals.take_while(|other| **other != who).count();
        let row = if matches!(who, Puller::Animal(_)) { before / 2 } else { 0 };
        ROPE + self.longer() + row as f32 * ROW
    }

    /// The `Life::id`s of the animals that pull it.
    pub fn team(&self) -> impl Iterator<Item = u32> {
        self.ropes.iter().filter_map(|who| if let Puller::Animal(id) = who { Some(*id) } else { None })
    }

    /// Whether someone has one of its ropes.
    pub fn is_pulled_by(&self, who: Puller) -> bool {
        self.ropes.contains(&who)
    }

    pub(crate) fn lose_rope(&mut self, who: Puller) {
        self.ropes.retain(|other| *other != who);
    }

    /// How far it is across the ground to a point from the middle of it, or from the closest place along that.
    fn to(&self, point: Point) -> Vec3 {
        let to = point - self.pos;
        (to - self.facing() * to.dot(self.facing()).clamp(-self.longer(), self.longer())).with_y(0.0)
    }

    /// Whether it's in a cell, also where it's longer than its `body`.
    pub(crate) fn overlaps(&self, cell: IVec3) -> bool {
        self.bodies().any(|body| body.overlaps(cell))
    }

    /// Which way its front is.
    pub(crate) fn facing(&self) -> Vec3 {
        Self::turn(self.yaw) * Vec3::NEG_Z
    }

    /// Where the middle of its bottom is seen.
    pub(crate) fn middle(&self) -> Point {
        self.pos + self.aside + Vec3::Y * self.lift
    }

    /// The middle of the bottom of a crate on it.
    pub fn crate_at(&self, i: usize) -> Vec3 {
        let rows = self.kind.holds().max(2) / 2;
        let (x, z) = ([-0.5, 0.5][i % 2], (i / 2) as f32 - (rows as f32 - 1.0) / 2.0);
        let (apart, back) = (self.crate_size() + 0.02, if self.kind.has_wheels() { 0.0 } else { 0.05 });
        Vec3::new(x * apart, self.frame().1.y, back + z * apart)
    }

    /// The middle of the bottom of the seat on it, across the front, where crates would be otherwise.
    pub fn seat_at(&self) -> Vec3 {
        self.crate_at(0).with_x(0.0)
    }

    /// Where a crate is in the world.
    pub(crate) fn crate_place(&self, i: usize) -> Point {
        self.middle() + self.turned(1.0) * self.crate_at(i)
    }

    /// How it's turned as it's drawn, `t` (0 to 1) of the way from the last tick to this one.
    pub fn turned(&self, t: f32) -> Quat {
        let pitch = self.previous_pitch + (self.pitch - self.previous_pitch) * t;
        Self::turn(self.drawn(t).1) * Quat::from_rotation_x(pitch)
    }

    /// Where it's drawn, and its yaw, `t` (0 to 1) of the way from the last tick to this one.
    pub fn drawn(&self, t: f32) -> (Point, f32) {
        let turned = angle(self.yaw - self.previous_yaw);
        let off = self.aside + Vec3::Y * (self.lift - self.rise);
        (self.previous_pos.lerp(self.pos, t) + off, self.previous_yaw + turned * t)
    }

    pub(crate) fn hold_still(&mut self) {
        (self.previous_pos, self.previous_yaw, self.previous_pitch) = (self.pos, self.yaw, self.pitch);
    }

    pub fn weight(&self) -> f32 {
        let motor = self.motor.map_or(0.0, |_| Item::Block(crate::trains::ENGINE.block()).weight());
        self.item().weight()
            + self.seat_weight()
            + motor
            + self.bears
            + self.crates.iter().flatten().map(Loaded::weight).sum::<f32>()
    }

    fn seat_weight(&self) -> f32 {
        if self.seat { Item::Seat.weight() } else { 0.0 }
    }

    /// Whether it's too heavy to float. It has no sides to keep water out, so only its wood and the crates' bears it.
    fn sinks(&self) -> bool {
        let crates = self.crates.iter().flatten().map(|loaded| Item::Block(loaded.block()).weight()).sum::<f32>();
        let wood = self.item().weight() + self.seat_weight() + crates;
        self.weight() > BUOYANCY * wood
    }

    pub(crate) fn cell(&self) -> IVec3 {
        (self.pos + Vec3::Y * 0.1).floor().as_ivec3()
    }

    pub(crate) fn body(&self) -> Body {
        let height = if self.is_high() { RIDDEN_HEIGHT } else { HEIGHT };
        let width = if self.kind.couples() { CAR_WIDTH } else { WIDTH };
        Body { pos: self.pos, width, height, in_snow: InSnow::Solid, fits_flaps: false }
    }

    /// The same for what's on rails, as it rolls off their end. What's beside those is up to `trains`.
    pub(crate) fn on_wheels(&self) -> Body {
        Body { width: WIDTH, ..self.body() }
    }

    /// Whether someone is in it or it has a cab, which is higher than crates.
    pub(crate) fn is_high(&self) -> bool {
        self.rider.is_some() || self.kind.is_engine()
    }

    /// Where the player in it is.
    fn seat(&self) -> Point {
        let seat = match self.kind {
            SledKind::EngineCar => DRIVER_SEAT,
            SledKind::TrainCar => CAR_SEAT,
            SledKind::Cart => SEAT,
            SledKind::Sled | SledKind::BigSled => self.seat_at() + Vec3::Y * (BENCH_ON_SLED.y + OVER_BENCH),
        };
        self.middle() + self.turned(1.0) * seat
    }

    /// Whether it's in water that's over its floor.
    pub(crate) fn is_wet(&self, world: &World) -> bool {
        world.is_in_water(self.pos + Vec3::Y * CART_FRAME.1.y)
    }

    /// Whether there's room for the head of someone in it, if it's there.
    fn has_headroom(&self, world: &World, pos: Point) -> bool {
        let head = Body {
            pos: pos + Vec3::Y * (RIDDEN_HEIGHT - HEAD),
            width: HEAD,
            height: HEAD,
            in_snow: InSnow::Solid,
            fits_flaps: false,
        };
        head.touched(world).is_empty()
    }

    /// The first crate with food in it.
    pub(crate) fn food(&self) -> Option<usize> {
        self.crates.iter().position(|l| l.as_ref().is_some_and(|l| l.food().is_some()))
    }

    /// The first place for a crate or a chest that's free.
    fn room(&self) -> Option<usize> {
        let first = if self.seat { 2 } else { 0 };
        let free = (first..self.kind.holds()).find(|&i| self.crates[i].is_none());
        free.filter(|_| self.rider.is_none() || self.seat)
    }

    /// Whether a seat fits on it: at the front, unless there are crates.
    fn has_room_for_seat(&self) -> bool {
        !self.kind.has_wheels() && !self.seat && self.crates[..2].iter().all(Option::is_none)
    }

    fn is_empty(&self) -> bool {
        self.rider.is_none() && !self.seat && self.motor.is_none() && self.crates.iter().all(Option::is_none)
    }

    /// How far along a ray it's hit, and where. `links` is which of its ends can be clicked.
    fn hit(&self, from: Point, direction: Vec3, links: [bool; 2]) -> Option<(f32, SledPart)> {
        let back = self.turned(1.0).inverse();
        let (from, direction) = (back * (from - self.middle()), back * direction);
        let nearest = |parts: &[(SledPart, Vec3, Vec3)]| {
            let hits = parts
                .iter()
                .filter_map(|&(part, min, max)| Some((Part { min, max, capped: false }.hit(from, direction)?.0, part)));
            hits.min_by(|a, b| a.0.total_cmp(&b.0))
        };
        let [on_it, frame] = self.boxes(links);
        // What's in a car is behind its sides.
        nearest(&on_it).or_else(|| nearest(&frame))
    }

    /// All that can be hit of it, and where that is before it's turned: what's on it, and the rest.
    pub(crate) fn boxes(&self, links: [bool; 2]) -> [Vec<(SledPart, Vec3, Vec3)>; 2] {
        let size = self.crate_size();
        let half = Vec3::new(size / 2.0, 0.0, size / 2.0);
        let crates = (0..CRATES).filter(|&i| self.crates[i].is_some()).map(|i| {
            let at = self.crate_at(i);
            (SledPart::Crate(i), at - half, at + half + Vec3::Y * size)
        });
        let (at, bench) = (self.seat_at(), BENCH_ON_SLED);
        let seat = self.seat.then(|| (SledPart::Seat, at - bench.with_y(0.0), at + bench));
        let on_it = crates.chain(seat).chain(self.motor.map(|_| (SledPart::Motor, MOTOR.0, MOTOR.1))).collect();
        let (min, max) = self.frame();
        let top = if self.kind == SledKind::TrainCar { SIDES } else { max.y };
        let (near, far, high) = LINK;
        let link = |end: usize| {
            let (from, to) = if end == 0 { (-far, -near) } else { (near, far) };
            (SledPart::Link(end), Vec3::new(min.x, 0.05, from), Vec3::new(max.x, high, to))
        };
        let frame =
            (0..2).filter(|&end| links[end]).map(link).chain([(SledPart::Frame, min, max.with_y(top))]).collect();
        [on_it, frame]
    }

    /// The cell that the surface is in when it floats.
    fn waterline(&self) -> IVec3 {
        (self.pos + Vec3::Y * UNDER).floor().as_ivec3()
    }

    /// The water that it floats in, if it does.
    fn floats_in(&self, world: &World) -> Option<IVec3> {
        let surface = self.waterline();
        (!self.sinks() && world.reaches_water(surface, self.pos.y)).then_some(surface)
    }

    /// How much of its weight is felt here.
    fn friction(&self, world: &World) -> f32 {
        if self.floats_in(world).is_some() {
            return IN_WATER;
        }
        if self.kind.has_wheels() {
            // Its wheels are small, and sink in.
            return world.on_rails(self.pos).map_or(ON_GROUND, |spot| world.rails_resist(spot.cell));
        }
        let (cell, below) = (self.cell(), (self.pos + Vec3::NEG_Y * 0.1).floor().as_ivec3());
        let on = |x: i32, z: i32| {
            let at = |p: IVec3| IVec3::new(x, p.y, z);
            match [at(cell), at(below)].into_iter().find_map(|p| world.layers_at(p)) {
                Some((_, true)) => Some(ON_PACKED),
                Some((_, false)) => Some(ON_LOOSE),
                None if world.at(at(below)).is_some_and(|b| b.is_any_ice() || world.is_iced_with(at(below), b)) => {
                    Some(ON_PACKED)
                }
                None => world.at(at(below)).is_some_and(Block::is_solid).then_some(ON_GROUND),
            }
        };
        // At the edge of a step, its middle hangs in the air.
        let around = || {
            let (lo, hi) = self.body().cells();
            let columns = columns_between(lo, hi);
            columns.filter_map(|(x, z)| on(x, z)).max_by(f32::total_cmp)
        };
        on(cell.x, cell.z).or_else(around).unwrap_or(ON_GROUND)
    }

    /// How far it would sink into loose snow.
    fn snow_over(&self, world: &World) -> f32 {
        let below = (self.pos + Vec3::NEG_Y * 0.1).floor().as_ivec3();
        let top = |p: IVec3| Some(p.y as f32 + f32::from(world.layers_at(p).filter(|s| !s.1)?.0) / 8.0);
        [self.cell(), below].into_iter().find_map(top).map_or(0.0, |top| (top - self.pos.y).clamp(0.0, 0.5))
    }

    /// How it lies on the ground under its front and its back: how far over where it stands, and how far up its front points.
    fn lies(&self, world: &World) -> (f32, f32) {
        if self.kind.has_wheels() {
            return (0.0, 0.0);
        }
        let reach = self.longer() + WIDTH / 2.0;
        let up = |side: f32| {
            let p = (self.pos + self.facing() * side * reach).floor().as_ivec3();
            let top =
                |y: i32| Some(world.standing_height(p.x, y, p.z)).filter(|high| *high > 0.0).map(|h| y as f32 + h);
            // What's higher than a step is a wall, and what's lower a ledge that it sticks out over.
            let top = (p.y - 1..=p.y + 1).rev().find_map(top)?;
            Some(top - self.pos.y).filter(|up| *up <= CLIMBS)
        };
        let [front, back] = [1.0, -1.0].map(|side| up(side).unwrap_or(0.0));
        let pitch = (front - back).atan2(2.0 * reach).clamp(-STEEPEST, STEEPEST);
        (((front + back) / 2.0).clamp(0.0, 0.5), pitch)
    }

    /// Get out of snow that fell where it is, or anything else.
    fn rise_out(&mut self, world: &World) {
        if self.body().touched(world).is_empty() {
            return;
        }
        let body = self.body();
        let touched = |y| Body { pos: body.pos.with_y(y), ..body }.touched(world);
        self.pos.y = risen(world, body.pos.y, touched).unwrap_or(body.pos.y);
    }

    /// What it does by itself where it isn't on rails.
    fn tick(&mut self, world: &World) {
        if self.kind.has_wheels() && world.on_rails(self.pos).is_some() {
            return;
        }
        self.rolling = Vec3::ZERO;
        self.aside = Vec3::ZERO;
        self.rise_out(world);
        let floats = self.floats_in(world);
        let (up, pitch) = if self.on_ground && floats.is_none() { self.lies(world) } else { (0.0, 0.0) };
        self.pitch += (pitch - self.pitch) * eases(TILTS);
        self.lift += (self.snow_over(world).max(up) - self.lift) * eases(14.0);
        if let Some(surface) = floats {
            let up = (surface.y as f32 + world.fill(surface) - UNDER - self.pos.y) * 4.0;
            let deep = world.has_water(surface + IVec3::Y);
            self.falling = if deep { -FLOATS } else { -up.clamp(-FLOATS, FLOATS) };
        } else if world.reaches_water(self.waterline(), self.pos.y) {
            self.falling = SINKS;
        } else {
            self.falling = (self.falling + GRAVITY * TICK).min(50.0);
        }
        let wanted = -self.falling * TICK;
        let moved = self.body().free_distance(world, 1, wanted);
        self.pos.y += moved;
        self.on_ground = floats.is_some() || moved != wanted;
        if moved != wanted {
            self.falling = 0.0;
        }
    }

    /// The same as `World::roll`, but it stops before the head of who's in it hits anything, and a car before any of it does.
    pub(crate) fn rolled(&self, world: &World, way: Vec3, far: f32) -> Option<Rolled> {
        let rolled = world.roll(self.on_wheels(), way, far)?;
        let hits = if self.kind.couples() {
            far > 0.0 && (self.is_stopped(world, rolled.pos, rolled.way) || self.runs_into(world, rolled.pos))
        } else {
            self.is_high() && !self.has_headroom(world, rolled.pos) && self.has_headroom(world, self.pos)
        };
        Some(if hits { Rolled { pos: self.pos, goes_on: false, ..rolled } } else { rolled })
    }

    /// How fast who's in it gets it to go that way by themselves, if it weighs this much with all that moves with it.
    pub(crate) fn ridden_at_most(&self, world: &World, weight: f32, way: Vec3) -> f32 {
        RIDES * load::speed(self.felt(world, weight, way))
    }

    /// Where its front and its back wheels are on the rails.
    pub(crate) fn wheels(&self, world: &World) -> [Point; 2] {
        [1.0, -1.0].map(|side| self.along(world, self.pos, side * self.axle()).map_or(self.pos, |rolled| rolled.pos))
    }

    /// A place on the rails that's so far towards its front, if it's somewhere.
    pub(crate) fn along(&self, world: &World, pos: Point, by: f32) -> Option<Rolled> {
        // Where rails part, it's on those that it came over.
        let facing = self.facing() * by.signum();
        let way = world.on_rails(pos)?.along(facing).0;
        let way = way + (facing - way * facing.dot(way)) * STEERS;
        world.roll(Body { pos, ..self.on_wheels() }, way, by.abs())
    }

    /// Stand with both pairs of wheels on the rails.
    fn settle(&mut self, world: &World) {
        // Either way, its front stays its front.
        let [front, back] = self.wheels(world);
        let along = front - back;
        let turn = eases(TURNS);
        self.yaw = (self.yaw + angle(heading::yaw(along) - self.yaw) * turn).rem_euclid(std::f32::consts::TAU);
        self.pitch += (along.y.atan2(along.with_y(0.0).length()) - self.pitch) * turn;
        let off = (front - self.pos + (back - self.pos)) / 2.0;
        self.lift = off.y;
        // Carts are too short for it to matter.
        self.aside = if self.kind.couples() { off.with_y(0.0) } else { Vec3::ZERO };
    }

    /// Be moved along the rails that it's on by someone who goes that fast. Returns whether it's on any.
    fn be_rolled(&mut self, world: &World, by: Vec3, velocity: Vec3) -> bool {
        let Some(spot) = world.on_rails_towards(self.pos, by).filter(|_| self.kind.has_wheels()) else { return false };
        let is_along = spot.track.legs.len() > 2 || spot.along(by).0.dot(by) > ALONG * by.length();
        if let Some(rolled) = self.rolled(world, by, by.length()).filter(|_| is_along && by != Vec3::ZERO) {
            self.pos = rolled.pos;
            // It doesn't bounce off them, and goes on as fast as they do.
            let speed = self.rolling.dot(rolled.way).max(velocity.dot(rolled.way)).max(0.0);
            self.rolling = if rolled.goes_on { rolled.way * speed.min(FASTEST_ROLL) } else { Vec3::ZERO };
        }
        true
    }

    /// How much is felt of a weight that's moved with it that way: more up a slope.
    fn felt(&self, world: &World, weight: f32, way: Vec3) -> f32 {
        let spot = world.on_rails_towards(self.pos, way).filter(|_| self.kind.has_wheels());
        let slope = spot.map_or(0.0, |spot| spot.along(way).1);
        weight * (self.friction(world) + pulls_down(slope).max(0.0))
    }

    /// Let a player pull or push it, and the carts that it pushes, which weigh this much with it. Returns how much weight
    /// they feel.
    fn be_moved(&mut self, world: &World, who: PlayerId, player: &Player, weight: f32) -> f32 {
        if world.at(self.cell()).is_none() {
            return 0.0;
        }
        let who = Puller::Player(who);
        if let Some(felt) = self.be_pulled(world, who, player.pos, player.pos - player.previous_pos, weight) {
            return felt;
        }
        // Who sits in something only passes by.
        if player.seated {
            return 0.0;
        }
        let (across, pushed) = (self.to(player.pos), if self.kind.couples() { CAR_PUSHED } else { PUSHED });
        let (far, way) = (across.length(), across.normalize_or_zero());
        if far < pushed && (player.pos.y - self.pos.y).abs() < HEIGHT {
            let by = -way * (pushed - far).min(FASTEST);
            // There's hardly room to walk beside a train without touching it.
            if self.kind.couples() && world.on_rails(self.pos).is_some_and(|spot| spot.along(way).0.dot(way) < ALONG) {
                return 0.0;
            }
            if !self.be_rolled(world, by, (player.pos - player.previous_pos) / TICK) {
                self.go_and_turn(world, by, 0.0, false);
            }
            return self.felt(world, weight, by);
        }
        0.0
    }

    /// Go after who's at a point, if they have its rope, unless they've got too far. Returns how much weight they feel.
    fn be_pulled(&mut self, world: &World, who: Puller, at: Point, moved: Vec3, weight: f32) -> Option<f32> {
        if !self.is_pulled_by(who) {
            return None;
        }
        let (to, rope) = (at - self.pos, self.rope(who));
        // It may just have moved up a row.
        let row = if matches!(who, Puller::Animal(_)) { ROW } else { 0.0 };
        if to.length() > rope + row + LOST {
            self.lose_rope(who);
            return None;
        }
        let across = to.with_y(0.0);
        let (far, way) = (across.length(), across.normalize_or_zero());
        if far > rope {
            // An animal that moves up in its team gets a shorter rope, which is taken in slowly.
            let fastest = match who {
                Puller::Player(_) => FASTEST_PULLED,
                Puller::Animal(_) => (moved.length() + TAKES_IN).min(FASTEST_PULLED),
            };
            let by = way * (far - rope).min(fastest);
            if !self.be_rolled(world, by, moved / TICK) {
                let turn = angle(heading::yaw(way) - self.yaw) * eases(6.0);
                self.go_and_turn(world, by, turn, moved != Vec3::ZERO);
            }
        }
        Some(self.felt(world, weight, way))
    }

    /// Move across the ground, and turn. One with a driver does only as much of that as keeps their head out of everything.
    fn go_and_turn(&mut self, world: &World, by: Vec3, turn: f32, around: bool) {
        let before = (self.pos, self.yaw, self.rise);
        let is_clear = |sled: &Self| sled.rider.is_none() || sled.kind.has_wheels() || sled.has_room_for_driver(world);
        // Or it'd never get out again.
        let was_clear = is_clear(self);
        for (goes, turns) in [(true, true), (true, false), (false, true), (false, false)] {
            (self.pos, self.yaw, self.rise) = before;
            if goes {
                self.go(world, by, around);
            }
            if turns {
                self.yaw = (self.yaw + turn).rem_euclid(std::f32::consts::TAU);
            }
            if !was_clear || is_clear(self) {
                break;
            }
        }
    }

    /// Whether there's room for the head of who sits on its seat, which is ahead of its middle.
    fn has_room_for_driver(&self, world: &World) -> bool {
        self.has_headroom(world, self.seat() + Vec3::NEG_Y * SEAT.y)
    }

    /// Move across the ground. `around` is whether to get around what's in the way.
    fn go(&mut self, world: &World, by: Vec3, around: bool) {
        let turns: &[f32] = if around { &[0.0, 0.8, -0.8, 1.4, -1.4] } else { &[0.0] };
        let slid = |turn: f32| self.slid(world, Quat::from_rotation_y(turn) * by);
        let is_far = |p: &Point| (*p - self.pos).with_y(0.0).length() > 0.5 * by.length();
        let to = turns.iter().map(|&turn| slid(turn)).find(is_far).unwrap_or_else(|| slid(0.0));
        self.rise += (to.y - self.pos.y).max(0.0);
        self.pos = to;
    }

    /// Where it gets to.
    fn slid(&self, world: &World, by: Vec3) -> Point {
        let mut body = self.body();
        for axis in [0, 2] {
            let moved = body.free_distance(world, axis, by[axis]);
            if moved != by[axis] && self.on_ground {
                let mut raised = body;
                raised.pos.y += body.free_distance(world, 1, CLIMBS);
                let further = raised.free_distance(world, axis, by[axis]);
                if further.abs() > moved.abs() {
                    raised.pos.go(axis, further);
                    raised.pos.y += raised.free_distance(world, 1, body.pos.y - raised.pos.y);
                    body = raised;
                    continue;
                }
            }
            body.pos.go(axis, moved);
        }
        body.pos
    }
}

/// How fast something goes after another tick on rails that make it this much slower by how steep they are, and resist that
/// much of its weight.
pub(crate) fn rolls_on(speed: f32, slows: f32, resists: f32) -> f32 {
    let speed = speed - slows;
    let slowed = (speed.abs() - GRAVITY * TICK * resists).clamp(0.0, FASTEST_ROLL);
    slowed * speed.signum()
}

/// How much slower a slope that goes up this far in a block makes what rolls up it, in a tick.
pub(crate) fn slows(slope: f32) -> f32 {
    // What pulls it down is level for as much as it goes sideways.
    GRAVITY * TICK * slope / (1.0 + slope * slope)
}

/// How fast a cart has to go before `rolls_on`, if who's in it pushes it, and gets it to go `most` that way.
pub(crate) fn pushed_off(speed: f32, most: f32, slows: f32, resists: f32) -> f32 {
    // They hold it on a slope.
    let held = slows.max(0.0) + GRAVITY * TICK * resists;
    speed.max((speed + STARTS * TICK).min(most) + held)
}

impl Sim {
    /// Which carts are on rails.
    pub(crate) fn rolling_carts(&self) -> Vec<usize> {
        let rolls = |&i: &usize| self.sleds[i].kind.has_wheels() && self.world.on_rails(self.sleds[i].pos).is_some();
        (0..self.sleds.len()).filter(rolls).collect()
    }

    /// Carts press down the snow on the rails that they get to.
    fn clear_rails(&mut self) {
        for i in self.rolling_carts() {
            let sled = &self.sleds[i];
            let [was, is] = [sled.previous_pos, sled.pos].map(|p| self.world.on_rails(p).map(|spot| spot.cell));
            if sled.kind.couples() {
                self.world.plow(&self.sleds[i]);
            }
            if let Some(cell) = is.filter(|&cell| was != is && self.world.buried(cell) > 0)
                && !self.world.at(cell + IVec3::Y).is_some_and(Block::is_snow)
            {
                self.world.press_snow(cell);
            }
        }
    }

    /// Rails break under more than they hold.
    pub(crate) fn strain_rails(&mut self, loads: &[Load]) {
        for &(cell, load) in loads.iter().flat_map(|load| &load.rails) {
            // Something else may have broken them just now.
            let rails = self.world.at(cell).filter(|b| b.rails().is_some() && load > holds(b.rail_metal()));
            let Some(rails) = rails else { continue };
            self.block_noise(Sound::Break, rails, cell);
            self.break_block(cell, rails);
        }
    }

    pub(crate) fn tick_sleds(&mut self) {
        self.each(|sim| sim.player.turned = 0.0);
        let wanted = self.seat_riders();
        self.tend_links();
        let trains = self.trains();
        let weights = self.weights(&trains);
        let falling: Vec<_> = self.sleds.iter().map(|sled| sled.falling).collect();
        for sled in &mut self.sleds {
            sled.hold_still();
            if self.world.at(sled.cell()).is_some() {
                sled.rise *= (-14.0 * TICK).exp();
                sled.tick(&self.world);
            }
        }
        self.roll_trains(&trains, &wanted, &weights);
        let mut landed = Vec::new();
        for (sled, falling) in self.sleds.iter().zip(falling) {
            let fell = if sled.falling == 0.0 { falling.max(0.0).powi(2) / (2.0 * GRAVITY) } else { 0.0 };
            landed.extend(sled.rider.map(|id| (id, fell)));
        }
        for (id, fell) in landed {
            self.as_player(id, |sim| sim.player.fell = fell);
        }
        let strengths: Vec<_> = self.sleds.iter().map(|sled| self.team_strength(sled)).collect();
        self.each_up(|sim| {
            let mut pull = 0.0;
            for i in 0..sim.sleds.len() {
                let from = sim.sleds[i].pos;
                let hauls = sim.sleds[i].is_pulled_by(Puller::Player(sim.id));
                let share = if hauls { PLAYER_PULLS / strengths[i] } else { 1.0 };
                pull += share * sim.sleds[i].be_moved(&sim.world, sim.id, &sim.player, weights[i]);
                sim.take_along(&trains, i, from);
            }
            sim.player.pull = pull;
        });
        self.animals.all.iter_mut().for_each(|animal| (animal.pull, animal.team) = (None, None));
        for (i, weight) in weights.iter().enumerate() {
            let sled = &mut self.sleds[i];
            let from = sled.pos;
            // Where it isn't loaded yet, it waits, as animals do.
            if sled.ropes.is_empty() || self.world.at(sled.cell()).is_none() {
                continue;
            }
            let first = sled.team().next();
            for who in sled.ropes.clone() {
                let Puller::Animal(id) = who else { continue };
                // A wild one gets rid of it.
                let puller = self.animals.all.iter_mut().find(|a| a.life.id == id && a.life.tame && !a.is_dead());
                let Some(a) = puller else {
                    sled.lose_rope(who);
                    continue;
                };
                let felt = sled.be_pulled(&self.world, who, a.pos, a.pos - a.previous_pos, *weight);
                a.pull = felt.map(|felt| felt * a.strength() / strengths[i]);
                a.team = first.filter(|_| felt.is_some());
            }
            self.take_along(&trains, i, from);
        }
        self.bump_trains(&trains);
        for i in self.rolling_carts() {
            self.sleds[i].settle(&self.world);
        }
        self.clear_rails();
        self.tick_motors();
        // Whoever drives a team steers by where they look, so that isn't turned with it.
        let turned = |s: &Sled| Some((s.rider.filter(|_| s.kind.has_wheels())?, angle(s.yaw - s.previous_yaw)));
        for (id, turned) in self.sleds.iter().filter_map(turned).collect::<Vec<_>>() {
            self.as_player(id, |sim| sim.player.turn_along(turned));
        }
    }

    /// See who's still in carts, and how heavy they are. Returns which way the one in each sled wants to go.
    fn seat_riders(&mut self) -> Vec<Vec3> {
        let riders: Vec<_> = self
            .sleds
            .iter()
            .map(|sled| {
                let who = self.someone(sled.rider?)?;
                let wanted = if who.is_up { who.player.heads(who.input.walk) } else { Vec3::ZERO };
                Some((who.id, who.inventory.weight_with_body(), wanted))
            })
            .collect();
        let seat = |(sled, rider): (&mut Sled, Option<(PlayerId, f32, Vec3)>)| {
            sled.rider = rider.map(|r| r.0);
            sled.bears = rider.map_or(0.0, |r| r.1);
            rider.map_or(Vec3::ZERO, |r| r.2)
        };
        self.sleds.iter_mut().zip(riders).map(seat).collect()
    }

    /// Sit down in a cart, facing the end of it that the player looks to, or on a sled, facing its front.
    fn get_in_cart(&mut self, i: usize) {
        let sled = &self.sleds[i];
        let has_room = if sled.kind.couples() {
            sled.has_room_for_rider(&self.world)
        } else if sled.kind.has_wheels() {
            sled.has_headroom(&self.world, sled.pos)
        } else {
            // It's higher with someone on it, and would rise out of a low roof, through it.
            let ridden = Sled { rider: Some(self.id), ..sled.clone() };
            sled.has_room_for_driver(&self.world) && ridden.body().touched(&self.world).is_empty()
        };
        if !has_room || sled.is_wet(&self.world) {
            return;
        }
        self.let_go();
        self.give_up_seat();
        let sled = &mut self.sleds[i];
        if sled.kind.is_pushed_by_rider() && angle(self.player.yaw - sled.yaw).abs() > std::f32::consts::FRAC_PI_2 {
            // Both of its ends look the same.
            sled.yaw = (sled.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
            sled.pitch = -sled.pitch;
            sled.hold_still();
        }
        sled.rider = Some(self.id);
        self.player.seated = true;
        (self.player.yaw, self.player.pitch) = (sled.yaw, 0.0);
    }

    /// Where the player sits, if it's in a cart.
    pub(crate) fn cart_seat(&self) -> Option<Point> {
        self.sleds.iter().find(|s| s.rider == Some(self.id)).map(Sled::seat)
    }

    /// Whether the player sits in a cart that went into water.
    pub(crate) fn rides_into_water(&self) -> bool {
        self.sleds.iter().any(|s| s.rider == Some(self.id) && s.is_wet(&self.world))
    }

    /// Get out of a cart, next to it if there's room, rather than in its way. Returns whether they were in one.
    pub(crate) fn leave_cart(&mut self) -> bool {
        let Some(i) = self.sleds.iter().position(|s| s.rider == Some(self.id)) else { return false };
        self.give_up_seat();
        let sled = &self.sleds[i];
        let along = Sled::turn(sled.yaw) * Vec3::NEG_Z;
        let far = |p: &Point| p.distance(sled.pos) + (*p - sled.pos).dot(along).abs();
        let is_clear = |p: &Point| !self.sleds.iter().any(|s| s.overlaps(p.floor().as_ivec3()));
        let nearest = |a: &Point, b: &Point| far(a).total_cmp(&far(b));
        let near = self.dry_ground(sled.pos).filter(is_clear).min_by(nearest);
        // In a tunnel there's only room right beside a train.
        let is_beside = |p: &Point| sled.kind.couples() && sled.to(*p).length() > 0.7;
        let beside = || self.dry_ground(sled.pos).filter(is_beside).min_by(nearest);
        let above = (0..3).map(|y| sled.seat() + Vec3::Y * y as f32);
        let above = above.filter(|p| !Player::at(*p).is_stuck(&self.world));
        let to = near.or_else(beside).or_else(|| above.into_iter().next());
        if let Some(to) = to {
            self.player.pos = to + Vec3::Y * GAP;
        }
        self.player.velocity = Vec3::ZERO;
        true
    }

    /// Which sled is in front of what's behind it, if it's in reach.
    pub(crate) fn sled_before(&self, target: Option<Target>, reach: f32) -> Option<(usize, SledPart)> {
        let (eye, direction) = (self.player.eye(1.0), self.player.look_direction());
        let near = self.sleds.iter().enumerate().filter(|(_, s)| s.pos.distance(eye) < reach + 3.0);
        let hits = near.filter_map(|(i, s)| Some((i, s.hit(eye, direction, [0, 1].map(|end| self.can_link(i, end)))?)));
        self.nearest_before(hits, target, reach)
    }

    /// Put a sled where the player looks, or a cart, if there's room.
    pub(crate) fn place_sled(&mut self, target: Target, kind: SledKind) {
        let at = |p: IVec3| p.as_vec3() + Vec3::new(0.5, GAP, 0.5);
        let mut sled = Sled { kind, ..Sled::at(at(target.front), self.player.yaw) };
        let rails = self.world.on_rails(at(target.pos).into()).filter(|_| kind.has_wheels());
        let is_free = if let Some(rails) = rails {
            sled.pos = rails.pos();
            let along = rails.along(sled.facing()).0;
            sled.yaw = along.x.atan2(-along.z);
            sled.hold_still();
            let fits = || {
                let is_stopped = |way: Vec3| sled.is_stopped(&self.world, sled.pos, way);
                !is_stopped(along) && !is_stopped(-along) && sled.hits(&self.world, sled.pos, sled.is_high()).is_empty()
            };
            (!sled.kind.couples() || fits()) && self.sleds.iter().all(|other| self.leaves_room(&sled, other))
        } else {
            sled.rise_out(&self.world);
            // The ends of a long one may be over higher ground.
            let is_free = |up: &f32| {
                let mut bodies = sled.bodies().map(|body| Body { pos: body.pos + Vec3::Y * *up, ..body });
                bodies.all(|body| body.touched(&self.world).is_empty())
            };
            let up = (0..=8).map(|i| i as f32 / 8.0).find(is_free).unwrap_or(0.0);
            sled.pos.y += up;
            sled.hold_still();
            sled.bodies().all(|body| body.touched(&self.world).is_empty()) && !self.someone_overlaps(target.front)
        };
        if is_free && self.inventory.take(sled.item(), 1) {
            self.block_noise(Sound::Place, Block::Planks, sled.cell());
            self.stats.add_of(Stat::Placed, sled.item().name(), 1.0);
            self.sleds.push(sled);
        }
    }

    /// Put a crate or a chest on a sled or use one that's there, or else get in what has wheels, or take its rope or let go
    /// of it. Of a train, fit or stoke its engine, or couple it.
    pub(crate) fn use_sled(&mut self, i: usize, part: SledPart, pressed: bool) {
        if let SledPart::Link(end) = part {
            if pressed {
                self.click_link(i, end);
            }
            return;
        }
        let held = self.inventory.held();
        let put = held.and_then(|item| if let Item::Block(block) = item { Loaded::of(block) } else { None });
        if pressed
            && let (Some(item), Some(loaded)) = (held, put)
            && let Some(free) = self.sleds[i].room()
        {
            if self.inventory.take(item, 1) {
                self.block_noise(Sound::Place, loaded.block(), self.sleds[i].cell());
                self.sleds[i].crates[free] = Some(loaded);
            }
            return;
        }
        if pressed && held == Some(Item::Seat) && self.sleds[i].has_room_for_seat() {
            if self.inventory.take(Item::Seat, 1) {
                self.block_noise(Sound::Place, Block::Planks, self.sleds[i].cell());
                self.sleds[i].seat = true;
            }
            return;
        }
        if self.sleds[i].kind.is_engine() && ((pressed && self.fit_motor(i)) || self.stoke_motor(i)) {
            return;
        }
        match part {
            SledPart::Crate(n) if self.sleds[i].crates[n].as_ref().is_some_and(|l| l.chest.is_some()) => {
                if pressed {
                    self.open_chest = Some(OpenChest::On(i, n));
                    self.block_noise(Sound::Place, Block::Chest, self.sleds[i].cell());
                }
            }
            SledPart::Crate(n) => self.use_stored(Holder::Sled(i, n), Block::Crate, self.sleds[i].cell(), pressed),
            SledPart::Seat if pressed && self.sleds[i].rider.is_none() => self.get_in_cart(i),
            SledPart::Frame | SledPart::Motor if pressed => {
                let sled = &self.sleds[i];
                let me = Puller::Player(self.id);
                let drops = sled.is_pulled_by(me);
                // Who crouches takes the rope of an empty cart.
                let has_seat = sled.is_empty() || (sled.kind.is_engine() && sled.rider.is_none());
                if sled.kind.has_wheels() && has_seat && !drops && !self.doing.crouch {
                    return self.get_in_cart(i);
                }
                // Not from where they sit in one, or from up on an animal.
                if self.cart_seat().is_some() || self.player.rides.is_some() {
                    return;
                }
                self.let_go();
                if !drops {
                    self.sleds[i].ropes.push(me);
                }
            }
            SledPart::Frame | SledPart::Seat | SledPart::Motor | SledPart::Link(_) => {}
        }
    }

    /// Unload what's pointed at: a full crate or chest next to the player. Or take the sled, if it's empty. Returns
    /// whether that's done.
    pub(crate) fn unload(&mut self, i: usize, part: SledPart) -> bool {
        let sled = &self.sleds[i];
        let from = sled.pos + Vec3::Y * 0.6;
        let one = Batch { rot: 0.0, count: 1 };
        match part {
            SledPart::Link(_) => return false,
            SledPart::Frame if !sled.is_empty() => return false,
            SledPart::Frame => {
                let item = self.sleds.remove(i).item();
                // They're known by which they are.
                self.each(|sim| {
                    if let Some(OpenChest::On(on, _)) = &mut sim.open_chest
                        && *on > i
                    {
                        *on -= 1;
                    }
                });
                self.drop_item(item, one, from);
            }
            SledPart::Seat => {
                if sled.rider.is_some() {
                    return false;
                }
                self.sleds[i].seat = false;
                self.drop_item(Item::Seat, one, from);
            }
            SledPart::Motor => {
                if sled.rider.is_some() || self.sleds[i].motor.take().is_none() {
                    return false;
                }
                self.drop_item(Item::Block(crate::trains::ENGINE.block()), one, from);
            }
            SledPart::Crate(n) if sled.crates[n].as_ref().is_some_and(|l| !l.is_empty()) => {
                let Some(p) = self.spot_by(i) else { return false };
                if let Some(loaded) = self.sleds[i].crates[n].take() {
                    self.set_down(p, loaded);
                }
                return true;
            }
            SledPart::Crate(n) => {
                let Some(loaded) = self.sleds[i].crates[n].take() else { return false };
                self.drop_item(Item::Block(loaded.block()), one, from);
            }
        }
        self.block_noise(Sound::Break, Block::Crate, from.floor().as_ivec3());
        true
    }

    /// How long that takes, in seconds.
    pub(crate) fn unloading_time(&self, i: usize, part: SledPart) -> f32 {
        let sled = &self.sleds[i];
        let stays = match part {
            SledPart::Frame => !sled.is_empty(),
            SledPart::Motor | SledPart::Seat => sled.rider.is_some(),
            SledPart::Link(_) => true,
            SledPart::Crate(_) => false,
        };
        if stays { f32::INFINITY } else { UNLOADING }
    }

    /// Where a crate from a sled goes: by the player, but not in the way of the sled.
    fn spot_by(&self, i: usize) -> Option<IVec3> {
        let sled = &self.sleds[i];
        let beside = if sled.kind.couples() { CAR_WIDTH / 2.0 + 0.6 } else { 1.2 };
        self.spot_by_player(|p| sled.to(center(p)).length() > beside)
    }

    /// Whether there's room for a crate here, on the ground.
    pub(crate) fn takes_crate(&self, p: IVec3) -> bool {
        self.world.at(p).is_some_and(Block::has_room)
            && self.world.buried(p) < 8
            && self.world.is_firm(p - IVec3::Y)
            && self.world.at(p - IVec3::Y).is_some_and(|b| !b.is_thin_snow() && !b.has_step())
            && !self.is_occupied(p, Block::Crate)
    }

    /// The nearest sled that a crate could be loaded onto.
    pub(crate) fn sled_for(&self, crate_at: IVec3) -> Option<usize> {
        let far = |s: &Sled| s.pos.distance(center(crate_at));
        let near =
            self.sleds.iter().enumerate().filter(|(_, s)| s.room().is_some() && far(s) < LOADS_FROM + s.longer());
        near.min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(i, _)| i)
    }

    /// Put a crate or a chest that's in the world on a sled, with what's in it.
    pub(crate) fn load_sled(&mut self, i: usize, p: IVec3) {
        let (Some(free), Some(block)) = (self.sleds[i].room(), self.world.at(p)) else { return };
        self.sleds[i].crates[free] = Some(self.take_up(p, block));
    }

    /// Take a crate or a chest that's in the world to load it, with what's in it.
    pub(crate) fn take_up(&mut self, p: IVec3, block: Block) -> Loaded {
        let chest = self.chests.remove(&p).map(Box::new);
        let loaded = Loaded { stored: self.crates.remove(&p), chest, wood: block.wood().unwrap_or_default() };
        self.gather(p, block);
        self.block_noise(Sound::Place, block, p);
        loaded
    }

    /// Put a crate or a chest on the ground, with what's in it.
    pub(crate) fn set_down(&mut self, p: IVec3, loaded: Loaded) {
        let block = loaded.block();
        self.world.set(p, block);
        self.crates.extend(loaded.stored.map(|s| (p, s)));
        self.chests.extend(loaded.chest.map(|chest| (p, *chest)));
        self.block_noise(Sound::Place, block, p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::food::CRATE_HOLDS;
    use crate::player::WALK_SPEED;
    use crate::rails::resists;
    use crate::{Animal, Metal};

    const LOG: Item = Item::Block(Block::SpruceLog);

    /// One with as many full crates of logs as fit, and the weight of those logs.
    fn full() -> (Sled, f32) {
        let mut sled = Sled::at(Vec3::ZERO, 0.0);
        let mut stored = Stored::new(LOG);
        stored.pile.add(Batch { rot: 0.0, count: (CRATE_HOLDS / LOG.weight()) as u32 });
        let logs = sled.kind.holds() as f32 * stored.weight();
        sled.crates[..4].fill(Some(Loaded { stored: Some(stored), ..Default::default() }));
        (sled, logs)
    }

    #[test]
    fn loaded_sleds_are_easier_than_carrying_but_not_in_summer() {
        let (sled, logs) = full();
        let carries = load::speed(logs);
        let pulls = |friction: f32| load::speed(sled.weight() * friction);
        assert!(pulls(ON_LOOSE).min(pulls(ON_PACKED)) > 1.5 * carries && pulls(ON_GROUND) < carries);
    }

    #[test]
    fn deer_haul_faster_than_players() {
        let weight = full().0.weight();
        let deer = Animal::at(Kind::Deer, Vec3::ZERO);
        for (friction, times) in [(ON_PACKED, 1.1), (ON_LOOSE, 1.1), (ON_GROUND, 2.5)] {
            let felt = weight * friction;
            assert!(
                deer.trots() * load::hauling_speed(deer.strength(), felt) > times * WALK_SPEED * load::speed(felt),
                "{friction}"
            );
        }
    }

    #[test]
    fn a_full_crate_lands_near_the_player_and_not_against_the_sled() {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::Stone);
        }
        let at = |x: i32| (p + IVec3::X * x).as_vec3() + Vec3::new(0.5, GAP, 0.5);
        sim.sleds.push(Sled::at(at(0), 0.0));
        for x in [2, 5] {
            sim.player.pos = at(x).into();
            let spot = sim.spot_by(0).expect("there's room");
            assert!(sim.player.pos.distance(center(spot)) < 2.0, "{x}: {spot}");
            assert!(sim.sleds[0].to(center(spot)).length() > 1.2, "{x}: {spot}");
        }
        // Not where the player isn't.
        sim.player.pos = at(20).into();
        assert_eq!(sim.spot_by(0), None);
    }

    #[test]
    fn they_are_light_on_snow_and_afloat_but_not_once_they_sink() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 5);
        world.set(p - IVec3::Y, Block::Stone);
        let mut sled = Sled::at(p.as_vec3() + Vec3::new(0.5, GAP, 0.5), 0.0);
        assert_eq!(sled.friction(&world), ON_GROUND);
        for (snow, friction) in [(Block::of_snow(3), ON_LOOSE), (Block::PackedSnow, ON_PACKED)] {
            world.set(p - IVec3::Y, snow);
            assert_eq!(sled.friction(&world), friction, "{snow:?}");
        }
        world.set(p - IVec3::Y, Block::Stone);
        world.set_soaked(p, Block::Slab, Some(14));
        world.freeze(p, Block::Ice);
        let on_ice = Sled::at(p.as_vec3() + Vec3::new(0.5, crate::water::FULL + GAP, 0.5), 0.0);
        assert_eq!(on_ice.friction(&world), ON_PACKED);
        world.empty(p);
        world.set(p, Block::Water);
        assert_eq!(sled.friction(&world), IN_WATER);
        let mut stones = Stored::new(Item::Block(Block::Stone));
        stones.pile.add(Batch { rot: 0.0, count: 20 });
        sled.crates[0] = Some(Loaded { stored: Some(stones), ..Default::default() });
        assert_eq!(sled.friction(&world), ON_GROUND);
    }

    #[test]
    fn a_big_one_is_put_down_next_to_higher_snow() {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20) + IVec3::new(8, 0, 8);
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::Stone);
            sim.world.set(p + IVec3::new(x, 0, z), Block::of_snow(if z < 0 { 3 } else { 1 }));
        }
        (sim.player.pos, sim.player.yaw) = (Point::from(p.as_vec3() + Vec3::new(3.5, 1.0, 3.5)), 0.0);
        sim.inventory.add(Item::BigSled, 1);
        sim.place_sled(Target { pos: p - IVec3::Y, front: p }, SledKind::BigSled);
        assert_eq!(sim.sleds.len(), 1);
    }

    #[test]
    fn who_moves_up_in_a_team_keeps_its_rope() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let mut sled = Sled::at(Vec3::new(8.5, crate::made::GROUND as f32 + 20.0, 8.5), 0.0);
        sled.ropes = [1, 2, 3].map(Puller::Animal).into();
        let (last, at) = (Puller::Animal(3), sled.pos + Vec3::new(0.0, 2.0, -(ROPE + ROW)));
        sled.lose_rope(Puller::Animal(1));
        let before = sled.pos;
        assert!(sled.be_pulled(&world, last, at, Vec3::ZERO, 1.0).is_some());
        assert!(sled.is_pulled_by(last) && sled.pos.distance(before) < 0.1, "nor is it jerked along");
    }

    #[test]
    fn nobody_sits_down_on_one_whose_middle_is_under_a_low_roof() {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::new(8, crate::made::GROUND + 20, 8);
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::PackedSnow);
        }
        let at = p.as_vec3() + Vec3::new(0.5, GAP, 0.1);
        sim.sleds = vec![Sled { kind: SledKind::BigSled, seat: true, ..Sled::at(at, 0.0) }];
        let roof = p + IVec3::Y;
        sim.world.set(roof, Block::Stone);
        assert!(sim.sleds[0].has_room_for_driver(&sim.world), "it's only over the middle");
        sim.get_in_cart(0);
        assert_eq!(sim.sleds[0].rider, None);
        sim.world.set(roof, Block::Air);
        sim.get_in_cart(0);
        assert_eq!(sim.sleds[0].rider, Some(sim.id));
    }

    #[test]
    fn the_head_of_who_drives_stays_out_of_walls() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, crate::made::GROUND + 20, 8);
        for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
            world.set(p + IVec3::new(x, -1, z), Block::PackedSnow);
            // A wall ahead, and one to the right.
            if x == 1 || z == -2 {
                (0..3).for_each(|y| world.set(p + IVec3::new(x, y, z), Block::Stone));
            }
        }
        let at = |yaw| Sled {
            kind: SledKind::BigSled,
            seat: true,
            rider: Some(PlayerId(1)),
            on_ground: true,
            ..Sled::at(p.as_vec3() + Vec3::new(0.5, GAP, 0.5), yaw)
        };
        assert!(at(0.0).has_room_for_driver(&world) && !at(1.57).has_room_for_driver(&world), "it's in the wall");
        for (by, turn) in [(Vec3::NEG_Z * 0.1, 0.0), (Vec3::ZERO, 0.1)] {
            let mut sled = at(0.0);
            (0..30).for_each(|_| sled.go_and_turn(&world, by, turn, false));
            assert!(sled.has_room_for_driver(&world), "{by} {turn}: {} {}", sled.pos, sled.yaw);
        }
        // Away from it, it goes.
        let mut sled = at(0.0);
        (0..10).for_each(|_| sled.go_and_turn(&world, Vec3::Z * 0.1, 0.0, false));
        assert!(sled.pos.z - at(0.0).pos.z > 0.9);
    }

    #[test]
    fn they_lie_along_a_slope_but_not_against_a_wall() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, crate::made::GROUND + 5, 8);
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            world.set(p + IVec3::new(x, -1, z), Block::Stone);
        }
        let sled = Sled { kind: SledKind::BigSled, ..Sled::at(p.as_vec3() + Vec3::new(0.5, GAP, 0.5), 0.0) };
        assert!(sled.lies(&world).1.abs() < 0.01);
        let ahead = |y: i32| (-1..=1).flat_map(move |x| (-3..=-1).map(move |z| p + IVec3::new(x, y, z)));
        ahead(0).for_each(|p| world.set(p, Block::Stone));
        let (up, pitch) = sled.lies(&world);
        assert!(up > 0.4 && pitch > 0.3, "{up} {pitch}");
        ahead(1).for_each(|p| world.set(p, Block::of_snow(2)));
        assert!(sled.lies(&world).1 >= pitch, "with snow on it");
        ahead(1).for_each(|p| world.set(p, Block::Stone));
        assert!(sled.lies(&world).1.abs() < 0.01, "that's a wall");
    }

    #[test]
    fn carts_roll_on_for_a_while_and_down_slopes() {
        let after = |mut speed: f32, slope: f32, resists: f32, seconds: f32| {
            (0..(seconds / TICK) as u32).for_each(|_| speed = rolls_on(speed, slows(slope), resists));
            speed
        };
        let [clear, buried] = [0, 8].map(|buried| resists(Some(Metal::Copper), buried));
        assert!(after(4.5, 0.0, clear, 2.0) > 2.0 && after(4.5, 0.0, buried, 2.0) == 0.0);
        assert_eq!(after(4.5, 0.0, clear, 20.0), 0.0);
        assert_eq!(after(0.0, 0.0, clear, 1.0), 0.0);
        // It comes back down, but never faster than it may.
        assert!(after(4.5, 1.0, clear, 1.0) < -4.0);
        assert_eq!(after(0.0, -1.0, clear, 60.0), FASTEST_ROLL);
    }

    #[test]
    fn those_in_carts_push_them_as_fast_as_they_can() {
        let after = |mut speed: f32, slope: f32, seconds: f32| {
            let resists = resists(None, 0);
            for _ in 0..(seconds / TICK) as u32 {
                speed = rolls_on(pushed_off(speed, 5.0, slows(slope), resists), slows(slope), resists);
            }
            speed
        };
        assert!(after(0.0, 0.0, 0.5) < 2.0);
        for slope in [0.0, 1.0, 2.0] {
            assert!((after(0.0, slope, 5.0) - 5.0).abs() < 0.01, "{slope}");
        }
        // It still rolls down faster, and is slowed by pushing back.
        assert!(after(0.0, -1.0, 5.0) > 10.0);
        assert!(after(-5.0, 0.0, 1.0) > -2.5);
    }
}
