//! Birds: they fly up into trees, to sleep and from whatever scares them, and come down to eat. On cold nights,
//! grouse sleep under the snow. Jays warn of danger.

use crate::animals::{Animal, Kind, Random};
use crate::body::GAP;
use crate::chunk::SIZE;
use crate::climate::winteriness;
use crate::hands::march;
use crate::paths::{Aim, LOOKS_QUICKLY, along};
use crate::senses::Creature;
use crate::{Block, ChunkPos, Material, Sim, Sound, TICK, World};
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
/// How far off jays see danger, and how far off their scream alarms others, in blocks.
const SEES: f32 = 20.0;
const ALARMS: f32 = 30.0;
/// Seconds that it alarms them for.
const ALARMED: f32 = 5.0;
/// Seconds between the screams of a jay while it sees a wolf, a bear, or an owl or eagle in the air.
const SCREAMS: (f32, f32) = (8.0, 15.0);
/// It screams once at the player, or an owl or eagle that sits, and again only if it hasn't seen any for this many seconds.
const USED_TO: f32 = 120.0;
/// Grouse sleep under the snow when it's colder than this, in °C.
const COLD: f32 = -5.0;
/// How far under the top of the snow they are, in blocks: it has to be that deep.
const UNDER: f32 = 0.75;
/// How near the player and wolves make them burst out, in blocks, and how near the player they don't go to sleep.
const BURSTS: f32 = 4.0;
const SHUNS: f32 = 10.0;

/// How much shorter a songbird stays in one place than others.
const FIDGETS: f32 = 0.5;
/// How likely a songbird in a tree goes on to another, rather than to the ground.
const STAYS_UP: f32 = 0.7;
/// About how many seconds a songbird waits to sing, in summer and in the middle of winter, and at least.
const SONG_EVERY: (f32, f32) = (10.0, 200.0);
const SONG_GAP: f32 = 6.0;
/// From when to when they sing, and how many hours later that starts and sooner it ends in the middle of winter.
const SINGS: (f32, f32) = (5.0, 20.5);
const SHORTER: f32 = 3.0;

/// A jay's scream.
pub(crate) struct Alarm {
    at: Vec3,
    /// Where the danger is.
    danger: Vec3,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Flight {
    pub to: Vec3,
    /// Whether it's after prey.
    pub hunts: bool,
    /// Where its middle has yet to get, and where the line to the first of that starts.
    path: VecDeque<Vec3>,
    from: Vec3,
    /// Seconds since it made sure of its way.
    pub time: f32,
}

impl Flight {
    pub(crate) fn along(to: Vec3, from: Vec3, path: Vec<Vec3>, hunts: bool) -> Self {
        Self { to, hunts, path: path.into(), from, time: 0.0 }
    }

