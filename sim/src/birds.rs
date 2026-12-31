//! Birds: they fly up into trees, to sleep and from whatever scares them, and come down to eat. On cold nights,
//! grouse sleep under the snow. Jays warn of danger.

use crate::animals::{Animal, Kind};
use crate::body::{GAP, cells_between};
use crate::chunk::{ChunkPos, SIZE};
use crate::generate::Tree;
use crate::hands::march;
use crate::herding;
use crate::noise::Random;
use crate::paths::{Aim, LOOKS_QUICKLY, along};
use crate::ranks::Sorts;
use crate::senses::Creature;
use crate::torus::off;
use crate::{Block, Flat, Material, Point, Sim, Sound, TICK, World, eases};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// How far it flies, in blocks: the least and the most, and the same if it's scared.
const FLIES: (f32, f32) = (6.0, 20.0);
const FLEES: (f32, f32) = (14.0, 32.0);
/// How far to a side of straight away from what scared it, in radians.
const ASIDE: f32 = 0.9;
/// How many places it considers.
const PLACES: u32 = 40;
/// How many blocks over the ground a bird in a tree is, at least.
const ALOFT: i32 = 3;
/// Seconds between making sure that nothing is in its way.
const CHECKS: f32 = 0.5;
/// How close it comes to where it turns before it flies on, and how far ahead on its way it aims, in blocks.
const FLIES_BY: f32 = 0.6;
const AHEAD: f32 = 1.5;
/// Seconds that it stays in a tree, and on the ground.
const SITS: (f32, f32) = (8.0, 30.0);
const FEEDS: (f32, f32) = (30.0, 90.0);
/// The most seconds until a bird that just turned up first flies.
pub(crate) const UNTIL_FLIGHT: f32 = 30.0;
/// With this much food in it, it goes from tree to tree.
const CONTENT: f32 = 0.9;
/// How far its mother gets before a chick flies after her, in blocks.
const LEFT_BEHIND: f32 = 12.0;
/// Seconds between the calls of a bird.
const CALLS: (f32, f32) = (8.0, 30.0);
/// The same for owls and eagles.
const RAPTOR_CALLS: (f32, f32) = (10.0, 45.0);
/// The most seconds until a bird that just turned up first calls.
pub(crate) const UNTIL_CALL: f32 = 20.0;
/// How far off a jay's scream alarms others, in blocks.
const ALARMS: f32 = 30.0;
/// Seconds that it alarms them for.
const ALARMED: f32 = 5.0;
/// Seconds between the screams of a jay while it sees a wolf, a bear, a dragon, or an owl or eagle in the air.
const SCREAMS: (f32, f32) = (8.0, 15.0);
/// It screams once at the player, or an owl or eagle that sits, and again only if it hasn't seen any for this many seconds.
const USED_TO: f32 = 120.0;
/// Grouse sleep under the snow when it's colder than this, in °C.
const COLD: f32 = -5.0;
/// How far under the top of the snow they are, in blocks: it has to be that deep.
const UNDER: f32 = 0.75;
/// How near the player they don't go to sleep there, in blocks.
const SHUNS: f32 = 10.0;

/// How much shorter a songbird stays in one place than others.
const FIDGETS: f32 = 0.5;
/// How likely a songbird in a tree goes on to another, rather than to the ground.
const STAYS_UP: f32 = 0.7;
/// How far off a songbird first looks for trees where none is in reach, in blocks. It looks twice as far each time, over all
/// loaded land.
const LOOKS_FOR_TREES: i32 = 2 * FLIES.1 as i32;
/// Seconds that it rests on the ground on its way there.
const RESTS: (f32, f32) = (2.0, 6.0);
/// How many flights ahead it looks for ground to land on, as there may be water in between.
const HOPS: u32 = 5;
/// Seconds until it tries again, a bit to a side, if there was nowhere to land.
const TRIES_AGAIN: f32 = 2.0;

/// A jay's scream, or how one of a herd warns the others in it.
pub(crate) struct Alarm {
    pub at: Point,
    /// Where the danger is.
    pub danger: Point,
    /// Whether tame ones don't mind it: see `Creature::is_friend_of_tame`.
    pub spares_tame: bool,
    /// Which herd it's for, if it isn't for all.
    pub herd: Option<u32>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Flight {
    pub to: Point,
    /// Whether it's after prey.
    pub hunts: bool,
    /// Where its middle has yet to get, and where the line to the first of that starts.
    path: VecDeque<Point>,
    from: Point,
    /// Seconds since it made sure of its way.
    pub time: f32,
}

impl Flight {
    pub(crate) fn along(to: Point, from: Point, path: Vec<Point>, hunts: bool) -> Self {
        Self { to, hunts, path: path.into(), from, time: 0.0 }
    }

    /// Where it turns next, from here.
    fn next(&mut self, middle: Point) -> Point {
        while self.path.len() > 1 {
            let to = self.path[0];
            let past = (middle - to).dot(to - self.from) >= 0.0;
            if !past && middle.distance(to) > FLIES_BY {
                break;
            }
            self.from = to;
            self.path.pop_front();
        }
        self.path.front().copied().unwrap_or(middle)
    }

    /// Where to aim.
    pub(crate) fn aim(&mut self, middle: Point) -> Point {
        let next = self.next(middle);
        along(self.from, next, middle, AHEAD)
    }
}

impl Kind {
    pub fn flies(self) -> bool {
        matches!(self, Kind::Grouse | Kind::Jay | Kind::Goose | Kind::Bat) || self.is_songbird() || self.is_raptor()
    }

    pub fn is_songbird(self) -> bool {
        Self::SONGBIRDS.contains(&self)
    }

    /// The leaves of the trees that a songbird lives among. That's what decides which ones are heard where.
    pub(crate) fn lives_among(self) -> &'static [Block] {
        match self {
            Kind::GreatTit => &[Block::BirchLeaves, Block::PineLeaves, Block::LarchLeaves, Block::SpruceLeaves],
            Kind::Warbler => &[Block::BirchLeaves],
            Kind::Chaffinch => &[Block::PineLeaves, Block::LarchLeaves],
            Kind::Robin => &[Block::SpruceLeaves],
            _ => &[],
        }
    }
}

