//! Boats, built piece by piece: a keel, ribs on it, and a hull over those. They carry seats and crates.

use crate::body::{Body, GAP, InSnow, STEP, columns_between, risen};
use crate::falling::height_for;
use crate::food::{Batch, Holder, Stored};
use crate::heading::{self, angle};
use crate::item::Item;
use crate::jobs::Job;
use crate::metal::Tool;
use crate::players::{Person, PlayerId};
use crate::shape::Part;
use crate::sleds::{CRATE_SIZE, Loaded};
use crate::{Block, Entity, Input, Material, Player, Point, Sim, Sound, Stat, TICK, Target, World, eases, is_entity};
use glam::{IVec3, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The most pieces of keel, each a block long, and the most blocks of width.
pub const LONGEST: usize = 10;
pub const WIDEST: usize = 4;
/// How deep the hull is, in blocks, and how high its floor is.
pub const DEPTH: f32 = 0.6;
pub const FLOOR: f32 = 0.1;
/// How much higher the tips are.
const SHEER: f32 = 0.22;
/// How deep it's pushed at most, of how deep the hull is. It's more than all of it, so that the water gets in.
const DEEPEST: f32 = 1.1;
/// How far apart things in it are, inside of its sides, which slant.
const APART: f32 = 0.72;
/// How wide and high each block of it is to what it bumps into.
const WIDTH: f32 = 0.8;
const HEIGHT: f32 = 0.9;
/// The weight that each block of room bears, about that of a full crate, and that the bow and the stern do.
const BEARS: f32 = 45.0;
const END_BEARS: f32 = 20.0;
/// How deep it's in the water with nothing in it, at least.
const SHALLOWEST: f32 = 0.08;
/// How uneven a load tips it over: about all of it on one side.
const TIPS: f32 = 0.25;
/// The most that any one thing in it adds to that, also the player: no two of them tip it.
const ONE_TIPS: f32 = 0.12;
/// How far that makes one lean that's a block wide, in radians. Wider ones lean less, so that their sides stay out of
/// the water.
const LEANS: f32 = 2.4;
/// How far one leans that tips over, in radians: enough for a side to go under, however wide it is.
const TIPPED: f32 = 1.0;
/// Seconds that it takes to fill with water, if a side is under it, and through each torn hide. And to be dry again,
/// afloat and on land.
const FILLS: f32 = 15.0;
const LEAKS: f32 = 45.0;
const DRIES: f32 = 60.0;
const DRAINS: f32 = 5.0;
/// How fast it sinks and floats up, in blocks per second.
const SINKS: f32 = 0.8;
const RISES: f32 = 1.5;
/// How fast it has to hit rocks or ice to tear hide.
const TEARS: f32 = 1.2;
/// How far from its end the player drags it, and how much farther it's lost.
const ROPE: f32 = 1.3;
const LOST: f32 = 3.0;
/// The most it's dragged in a tick, and up.
const FASTEST: f32 = 0.2;
const CLIMBS: f32 = 1.3;
/// How much of its weight is felt when it's moved: on ground, on snow or ice, and in water.
const ON_GROUND: f32 = 1.5;
const ON_SNOW: f32 = 0.5;
pub(crate) const IN_WATER: f32 = 0.05;
/// How much lower the eyes are sitting down.
pub(crate) const SITS: f32 = 0.65;
/// How quickly it comes to go as fast as the water, per second.
const CARRIED: f32 = 1.5;
/// Up to how fast water doesn't move it, as it's only sloshing about, and from how fast on it fully does, in blocks per
/// second.
const STILL: (f32, f32) = (0.1, 0.2);
/// How high over water it can stick out from a ledge and slide off, as at a waterfall, in blocks.
const LEDGE: i32 = 3;
/// How much the current turns it lengthwise if nobody is in it.
const STRAIGHTENS: f32 = 0.6;
/// Seconds that a stroke of the paddle takes.
const STROKE: f32 = 1.3;
/// Seconds to take a piece off.
const TAKES: f32 = 0.5;
/// How far up someone in the water can climb into it, in blocks.
const CLIMBS_IN: f32 = 1.3;
/// How high a seat is.
const SEAT_HEIGHT: f32 = 0.31;
/// How far over it they're still taken along, as they jump.
const JUMPS: f32 = 2.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Hull {
    Hide,
    /// Hide that lets water in.
    Torn,
    Wood,
}

impl Hull {
    pub(crate) const ALL: [Self; 3] = [Hull::Hide, Hull::Torn, Hull::Wood];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Hull::Hide => "hide",
            Hull::Torn => "torn",
            Hull::Wood => "wood",
        }
    }

    fn panel(self) -> Item {
        if self == Hull::Wood { Item::WoodPanel } else { Item::HidePanel }
    }
}

/// What's in a block of a boat's room.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Fitting {
    Seat,
    Crate(Loaded),
}

impl Fitting {
    /// What's put in a boat as it is in hand, if it's for that.
    fn of(item: Item) -> Option<Self> {
        match item {
            Item::Seat => Some(Fitting::Seat),
            Item::Block(block) if block.in_spruce() == Block::Crate => Loaded::of(block).map(Fitting::Crate),
            _ => None,
        }
    }

    fn weight(&self) -> f32 {
        match self {
            Fitting::Seat => Item::Seat.weight(),
            Fitting::Crate(loaded) => loaded.weight(),
        }
    }
}

/// A piece of keel, and what's on it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Section {
    /// Of its ribs, in blocks. 0 is none.
    pub width: usize,
    pub hull: Option<Hull>,
    /// From left to right.
    pub room: [Option<Fitting>; WIDEST],
}

impl Section {
    fn is_empty(&self) -> bool {
        self.room.iter().all(Option::is_none)
    }
}

/// What of a boat is pointed at: which section, and which block of its room.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BoatPart {
    Side(usize),
    Floor(usize, usize),
    Fitting(usize, usize),
}

impl BoatPart {
    fn section(self) -> usize {
        match self {
            BoatPart::Side(s) | BoatPart::Floor(s, _) | BoatPart::Fitting(s, _) => s,
        }
    }
}

/// How the player drags one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Dragged {
    ByBow,
    ByStern,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Boat {
    pub entity: Entity,
    pub previous_yaw: f32,
    /// From bow to stern.
    pub sections: Vec<Section>,
    /// By whom, and which end.
    pub dragged: Option<(PlayerId, Dragged)>,
    /// Who sits in it, and in which seat: which section, and which block of it. They all paddle.
    pub rowers: Vec<(PlayerId, (usize, usize))>,
    /// How full of water it is, 0 to 1. At 1, it sinks.
    pub water: f32,
    /// How far it leans to the right, and to its stern, in radians.
    pub lean: Vec2,
    /// How far along a stroke of the paddle is, 0 to 1, if anyone is paddling.
    pub stroke: Option<f32>,
    /// How far along the last one was.
    pub(crate) paddled: f32,
    /// How far over `pos` it's drawn, on top of snow that it sinks into. Under 0, it's on its way up onto something.
    pub(crate) lift: f32,
    pub(crate) speed: f32,
    pub(crate) spin: f32,
    /// How fast the current carries it, and turns it.
    pub(crate) drift: Vec3,
    pub(crate) drift_spin: f32,
    pub(crate) afloat: bool,
    /// The players in it, sitting or standing: where, and how heavy with what they carry.
    pub(crate) bears_players: Vec<(Vec3, f32)>,
}

is_entity!(Boat);

impl Boat {
    pub fn at(pos: impl Into<Point>, yaw: f32) -> Self {
        let pos = pos.into();
        Self {
            entity: Entity { yaw, ..Entity::at(pos) },
            previous_yaw: yaw,
            sections: Vec::new(),
            dragged: None,
            rowers: Vec::new(),
            water: 0.0,
            lean: Vec2::ZERO,
            stroke: None,
            paddled: 0.0,
            lift: 0.0,
            speed: 0.0,
            spin: 0.0,
            drift: Vec3::ZERO,
            drift_spin: 0.0,
            afloat: false,
            bears_players: Vec::new(),
        }
    }

    pub(crate) fn hold_still(&mut self) {
        (self.previous_pos, self.previous_yaw) = (self.pos, self.yaw);
    }