    /// Where it turns next, from here.
    fn next(&mut self, middle: Vec3) -> Vec3 {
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
    pub(crate) fn aim(&mut self, middle: Vec3) -> Vec3 {
        let next = self.next(middle);
        along(self.from, next, middle, AHEAD)
    }
}

impl Kind {
    pub fn flies(self) -> bool {
        matches!(self, Kind::Grouse | Kind::Jay | Kind::Goose) || self.is_songbird() || self.is_raptor()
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

impl World {
    /// Whether a bird can't fly through a cell. It gets through leaves.
    pub(crate) fn stops_birds(&self, p: IVec3) -> bool {
        self.at(p).is_none_or(|b| b.is_solid() && !b.is_leaves())
    }

    /// Whether something of this size, which is less than a block, flies straight from one point to another.
    pub(crate) fn is_open(&self, from: Vec3, to: Vec3, (width, height): (f32, f32)) -> bool {
        let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
        let half = Vec3::new(width, height, width) / 2.0 - 0.005;
        (0..8).all(|corner| {
            let side = |bit: i32| if corner & bit == 0 { -1.0 } else { 1.0 };
            let from = from + half * Vec3::new(side(1), side(2), side(4));
            !march(from, direction, distance).any(|s| self.stops_birds(s.pos))
        })
    }

    /// Whether a bird sees something: leaves don't keep it from that either.
    fn bird_sees(&self, from: Vec3, to: Vec3) -> bool {
        let distance = from.distance(to);
        distance < SEES && !march(from, (to - from).normalize_or_zero(), distance).any(|s| self.stops_birds(s.pos))
    }

    fn is_aloft(&self, pos: Vec3) -> bool {
        let p = pos.floor().as_ivec3();
        self.ground(p.x, p.z).is_none_or(|y| p.y > y + ALOFT)
    }

    /// Where to sit on the tree in a column, if there's one.
    pub(crate) fn treetop(&self, at: Vec2) -> Option<Vec3> {
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        let top = self.chunk(ChunkPos::of_block(x, z))?.top(x.rem_euclid(SIZE), z.rem_euclid(SIZE));
        // Under snow.
        let on = (0..=top).rev().find(|&y| self.block(x, y, z).is_some_and(|b| !b.is_snow()))?;
        let is_tree = self.block(x, on, z).is_some_and(|b| b.is_leaves() || b.is_log());
        let tall = on >= self.ground(x, z)? + ALOFT;
        let y = top as f32 + 1.0 + self.standing_height(x, top + 1, z);
        (is_tree && tall).then(|| Vec3::new(x as f32 + 0.5, y, z as f32 + 0.5))
    }

    /// Whether the top of a tree is of one that a bird lives among.
    fn is_home(&self, kind: Kind, top: Vec3) -> bool {
        let top = top.floor().as_ivec3();
        // Under snow.
        let leaves = (0..=2).filter_map(|down| self.at(top - IVec3::Y * down)).find(|b| b.is_leaves());
        leaves.is_some_and(|b| kind.lives_among().contains(&b))
    }

    /// The top of the loose snow in a column, if it's deep enough for a grouse to sleep in.
    fn snow_bed(&self, at: Vec2) -> Option<Vec3> {
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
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
        (deep >= UNDER && free).then(|| Vec3::new(x as f32 + 0.5, top, z as f32 + 0.5))
    }

    /// The same, near a bird, and away from players.
    pub(crate) fn snow_bed_near(&self, pos: Vec3, players: &[Vec3], random: &mut Random) -> Option<Vec3> {
        (0..PLACES).find_map(|_| {
            let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
            let at = Vec2::new(pos.x, pos.z) + way * random.between(0.0, FLIES.1);
            self.snow_bed(at).filter(|bed| players.iter().all(|p| bed.distance(*p) > SHUNS))
        })
    }

    /// Whether an animal sleeps under the snow, out of sight.
    pub fn is_under_snow(&self, animal: &Animal) -> bool {
        if animal.kind != Kind::Grouse || !animal.asleep || animal.is_dead() {
            return false;
        }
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
        pos: Vec3,
        from: Option<Vec3>,
        in_tree: bool,
        random: &mut Random,
    ) -> Option<Vec3> {
        let (least, most) = if from.is_some() { FLEES } else { FLIES };
        let mut place = || {
            let angle = match from {
                Some(from) => (pos.z - from.z).atan2(pos.x - from.x) + random.between(-ASIDE, ASIDE),
                None => random.between(0.0, std::f32::consts::TAU),
            };
            let at = Vec2::new(pos.x, pos.z) + Vec2::from_angle(angle) * random.between(least, most);
            if in_tree { self.treetop(at) } else { self.place_to_stand(Vec3::new(at.x, 0.0, at.y)) }
        };
        let home = if in_tree && kind.is_songbird() {
            (0..PLACES).find_map(|_| place().filter(|top| self.is_home(kind, *top)))
        } else {
            None
        };
        home.or_else(|| (0..PLACES).find_map(|_| place()))
    }
}

impl Animal {
    /// Fish, and those deep asleep, in their lodge or under the snow, don't hear it, and predators don't mind.
    pub(crate) fn hear_alarm(&mut self, world: &World, alarm: &Alarm) {
        let deaf = self.kind.swims() || self.kind.fights() || self.hibernating || self.den.is_some();
        let deaf = deaf || self.kind.is_raptor() || world.is_under_snow(self);
        if deaf || self.is_dead() || self.pos.distance(alarm.at) > ALARMS * self.hears() {
            return;
        }
        // What it already runs from is worse.
        if self.fear <= 0.0 {
            self.warned_of = Some(alarm.danger);
        }
        self.fear = self.fear.max(ALARMED);
    }

    /// Go to sleep under the snow, whose top this is.
    pub(crate) fn dive(&mut self, top: Vec3) {
        self.previous_pos = self.pos;
        self.pos = top - Vec3::Y * (UNDER - GAP);
        (self.velocity, self.airborne, self.asleep) = (Vec3::ZERO, 0.0, true);
    }

    /// Where its middle is when it sits somewhere.
    fn middle_at(&self, to: Vec3) -> Vec3 {
        to + Vec3::Y * (GAP + self.size().1 / 2.0)
    }

    /// A flight to somewhere, if it gets there: in an arc, if that's free.
    pub(crate) fn plan_flight(&self, world: &World, to: Vec3) -> Option<Flight> {
        let (from, end) = (self.middle(), self.middle_at(to));
        let highest = if self.kind == Kind::Eagle { 10.0 } else { 4.0 };
        let next = |at: &Vec3| {
            let left = end - *at;
            let far = left.with_y(0.0).length();
            let way = (left + Vec3::Y * (far * 0.35).min(highest)).normalize_or_zero();
            (far > 1.0).then(|| *at + way)
        };
        let mut arc: Vec<_> = std::iter::successors(Some(from), next).skip(1).collect();
        arc.push(end);
        let mut legs = std::iter::once(&from).chain(&arc).zip(&arc);
        let is_free = legs.all(|(a, b)| world.is_open(*a, *b, self.size()));
        let path = if is_free { Some(arc) } else { self.way_by_air(world, end) };
        Some(Flight::along(to, from, path?, false))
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
        self.velocity += (wanted - self.velocity) * (1.0 - (-5.0 * TICK).exp());
        for axis in [1, 0, 2] {
            let mut body = self.body();
            // It may sit in a block that isn't as wide as its cell, and gets out of that.
            let (low, high) = (body.min().floor().as_ivec3(), body.max().floor().as_ivec3());
            let is_in = |p: IVec3| p.cmpge(low).all() && p.cmple(high).all();
            body.pos[axis] += self.velocity[axis] * TICK;
            let (lo, hi) = (body.min().floor().as_ivec3(), body.max().floor().as_ivec3());
            let mut cells = (lo.x..=hi.x)
                .flat_map(|x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))));
            if !cells.any(|p| world.stops_birds(p) && !is_in(p)) {
                self.pos = body.pos;
                continue;
            }
            self.velocity[axis] = 0.0;
        }
        if self.velocity.with_y(0.0).length() > 0.5 {
            self.turn_to(self.velocity);
        }
    }
}

impl Sim {
    /// Set off to somewhere, if there's anywhere to go. Returns whether there is.
    pub(crate) fn take_off(&mut self, bird: &mut Animal, from: Option<Vec3>, in_tree: bool) -> bool {
        // It just found out that it can't.
        if from.is_some() && self.ticks < bird.looked[Aim::Perch as usize] {
            return false;
        }
        let player = self.nearest(bird.pos).player.pos;
        let random = &mut self.animals.random;
        let roost =
            if from.is_none() && bird.kind.is_raptor() { self.world.roost(bird.kind, bird.pos, random) } else { None };
        // An owl with no old trees around goes elsewhere.
        let from = from.or_else(|| (roost.is_none() && bird.kind == Kind::Owl).then_some(player));
        let mut to = roost.or_else(|| self.world.landing(bird.kind, bird.pos, from, in_tree, random));
        if from.is_some() {
            to = to.or_else(|| self.world.landing(bird.kind, bird.pos, from, !in_tree, random));
        }
        let Some(to) = to else { return false };
        let (least, most) = if in_tree { SITS } else { FEEDS };
        let stays = random.between(least, most);
        self.fly_to(bird, to, stays, from.is_some())
    }