/// Which way a songbird looks for trees: to the top of one, or along a direction.
#[derive(Clone, Copy)]
enum Way {
    To(Point),
    Along(Vec2),
}

/// How far a bird gets in a flight that's going somewhere, in blocks, and then some.
const ONWARD: f32 = 20.0;

/// What a bird does that doesn't fly right now.
#[derive(Clone, Copy, PartialEq, Debug)]
enum BirdDoes {
    /// From what it fears, or was warned of.
    GetsAway,
    /// For another that sings here.
    MakesRoom,
    Nests,
    StaysUnderSnow,
    TurnsInUnderSnow,
    GoesUpToSleep,
    FollowsMother,
    /// To another tree, or down to eat.
    MovesOn,
    /// In a tree, or wherever a bird of prey is.
    Sits,
    /// On the ground, or asleep, like other prey: see `Doing`.
    GoesAbout,
}

impl BirdDoes {
    /// What it may do, from what matters the most. It can always do the last.
    fn all(scared: bool, tired: bool) -> &'static [Self] {
        use BirdDoes::*;
        match (scared, tired) {
            (false, false) => &[GetsAway, MakesRoom, Nests, FollowsMother, MovesOn, Sits, GoesAbout],
            (true, false) => &[GetsAway, FollowsMother, MovesOn, Sits, GoesAbout],
            (false, true) => &[GetsAway, MakesRoom, Nests, StaysUnderSnow, TurnsInUnderSnow, GoesUpToSleep, GoesAbout],
            (true, true) => &[GetsAway, GoesUpToSleep, GoesAbout],
        }
    }

    /// Whether it sings or calls meanwhile.
    fn has_a_voice(self) -> bool {
        matches!(self, Self::FollowsMother | Self::MovesOn | Self::Sits | Self::GoesAbout)
    }
}

/// How a bird sits, for what it does.
#[derive(Clone, Copy)]
struct Perch<'a> {
    threats: &'a [Creature],
    aloft: bool,
    under_snow: bool,
    tired: bool,
    /// What it gets away from.
    from: Option<Point>,
    /// Who sings here instead.
    rival: Option<Point>,
}

/// Whether nothing flies through a block.
pub(crate) fn stops_flight(block: Block) -> bool {
    block.is_solid() && !block.is_leaves()
}

impl World {
    /// Whether a bird can't fly through a cell. It gets through leaves.
    pub(crate) fn stops_birds(&self, p: IVec3) -> bool {
        self.at(p).is_none_or(stops_flight)
    }

    /// Whether something of this size, which is less than a block, flies straight from one point to another.
    pub(crate) fn is_open(&self, from: Point, to: Point, (width, height): (f32, f32)) -> bool {
        let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
        let half = Vec3::new(width, height, width) / 2.0 - 0.005;
        (0..8).all(|corner| {
            let side = |bit: i32| if corner & bit == 0 { -1.0 } else { 1.0 };
            let from = from + half * Vec3::new(side(1), side(2), side(4));
            !march(from, direction, distance).any(|s| self.stops_birds(s.pos))
        })
    }

    pub(crate) fn is_aloft(&self, pos: Point) -> bool {
        let p = pos.floor().as_ivec3();
        // Every bird asks in every tick, so where the ground is under it isn't looked for.
        !self.has_ground_from(p.with_y(p.y - ALOFT))
    }