    pub fn len(&self) -> usize {
        self.sections.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    /// How far along it the middle of a section is.
    pub fn along(&self, section: usize) -> f32 {
        section as f32 - (self.len() as f32 - 1.0) / 2.0
    }

    /// The middle of the floor of a block of its room.
    pub fn room_at(&self, section: usize, n: usize) -> Vec3 {
        let across = n as f32 - (self.sections[section].width as f32 - 1.0) / 2.0;
        Vec3::new(across * APART, FLOOR, self.along(section))
    }

    /// Whether it's a single piece of keel, which doesn't have a direction yet.
    fn is_bare(&self) -> bool {
        self.sections == [Section::default()]
    }

    fn is_end(&self, section: usize) -> bool {
        section == 0 || section + 1 == self.len()
    }

    /// Whether it's finished.
    pub fn is_whole(&self) -> bool {
        self.len() >= 3 && self.sections.iter().all(|s| s.hull.is_some())
    }

    /// How it's turned, with how it leans.
    pub fn turn(&self, yaw: f32) -> Quat {
        Quat::from_rotation_y(-yaw) * Quat::from_rotation_z(-self.lean.x) * Quat::from_rotation_x(self.lean.y)
    }

    /// Where it's drawn, and its yaw, `t` (0 to 1) of the way from the last tick to this one.
    pub fn drawn(&self, t: f32) -> (Point, f32) {
        let turned = angle(self.yaw - self.previous_yaw);
        (self.drawn_at(t) + Vec3::Y * self.lift, self.previous_yaw + turned * t)
    }

    /// Where a point on it is in the world.
    pub fn place(&self, p: Vec3) -> Point {
        self.pos + Vec3::Y * self.lift + self.turn(self.yaw) * p
    }

    /// Where a point in the world is on it, if it didn't lean.
    fn local(&self, p: Point) -> Vec3 {
        Quat::from_rotation_y(self.yaw) * (p - self.pos - Vec3::Y * self.lift)
    }

    /// How high someone who's here stands in it, if they're over or under its hull.
    fn deck(&self, p: Point) -> Option<f32> {
        let at = self.local(p);
        let along = at.z + self.len() as f32 / 2.0;
        if self.water >= 1.0 || along < 0.0 {
            return None;
        }
        let i = along as usize;
        let s = self.sections.get(i).filter(|s| s.hull.is_some() && at.x.abs() <= s.width as f32 / 2.0)?;
        let high = |n: usize| {
            let from = at - self.room_at(i, n);
            match &s.room[n] {
                Some(Fitting::Crate(_)) if from.x.abs().max(from.z.abs()) <= CRATE_SIZE / 2.0 => CRATE_SIZE,
                Some(Fitting::Seat) if from.x.abs() <= 0.34 && from.z.abs() <= 0.17 => SEAT_HEIGHT,
                _ => 0.0,
            }
        };
        let high = (0..s.width.min(WIDEST)).map(high).fold(0.0, f32::max);
        Some(self.place(Vec3::new(at.x, FLOOR + high, at.z)).y)
    }

    fn forward(&self) -> Vec3 {
        Quat::from_rotation_y(-self.yaw) * Vec3::NEG_Z
    }

    /// Everything in it, also players: where, and how heavy.
    fn loads(&self) -> impl Iterator<Item = (Vec3, f32)> {
        let room = self.sections.iter().enumerate().flat_map(move |(i, s)| {
            let fittings = s.room.iter().enumerate();
            fittings.filter_map(move |(n, f)| Some((self.room_at(i, n), f.as_ref()?.weight())))
        });
        room.chain(self.bears_players.iter().copied())
    }

    /// Of the boat and everything in it.
    pub fn weight(&self) -> f32 {
        let section = |s: &Section| {
            let width = s.width as f32;
            let hull = s.hull.map_or(0.0, |h| h.panel().weight() * width);
            Item::Keel.weight() + Item::Ribs.weight() * width + hull
        };
        self.sections.iter().map(section).sum::<f32>() + self.loads().map(|l| l.1).sum::<f32>()
    }

    /// The top of its right side along a section: at the front, middle and back of that. The left one is the same.
    pub fn rim(&self, section: usize) -> [Vec3; 3] {
        let half = |i: usize| {
            let width = self.sections[i].width as f32 / 2.0;
            if self.is_end(i) { width.min(0.36) } else { width }
        };
        let z = self.along(section);
        let edge = |other: Option<usize>, z: f32| match other.filter(|&o| o < self.len()) {
            Some(o) if self.sections[o].width > 0 => Vec3::new((half(section) + half(o)) / 2.0, DEPTH, z),
            Some(_) => Vec3::new(half(section), DEPTH, z),
            None => Vec3::new(0.03, DEPTH + SHEER, z),
        };
        let top = if self.is_end(section) { DEPTH + 0.3 * SHEER } else { DEPTH };
        let middle = Vec3::new(half(section), top, z);
        [edge(section.checked_sub(1), z - 0.5), middle, edge(Some(section + 1), z + 0.5)]
    }

    /// Whether the top of a side is under the water that's there, leaning as it does now, so that water comes in over it.
    fn is_side_under(&self, world: &World) -> bool {
        (0..self.len()).any(|i| {
            let Some(p) = self.water_at(world, i) else { return false };
            let top = p.y as f32 + world.fill(p);
            let mut rim = self.rim(i).into_iter().flat_map(|p| [p, p.with_x(-p.x)]);
            rim.any(|p| self.place(p).y < top)
        })
    }

    /// Whether its load is so uneven that it tips over.
    fn tips(&self) -> bool {
        self.afloat && self.imbalance().x.abs() > TIPS
    }

    /// How far it leans in the end, with its load as it is.
    fn leans_to(&self) -> Vec2 {
        if !self.afloat {
            return Vec2::ZERO;
        }
        let uneven = self.imbalance();
        let widest = self.sections.iter().map(|s| s.width).max().unwrap_or(0).max(1) as f32;
        let right = if self.tips() { TIPPED * uneven.x.signum() } else { uneven.x * LEANS / widest };
        Vec2::new(right, uneven.y.clamp(-0.3, 0.3) * 0.3)
    }

    /// The weight at which its sides are level with the water, if it doesn't lean.
    pub fn bears(&self) -> f32 {
        let section = |i: usize| if self.is_end(i) { END_BEARS } else { BEARS * self.sections[i].width as f32 };
        (0..self.len()).map(section).sum()
    }

    /// How loaded it is. Over 1, it sinks, and sooner if it leans.
    pub fn burden(&self) -> f32 {
        self.weight() / self.bears().max(1.0)
    }

    /// How uneven its load is: to the right, and to the stern.
    fn imbalance(&self) -> Vec2 {
        let across: f32 = self.sections.iter().map(|s| BEARS * (s.width * s.width) as f32 / 4.0).sum();
        let along = self.bears() * self.len() as f32 / 2.0;
        let uneven = |(at, weight): (Vec3, f32)| {
            let right = at.x * weight / across.max(1.0);
            Vec2::new(right.clamp(-ONE_TIPS, ONE_TIPS), at.z * weight / along.max(1.0))
        };
        self.loads().map(uneven).sum()
    }

    /// How fast it's paddled.
    fn top_speed(&self) -> f32 {
        let widest = self.sections.iter().map(|s| s.width).max().unwrap_or(1) as f32;
        let shape = (9.0 + 0.8 * (self.len() as f32 - 3.0) - 1.2 * (widest - 1.0)).max(5.0);
        let uneven = self.imbalance().abs();
        let level = (1.0 - uneven.x - uneven.y).max(0.3);
        shape * (1.0 - 0.4 * self.burden().min(1.0)) * level * (1.0 - 0.7 * self.water)
    }

    /// What bumps into things, and the section that each is of.
    pub(crate) fn bodies(&self) -> Vec<(usize, Body)> {
        let turn = Quat::from_rotation_y(-self.yaw);
        let mut bodies = Vec::new();
        for (i, s) in self.sections.iter().enumerate() {
            for n in 0..s.width.max(1) {
                let across = n as f32 - (s.width.max(1) as f32 - 1.0) / 2.0;
                let pos = self.pos + turn * Vec3::new(across, 0.0, self.along(i));
                bodies.push((i, Body { pos, width: WIDTH, height: HEIGHT, in_snow: InSnow::Solid, fits_flaps: false }));
            }
        }
        bodies
    }

    pub(crate) fn overlaps(&self, cell: IVec3) -> bool {
        self.bodies().iter().any(|(_, b)| b.overlaps(cell))
    }

    fn is_stuck(&self, world: &World) -> bool {
        self.bodies().iter().any(|(_, b)| !b.touched(&world.chunks).is_empty())
    }

    /// How much of `distance` it can go along an axis.
    fn free_distance(&self, world: &World, axis: usize, distance: f32) -> f32 {
        let free = self.bodies().into_iter().map(|(_, b)| b.free_distance(&world.chunks, axis, distance));
        free.min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(distance)
    }

    /// The topmost cell of the water that a section is in or over.
    fn water_at(&self, world: &World, section: usize) -> Option<IVec3> {
        let is_water = |p: IVec3| world.has_water(p);
        let along = Quat::from_rotation_y(-self.yaw) * Vec3::Z * self.along(section);
        let p = (self.pos + along + Vec3::Y * 0.05).floor().as_ivec3();
        // Not past what sticks out of the water that's around it.
        let is_covered = |p: IVec3| is_water(p) && world.fill(p) > world.standing_height(p.x, p.y, p.z);
        let is_open = |p: &IVec3| is_covered(*p) || world.at(*p).is_some() && !world.is_firm(*p);
        let start = (0..=LEDGE).map(|y| p - IVec3::Y * y).take_while(is_open).find(|&p| is_water(p))?;
        (start.y..).map(|y| start.with_y(y)).take_while(|&p| is_water(p)).last()
    }

    /// The top of the water that it's in or over, and whether that's enough of it to float.
    fn surface(&self, world: &World) -> Option<(f32, bool)> {
        let cells = (0..self.len()).filter_map(|i| self.water_at(world, i));
        let tops: Vec<f32> = cells.map(|p| p.y as f32 + world.fill(p)).collect();
        let highest = tops.iter().copied().max_by(f32::total_cmp)?;
        Some((highest, tops.len() * 2 >= self.len()))
    }

    /// How far the top of the snow is over its bottom.
    fn snow_over(&self, world: &World) -> f32 {
        let top = |b: &Body| {
            let p = b.pos.floor().as_ivec3();
            let height = |y: i32| world.layers_at(p.with_y(y)).map_or(0.0, |s| f32::from(s.0) / 8.0);
            let tops = (p.y..=p.y + 2).map(|y| (y, height(y))).take_while(|t| t.1 > 0.0);
            tops.last().map_or(0.0, |(y, height)| y as f32 + height - b.pos.y)
        };
        self.bodies().iter().map(|(_, b)| top(b)).fold(0.0, f32::max)
    }

    /// Get on top of snow that fell where it is, or of ice that formed there and carries something, if nothing over it is
    /// in the way.
    fn rise_out(&mut self, world: &World) {
        if !self.is_stuck(world) {
            return;
        }
        let bodies = self.bodies();
        let at = |y| {
            let raised = bodies.iter().map(move |(_, b)| Body { pos: b.pos.with_y(y), ..*b });
            raised.flat_map(|b| b.touched(&world.chunks)).collect::<Vec<_>>()
        };
        let (inside, is_blocked) = (at(self.pos.y), Cell::new(false));
        let touched = |y| {
            let cells = at(y);
            // Not what snow only lies on, or what was built of it.
            let is_soft = |b: Block| !b.is_solid() || b.lying_snow().is_some_and(|(_, packed)| !packed);
            let gives_way = |p: &IVec3| inside.contains(p) || world.at(*p).is_some_and(is_soft);
            is_blocked.set(is_blocked.get() || !cells.iter().all(gives_way));
            cells
        };
        if let Some(y) = risen(&world.chunks, self.pos.y, touched).filter(|_| !is_blocked.get()) {
            self.ease_up(y - self.pos.y);
            self.pos.y = y;
        }
    }

    /// As it's put this much higher at once, have it drawn on its way there, from where it was.
    fn ease_up(&mut self, by: f32) {
        self.lift -= by;
        // Or it would start this tick too low, by as much.
        self.previous_pos.y += by;
    }

    /// How much of its weight is felt here.
    fn friction(&self, world: &World) -> f32 {
        let below = (self.pos + Vec3::NEG_Y * 0.1).floor().as_ivec3();
        let slides = |p: IVec3| world.layers_at(p).is_some() || world.ice_in(p).is_some_and(Block::is_ice);
        match () {
            _ if self.afloat => IN_WATER,
            _ if slides(below) || slides(below + IVec3::Y) => ON_SNOW,
            _ => ON_GROUND,
        }
    }

    /// Fall, float or sink.
    fn settle(&mut self, world: &World) {
        let surface = self.surface(world);
        // With an end on a ledge and the rest over water, it slides off.
        let above = if self.on_ground { LEDGE as f32 + 1.0 } else { 0.15 };
        self.afloat = surface.is_some_and(|(top, enough)| enough && self.water < 1.0 && self.pos.y < top + above);
        let wanted = match surface {
            Some((top, _)) if self.pos.y < top => {
                self.velocity.y = 0.0;
                let draft = DEPTH * self.burden().clamp(SHALLOWEST / DEPTH, DEEPEST);
                let sits = draft + (DEPTH - draft).max(0.0) * 0.8 * self.water;
                let up = if self.water >= 1.0 { -SINKS } else { (top - sits - self.pos.y) * 3.0 };
                up.clamp(-RISES, RISES) * TICK
            }
            _ => {
                self.fall(TICK, 50.0);
                self.velocity.y * TICK
            }
        };
        let moved = self.free_distance(world, 1, wanted);
        self.pos.y += moved;
        if self.lift < 0.0 && moved < 0.0 {
            // The ice that it was getting up onto broke: it hasn't looked that high yet.
            self.ease_up(moved.max(self.lift));
        }
        self.on_ground = moved != wanted && wanted < 0.0;
        if self.on_ground {
            self.velocity.y = 0.0;
        }
    }

    /// Let water in, or out.
    fn fill(&mut self, world: &World) {
        if self.surface(world).is_none_or(|s| self.pos.y >= s.0) {
            self.water = (self.water - TICK / DRAINS).max(0.0);
            return;
        }
        let torn = self.sections.iter().filter(|s| s.hull == Some(Hull::Torn)).count() as f32;
        let is_under = self.is_side_under(world);
        if !self.is_whole() || (is_under && self.tips()) {
            self.water = 1.0;
        } else if self.water < 1.0 {
            let gets_in = f32::from(u8::from(is_under)) / FILLS + torn / LEAKS;
            let by = if gets_in > 0.0 { gets_in } else { -1.0 / DRIES };
            self.water = (self.water + by * TICK).clamp(0.0, 1.0);
        }
    }

    /// Let the current take it along.
    fn be_carried(&mut self, world: &World) {
        if !self.afloat {
            self.drift_spin = 0.0;
            // Over a waterfall, it keeps going.
            if self.on_ground {
                self.drift = Vec3::ZERO;
            }
            return;
        }
        let right = Quat::from_rotation_y(-self.yaw) * Vec3::X;
        let (mut sum, mut wet, mut twist, mut arms) = (Vec3::ZERO, 0.0, 0.0, 0.0);
        for i in 0..self.len() {
            let along = self.along(i);
            arms += along * along;
            if let Some(p) = self.water_at(world, i) {
                let current = world.flowing(p).map_or(Vec3::ZERO, |f| f.velocity);
                sum += current;
                wet += 1.0;
                // The stern swings left as the bow goes right.
                twist -= along * current.dot(right);
            }
        }
        let average = sum / f32::max(wet, 1.0);
        let carries = ((average.length() - STILL.0) / (STILL.1 - STILL.0)).clamp(0.0, 1.0);
        let current = average * carries;
        let mut spin = if arms > 0.0 { carries * twist / arms } else { 0.0 };
        if self.rowers.is_empty() && self.dragged.is_none() {
            // With either end first. This is most at 45 degrees, and nothing both along and across.
            spin += STRAIGHTENS * current.dot(right) * current.normalize_or_zero().dot(self.forward());
        }
        let ease = eases(CARRIED);
        self.drift += (current - self.drift) * ease;
        self.drift_spin += (spin.clamp(-1.0, 1.0) - self.drift_spin) * ease;
        if current == Vec3::ZERO && self.drift.length() < 0.01 {
            (self.drift, self.drift_spin) = (Vec3::ZERO, 0.0);
        }
    }

    /// The seat that someone is in.
    fn seat_of(&self, who: PlayerId) -> Option<(usize, usize)> {
        self.rowers.iter().find(|r| r.0 == who).map(|r| r.1)
    }

    /// `input` is what those in it do. Returns whether it can be dragged and pushed now, and whether hide was torn.
    fn tick(&mut self, world: &World, input: &Input) -> (bool, bool) {
        self.hold_still();
        self.stroke = None;
        let is_loaded = |(_, b): &(usize, Body)| world.at(b.pos.floor().as_ivec3()).is_some();
        if self.is_empty() || !self.bodies().iter().all(is_loaded) {
            return (false, false);
        }
        let ease = eases(6.0);
        self.lift += (self.snow_over(world).min(2.0) - self.lift) * ease;
        self.rise_out(world);
        self.settle(world);
        self.fill(world);
        self.lean += (self.leans_to() - self.lean) * ease * 0.5;
        if !self.is_whole() {
            self.dragged = None;
            return (false, false);
        }
        self.be_carried(world);
        let paddled = !self.rowers.is_empty() || self.speed.abs() > 0.05;
        let torn = (paddled || self.drift != Vec3::ZERO) && self.paddle(world, input);
        (!paddled, torn)
    }

    /// Go where it's paddled and carried. Returns whether hide was torn.
    fn paddle(&mut self, world: &World, input: &Input) -> bool {
        if !self.afloat {
            // As it drops, it keeps going.
            if self.on_ground {
                (self.speed, self.spin) = (0.0, 0.0);
            }
            return self.advance(world);
        }
        let harder = if input.run { 1.25 } else { 1.0 };
        let ahead = if input.walk.y < 0.0 { 0.5 * input.walk.y } else { input.walk.y };
        let turn = (7.0 / self.len() as f32).clamp(0.7, 1.3) * input.walk.x;
        self.speed += (self.top_speed() * ahead * harder - self.speed) * eases(0.9);
        self.spin += (turn - self.spin) * eases(2.5);
        if input.walk != Vec2::ZERO {
            self.stroke = Some(0.0);
        }
        let yaw = self.yaw;
        self.yaw = (yaw + (self.spin + self.drift_spin) * TICK).rem_euclid(TAU);
        if self.is_stuck(world) {
            (self.yaw, self.spin, self.drift_spin) = (yaw, 0.0, 0.0);
        }
        self.advance(world)
    }

    /// Returns whether hide was torn.
    fn advance(&mut self, world: &World) -> bool {
        let mut torn = false;
        let paddled = self.forward() * self.speed * TICK;
        let by = paddled + self.drift * TICK;
        for axis in [0, 2] {
            // The current alone has to take it right into something, not along it.
            let fast = self.speed.abs() > TEARS || by[axis].abs() > TEARS * TICK;
            let start = self.pos;
            let moved = self.free_distance(world, axis, by[axis]);
            if fast && moved != by[axis] {
                for (i, mut body) in self.bodies() {
                    body.pos.go(axis, by[axis] + 2.0 * GAP * by[axis].signum());
                    let is_rock = |p: &IVec3| {
                        let rock = |b: Block| b.is_rock() || b.is_any_ice() || b.is_spring();
                        world.at(*p).is_some_and(|b| rock(b) || world.is_iced_with(*p, b))
                    };
                    if body.touched(&world.chunks).iter().any(is_rock) {
                        torn |= self.tear(i);
                    }
                }
            }
            self.pos.go(axis, moved);
            let is_blocked = (self.pos - start)[axis].abs() < 0.5 * by[axis].abs();
            if is_blocked {
                if paddled[axis] * by[axis] > 0.0 && paddled[axis].abs() > 0.5 * paddled.length() {
                    self.speed *= 0.2;
                }
                self.drift[axis] = 0.0;
            }
        }
        torn
    }

    fn tear(&mut self, section: usize) -> bool {
        let hull = &mut self.sections[section].hull;
        let tears = *hull == Some(Hull::Hide);
        if tears {
            *hull = Some(Hull::Torn);
        }
        tears
    }

    /// Let a player drag or push it. Returns how much weight they feel of it.
    fn drag(&mut self, world: &World, who: PlayerId, player: &Player, jumps: bool) -> f32 {
        let to = player.pos - self.pos;
        let across = to.with_y(0.0);
        let (far, way) = (across.length(), across.normalize_or_zero());
        let rope = self.len() as f32 / 2.0 + ROPE;
        let dragged = self.dragged.filter(|d| d.0 == who).map(|d| d.1);
        let is_lost = far > rope + LOST || to.y.abs() > 6.0;
        if dragged.is_some() && is_lost {
            self.dragged = None;
        }
        let felt = self.weight() * self.friction(world);
        if let Some(dragged) = dragged.filter(|_| !is_lost) {
            if far > rope {
                self.go(world, way * (far - rope).min(FASTEST));
                let wanted = heading::yaw(way) + if dragged == Dragged::ByStern { PI } else { 0.0 };
                let yaw = self.yaw;
                let turn = angle(wanted - yaw) * eases(3.0);
                self.yaw = (yaw + turn).rem_euclid(TAU);
                if self.is_stuck(world) {
                    self.yaw = yaw;
                }
            }
            return felt;
        }
        let local = Quat::from_rotation_y(self.yaw) * to;
        let section = (local.z + self.len() as f32 / 2.0).floor().clamp(0.0, self.len() as f32 - 1.0) as usize;
        let touches = local.x.abs() < self.sections[section].width as f32 / 2.0 + 0.3
            && local.z.abs() < self.len() as f32 / 2.0 + 0.3
            && to.y.abs() < 1.2;
        let step = player.moved().with_y(0.0);
        // Who jumps wants to get in.
        let pushes = !player.seated && !player.aboard && !jumps && (player.on_ground || player.in_water(world));
        if touches && pushes && step.dot(across) < 0.0 {
            self.go(world, step.clamp_length_max(FASTEST));
            return felt;
        }
        0.0
    }

    /// Move across the ground, or the water, and up onto what's in the way.
    fn go(&mut self, world: &World, by: Vec3) {
        for axis in [0, 2] {
            let moved = self.free_distance(world, axis, by[axis]);
            if moved != by[axis] && (self.on_ground || self.afloat) {
                let low = self.pos;
                self.pos.y += self.free_distance(world, 1, CLIMBS);
                let further = self.free_distance(world, axis, by[axis]);
                if further.abs() > moved.abs() {
                    self.pos.go(axis, further);
                    self.pos.y += self.free_distance(world, 1, low.y - self.pos.y);
                    self.ease_up(self.pos.y - low.y);
                    continue;
                }
                self.pos = low;
            }
            self.pos.go(axis, moved);
        }
    }

    /// How far along a ray it's hit, and where.
    fn hit(&self, from: Point, direction: Vec3) -> Option<(f32, BoatPart)> {
        let back = self.turn(self.yaw).inverse();
        let (from, direction) = (back * (from - self.pos - Vec3::Y * self.lift), back * direction);
        self.boxes()
            .into_iter()
            .filter_map(|(part, min, max)| Some((Part { min, max, capped: false }.hit(from, direction)?.0, part)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// All that can be hit of it, and where that is before it's turned.
    pub(crate) fn boxes(&self) -> Vec<(BoatPart, Vec3, Vec3)> {
        let mut boxes = Vec::new();
        for (i, s) in self.sections.iter().enumerate() {
            let (z, half) = (self.along(i), s.width as f32 / 2.0);
            let mut add = |part, x: [f32; 2], y: [f32; 2], deep: f32| {
                boxes.push((part, Vec3::new(x[0], y[0], z - deep), Vec3::new(x[1], y[1], z + deep)));
            };
            add(BoatPart::Side(i), [-0.12, 0.12], [0.0, 0.2], 0.5);
            if s.width == 0 {
                continue;
            }
            // Ribs are thinner than a hull.
            let deep = if s.hull.is_some() { 0.5 } else { 0.2 };
            add(BoatPart::Side(i), [-half, 0.12 - half], [0.0, DEPTH], deep);
            add(BoatPart::Side(i), [half - 0.12, half], [0.0, DEPTH], deep);
            add(BoatPart::Side(i), [-half, half], [0.0, FLOOR - 0.01], deep);
            for n in 0..s.width {
                let x = self.room_at(i, n).x;
                add(BoatPart::Floor(i, n), [x - APART / 2.0, x + APART / 2.0], [0.0, FLOOR], deep);
                let small = CRATE_SIZE / 2.0;
                match &s.room[n] {
                    Some(Fitting::Crate(_)) => {
                        add(BoatPart::Fitting(i, n), [x - small, x + small], [FLOOR, FLOOR + CRATE_SIZE], small);
                    }
                    Some(Fitting::Seat) if self.rowers.iter().all(|r| r.1 != (i, n)) => {
                        add(BoatPart::Fitting(i, n), [x - 0.35, x + 0.35], [FLOOR, 0.42], 0.25);
                    }
                    _ => {}
                }
            }
        }
        boxes
    }

    /// How wide a section's ribs can be at most. The ends are narrow, and each is at most a block wider than the one
    /// beside it, also where there are no ribs yet: else the boat couldn't be finished.
    fn most(&self, section: usize) -> usize {
        let from_end = section.min(self.len() - 1 - section);
        WIDEST.min(from_end + 1)
    }

    /// Whether a section can have ribs this wide.
    fn fits(&self, section: usize, width: usize) -> bool {
        let beside = [section.checked_sub(1), Some(section + 1)].into_iter().flatten();
        let mut widths = beside.filter_map(|i| self.sections.get(i)).map(|s| s.width).filter(|&w| w > 0);
        width <= self.most(section) && (width == 0 || widths.all(|w| w.abs_diff(width) <= 1))
    }

    /// How wide a section's ribs would be with more, if it can have more. If it would be too narrow beside the others
    /// with one, it's as many as it takes.
    fn wider(&self, section: usize) -> Option<usize> {
        (self.sections[section].width + 1..=WIDEST).find(|&width| self.fits(section, width))
    }

    /// Why a section can't have more ribs, if it can't.
    fn narrow_because(&self, section: usize) -> Option<&'static str> {
        let width = self.sections[section].width;
        match width {
            _ if self.wider(section).is_some() => None,
            0 if self.is_end(section) => Some("the ribs beside it are too wide"),
            0 => Some("the ribs beside it are too uneven"),
            _ if self.is_end(section) => Some("the ends can't be wider"),
            WIDEST.. => Some("already as wide as can be"),
            _ if width >= self.most(section) => Some("too near the end to be wider"),
            _ => Some("widen the ribs beside it first"),
        }
    }

    /// Where the middle of a section is in the world, if it doesn't lean.
    fn middle_of(&self, section: usize) -> Point {
        self.pos + self.forward() * -self.along(section)
    }

    /// Whether a section of it is right here.
    fn has_section_at(&self, p: Point) -> bool {
        (0..self.len()).map(|s| self.middle_of(s) - p).any(|d| d.with_y(0.0).length() < 0.5 && d.y.abs() < HEIGHT)
    }

    /// Swap its bow and stern. Everything stays where it is.
    fn turn_around(&mut self) {
        self.yaw = (self.yaw + PI).rem_euclid(TAU);
        let widths: Vec<_> = self.sections.iter().map(|s| s.width).collect();
        for (_, (s, n)) in &mut self.rowers {
            (*s, *n) = (widths.len() - 1 - *s, widths[*s] - 1 - *n);
        }
        for s in &mut self.sections {
            s.room[..s.width].reverse();
        }
        self.sections.reverse();
        self.lean = -self.lean;
    }

    /// Whether another frame is in line with this one, and starts right where this one ends.
    fn meets(&self, other: &Boat, at_bow: bool) -> bool {
        let next = self.next(at_bow);
        let is_next = |s: usize| {
            let d = other.middle_of(s) - next;
            d.with_y(0.0).length() < 0.25 && d.y.abs() < HEIGHT
        };
        let in_line = other.is_bare() || self.forward().dot(other.forward()).abs() > 0.99;
        in_line && !other.is_whole() && self.len() + other.len() <= LONGEST && (is_next(0) || is_next(other.len() - 1))
    }

    /// Make another frame that it `meets` a part of it.
    fn join(&mut self, mut other: Boat, at_bow: bool) {
        if !other.is_bare() && self.forward().dot(other.forward()) < 0.0 {
            other.turn_around();
        }
        let (len, more) = (self.len(), other.len());
        let pos = self.pos + (other.pos - self.pos) * more as f32 / (len + more) as f32;
        // On the higher ground of the two.
        self.pos = pos.with_y(self.pos.y.max(other.pos.y));
        self.water = self.water.max(other.water);
        let (moved, by) = if at_bow { (&mut self.rowers, more) } else { (&mut other.rowers, len) };
        moved.iter_mut().for_each(|(_, (s, _))| *s += by);
        self.rowers.append(&mut other.rowers);
        let at = if at_bow { 0 } else { len };
        self.sections.splice(at..at, other.sections);
        self.hold_still();
    }

    /// Where the next piece of keel would go at an end.
    fn next(&self, at_bow: bool) -> Point {
        let way = if at_bow { self.forward() } else { -self.forward() };
        self.pos + way * (self.len() as f32 + 1.0) / 2.0
    }

    /// Add a piece of keel. Returns whether there's room.
    fn lengthen(&mut self, world: &World, at_bow: bool) -> bool {
        let pos = self.next(at_bow);
        let body =
            Body { pos: pos + Vec3::Y * GAP, width: WIDTH, height: 0.4, in_snow: InSnow::Solid, fits_flaps: false };
        if self.len() >= LONGEST || !body.touched(&world.chunks).is_empty() {
            return false;
        }
        let at = if at_bow { 0 } else { self.len() };
        let by = (pos - self.pos) / (self.len() + 1) as f32;
        self.pos += by;
        self.sections.insert(at, Section::default());
        if at_bow {
            self.rowers.iter_mut().for_each(|(_, (s, _))| *s += 1);
        }
        self.hold_still();
        true
    }

    /// Remove the piece of keel at an end.
    fn shorten(&mut self, at_bow: bool) {
        let way = if at_bow { -self.forward() } else { self.forward() };
        self.sections.remove(if at_bow { 0 } else { self.len() - 1 });
        self.pos += way / 2.0;
        self.hold_still();
    }

    /// The items that a piece at a section would be taken off as, if it can be.
    fn removable(&self, i: usize) -> Option<(Item, u32)> {
        let s = &self.sections[i];
        match s.hull {
            _ if !s.is_empty() => None,
            // One of them is in shreds: a patch is one too.
            Some(Hull::Torn) => Some((Item::HidePanel, s.width.saturating_sub(1) as u32)),
            Some(hull) => Some((hull.panel(), s.width as u32)),
            // All of them, if it would be too narrow beside the others.
            None if s.width > 0 => Some((Item::Ribs, if self.fits(i, s.width - 1) { 1 } else { s.width as u32 })),
            None if self.is_end(i) => {
                // What's at the end then has to be empty, and the others narrow enough for where they are then.
                let mut rest: Vec<_> = self.sections.iter().collect();
                if i > 0 {
                    rest.reverse();
                }
                let is_narrow = rest.iter().enumerate().all(|(from_end, s)| s.width <= from_end.max(1));
                (is_narrow && rest.get(1).is_none_or(|n| n.is_empty())).then_some((Item::Keel, 1))
            }
            None => None,
        }
    }

    /// Where food is in it.
    pub(crate) fn food(&self) -> Option<(usize, usize)> {
        let is_crate = |f: &Option<Fitting>| matches!(f, Some(Fitting::Crate(l)) if l.food().is_some());
        let found = |(i, s): (usize, &Section)| Some((i, s.room.iter().position(is_crate)?));
        self.sections.iter().enumerate().find_map(found)
    }

    pub(crate) fn room_cell(&self, (section, n): (usize, usize)) -> IVec3 {
        (self.place(self.room_at(section, n)) + Vec3::Y * 0.1).floor().as_ivec3()
    }

    pub(crate) fn loaded_mut(&mut self, section: usize, n: usize) -> Option<&mut Loaded> {
        match self.sections.get_mut(section)?.room.get_mut(n)? {
            Some(Fitting::Crate(loaded)) => Some(loaded),
            _ => None,
        }
    }

    pub(crate) fn loaded(&self, section: usize, n: usize) -> Option<&Loaded> {
        match self.sections.get(section)?.room.get(n)? {
            Some(Fitting::Crate(loaded)) => Some(loaded),
            _ => None,
        }
    }

    /// What's in its crates.
    pub(crate) fn stored_mut(&mut self) -> impl Iterator<Item = &mut Stored> {
        self.sections.iter_mut().flat_map(|s| s.room.iter_mut().flatten()).filter_map(|f| match f {
            Fitting::Crate(loaded) => loaded.stored.as_mut(),
            Fitting::Seat => None,
        })
    }

    /// Blocks of its room that nothing is in yet.
    fn free_room(&self) -> impl Iterator<Item = (usize, usize)> {
        let inside = (0..self.len()).filter(|&i| !self.is_end(i) && self.sections[i].hull.is_some());
        let room = inside.flat_map(|i| (0..self.sections[i].width).map(move |n| (i, n)));
        room.filter(|&(i, n)| self.sections[i].room[n].is_none())
    }
}

impl Sim {
    /// Keep the player from falling through a boat that they're over, or let them get up into it. Call it after they
    /// moved.
    pub(crate) fn step_into_boat(&mut self) {
        let was_aboard = std::mem::take(&mut self.entities.me.player.aboard);
        let Person { player, doing, .. } = &mut *self.entities.me;
        let swims = !was_aboard && player.in_water(&self.around.world);
        let reach = match () {
            // Onto a crate.
            _ if was_aboard => CRATE_SIZE + 0.1,
            _ if !swims => STEP,
            _ if doing.jump => CLIMBS_IN,
            _ => 0.0,
        };
        // Not one that's far over them.
        let gets_to = |deck: &f32| deck + GAP - player.pos.y <= reach || player.previous_pos.y >= *deck;
        let decks = self.entities.boats.iter().filter_map(|b| b.deck(player.pos)).filter(gets_to);
        let Some(deck) = decks.max_by(f32::total_cmp).filter(|_| !player.seated) else { return };
        let up = deck + GAP - player.pos.y;
        let rises = player.velocity.y > 0.0 && !swims;
        if up < 0.0 || rises {
            player.aboard = was_aboard && -up < JUMPS;
            return;
        }
        if player.free_distance(&self.around.world, 1, up) < up {
            return;
        }
        player.pos.y += up;
        player.rise += (player.pos.y - player.previous_pos.y).max(0.0);
        if !player.on_ground && player.velocity.y < 0.0 {
            player.fell = height_for(player.velocity.y);
        }
        player.velocity.y = 0.0;
        (player.on_ground, player.aboard) = (true, true);
    }

    pub(crate) fn tick_boats(&mut self) {
        self.each_up(|sim| {
            let leaves =
                sim.entities.me.sleep.is_some() || sim.rides_into_water() || sim.lost_chair() || sim.lost_mount();
            if leaves && sim.entities.me.player.seated {
                sim.leave_seat();
            }
        });
        self.each(Self::ride);
        for i in 0..self.entities.boats.len() {
            let boat = &self.entities.boats[i];
            let (mut bears, mut standing, mut input) = (Vec::new(), Vec::new(), Input::default());
            for someone in self.everyone() {
                let player = someone.player;
                let seat = boat.seat_of(someone.id).map(|(s, n)| boat.room_at(s, n));
                let stood = boat.local(player.pos);
                let rides = player.aboard && boat.deck(player.pos).is_some_and(|y| (y - player.pos.y).abs() < JUMPS);
                if rides {
                    standing.push((someone.id, stood));
                }
                let at = seat.or(rides.then_some(stood));
                bears.extend(at.map(|at| (at, someone.inventory.weight_with_body())));
                if seat.is_some() && someone.is_up {
                    input.walk += someone.input.walk;
                    input.run |= someone.input.run;
                }
            }
            // Two don't go any faster than one.
            input.walk = input.walk.clamp(Vec2::NEG_ONE, Vec2::ONE);
            let boat = &mut self.entities.boats[i];
            if !standing.is_empty() {
                boat.dragged = None;
            }
            boat.bears_players = bears;
            let (is_free, torn) = boat.tick(&self.around.world, &input);
            if is_free {
                self.each_up(|sim| {
                    sim.entities.me.player.pull += sim.entities.boats[i].drag(
                        &sim.around.world,
                        sim.entities.me.id,
                        &sim.entities.me.player,
                        sim.entities.me.doing.jump,
                    );
                });
            }
            let boat = &mut self.entities.boats[i];
            let (at, sinks) = (boat.pos, boat.water >= 1.0);
            let turned = angle(boat.yaw - boat.previous_yaw);
            if boat.stroke.is_some() {
                let before = boat.paddled;
                boat.paddled = (before + TICK / STROKE).fract();
                boat.stroke = Some(boat.paddled);
                if boat.paddled < before {
                    self.make_noise(Sound::Step(Material::Water), at);
                }
            }
            for (id, stood) in standing {
                self.as_player(id, |sim| sim.be_taken_along(i, stood));
            }
            for (id, _) in self.entities.boats[i].rowers.clone() {
                self.as_player(id, |sim| sim.entities.me.player.turn_along(turned));
            }
            if torn {
                self.make_noise(Sound::Break(Material::Leaves), at);
            }
            if sinks {
                self.spill_boat(i);
            }
        }
        self.each(Self::sit);
        if self.is_due(Job::Flatten) {
            self.flatten_grass();
        }
    }

    /// A boat that the player stands in takes them along. They stood at this point of it.
    fn be_taken_along(&mut self, i: usize, stood: Vec3) {
        let boat = &self.entities.boats[i];
        let to = boat.pos + Vec3::Y * boat.lift + Quat::from_rotation_y(-boat.yaw) * stood;
        let (by, turned) = (to - self.entities.me.player.pos, angle(boat.yaw - boat.previous_yaw));
        for axis in [1, 0, 2] {
            let free = self.entities.me.player.free_distance(&self.world, axis, by[axis]);
            self.entities.me.player.pos.go(axis, free);
        }
        self.entities.me.player.turn_along(turned);
    }

    /// Or it would be seen in boats that lie on it.
    fn flatten_grass(&mut self) {
        for body in self.entities.boats.iter().flat_map(Boat::bodies).map(|b| b.1).collect::<Vec<_>>() {
            let (lo, hi) = body.cells();
            for p in columns_between(lo, hi).map(|(x, z)| IVec3::new(x, lo.y, z)) {
                if self.world.at(p) == Some(Block::Reeds) {
                    self.world.set(p, Block::Air);
                }
                // Both halves of it.
                if let Some(grass) = self.world.at(p).filter(|b| b.is_tall_grass()) {
                    self.world.break_up(p, grass);
                    self.world.set(p, Block::Air);
                    if self.world.at(p + IVec3::Y).is_some_and(Block::is_grass_top) {
                        self.world.set(p + IVec3::Y, Block::Air);
                    }
                }
            }
        }
    }

    /// Be where the seat is, if they're in one, or in a cart or a chair, or on an animal.
    fn sit(&mut self) {
        let seat = self
            .entities
            .boats
            .iter()
            .find_map(|b| b.seat_of(self.entities.me.id).map(|(s, n)| b.place(b.room_at(s, n))));
        let in_cart = self.cart_seat();
        let seat = seat.or(in_cart).or_else(|| self.chair_seat()).or_else(|| self.saddle_seat());
        if self.lost_mount() {
            self.entities.me.player.rides = None;
        }
        // Their chair may not be loaded yet.
        self.entities.me.player.seated = seat.is_some() || self.entities.me.player.chair.is_some();
        if let Some(seat) = seat {
            self.entities.me.player.pos = seat;
            self.entities.me.player.velocity = Vec3::ZERO;
            self.entities.me.player.rise += (SITS - self.entities.me.player.rise) * eases(14.0);
            self.entities.me.player.on_ground = false;
            // Those come down hard.
            if in_cart.is_none() && self.entities.me.player.rides.is_none() {
                self.entities.me.player.fell = 0.0;
            }
        }
    }

    /// It went under: whoever and whatever is in it comes out.
    fn spill_boat(&mut self, i: usize) {
        for (id, _) in self.entities.boats[i].rowers.clone() {
            self.around.make_noise(Sound::Break(Material::Water), self.entities.boats[i].pos);
            self.as_player(id, Self::leave_seat);
        }
        for s in 0..self.entities.boats[i].len() {
            for n in 0..WIDEST {
                let boat = &mut self.entities.boats[i];
                if boat.loaded(s, n).is_none() {
                    continue;
                }
                let from = boat.place(boat.room_at(s, n)) + Vec3::Y * 0.4;
                if let Some(Fitting::Crate(loaded)) = boat.sections[s].room[n].take() {
                    self.spill_loaded(loaded, from);
                }
            }
        }
    }

    /// Where the player could stand around a point, on what's solid, and not in water.
    pub(crate) fn dry_ground(&self, around: Point) -> impl Iterator<Item = Point> {
        let is_free = |p: &Point| !Player::at(*p).is_stuck(&self.world);
        let is_dry = |p: &Point| {
            let cell = p.floor().as_ivec3();
            let below = cell - IVec3::Y;
            self.world.standing_height(below.x, below.y, below.z) == 1.0 && !self.world.has_water(cell)
        };
        let middle = Point::from(around.floor()) + Vec3::new(0.5, 0.0, 0.5);
        let cells = (-3..=3).flat_map(|x| (-1..=2).flat_map(move |y| (-3..=3).map(move |z| IVec3::new(x, y, z))));
        let near = cells.map(move |d| middle + d.as_vec3()).map(|p| {
            // On top of snow.
            let cell = p.floor().as_ivec3();
            p.with_y(cell.y as f32 + self.world.standing_height(cell.x, cell.y, cell.z).min(0.99))
        });
        near.filter(move |p| p.distance(around) < 3.5 && is_dry(p) && is_free(p))
    }

    /// Get out: onto what's solid, if there's any near. Or else stand up, unless the boat sinks.
    pub(crate) fn leave_seat(&mut self) {
        if self.leave_cart() || self.leave_chair() || self.dismount() {
            return;
        }
        let id = self.entities.me.id;
        let found = self.entities.boats.iter().enumerate().find_map(|(i, b)| Some((i, b.seat_of(id)?)));
        self.turn().give_up_seat();
        let Some((i, (s, n))) = found else { return };
        let boat = &self.entities.boats[i];
        let seat = boat.place(boat.room_at(s, n));
        let is_free = |p: &Point| {
            let player = Player::at(*p);
            !player.is_stuck(&self.world)
        };
        let dry = self.dry_ground(seat).filter(|p| !boat.overlaps(p.floor().as_ivec3()));
        let dry = dry.min_by(|a, b| a.distance(seat).total_cmp(&b.distance(seat)));
        let aside = boat.sections[s].width as f32 / 2.0 + 0.5;
        let end = boat.len() as f32 / 2.0 + 0.5;
        let wet = [(aside, boat.along(s)), (-aside, boat.along(s)), (0.0, -end), (0.0, end)];
        let wet = wet.map(|(x, z)| boat.place(Vec3::new(x, 0.0, z)) + Vec3::NEG_Y * 0.4);
        let wet = wet.into_iter().find(is_free);
        let above = (0..3).map(|y| seat + Vec3::Y * y as f32).find(is_free);
        let stands = boat.deck(seat).map(|y| seat.with_y(y)).filter(is_free).filter(|_| dry.is_none());
        self.entities.me.player.aboard = stands.is_some();
        if let Some(to) = dry.or(stands).or(wet).or(above) {
            self.entities.me.player.pos = to + Vec3::Y * GAP;
        }
        self.entities.me.player.velocity = Vec3::ZERO;
    }

    /// The boat that the player is looking at, and what of it.
    pub fn boat_in_reach(&self) -> Option<(usize, BoatPart)> {
        self.boat_before(self.target_block(), crate::hands::REACH)
    }

    /// The same, if it's what would be dug. Ice and snow are dug from under it.
    pub(crate) fn boat_to_dig(&self, target: Option<Target>, reach: f32) -> Option<(usize, BoatPart)> {
        let digs_through =
            matches!(self.entities.me.inventory.held().and_then(Item::tool), Some(Tool::Pick | Tool::Shovel));
        self.boat_before(target, reach).filter(|_| !digs_through)
    }

    /// Which boat is in front of what's behind it, if it's in reach.
    pub(crate) fn boat_before(&self, target: Option<Target>, reach: f32) -> Option<(usize, BoatPart)> {
        let (eye, direction) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let hits = self.entities.boats.iter().enumerate().filter_map(|(i, b)| Some((i, b.hit(eye, direction)?)));
        self.nearest_before(hits, target, reach)
    }

    /// Add a piece of keel to a boat, and what's on the other side of that, if it's a frame in line with it: they may be
    /// laid in any order. Returns whether there's room.
    fn lengthen_boat(&mut self, i: usize, at_bow: bool) -> bool {
        let next = self.entities.boats[i].next(at_bow);
        let is_taken = self.entities.boats.iter().enumerate().any(|(j, b)| j != i && b.has_section_at(next));
        let was_whole = self.entities.boats[i].is_whole();
        if is_taken || !self.entities.boats[i].lengthen(&self.around.world, at_bow) {
            return false;
        }
        let boat = &self.entities.boats[i];
        let met = (0..self.entities.boats.len())
            .find(|&j| j != i && !was_whole && boat.meets(&self.entities.boats[j], at_bow));
        if let Some(j) = met {
            let other = self.entities.boats.remove(j);
            self.entities.boats[if j < i { i - 1 } else { i }].join(other, at_bow);
        }
        true
    }

    /// Lay a piece of keel where the player looks: at the end of one that's there, or else a new one.
    pub(crate) fn lay_keel(&mut self, target: Target) {
        if self.entities.me.inventory.count(Item::Keel) == 0 {
            return;
        }
        let replaces = self.world.at(target.pos).is_some_and(Block::is_junk);
        let cell = if replaces { target.pos } else { target.front };
        if [target.pos, cell].into_iter().any(|p| self.is_in_the_way(p)) {
            return;
        }
        let at = cell.as_vec3() + Vec3::new(0.5, GAP, 0.5);
        let is_near = |p: Point| (p - at.into()).with_y(0.0).length() < 0.75 && (p.y - at.y).abs() < 1.1;
        for i in 0..self.entities.boats.len() {
            let yaw = self.entities.boats[i].yaw;
            let turns = if self.entities.boats[i].is_bare() { 4 } else { 1 };
            for turn in 0..turns {
                let boat = &mut self.entities.boats[i];
                boat.yaw = (yaw + turn as f32 * FRAC_PI_2).rem_euclid(TAU);
                let end = [true, false].into_iter().find(|&at_bow| is_near(boat.next(at_bow)));
                if let Some(at_bow) = end {
                    if self.lengthen_boat(i, at_bow) {
                        self.entities.me.inventory.take(Item::Keel, 1);
                        self.lay_over(cell);
                    } else {
                        self.entities.boats[i].yaw = yaw;
                    }
                    return;
                }
            }
            self.entities.boats[i].yaw = yaw;
        }
        // The ground beside a keel is in the same cell as it.
        if self.entities.boats.iter().any(|b| b.has_section_at(at.into())) {
            return;
        }
        let way = self.entities.me.player.way();
        let mut boat = Boat::at(at, heading::yaw(way.as_vec3()).rem_euclid(TAU));
        boat.sections.push(Section::default());
        boat.rise_out(&self.world);
        if !boat.is_stuck(&self.world) && self.entities.me.inventory.take(Item::Keel, 1) {
            self.lay_over(cell);
            self.entities.boats.push(boat);
        }
    }

    /// A keel was laid in this cell, in place of any junk.
    fn lay_over(&mut self, cell: IVec3) {
        self.entities.me.stats.add_of(Stat::Placed, Item::Keel.name(), 1.0);
        self.block_noise(Sound::Place, Block::Planks, cell);
        if self.world.at(cell).is_some_and(Block::is_junk) {
            self.world.set(cell, Block::Air);
        }
    }

    /// Add what's in hand to a boat, or use what's in it, or else take hold of it or let go.
    pub(crate) fn use_boat(&mut self, i: usize, part: BoatPart, pressed: bool) {
        let s = part.section();
        let held = self.entities.me.inventory.held();
        if !pressed || held.is_some_and(|item| self.add_to_boat(i, part, item)) {
            // More is taken out of a crate as long as the button is held.
            if let BoatPart::Fitting(s, n) = part
                && !pressed
                && self.entities.boats[i].loaded(s, n).is_some()
            {
                self.use_stored(
                    Holder::Boat(self.entities.boats[i].id, s, n),
                    Block::Crate,
                    self.entities.boats[i].room_cell((s, n)),
                    false,
                );
            }
            return;
        }
        if let BoatPart::Fitting(s, n) = part {
            if self.entities.boats[i].loaded(s, n).is_some() {
                let cell = self.entities.boats[i].room_cell((s, n));
                return self.use_stored(Holder::Boat(self.entities.boats[i].id, s, n), Block::Crate, cell, true);
            }
            if self.entities.boats[i].water < 1.0 {
                self.turn().let_go();
                self.turn().give_up_seat();
                self.entities.boats[i].rowers.push((self.entities.me.id, (s, n)));
                self.entities.boats[i].dragged = None;
                self.entities.me.player.seated = true;
                // They looked down at the seat.
                (self.entities.me.player.yaw, self.entities.me.player.pitch) = (self.entities.boats[i].yaw, 0.0);
            }
            return;
        }
        if self.entities.me.player.seated || !self.entities.boats[i].is_whole() {
            return;
        }
        let drops = self.entities.boats[i].dragged.is_some_and(|d| d.0 == self.entities.me.id);
        let by = if s * 2 < self.entities.boats[i].len() { Dragged::ByBow } else { Dragged::ByStern };
        self.turn().let_go();
        if !drops {
            self.entities.boats[i].dragged = Some((self.entities.me.id, by));
        }
    }

    /// Returns whether it's something that boats are built of, even if it doesn't go there.
    fn add_to_boat(&mut self, i: usize, part: BoatPart, item: Item) -> bool {
        let s = part.section();
        if item == Item::Keel {
            let at = self.entities.boats[i].room_cell((s, 0));
            if self.lengthen_boat(i, s * 2 < self.entities.boats[i].len()) {
                self.entities.me.inventory.take(item, 1);
                self.entities.me.stats.add_of(Stat::Placed, item.name(), 1.0);
                self.block_noise(Sound::Place, Block::Planks, at);
            }
            return true;
        }
        let boat = &mut self.entities.boats[i];
        let section = &boat.sections[s];
        let (bare, width) = (section.hull.is_none(), section.width);
        let added = match item {
            Item::Ribs => {
                let wider = boat.wider(s).filter(|_| bare);
                let wider = wider.filter(|w| self.entities.me.inventory.take(item, (w - width) as u32));
                boat.sections[s].width = wider.unwrap_or(width);
                wider.is_some()
            }
            Item::HidePanel | Item::WoodPanel => {
                // A patch is enough for a tear.
                let patches = section.hull == Some(Hull::Torn) && item == Item::HidePanel;
                let needed = if patches { 1 } else { width as u32 };
                let added = (patches || bare) && width > 0 && self.entities.me.inventory.take(item, needed);
                if added {
                    boat.sections[s].hull = Some(if item == Item::WoodPanel { Hull::Wood } else { Hull::Hide });
                }
                added
            }
            _ if let Some(fitting) = Fitting::of(item) => {
                let pointed = match part {
                    BoatPart::Floor(s, n) | BoatPart::Fitting(s, n) => Some((s, n)),
                    BoatPart::Side(_) => None,
                };
                let free: Vec<_> = boat.free_room().filter(|r| r.0 == s).collect();
                let room = pointed.filter(|p| free.contains(p)).or(free.first().copied());
                // An empty crate can also be put in one that's there.
                let Some((s, n)) = room else { return !matches!(part, BoatPart::Fitting(..)) };
                let added = self.entities.me.inventory.take(item, 1);
                if added {
                    boat.sections[s].room[n] = Some(fitting);
                }
                added
            }
            _ => return false,
        };
        if added {
            let at = self.entities.boats[i].room_cell((s, 0));
            let hide = item == Item::HidePanel;
            self.block_noise(Sound::Place, if hide { Block::Shrub } else { Block::Planks }, at);
        }
        true
    }

    /// Why what's in hand can't be added to the boat that the player looks at, if it's a part of one.
    pub fn boat_lacks(&self) -> Option<String> {
        let item = self.entities.me.inventory.held()?;
        let (i, part) = self.boat_in_reach()?;
        let (boat, s) = (&self.entities.boats[i], part.section());
        let section = &boat.sections[s];
        if section.hull.is_some() {
            return None;
        }
        let needed = match item {
            Item::Ribs => match boat.wider(s) {
                Some(wider) => wider - section.width,
                None => return boat.narrow_because(s).map(Into::into),
            },
            Item::HidePanel | Item::WoodPanel if section.width == 0 => return Some("needs ribs first".into()),
            Item::HidePanel | Item::WoodPanel => section.width,
            _ => return None,
        };
        let plural = if needed > 1 && item != Item::Ribs { "s" } else { "" };
        (self.entities.me.inventory.count(item) < needed as u32)
            .then(|| format!("needs {needed} {}{plural}", item.name()))
    }

    /// How long it takes to take off what's pointed at, in seconds.
    pub(crate) fn dismantling_time(&self, i: usize, part: BoatPart) -> f32 {
        let boat = &self.entities.boats[i];
        let possible = match part {
            BoatPart::Fitting(..) => true,
            // Not from under themselves.
            _ => boat.rowers.is_empty() && boat.removable(part.section()).is_some(),
        };
        match part {
            _ if !possible => f32::INFINITY,
            BoatPart::Fitting(..) => TAKES,
            // A click is enough.
            _ if matches!(boat.removable(part.section()), Some((Item::Ribs, _))) => TICK,
            _ => TAKES,
        }
    }

    /// Take off what's pointed at. Returns whether that's done.
    pub(crate) fn dismantle(&mut self, i: usize, part: BoatPart) -> bool {
        let s = part.section();
        let boat = &self.entities.boats[i];
        let from = boat.place(Vec3::new(0.0, 0.5, boat.along(s)));
        match part {
            BoatPart::Fitting(s, n) => match self.entities.boats[i].sections[s].room[n].take() {
                Some(Fitting::Seat) => self.turn().drop_item(Item::Seat, Batch { rot: 0.0, count: 1 }, from),
                Some(Fitting::Crate(loaded)) => self.spill_loaded(loaded, from),
                None => return false,
            },
            _ => {
                let Some((item, count)) = boat.removable(s) else { return false };
                let boat = &mut self.entities.boats[i];
                match item {
                    Item::Keel if boat.len() == 1 => {
                        self.entities.boats.remove(i);
                    }
                    Item::Keel => boat.shorten(s == 0),
                    Item::Ribs => boat.sections[s].width -= count as usize,
                    _ => boat.sections[s].hull = None,
                }
                self.turn().drop_item(item, Batch { rot: 0.0, count }, from);
            }
        }
        self.block_noise(Sound::Break, Block::Planks, from.floor().as_ivec3());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TICK_RATE;
    use crate::food::CRATE_HOLDS;
    use crate::water::FULL;

    /// One that's finished, afloat.
    fn built(widths: &[usize], hull: Hull) -> Boat {
        let section = |&width: &usize| Section { width, hull: Some(hull), ..Section::default() };
        Boat { sections: widths.iter().map(section).collect(), afloat: true, ..Boat::at(Vec3::ZERO, 0.0) }
    }

    fn full_crate() -> Option<Fitting> {
        let log = Item::Block(Block::SpruceLog);
        let mut stored = Stored::new(log);
        stored.pile.add(Batch { rot: 0.0, count: (CRATE_HOLDS / log.weight()) as u32 });
        Some(Fitting::Crate(Loaded { stored: Some(stored), ..Default::default() }))
    }

    #[test]
    fn long_narrow_light_ones_are_fastest() {
        // With someone in it who carries this much.
        let fast = |widths: &[usize], carries: f32| {
            let mut boat = built(widths, Hull::Wood);
            boat.bears_players = vec![(boat.room_at(widths.len() - 2, 0), 20.0 + carries)];
            boat.top_speed()
        };
        let canoe = fast(&[1; 8], 0.0);
        assert!(canoe > 10.0, "{canoe}");
        for slower in [fast(&[1; 4], 0.0), fast(&[1, 2, 3, 4, 4, 3, 2, 1], 0.0), fast(&[1; 8], 60.0)] {
            assert!(slower < canoe, "{slower} and {canoe}");
        }
    }

    #[test]
    fn uneven_loads_lean_and_only_tip_if_its_overdone() {
        let load = |crates: std::ops::RangeInclusive<usize>| {
            let mut boat = built(&[1, 2, 2, 2, 2, 2, 1], Hull::Wood);
            crates.for_each(|i| boat.sections[i].room[1] = full_crate());
            (boat.leans_to().x, boat.tips())
        };
        let (leans, tips) = load(2..=2);
        assert!(leans > 0.02 && !tips, "{leans}");
        assert_eq!(load(1..=5), (TIPPED, true));
    }

    #[test]
    fn heavier_ones_are_dragged_slower() {
        let dragged = |hull, crates: usize| {
            let mut boat = built(&[1; 5], hull);
            (1..=crates).for_each(|i| boat.sections[i].room[0] = full_crate());
            crate::load::speed(boat.weight() * ON_GROUND)
        };
        let fast = [dragged(Hull::Hide, 0), dragged(Hull::Wood, 0), dragged(Hull::Wood, 1), dragged(Hull::Wood, 3)];
        assert!(fast.is_sorted_by(|a, b| *a > *b + 0.01) && fast[3] > 0.05, "{fast:?}");
    }

    #[test]
    fn only_frames_that_fit_together_are_joined() {
        let frame = |len| Boat { sections: vec![Section::default(); len], ..Boat::at(Vec3::ZERO, 0.0) };
        // Whether a frame of this many pieces meets another right behind it.
        let meets = |len: usize, mut other: Boat| {
            let frame = frame(len);
            other.pos = frame.next(false) + Vec3::Z * (other.len() as f32 - 1.0) / 2.0;
            frame.meets(&other, false)
        };
        assert!(meets(5, frame(5)) && !meets(6, frame(5)), "longer than a boat can be");
        assert!(meets(4, frame(3)) && !meets(4, built(&[1; 3], Hull::Wood)), "it's finished");
    }

    #[test]
    fn it_says_why_ribs_cannot_be_wider() {
        for (widths, i, why) in [
            ([1; 7], 3, None),
            ([1; 7], 0, Some("the ends can't be wider")),
            ([1, 1, 1, 2, 1, 1, 1], 3, Some("widen the ribs beside it first")),
            ([1, 2, 3, 4, 3, 2, 1], 3, Some("already as wide as can be")),
            ([0, 2, 0, 0, 0, 0, 0], 1, Some("too near the end to be wider")),
            ([0, 3, 3, 3, 3, 2, 1], 0, Some("the ribs beside it are too wide")),
            ([1, 1, 0, 4, 3, 2, 1], 2, Some("the ribs beside it are too uneven")),
        ] {
            assert_eq!(built(&widths, Hull::Wood).narrow_because(i), why, "{widths:?}");
        }
    }

    #[test]
    fn frames_can_be_finished_however_ribs_go_on_and_keels_come_off() {
        let bare = |len| Boat { sections: vec![Section::default(); len], ..Boat::at(Vec3::ZERO, 0.0) };
        let widths = |boat: &Boat| boat.sections.iter().map(|s| s.width).collect::<Vec<_>>();
        // Put on as many as go there, one section after the other.
        let widen = |boat: &mut Boat, order: &mut dyn Iterator<Item = usize>| {
            for i in order {
                while let Some(width) = boat.wider(i) {
                    boat.sections[i].width = width;
                }
            }
        };
        for len in 3..=LONGEST {
            for first in 0..len {
                let mut boat = bare(len);
                // The ends last.
                widen(&mut boat, &mut (0..len).map(|i| (first + i) % len).filter(|&i| i > 0 && i + 1 < len));
                (0..len).for_each(|_| widen(&mut boat, &mut (0..len)));
                assert!(boat.sections.iter().all(|s| s.width > 0), "{first}: {:?}", widths(&boat));
            }
        }
        let mut boat = bare(7);
        boat.sections[2].width = 3;
        assert_eq!(boat.removable(0), None, "it would be too wide beside the end");
        assert_eq!(boat.removable(6), Some((Item::Keel, 1)));
        boat.sections[2].width = 2;
        assert_eq!(boat.removable(0), Some((Item::Keel, 1)));
    }

    #[test]
    fn keels_take_the_place_of_junk_but_not_of_what_is_worth_having() {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::Stone);
        }
        sim.entities.me.inventory.add(Item::Keel, 2);
        for (block, laid) in [(Block::CopperNugget, false), (Block::LooseDirt, true)] {
            sim.world.set(p, block);
            // At it, and at the ground under it.
            sim.lay_keel(Target { pos: p, front: p + IVec3::Y });
            sim.lay_keel(Target { pos: p - IVec3::Y, front: p });
            let left = if laid { Block::Air } else { block };
            assert_eq!((sim.entities.boats.len(), sim.world.at(p)), (usize::from(laid), Some(left)), "{block:?}");
        }
        assert_eq!(sim.entities.boats[0].pos.floor().as_ivec3(), p);
    }

    /// One that has settled in water this deep, with these weights in it, and the lowest that its sides were over the
    /// water until it began to sink, if it did.
    fn settled(widths: &[usize], depth: i32, loads: &[(Vec3, f32)]) -> (Boat, f32) {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
            for y in -4..0 {
                sim.world.set(p + IVec3::new(x, y, z), if y < -depth { Block::Stone } else { Block::Water });
            }
        }
        let top = p.y as f32 - 1.0 + sim.world.fill(p - IVec3::Y);
        let pos = Vec3::new(0.5, top - 0.3, 0.5);
        let mut boat = Boat { entity: Entity::at(pos), bears_players: loads.to_vec(), ..built(widths, Hull::Wood) };
        let mut lowest = f32::MAX;
        for _ in 0..30 * TICK_RATE as u32 {
            boat.tick(&sim.world, &Input::default());
            if boat.water >= 1.0 {
                break;
            }
            let rim = (0..boat.len()).flat_map(|i| boat.rim(i)).flat_map(|p| [p, p.with_x(-p.x)]);
            lowest = rim.map(|p| boat.place(p).y - top).fold(lowest, f32::min);
        }
        (boat, lowest)
    }

    #[test]
    fn they_sink_once_a_side_is_under_water_and_not_before() {
        const WIDE: [usize; 5] = [1, 2, 2, 2, 1];
        const LONG: [usize; 10] = [1; 10];
        let at = |x: f32, z: f32, weight: f32| (Vec3::new(x, FLOOR, z), weight);
        for (what, widths, loads, sinks) in [
            ("nothing", &WIDE[..], vec![], false),
            ("level", &WIDE, vec![at(0.0, 0.0, 150.0)], false),
            ("level, too much", &WIDE, vec![at(0.0, 0.0, 330.0)], true),
            ("a bit to the right", &WIDE, vec![at(0.4, 0.0, 60.0)], false),
            // Less than it bears, but it leans.
            ("right", &WIDE, vec![at(0.0, 0.0, 130.0), at(0.4, 0.0, 60.0), at(0.4, 1.0, 60.0)], true),
            ("left", &WIDE, vec![at(0.0, 0.0, 130.0), at(-0.4, 0.0, 60.0), at(-0.4, 1.0, 60.0)], true),
            ("stern", &LONG, vec![at(0.0, 3.0, 250.0)], true),
            ("bow", &LONG, vec![at(0.0, -3.0, 250.0)], true),
            ("as much, level", &LONG, vec![at(0.0, 0.0, 250.0)], false),
            // It rolls over.
            ("all on a side", &WIDE, vec![at(0.9, 0.0, 40.0), at(0.9, 1.0, 40.0), at(0.9, -1.0, 40.0)], true),
        ] {
            let (boat, lowest) = settled(widths, 4, &loads);
            let burden = boat.burden();
            assert_eq!(boat.water >= 1.0, sinks, "{what}: {burden}, {lowest}");
            assert_eq!(lowest < 0.0, sinks, "{what} looks like it: {burden}, {lowest}");
            assert_eq!(burden > 1.0, what == "level, too much", "{what}: {burden}");
        }
    }

    #[test]
    fn overloaded_ones_that_lie_on_the_bottom_stay_dry_if_their_sides_stick_out() {
        // A cell of water isn't quite full, and stones under it hold the boat up.
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::Stone);
            sim.world.set(p + IVec3::new(x, 0, z), Block::Water);
            sim.world.set_fill(p + IVec3::new(x, 0, z), Some(5));
        }
        let pos = p.as_vec3() + Vec3::new(0.5, 0.1, 0.5);
        let mut boat =
            Boat { entity: Entity::at(pos), bears_players: vec![(Vec3::ZERO, 200.0)], ..built(&[1; 3], Hull::Wood) };
        (0..20 * TICK_RATE as u32).for_each(|_| _ = boat.tick(&sim.world, &Input::default()));
        assert!(boat.burden() > 1.0 && boat.on_ground);
        assert_eq!(boat.water, 0.0);
    }

    #[test]
    fn it_floats_in_the_water_over_slabs() {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        let mut over = |block: Block, fill: u8, up: f32| {
            for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
                sim.world.set_soaked(p + IVec3::new(x, 0, z), block, Some(fill));
            }
            let boat = Boat { entity: Entity::at(p.as_vec3() + Vec3::new(0.5, up, 0.5)), ..built(&[1; 3], Hull::Wood) };
            boat.surface(&sim.world)
        };
        assert_eq!(over(Block::Slab, 14, 0.8), Some((p.y as f32 + 0.875, true)));
        // Not on what's higher than the water.
        assert_eq!((over(Block::Slab, 2, 0.5), over(Block::TopSlab, 14, 1.0)), (None, None));
    }

    #[test]
    fn it_gets_on_top_of_ice_that_forms_around_it_and_slides_over_that() {
        for (block, high) in [(Block::Air, 1.0), (Block::Slab, FULL)] {
            let mut sim = crate::made::sim(1, 1);
            let p = IVec3::Y * (crate::made::GROUND + 20);
            let cells = || (-4..=4).flat_map(|x| (-4..=4).map(move |z| p + IVec3::new(x, 0, z)));
            for cell in cells() {
                sim.world.set(cell - IVec3::Y, Block::Stone);
                sim.world.set(cell, Block::Water);
                if block != Block::Air {
                    sim.world.set_soaked(cell, block, Some(14));
                }
            }
            let start = p.as_vec3() + Vec3::new(0.5, 0.8, 0.5);
            let mut boat = Boat { entity: Entity::at(start), ..built(&[1; 3], Hull::Hide) };
            let mut settle = |ice: Block| {
                cells().for_each(|cell| sim.world.freeze(cell, ice));
                for _ in 0..2 * TICK_RATE as u32 {
                    let seen = boat.drawn(1.0).0.y;
                    boat.tick(&sim.world, &Input::default());
                    let [from, to] = [0.0, 1.0].map(|t| (boat.drawn(t).0.y - seen).abs());
                    assert!(from.max(to) < 0.2, "{block:?}, {ice:?}: it doesn't jump, {from}, {to}");
                }
                (boat.place(Vec3::ZERO).y - p.y as f32, boat.afloat)
            };
            let floats = settle(Block::Water);
            assert!(floats.0 < FULL && floats.1, "{block:?}: {floats:?}");
            assert_eq!(settle(Block::ThinIce), floats, "{block:?}: thin ice doesn't carry it");
            let (up, afloat) = settle(Block::Ice);
            assert!((up - high).abs() < 0.02 && !afloat, "{block:?}: {up}");
            let before = boat.pos;
            boat.go(&sim.world, Vec3::X * FASTEST);
            assert!((boat.pos - before).x > 0.9 * FASTEST, "{block:?}");
            assert_eq!(boat.friction(&sim.world), ON_SNOW, "{block:?}");
        }
    }

    #[test]
    fn ice_does_not_lift_it_through_a_dock() {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        let cells = || (-4..=4).flat_map(|x| (-4..=4).map(move |z| p + IVec3::new(x, 0, z)));
        for cell in cells() {
            sim.world.set(cell - IVec3::Y, Block::Stone);
            sim.world.set(cell, Block::Water);
        }
        let mut lies = |over: Block, snow: u8, up: f32| {
            cells().for_each(|cell| sim.world.freeze(cell, Block::Water));
            cells().for_each(|cell| sim.world.set(cell + IVec3::Y, over));
            cells().for_each(|cell| sim.world.bury(cell + IVec3::Y, snow));
            let start = p.as_vec3() + Vec3::new(0.5, up, 0.5);
            let mut boat = Boat { entity: Entity::at(start), ..built(&[1; 3], Hull::Wood) };
            cells().for_each(|cell| sim.world.freeze(cell, Block::ThickIce));
            (0..TICK_RATE as u32).for_each(|_| _ = boat.tick(&sim.world, &Input::default()));
            boat.pos.y - p.y as f32
        };
        assert!(lies(Block::Air, 0, 0.5) >= 1.0);
        assert!(lies(Block::TopSlab, 0, 0.5) < 0.6, "there's no room under that");
        assert!(lies(Block::Slab, 3, 0.05) < 0.1, "nor with snow on it");
        for built in [Block::PackedSnow, Block::IceBlock] {
            assert!(lies(built, 0, 0.05) < 0.1, "{built:?}");
        }
    }

    #[test]
    fn it_is_drawn_on_top_of_loose_snow() {
        let mut sim = crate::made::sim(1, 1);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::Stone);
            sim.world.pile(p + IVec3::new(x, -1, z), 6);
        }
        let start = p.as_vec3() + Vec3::new(0.5, 0.1, 0.5);
        let mut boat = Boat { entity: Entity::at(start), ..built(&[1; 3], Hull::Wood) };
        (0..2 * TICK_RATE as u32).for_each(|_| _ = boat.tick(&sim.world, &Input::default()));
        let up = boat.place(Vec3::ZERO).y - p.y as f32;
        assert!((up - 0.75).abs() < 0.02, "{up}");
        assert!(boat.lift > 0.1, "it sinks in, but isn't drawn that way");
    }

    #[test]
    fn ice_around_a_block_tears_hide_as_other_ice_does() {
        let tears = |block: Block, ice: Block| {
            let mut sim = crate::made::sim(1, 1);
            sim.world.prepare(0, 0);
            let p = IVec3::new(8, crate::made::GROUND + 20, 8);
            sim.world.set(p, Block::Water);
            sim.world.set(p, block);
            sim.world.freeze(p, ice);
            let mut boat =
                Boat { entity: Entity::at(p.as_vec3() + Vec3::new(3.0, 0.3, 0.5)), ..built(&[1], Hull::Hide) };
            (0..120).any(|_| {
                boat.drift = Vec3::NEG_X * 3.0;
                boat.advance(&sim.world)
            })
        };
        for block in [Block::Water, Block::Ladder, Block::Fence] {
            assert!(tears(block, Block::Ice), "{block:?}");
        }
        assert!(!tears(Block::Ladder, Block::Water));
    }

    #[test]
    fn a_patch_gives_no_more_panels_than_it_took() {
        let panels = |width: usize, hull: Hull| built(&[width], hull).removable(0).map(|(_, count)| count);
        for width in 1..=4 {
            assert_eq!(panels(width, Hull::Torn).map(|n| n + 1), panels(width, Hull::Hide));
        }
    }
}