    /// Fly to near a chick's mother, if there's a place. Returns whether there is.
    fn fly_after(&mut self, bird: &mut Animal, mother: Vec3) -> bool {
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
    pub(crate) fn fly_to(&mut self, bird: &mut Animal, to: Vec3, stays: f32, hurries: bool) -> bool {
        let (start, under_snow) = (bird.pos, self.world.is_under_snow(bird));
        // Of snow that fell on it.
        bird.climb_out(&self.world);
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
            kind if kind.is_songbird() => hurries,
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
        let here = Vec2::new(bird.pos.x, bird.pos.z);
        if !aloft && let Some(top) = self.world.snow_bed(here).filter(|bed| bed.distance(bird.pos) < 1.0) {
            bird.dive(top);
            self.make_noise(Sound::Dig(Material::Snow), top);
            return true;
        }
        // If it was just scared, it sits in a tree for a while.
        bird.until_flight -= TICK;
        if aloft && bird.until_flight > 0.0 {
            bird.step(&self.world, Vec3::ZERO, false);
            return true;
        }
        let players = self.positions();
        let Some(to) = self.world.snow_bed_near(bird.pos, &players, &mut self.animals.random) else {
            return false;
        };
        self.fly_to(bird, to, SITS.0, false)
    }

    pub(crate) fn tick_bird(&mut self, bird: &mut Animal, threats: &[Creature]) {
        if bird.flight.is_some() {
            return bird.fly(&self.world);
        }
        // Whatever it sat on is gone.
        if bird.airborne > 0.3 {
            bird.asleep = false;
            if bird.kind.is_raptor() && self.take_off(bird, None, true) {
                return;
            }
            return bird.step(&self.world, Vec3::ZERO, false);
        }
        let aloft = self.world.is_aloft(bird.pos);
        let under_snow = self.world.is_under_snow(bird);
        let threat = match under_snow {
            true => bird.nearest(threats, |c| c.pos.distance(bird.pos) < BURSTS),
            false => bird.hears_any(threats, bird.hears()),
        };
        if let Some(threat) = threat {
            bird.flees_from = threat.pos;
        }
        // A warning only makes those on the ground fly up.
        if aloft && bird.warned_of.take().is_some() {
            (bird.asleep, bird.fear) = (false, 0.0);
        }
        let scared = bird.fear > 0.0 || threat.is_some();
        let seen = threat.map(|t| t.pos);
        if let Some(from) = seen.or(bird.warned_of).or(scared.then_some(bird.flees_from))
            && self.take_off(bird, Some(from), true)
        {
            return;
        }
        let tired = bird.is_tired(self.hour());
        if !under_snow && !scared && self.tick_nesting(bird, tired) {
            return;
        }
        if tired {
            if under_snow && !scared {
                // Without getting out of it.
                bird.previous_pos = bird.pos;
                bird.since_hit += TICK;
                return;
            }
            if under_snow {
                // It has nowhere to fly, so it runs.
                (bird.asleep, bird.fear) = (false, 3.0);
            } else if !scared && self.turn_in_under_snow(bird, aloft) {
                return;
            }
            if !aloft && !bird.asleep && !bird.leads_chicks && self.take_off(bird, None, true) {
                return;
            }
            // Here, then.
            return self.tick_prey(bird, threats);
        }
        if bird.kind.is_songbird() {
            self.sing(bird, aloft);
        } else {
            self.call(bird);
        }
        // After its mother, if she flew off.
        if let Some(mother) = bird.strayed_from().filter(|m| m.distance(bird.pos) > LEFT_BEHIND)
            && self.fly_after(bird, mother)
        {
            return;
        }
        bird.until_flight -= TICK;
        let raptor = bird.kind.is_raptor();
        if raptor && !aloft {
            bird.until_flight = bird.until_flight.min(2.0);
        }
        // One with chicks that can't fly stays on the ground.
        if bird.until_flight <= 0.0 && (aloft || !bird.leads_chicks) {
            let in_tree = match bird.kind {
                _ if bird.leads_chicks => false,
                kind if kind.is_songbird() => !aloft || self.animals.random.next() < STAYS_UP,
                _ => !aloft || raptor || bird.food > CONTENT,
            };
            if self.take_off(bird, None, in_tree) {
                return;
            }
            bird.until_flight = SITS.0;
        }
        if aloft || raptor {
            bird.asleep = false;
            bird.step(&self.world, Vec3::ZERO, false);
        } else {
            self.tick_prey(bird, threats);
        }
    }

    /// Now and then, from a tree by day.
    fn sing(&mut self, bird: &mut Animal, aloft: bool) {
        bird.until_voice -= TICK;
        let winter = winteriness(self.time);
        let day = SINGS.0 + SHORTER * winter..SINGS.1 - SHORTER * winter;
        if bird.until_voice > 0.0 || !aloft || !day.contains(&self.hour()) {
            return;
        }
        let every = SONG_EVERY.0 + (SONG_EVERY.1 - SONG_EVERY.0) * winter;
        if self.animals.voices.next() < TICK / every && !self.is_hushed(bird) {
            bird.until_voice = SONG_GAP;
            self.make_noise(Sound::Song(bird.kind), bird.pos + Vec3::Y * 0.3);
        }
    }

    /// Now and then.
    fn call(&mut self, bird: &mut Animal) {
        bird.until_voice -= TICK;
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

    /// A jay screams if it sees one of `hunters`, a player, or one of `sitting`, which are birds of prey.
    pub(crate) fn keep_watch(&mut self, jay: &mut Animal, hunters: &[Vec3], sitting: &[Vec3]) {
        jay.until_scream = jay.until_scream.map(|t| t - TICK);
        if jay.asleep {
            return;
        }
        let eye = jay.middle();
        let mut danger = None;
        let players: Vec<_> = self.those_up().map(|p| p.player.eye(1.0)).collect();
        for (i, calm) in [(2, sitting), (1, &players[..])] {
            if let Some(seen) = calm.iter().copied().find(|c| self.world.bird_sees(eye, *c)) {
                if jay.until_scream[i] <= 0.0 {
                    danger = Some(seen);
                }
                jay.until_scream[i] = USED_TO;
            }
        }
        if jay.until_scream[0] <= 0.0
            && let Some(hunter) = hunters.iter().copied().find(|h| self.world.bird_sees(eye, *h))
        {
            danger = Some(hunter);
            jay.until_scream[0] = self.animals.voices.between(SCREAMS.0, SCREAMS.1);
        }
        if let Some(danger) = danger {
            // It doesn't call right after that.
            jay.until_voice = jay.until_voice.max(CALLS.0);
            self.make_noise(Sound::JayScream, jay.pos);
            self.animals.alarms.push(Alarm { at: jay.pos, danger });
        }
    }
}