    /// Where to sit on the tree in a column, if there's one.
    pub(crate) fn treetop(&self, at: Flat) -> Option<Point> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let top = self.top(x, z)?;
        // Under snow.
        let on = (0..=top).rev().find(|&y| self.block(x, y, z).is_some_and(|b| !b.is_snow()))?;
        let is_tree = self.block(x, on, z).is_some_and(|b| b.is_leaves() || b.is_log());
        let tall = on >= self.ground(x, z)? + ALOFT;
        let y = top as f32 + 1.0 + self.standing_height(x, top + 1, z);
        (is_tree && tall).then(|| Vec3::new(x as f32 + 0.5, y, z as f32 + 0.5)).map(Point::from)
    }

    /// Whether a bird here sits on a tree, rather than on the ground or a rock.
    fn is_on_tree(&self, pos: Point) -> bool {
        let on = pos.floor().as_ivec3();
        // Under snow.
        (0..=2).any(|down| self.at(on - IVec3::Y * down).is_some_and(|b| b.is_leaves() || b.is_log()))
    }

    /// Whether the top of a tree is of one that a bird lives among.
    fn is_home(&self, kind: Kind, top: Point) -> bool {
        let top = top.floor().as_ivec3();
        // Under snow.
        let leaves = (0..=2).filter_map(|down| self.at(top - IVec3::Y * down)).find(|b| b.is_leaves());
        leaves.is_some_and(|b| kind.lives_among().contains(&b.without_cones().in_leaf()))
    }

    /// The top of the loose snow in a column, if it's deep enough for a grouse to sleep in.
    fn snow_bed(&self, at: Flat) -> Option<Point> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let mut p = IVec3::new(x, self.ground(x, z)? + 1, z);
        let mut depth = 0;
        loop {
            let soft = self.at(p).is_some_and(|b| b.lying_snow().is_some() || b.is_plant());
            let layers = match self.snow_at(p) {
                Some((_, true)) => return None,
                Some((layers, false)) if soft => layers,
                _ => 0,
            };
            depth += layers;
            if layers < 8 {
                break;
            }
            p.y += 1;
        }
        let deep = f32::from(depth) / 8.0;
        let top = (p.y - i32::from(depth / 8)) as f32 + deep;
        let free = !self.stops_birds(p) && !self.stops_birds(p + IVec3::Y);
        (deep >= UNDER && free).then(|| Vec3::new(x as f32 + 0.5, top, z as f32 + 0.5)).map(Point::from)
    }

    /// The same, near a bird, and away from players.
    pub(crate) fn snow_bed_near(&self, pos: Point, players: &[Point], random: &mut Random) -> Option<Point> {
        (0..PLACES).find_map(|_| {
            let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
            let at = pos.xz() + way * random.between(0.0, FLIES.1);
            self.snow_bed(at.into()).filter(|bed| players.iter().all(|p| bed.distance(*p) > SHUNS))
        })
    }

    /// Whether an animal sleeps under the snow, out of sight.
    pub fn is_under_snow(&self, animal: &Animal) -> bool {
        animal.kind == Kind::Grouse && animal.asleep && !animal.is_dead() && self.is_buried(animal)
    }

    /// Whether there's snow over all of an animal.
    fn is_buried(&self, animal: &Animal) -> bool {
        let feet = animal.pos.floor().as_ivec3();
        let mut top = feet.y as f32;
        for y in feet.y..=feet.y + 1 {
            let layers = self.snow_at(feet.with_y(y)).map_or(0, |s| s.0);
            top += f32::from(layers) / 8.0;
            if layers < 8 {
                break;
            }
        }
        top > animal.pos.y + animal.size().1
    }

    /// Somewhere for a bird to go, in a tree or on the ground, and away from something if need be. Songbirds go to a tree
    /// like those they live among, if there's one.
    pub(crate) fn landing(
        &self,
        kind: Kind,
        pos: Point,
        from: Option<Point>,
        in_tree: bool,
        random: &mut Random,
    ) -> Option<Point> {
        let (least, most) = if from.is_some() { FLEES } else { FLIES };
        let mut place = || {
            let angle = match from {
                Some(from) => pos.angle_from(from) + random.between(-ASIDE, ASIDE),
                None => random.between(0.0, std::f32::consts::TAU),
            };
            let at = pos.xz() + Vec2::from_angle(angle) * random.between(least, most);
            if in_tree { self.treetop(at) } else { self.place_to_stand(at.with_y(0.0)) }
        };
        let home = if in_tree && kind.is_songbird() {
            (0..PLACES).find_map(|_| place().filter(|top| self.is_home(kind, *top)))
        } else {
            None
        };
        home.or_else(|| (0..PLACES).find_map(|_| place()))
    }

    /// The top of the nearest tree on loaded land that a bird can sit on.
    fn nearest_treetop(&self, pos: Point) -> Option<Point> {
        let p = pos.floor().as_ivec3();
        let loaded = (self.load_radius() + 1) * SIZE;
        let mut reaches = std::iter::successors(Some(LOOKS_FOR_TREES), |far| (*far < loaded).then_some(far * 2));
        reaches.find_map(|reach| {
            let far = |t: &Tree| (t.x - p.x).pow(2) + (t.z - p.z).pow(2);
            let mut trees = self.trees_around(p.x, p.z, reach);
            trees.sort_by_rank(far);
            trees.iter().find_map(|t| self.treetop(Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5).into()))
        })
    }

    /// Where a songbird with no tree in reach goes: to the nearest one, or somewhere on the ground that way, but not past it.
    fn toward_trees(&self, pos: Point, way: Way, random: &mut Random) -> Option<Point> {
        let (top, way, left) = match way {
            Way::To(top) => {
                let off = top.xz() - pos.xz();
                (Some(top), off.normalize_or_zero(), off.length())
            }
            Way::Along(way) => (None, way, f32::INFINITY),
        };
        if left <= FLIES.1 {
            return top;
        }
        let hop = (0..HOPS).find_map(|hop| {
            // Something may be straight ahead, like a cliff.
            let way = Vec2::from_angle(random.between(-ASIDE, ASIDE)).rotate(way);
            let far = random.between(FLIES.0, FLIES.1) + FLIES.1 * hop as f32;
            if far < left { self.place_to_stand((pos.xz() + way * far).with_y(0.0)) } else { None }
        });
        // There's only water on the way.
        hop.or(top)
    }
}

impl Animal {
    /// Do nothing in the next ticks if it sits where it was, with nothing to fear.
    fn may_sit_idly(&mut self, was_at: Point) {
        self.is_idle = self.is_still_since(was_at) && self.airborne == 0.0 && self.fear <= 0.0;
        if self.is_idle {
            self.velocity = Vec3::ZERO;
        }
        (self.doing, self.skipped) = (None, 0);
    }

    /// Do nothing for a tick but wait for when it sings, flies or goes to its nest.
    fn sit_idly(&mut self, ticks: u32) {
        // Those that are tired go to their nests too, or the eggs would get cold.
        self.until_nest -= TICK;
        if !self.asleep {
            self.until_voice -= TICK;
            self.until_flight -= TICK;
        }
        self.did_at = ticks;
        self.idle();
    }

    /// Fish, and those deep asleep, in their lodge or under the snow, don't hear it, and predators don't mind.
    pub(crate) fn hear_alarm(&mut self, world: &World, alarm: &Alarm) {
        let deaf = self.kind.swims() || self.kind.fights() || self.hibernating || self.den.is_some();
        let deaf = deaf || self.kind.is_raptor() || world.is_under_snow(self);
        let deaf = deaf || self.life.tame && alarm.spares_tame;
        let far = match alarm.herd {
            Some(_) if alarm.herd != self.herd => return,
            Some(_) => herding::WARNS,
            None => ALARMS * self.hears(),
        };
        if deaf || self.is_dead() || self.pos.distance(alarm.at) > far {
            return;
        }
        // What it already runs from is worse.
        if self.fear <= 0.0 {
            self.warned_of = Some(alarm.danger);
        }
        self.fear = self.fear.max(ALARMED);
    }

    /// Go to sleep under the snow, whose top this is.
    pub(crate) fn dive(&mut self, top: Point) {
        self.previous_pos = self.pos;
        self.pos = top + Vec3::NEG_Y * (UNDER - GAP);
        (self.velocity, self.airborne, self.asleep) = (Vec3::ZERO, 0.0, true);
    }

    /// Where its middle is when it sits somewhere.
    fn middle_at(&self, to: Point) -> Point {
        to + Vec3::Y * (GAP + self.size().1 / 2.0)
    }

    /// A flight to somewhere, if it gets there: in an arc, if that's free.
    pub(crate) fn plan_flight(&self, world: &World, to: Point) -> Option<Flight> {
        let around = || Some(Flight::along(to, self.middle(), self.way_by_air(world, self.middle_at(to))?, false));
        self.plan_arc(world, to).or_else(around)
    }

    /// A flight to somewhere in an arc, if that's free. This takes far less long to tell than whether there's any way.
    pub(crate) fn plan_arc(&self, world: &World, to: Point) -> Option<Flight> {
        let (from, end) = (self.middle(), self.middle_at(to));
        let highest = if self.kind == Kind::Eagle { 10.0 } else { 4.0 };
        let next = |at: &Point| {
            let left = end - (*at);
            let far = left.with_y(0.0).length();
            let way = (left + Vec3::Y * (far * 0.35).min(highest)).normalize_or_zero();
            (far > 1.0).then(|| *at + way)
        };
        let mut arc: Vec<_> = std::iter::successors(Some(from), next).skip(1).collect();
        arc.push(end);
        let mut legs = std::iter::once(&from).chain(&arc).zip(&arc);
        let is_free = legs.all(|(a, b)| world.is_open(*a, *b, self.size()));
        is_free.then(|| Flight::along(to, from, arc, false))
    }

    /// Fly for a tick.
    pub(crate) fn fly(&mut self, world: &World) {
        let Some(mut flight) = self.flight.take() else { return };
        // Where it walked to is far off once it lands.
        self.route = None;
        flight.time += TICK;
        let middle = self.middle();
        if flight.time >= CHECKS {
            flight.time = 0.0;
            // Something may be in its way by now.
            if !world.is_open(middle, flight.next(middle), self.size()) {
                let Some(other) = self.plan_flight(world, flight.to) else {
                    // It comes down here.
                    return self.step(world, Vec3::ZERO, false);
                };
                flight = other;
            }
        }
        let aim = flight.aim(middle);
        let left = self.middle_at(flight.to) - middle;
        let speed = self.speed().min(1.5 + left.length() * 1.5);
        self.glide(world, (aim - middle).normalize_or_zero() * speed);
        if left.length() < 0.4 {
            (self.pos, self.velocity) = (flight.to + Vec3::Y * GAP, Vec3::ZERO);
            self.airborne = 0.0;
        } else {
            self.flight = Some(flight);
        }
    }

    /// Move through the air for a tick, with the velocity it wants.
    pub(crate) fn glide(&mut self, world: &World, wanted: Vec3) {
        self.previous_pos = self.pos;
        self.since_hit += TICK;
        self.airborne += TICK;
        self.velocity += (wanted - self.velocity) * eases(5.0);
        let mut body = self.body();
        let mut was = body.cells();
        for axis in [1, 0, 2] {
            let from = body.pos;
            body.pos.go(axis, self.velocity[axis] * TICK);
            let now = body.cells();
            // It may sit in a block that isn't as wide as its cell, and gets out of that.
            let was_in = |p: IVec3| off(p, was.0).cmpge(IVec3::ZERO).all() && off(p, was.1).cmple(IVec3::ZERO).all();
            // In most ticks, it stays in the same cells.
            if now == was || cells_between(now.0, now.1).all(|p| was_in(p) || !world.stops_birds(p)) {
                was = now;
            } else {
                (body.pos, self.velocity[axis]) = (from, 0.0);
            }
        }
        self.pos = body.pos;
        if self.velocity.with_y(0.0).length() > 0.5 {
            self.turn_to(self.velocity);
        }
    }
}

impl Sim {
    /// Set off to somewhere, if there's anywhere to go. Returns whether there is.
    pub(crate) fn take_off(&mut self, bird: &mut Animal, from: Option<Point>, in_tree: bool) -> bool {
        // It just found out that it can't.
        if from.is_some() && self.ticks < bird.looked[Aim::Perch as usize] {
            return false;
        }
        let far = |p: &Point| p.distance_squared(bird.pos);
        let player = self.positions_up().into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(bird.pos);
        // One that's going somewhere looks around farther on.
        let on = bird
            .bound
            .filter(|_| from.is_none())
            .map_or(Vec2::ZERO, |to| (to - bird.pos.xz()).clamp_length_max(ONWARD));
        let at = bird.pos + Vec3::new(on.x, 0.0, on.y);
        let random = &mut self.animals.random;
        let roost =
            if from.is_none() && bird.kind.is_raptor() { self.world.roost(bird.kind, at, random) } else { None };
        // An owl with no old trees around goes elsewhere.
        let from = from.or_else(|| (roost.is_none() && bird.kind == Kind::Owl).then_some(player));
        let mut to = roost.or_else(|| self.world.landing(bird.kind, at, from, in_tree, random));
        if from.is_some() {
            to = to.or_else(|| self.world.landing(bird.kind, bird.pos, from, !in_tree, random));
        }
        let Some(to) = to else { return false };
        let (least, most) = if in_tree { SITS } else { FEEDS };
        let stays = random.between(least, most);
        self.fly_to(bird, to, stays, from.is_some())
    }

    fn is_loaded_at(&self, at: Flat) -> bool {
        self.world.chunks.is_loaded(&ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32))
    }

    /// Which way a songbird with no tree in reach goes: on to where it's bound, or else to the nearest tree. If there are none on
    /// loaded land, that's always the same way, until it finds some or leaves loaded land.
    fn way_to_trees(&self, bird: &mut Animal) -> Way {
        let here = bird.pos.xz();
        // Once it's there, it needs a tree there.
        bird.bound = bird.bound.filter(|to| to.distance(here) > FLIES.1 || !self.is_loaded_at(*to));
        if let Some(to) = bird.bound {
            return Way::Along((to - here).normalize_or_zero());
        }
        if let Some(top) = self.world.nearest_treetop(bird.pos) {
            return Way::To(top);
        }
        let way = Vec2::from_angle(bird.habit * std::f32::consts::TAU);
        let on = here + way * FLIES.1;
        if !self.is_loaded_at(on) {
            bird.bound = Some(on);
        }
        Way::Along(way)
    }

    /// Set off to where trees are, from where none is in reach. Returns whether it does. If not, it waits before it tries again.
    fn head_for_trees(&mut self, bird: &mut Animal) -> bool {
        let way = self.way_to_trees(bird);
        let any = Way::Along(Vec2::from_angle(self.animals.random.between(0.0, std::f32::consts::TAU)));
        bird.until_flight = TRIES_AGAIN;
        // If it can't get there through the air, it may from somewhere else.
        for way in [way, any] {
            let random = &mut self.animals.random;
            let Some(to) = self.world.toward_trees(bird.pos, way, random) else {
                let here = bird.pos.xz();
                let ahead = bird.bound.map(|to| here + (to - here).clamp_length_max(FLIES.1));
                if ahead.is_some_and(|at| !self.is_loaded_at(at)) {
                    // By the edge, it leaves soon.
                    return false;
                }
                // There's only water that way, so it doesn't go there after all.
                bird.bound = None;
                continue;
            };
            let (least, most) = if self.world.is_on_tree(to) { SITS } else { RESTS };
            let stays = random.between(least, most);
            if self.fly_to(bird, to, stays, false) {
                return true;
            }
            // Finding that out takes long.
            bird.until_flight = SITS.0;
        }
        false
    }

    /// Fly to near a chick's mother, if there's a place. Returns whether there is.
    fn fly_after(&mut self, bird: &mut Animal, mother: Point) -> bool {
        if self.ticks < bird.looked[Aim::Perch as usize] {
            return false;
        }
        let in_tree = self.world.is_aloft(mother);
        let random = &mut self.animals.random;
        let to = match bird.kind {
            Kind::Owl => self.world.roost(bird.kind, mother, random),
            _ => self.world.landing(bird.kind, mother, None, in_tree, random),
        };
        let Some(to) = to else { return false };
        // Wherever that is, it doesn't follow at once again.
        if to.distance(mother) >= bird.pos.distance(mother) {
            return false;
        }
        let (least, most) = if in_tree { SITS } else { FEEDS };
        let stays = self.animals.random.between(least, most);
        self.fly_to(bird, to, stays, false)
    }

    /// Set off to a point, and stay there for some seconds, or a songbird for less. Returns whether it gets there.
    pub(crate) fn fly_to(&mut self, bird: &mut Animal, to: Point, stays: f32, hurries: bool) -> bool {
        let (start, under_snow) = (bird.pos, self.world.is_buried(bird));
        // Of snow that fell on it.
        bird.get_on_top(&self.world);
        bird.flight = bird.plan_flight(&self.world, to);
        if bird.flight.is_none() {
            bird.pos = start;
            bird.looked[Aim::Perch as usize] = self.ticks + LOOKS_QUICKLY;
            return false;
        }
        if under_snow {
            self.make_noise(Sound::Break(Material::Snow), bird.pos);
        }
        bird.until_flight = stays * if bird.kind.is_songbird() { FIDGETS } else { 1.0 };
        (bird.asleep, bird.fear, bird.warned_of) = (false, 0.0, None);
        bird.velocity.y = 3.0;
        // Owls are silent, and a small one is only heard if it's in a hurry.
        let heard = match bird.kind {
            Kind::Owl => false,
            kind if kind.is_songbird() || kind == Kind::Bat => hurries,
            _ => true,
        };
        if heard {
            self.make_noise(Sound::Wings, bird.pos);
        }
        true
    }

    /// Whether a bird that's tired would sleep under the snow now.
    pub(crate) fn sleeps_in_snow(&self, bird: &Animal) -> bool {
        bird.kind == Kind::Grouse && self.feels(bird.pos + Vec3::Y * bird.size().1 / 2.0) < COLD
    }

    /// Go to sleep under the snow, if it's cold, and deep enough somewhere near. Returns whether it's busy with that.
    fn turn_in_under_snow(&mut self, bird: &mut Animal, aloft: bool) -> bool {
        if bird.asleep || !self.sleeps_in_snow(bird) {
            return false;
        }
        let here = bird.pos.xz();
        if !aloft && let Some(top) = self.world.snow_bed(here.into()).filter(|bed| bed.distance(bird.pos) < 1.0) {
            bird.dive(top);
            self.make_noise(Sound::Dig(Material::Snow), top);
            return true;
        }
        // If it was just scared, it sits in a tree for a while.
        bird.until_flight -= bird.since_it_decided();
        if aloft && bird.until_flight > 0.0 {
            bird.step(&self.world, Vec3::ZERO, false);
            return true;
        }
        let players = self.positions_up();
        let Some(to) = self.world.snow_bed_near(bird.pos, &players, &mut self.animals.random) else {
            return false;
        };
        self.fly_to(bird, to, SITS.0, false)
    }

    pub(crate) fn tick_bird(&mut self, bird: &mut Animal, threats: &[Creature]) {
        if bird.flight.is_some() {
            return bird.fly(&self.world);
        }
        if bird.airborne == 0.0 && bird.warned_of.is_none() && bird.stays_idle(self.ticks) {
            return bird.sit_idly(self.ticks);
        }
        bird.is_idle = false;
        // Whatever it sat on is gone.
        if bird.airborne > 0.3 {
            bird.asleep = false;
            if bird.kind.is_raptor() && self.take_off(bird, None, true) {
                return;
            }
            return bird.step(&self.world, Vec3::ZERO, false);
        }
        let aloft = self.world.is_aloft(bird.pos);
        let threat = bird.hears_any(threats);
        if let Some(threat) = threat {
            bird.flees_from = threat.pos;
        }
        // A warning only makes those on the ground fly up.
        if aloft && bird.warned_of.take().is_some() {
            (bird.asleep, bird.fear) = (false, 0.0);
        }
        let scared = bird.fear > 0.0 || threat.is_some();
        let tired = bird.is_tired(self.hour());
        let perch = Perch {
            threats,
            aloft,
            under_snow: self.world.is_under_snow(bird),
            tired,
            from: threat.map(|t| t.pos).or(bird.warned_of).or(scared.then_some(bird.flees_from)),
            rival: bird.yields(),
        };
        let does = BirdDoes::all(scared, tired).iter().find(|&&does| self.bird_does(bird, does, perch));
        if !tired && does.is_some_and(|does| does.has_a_voice()) {
            if bird.kind.is_songbird() {
                self.sing(bird, aloft);
            } else {
                self.call(bird);
            }
        }
    }

    /// Returns whether it does that now, rather than what matters less.
    fn bird_does(&mut self, bird: &mut Animal, does: BirdDoes, perch: Perch) -> bool {
        let Perch { threats, aloft, under_snow, tired, from, rival } = perch;
        let raptor = bird.kind.is_raptor();
        match does {
            BirdDoes::GetsAway => from.is_some() && self.take_off(bird, from, true),
            BirdDoes::MakesRoom => rival.is_some() && self.take_off(bird, rival, true),
            BirdDoes::Nests => !under_snow && self.tick_nesting(bird, tired),
            BirdDoes::StaysUnderSnow => {
                if under_snow {
                    // Without getting out of it.
                    bird.previous_pos = bird.pos;
                    bird.since_hit += TICK;
                    bird.may_sit_idly(bird.pos);
                }
                under_snow
            }
            BirdDoes::TurnsInUnderSnow => self.turn_in_under_snow(bird, aloft),
            BirdDoes::GoesUpToSleep => {
                if under_snow {
                    // It has nowhere to fly, so it runs.
                    (bird.asleep, bird.fear) = (false, 3.0);
                }
                !aloft && !bird.asleep && !bird.leads_chicks && self.take_off(bird, None, true)
            }
            BirdDoes::FollowsMother => {
                let left = bird.strayed_from().filter(|m| m.distance(bird.pos) > LEFT_BEHIND);
                left.is_some_and(|mother| self.fly_after(bird, mother))
            }
            BirdDoes::MovesOn => self.move_on(bird, aloft),
            BirdDoes::Sits => {
                if aloft || raptor {
                    bird.asleep = false;
                    let at = bird.pos;
                    bird.step(&self.world, Vec3::ZERO, false);
                    bird.may_sit_idly(at);
                }
                aloft || raptor
            }
            BirdDoes::GoesAbout => {
                self.tick_prey(bird, threats);
                true
            }
        }
    }

    /// Fly elsewhere, once it has been here for long enough.
    fn move_on(&mut self, bird: &mut Animal, aloft: bool) -> bool {
        bird.until_flight -= bird.since_it_decided();
        let raptor = bird.kind.is_raptor();
        if raptor && !aloft {
            bird.until_flight = bird.until_flight.min(2.0);
        }
        // One with chicks that can't fly stays on the ground.
        if bird.until_flight > 0.0 || !aloft && bird.leads_chicks {
            return false;
        }
        let lost = bird.kind.is_songbird() && !(aloft && self.world.is_on_tree(bird.pos));
        let in_tree = match bird.kind {
            _ if bird.leads_chicks => false,
            kind if kind.is_songbird() => lost || self.animals.random.next() < STAYS_UP,
            _ => !aloft || raptor || bird.food > CONTENT,
        };
        if self.take_off(bird, None, in_tree) {
            return true;
        }
        if in_tree && lost {
            return self.head_for_trees(bird);
        }
        bird.until_flight = SITS.0;
        false
    }

    /// Now and then.
    fn call(&mut self, bird: &mut Animal) {
        bird.until_voice -= bird.since_it_decided();
        let (sound, (least, most)) = match bird.kind {
            Kind::Jay => (Sound::JayCall, CALLS),
            Kind::Grouse => (Sound::GrouseCall, CALLS),
            Kind::Owl if self.is_night() => (Sound::Hoot, RAPTOR_CALLS),
            Kind::Eagle => (Sound::Scream, RAPTOR_CALLS),
            _ => return,
        };
        if bird.until_voice <= 0.0 {
            bird.until_voice = self.animals.voices.between(least, most);
            if !self.is_hushed(bird) {
                self.make_noise(sound, bird.pos);
            }
        }
    }

    /// A jay screams at danger.
    pub(crate) fn keep_watch(
        &mut self,
        jay: &mut Animal,
        hunters: &[Creature],
        players: &[Creature],
        sitting: &[Creature],
    ) {
        if let Some(danger) = jay.screams_at(hunters, players, sitting, &mut self.animals.voices) {
            // It doesn't call right after that.
            jay.until_voice = jay.until_voice.max(CALLS.0);
            self.make_noise(Sound::JayScream, jay.pos);
            let spares_tame = danger.is_friend_of_tame();
            self.animals.alarms.push(Alarm { at: jay.pos, danger: danger.pos, spares_tame, herd: None });
        }
    }
}

impl Animal {
    /// The danger that a jay screams at now: one of `hunters`, a player, or one of `sitting`, which are birds of
    /// prey.
    fn screams_at<'a>(
        &mut self,
        hunters: &'a [Creature],
        players: &'a [Creature],
        sitting: &'a [Creature],
        voices: &mut Random,
    ) -> Option<&'a Creature> {
        let since = self.since_it_decided();
        self.until_scream = self.until_scream.map(|t| t - since);
        if self.asleep {
            return None;
        }
        // One that tame animals fear comes first, or they'd ignore the scream.
        let worst = |all: &'a [Creature]| all.iter().filter(|c| self.notices(c)).min_by_key(|c| c.is_friend_of_tame());
        let mut danger: Option<&Creature> = None;
        for (i, noticed) in [hunters, players, sitting].map(worst).into_iter().enumerate() {
            let Some(noticed) = noticed else { continue };
            let is_due = self.until_scream[i] <= 0.0;
            if is_due && danger.is_none_or(|d| d.is_friend_of_tame() && !noticed.is_friend_of_tame()) {
                danger = Some(noticed);
            }
            if i > 0 {
                self.until_scream[i] = USED_TO;
            } else if is_due {
                self.until_scream[i] = voices.between(SCREAMS.0, SCREAMS.1);
            }
        }
        danger
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, made};

    #[test]
    fn jays_scream_at_danger_and_get_used_to_players() {
        let near = [Creature::animal(0, &Animal::at(Kind::Deer, Vec3::X * 8.0))];
        // How often within 20 seconds.
        let screams = |[hunters, players, sitting]: [&[Creature]; 3]| {
            let (mut jay, mut voices) = (Animal::at(Kind::Jay, Vec3::ZERO), Random(1));
            let mut is_heard = || jay.screams_at(hunters, players, sitting, &mut voices).is_some();
            (0..20 * crate::TICK_RATE as u32).filter(|_| is_heard()).count()
        };
        assert_eq!([[&[][..]; 3], [&[], &near, &[]], [&[], &[], &near]].map(screams), [0, 1, 1]);
        assert!(screams([&near, &[], &[]]) > 1, "hunters stay dangerous");
    }

    #[test]
    fn jays_scream_at_what_tame_animals_fear_before_a_tame_wolf() {
        let near = |kind, tame| {
            let mut animal = Animal::at(kind, Vec3::X * 8.0);
            animal.life.tame = tame;
            Creature::animal(0, &animal)
        };
        let [tame, wild] = [true, false].map(|tame| near(Kind::Wolf, tame));
        let owl = near(Kind::Owl, false);
        let spares_tame = |hunters: &[Creature], sitting: &[Creature]| {
            let mut jay = Animal::at(Kind::Jay, Vec3::ZERO);
            jay.screams_at(hunters, &[], sitting, &mut Random(1)).unwrap().is_friend_of_tame()
        };
        assert!(spares_tame(&[tame], &[]));
        assert!(!spares_tame(&[tame, wild], &[]) && !spares_tame(&[wild, tame], &[]) && !spares_tame(&[tame], &[owl]));
    }

    #[test]
    fn asleep_they_still_wait_no_longer_to_go_to_their_nests() {
        let mut robin = Animal::at(Kind::Robin, Vec3::ZERO);
        (robin.asleep, robin.until_nest, robin.until_voice) = (true, 1.0, 1.0);
        (0..30).for_each(|tick| robin.sit_idly(tick));
        assert!((robin.until_nest - 0.5).abs() < 1e-3, "{}", robin.until_nest);
        assert_eq!(robin.until_voice, 1.0);
    }

    #[test]
    fn one_that_decides_less_often_waits_no_longer_to_fly_elsewhere() {
        let mut sim = made::sim(1, 1);
        (sim.animals.spawning, sim.time) = (false, 1.5 * crate::DAY);
        let at = sim.world.prepare(0, 0);
        // Nobody else is there to fly from.
        sim.player.pos.x -= 40.0;
        let mut grouse = Animal::at(Kind::Grouse, at + Vec3::Y * GAP);
        (grouse.food, grouse.until_flight) = (0.3, 10.0);
        sim.animals.all = vec![grouse];
        let mut decided = 0;
        for _ in 0..2 * crate::TICK_RATE as u32 {
            sim.ticks += 1;
            sim.tick_animals();
            let grouse = &sim.animals.all[0];
            decided += u32::from(grouse.went_on() == 0 && grouse.skipped == 0);
        }
        let left = sim.animals.all[0].until_flight;
        assert!((left - 8.0).abs() < 0.1, "it stays for {left} s more");
        assert!(decided < 60, "it decided {decided} times");
    }

    #[test]
    fn one_that_flies_stops_at_a_wall_but_gets_out_of_a_block_that_its_in() {
        let mut world = made::world(1, 1);
        let start = world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 20;
        let glides = |world: &World| {
            let mut robin = Animal::at(Kind::Robin, start.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
            let from = robin.pos;
            (0..crate::TICK_RATE as u32).for_each(|_| robin.glide(world, Vec3::X * 6.0));
            (robin.pos - from).x
        };
        assert!(glides(&world) > 3.0);
        world.set(start, Block::Stone);
        assert!(glides(&world) > 3.0, "out of it");
        world.set(start + IVec3::X * 2, Block::Stone);
        let half = Kind::Robin.size().0 / 2.0;
        let far = glides(&world);
        assert!(far > 1.0 && far <= 1.5 - half, "up to the wall: {far}");
    }

    #[test]
    fn one_is_aloft_when_the_ground_is_far_below_it() {
        let mut world = made::world(1, 1);
        let ground = world.prepare(8, 8).floor().as_ivec3() - glam::IVec3::Y;
        let is_aloft = |world: &World, up: i32| world.is_aloft(Point::from((ground + glam::IVec3::Y * up).as_vec3()));
        assert!((1..=ALOFT).all(|up| !is_aloft(&world, up)) && is_aloft(&world, ALOFT + 1));
        // Leaves over it or under it aren't ground.
        [2, 9].into_iter().for_each(|up| world.set(ground + glam::IVec3::Y * up, Block::SpruceLeaves));
        assert!(!is_aloft(&world, ALOFT) && is_aloft(&world, ALOFT + 1));
        // Nowhere that isn't loaded has any.
        assert!(world.is_aloft(Vec3::new(5000.0, 10.0, 0.0).into()));
    }

    #[test]
    fn a_bird_that_sits_does_nothing_most_of_the_time_until_its_warned() {
        let mut sim = made::sim(1, 1);
        (sim.animals.spawning, sim.time) = (false, 20.5 * crate::DAY);
        let mut eagle = Animal::at(Kind::Eagle, sim.world.prepare(0, 0));
        eagle.until_flight = 30.0;
        let mut tick = |eagle: &mut Animal| {
            sim.ticks += 1;
            sim.tick_bird(eagle, &[]);
            eagle.skipped > 0
        };
        (0..60).for_each(|_| _ = tick(&mut eagle));
        eagle.until_flight = 1.5;
        let idle = (0..60).filter(|_| tick(&mut eagle)).count();
        assert!(idle > 45 && (eagle.until_flight - 0.5).abs() < 0.1, "{idle}, {}", eagle.until_flight);
        while !tick(&mut eagle) {}
        eagle.warned_of = Some(eagle.pos + Vec3::X * 5.0);
        assert!(!tick(&mut eagle) || eagle.flight.is_some(), "at once");
    }

    /// A songbird on the ground by day, with no trees within so many blocks.
    fn robin_far_from_trees(reach: i32) -> Sim {
        let mut sim = made::sim(1, 5);
        sim.animals.spawning = false;
        sim.time = 20.5 * crate::DAY;
        sim.clear_trees(0, 0, reach);
        sim.player.pos = sim.world.prepare(0, 0);
        let mut robin = Animal::at(Kind::Robin, sim.world.place_to_stand(Vec3::new(4.5, 0.0, 4.5).into()).unwrap());
        robin.until_flight = 0.0;
        sim.animals.all = vec![robin];
        sim
    }

    #[test]
    fn a_songbird_with_no_tree_in_reach_flies_to_the_nearest() {
        let mut sim = robin_far_from_trees(45);
        let start = sim.animals.all[0].pos;
        let is_there = |sim: &Sim| {
            sim.animals
                .all
                .first()
                .is_some_and(|a| a.flight.is_none() && sim.world.is_aloft(a.pos) && a.airborne == 0.0)
        };
        for _ in 0..90 * crate::TICK_RATE as u32 {
            sim.animals.all.truncate(1);
            if is_there(&sim) {
                break;
            }
            sim.tick(&crate::Input::default());
        }
        assert!(is_there(&sim) && sim.animals.all[0].pos.distance(start) > 30.0);
    }

    #[test]
    fn a_songbird_doesnt_fly_past_the_tree_that_its_going_to() {
        let mut sim = robin_far_from_trees(0);
        let from = sim.animals.all[0].pos;
        let random = &mut sim.animals.random;
        let top = from + Vec3::new(25.0, 5.0, 0.0);
        for _ in 0..50 {
            let to = sim.world.toward_trees(from, Way::To(top), random).unwrap();
            assert!(to == top || to.xz().distance(from.xz()) < 26.0);
        }
        // With nowhere to land on the way, it gets there at once.
        let lake = Point::from(Vec3::new(5000.0, 80.0, 0.0));
        let top = lake + Vec3::X * 60.0;
        assert!(sim.world.toward_trees(lake, Way::To(top), random) == Some(top));
    }

    #[test]
    fn a_songbird_that_goes_to_a_better_region_isnt_sent_back_to_the_nearest_trees() {
        let mut sim = robin_far_from_trees(45);
        let mut robin = sim.animals.all.remove(0);
        let to = robin.pos.xz() + Vec2::X * 300.0;
        robin.bound = Some(to);
        assert!(matches!(sim.way_to_trees(&mut robin), Way::Along(way) if way.distance(Vec2::X) < 0.01));
        assert!(robin.bound == Some(to));
        robin.bound = None;
        assert!(matches!(sim.way_to_trees(&mut robin), Way::To(_)));
    }

    #[test]
    fn a_songbird_that_got_where_it_was_bound_isnt_sent_back_there() {
        let mut sim = robin_far_from_trees(45);
        let mut robin = sim.animals.all.remove(0);
        robin.bound = Some(robin.pos.xz() + Vec2::X * 10.0);
        assert!(matches!(sim.way_to_trees(&mut robin), Way::To(_)) && robin.bound.is_none());
    }

    #[test]
    fn a_songbird_that_only_has_water_ahead_goes_another_way() {
        let mut sim = robin_far_from_trees(45);
        let mut robin = sim.animals.all.remove(0);
        let from = robin.pos;
        for (x, z) in (6..100).flat_map(|x| (-100..100).map(move |z| (x, z))) {
            if let Some(ground) = sim.world.ground(x, z) {
                (1..=2).for_each(|up| sim.world.set(IVec3::new(x, ground + up, z), Block::Water));
            }
        }
        robin.bound = Some(from.xz() + Vec2::X * 300.0);
        assert!((0..20).any(|_| sim.head_for_trees(&mut robin)) && robin.bound.is_none());
        assert!(robin.flight.unwrap().to.xz().distance(from.xz()) > FLIES.0 - 1.0);
    }

    #[test]
    fn a_songbird_on_a_narrow_rock_is_not_on_a_tree() {
        let mut world = made::world(1, 1);
        let top = world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 6;
        let sits = Point::from(top.as_vec3() + Vec3::new(0.5, 1.0 + GAP, 0.5));
        for (block, is_tree) in [(Block::Stone, false), (Block::SpruceLeaves, true), (Block::SpruceLog, true)] {
            world.set(top, block);
            assert!(world.is_aloft(sits) && world.is_on_tree(sits) == is_tree, "{block:?}");
        }
    }

    #[test]
    fn with_no_trees_on_loaded_land_a_songbird_keeps_going_the_same_way_until_it_leaves() {
        let mut sim = robin_far_from_trees(0);
        // As if there were none.
        sim.world.growing = Default::default();
        let mut robin = sim.animals.all.remove(0);
        let from = robin.pos;
        for (habit, way) in [(0.0, Vec2::X), (0.25, Vec2::Y)] {
            (robin.habit, robin.pos) = (habit, from);
            assert!((0..20).any(|_| sim.head_for_trees(&mut robin)) && robin.bound.is_none());
            let went = robin.flight.take().unwrap().to.xz() - from.xz();
            assert!(went.length() > FLIES.0 - 1.0 && went.angle_to(way).abs() < ASIDE + 0.1, "{went}");
        }
        // By the edge.
        let far = |i: i32| from + Vec3::Z * i as f32;
        let is_loaded = |sim: &Sim, p: Point| sim.world.top(p.x.floor() as i32, p.z.floor() as i32).is_some();
        robin.pos = far((0..200).find(|i| !is_loaded(&sim, far(*i))).unwrap() - 5);
        sim.head_for_trees(&mut robin);
        assert!(robin.bound.is_some_and(|to| !is_loaded(&sim, to.with_y(0.0))));
    }
}
