//! Geese: they live on open water, fly off south in flocks in autumn, and come back in spring. When and
//! where to is up to their herd: see `regions::herds`. Those that are real go after it.

use crate::animals::{Animal, Animals, Kind};
use crate::climate::day_of_year;
use crate::hash::{HashMap, HashSet};
use crate::herding;
use crate::jobs::Job;
use crate::nests;
use crate::noise::Random;
use crate::noise::hash01;
use crate::paths::{self, Aim};
use crate::regions::real::Head;
use crate::senses::Creature;
use crate::tally::Why;
use crate::young::Life;
use crate::{Flat, Point, Sim, Sound, TICK, TICK_RATE, Turn, World, heading};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

/// From which day of the year to which those that live elsewhere fly by to the south, and to the north.
const PASS_SOUTH: (f64, f64) = (6.3, 8.8);
const PASS_NORTH: (f64, f64) = (20.2, 22.5);
/// How near the nearest goose with a herd is that one without joins, in blocks.
const TOGETHER: f32 = 128.0;
/// About how many seconds it is from one that flies by to the next, and how many geese those have.
const PASSES: f32 = 130.0;
const PASSING: (f32, f32) = (7.0, 15.0);
/// How far to a side of the player they do, in blocks.
const ASIDE: f32 = 70.0;

/// How far from the middle of their herd's spot flocks land, in blocks each way, and how many places they look at.
const APART: f32 = 32.0;
const LOOKS: usize = 12;
/// How far from the player flocks fly, in blocks; how high over the ground; and how fast, and how fast they climb.
pub(crate) const SEEN: f32 = 260.0;
const HIGH: f32 = 42.0;
const SPEED: f32 = 14.0;
const CLIMB: f32 = 5.0;
/// How fast they are when they take off, and get faster each second.
const START: f32 = 5.0;
const FASTER: f32 = 1.2;
/// How far behind and beside the one in front each flies, in blocks.
const BEHIND: f32 = 2.0;
const BESIDE: f32 = 1.8;
/// How far from where they land they come apart.
const LANDS: f32 = 28.0;
/// Seconds between the calls of a flock, and of a goose on the water.
const FLOCK_CALLS: (f32, f32) = (0.5, 1.8);
const CALLS: (f32, f32) = (15.0, 60.0);

/// How far one that's scared flies, in blocks.
const FLEES: (f32, f32) = (16.0, 45.0);
/// Seconds until it looks for a way to fly again, when there was none.
const TRIES_AGAIN: f32 = 3.0;
/// How many places it considers.
const PLACES: u32 = 50;
/// How near a flock that's down one has to be to join it, and how far off it's no longer of it, in blocks.
const JOINS: f32 = 30.0;
const STRAYS: f32 = 60.0;
/// Two flocks this close are one from then on. None has more than so many, unless it came like that.
const MEETS: f32 = 12.0;
const MOST: usize = 20;
/// How far from its middle a flock reaches: at least this, and so much more the more there are.
const ROOM: f32 = 2.0;
const ROOM_EACH: f32 = 1.2;
/// How far from its nest one goes along with its flock, in blocks.
const BY_NEST: f32 = 30.0;
/// How near its place in the flock one is there.
const THERE: f32 = 1.5;
/// Seconds that one keeps the same place in it, and that a flock stays somewhere, and how far it goes then.
const SHIFTS: f32 = 15.0;
const STAYS: (f32, f32) = (20.0, 60.0);
const MOVES: (f32, f32) = (8.0, 20.0);
/// How often it goes to water, rather than ashore.
const WET: f32 = 0.85;
/// Seconds that a flock is wary after any of it noticed something.
const WARY: f32 = 2.0;
const SWIMS: f32 = 1.0;
const SWIMS_OFF: f32 = 3.5;

/// Where a flock starts, from the player: as far as they're seen, on the way back from where it lands. Any further off, and
/// it would land at once.
fn starts(lands: Vec2, back: Vec2) -> Vec2 {
    let along = lands.dot(back);
    let left = along * along - lands.length_squared() + SEEN * SEEN;
    lands + back * (left.max(0.0).sqrt() - along).max(0.0)
}

/// Whether those from elsewhere fly by to the south, or to the north, if they do.
fn pass_south(time: f64) -> Option<bool> {
    let day = day_of_year(time);
    let within = |(from, to): (f64, f64)| (from..to).contains(&day);
    if within(PASS_SOUTH) { Some(true) } else { within(PASS_NORTH).then_some(false) }
}

/// Geese that fly together, high up.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Flock {
    /// The first one leads.
    pub geese: Vec<Animal>,
    /// Where the one that leads should be.
    lead: Point,
    heading: Vec2,
    speed: f32,
    /// How high it flies.
    cruise: f32,
    /// Whether they're of those that live in the world, and not just passing by.
    #[serde(skip)]
    pub(crate) lives_here: bool,
    /// The water where it lands, if it does.
    pub(crate) goal: Option<Point>,
    until_call: f32,
}

impl Flock {
    /// What a client elsewhere is told of one.
    pub(crate) fn seen(geese: Vec<Animal>) -> Self {
        Self {
            lives_here: false,
            geese,
            lead: Vec3::ZERO.into(),
            heading: Vec2::ZERO,
            speed: 0.0,
            cruise: 0.0,
            goal: None,
            until_call: 0.0,
        }
    }

    fn new(mut geese: Vec<Animal>, lead: Point, heading: Vec2, speed: f32, goal: Option<Point>) -> Self {
        for (i, goose) in geese.iter_mut().enumerate() {
            (goose.asleep, goose.flight) = (false, None);
            // They don't all beat their wings at once.
            goose.airborne = 1.0 + (i as f32 * 0.77).fract();
        }
        Self { geese, lead, heading, speed, cruise: lead.y, goal, until_call: 0.0, lives_here: false }
    }

    /// Where one flies, in a V.
    fn place(&self, i: usize) -> Point {
        let row = i.div_ceil(2) as f32;
        let side = if i.is_multiple_of(2) { row } else { -row };
        let offset = self.heading.perp() * side * BESIDE - self.heading * row * BEHIND;
        self.lead + Vec3::new(offset.x, 0.0, offset.y)
    }

    fn tick(&mut self) {
        let mut to = self.cruise;
        if let Some(goal) = self.goal {
            let way = goal.xz() - self.lead.xz();
            self.heading = way.normalize_or(self.heading);
            to = to.min(goal.y + way.length() * 0.35);
        }
        self.speed = (self.speed + FASTER * TICK).min(SPEED);
        let fastest = if to < self.lead.y { 2.0 * CLIMB } else { CLIMB };
        let up = (to - self.lead.y).clamp(-fastest, fastest);
        let velocity = Vec3::new(self.heading.x * self.speed, up, self.heading.y * self.speed);
        self.lead += velocity * TICK;
        for i in 0..self.geese.len() {
            let place = self.place(i);
            let goose = &mut self.geese[i];
            goose.hold_still();
            goose.velocity = velocity + ((place - goose.pos) * 0.8).clamp_length_max(5.0);
            goose.entity.pos += goose.entity.velocity * TICK;
            goose.airborne += TICK;
            goose.since_hit += TICK;
            goose.turn_to(goose.velocity);
        }
    }

    pub(crate) fn hold_still(&mut self) {
        self.geese.iter_mut().for_each(|g| g.hold_still());
    }
}

impl World {
    /// Open water for a goose to fly to, away from something.
    fn water_to_land_on(&self, pos: Point, from: Point, mut random: impl FnMut() -> f32) -> Option<Point> {
        let away = pos.angle_from(from);
        (0..PLACES).find_map(|i| {
            // At worst, past it.
            let aside = if i < PLACES / 2 { 0.9 } else { PI };
            let angle = away + (random() * 2.0 - 1.0) * aside;
            let far = FLEES.0 + (FLEES.1 - FLEES.0) * random();
            self.place_to_float(pos.xz() + Vec2::from_angle(angle) * far)
        })
    }
}

/// Geese that are down together, on water or ashore. It decides what they do, and each of them goes along. It takes off as a
/// `Flock` to go far, and that's one of these again where it lands.
pub(crate) struct Raft {
    id: u32,
    /// The tags of those in it.
    geese: Vec<u32>,
    /// Where the middle of them is, and where it's going, or stays.
    middle: Point,
    at: Point,
    /// The tick when it goes elsewhere, and from when it can try to fly from something.
    moves_on: u32,
    flies_again: u32,
    /// For how many more seconds it's afraid, and of what's where.
    fear: f32,
    flees_from: Point,
    /// Where it bursts up to in this tick.
    flies_to: Option<Point>,
    asleep: bool,
}

/// What a flock is like in a tick, all of it together.
struct Mood {
    middle: Point,
    /// Whether any of it are in the air.
    flies: bool,
    /// For how long any of it is afraid, and of what's where.
    scared: Option<(f32, Point)>,
    tired: bool,
}

/// What a goose has to know of what its flock does.
#[derive(Clone, Copy)]
pub(crate) struct Plan {
    at: Point,
    room: f32,
    flees_from: Option<Point>,
    flies_to: Option<Point>,
    asleep: bool,
}

impl Raft {
    fn new(id: u32, geese: Vec<u32>, at: Point, ticks: u32) -> Self {
        Self {
            id,
            geese,
            middle: at,
            at,
            moves_on: ticks + in_ticks(STAYS.0),
            flies_again: ticks,
            fear: 0.0,
            flees_from: at,
            flies_to: None,
            asleep: false,
        }
    }

    /// If it just burst up, those that couldn't, like goslings, or that sit on eggs, are a flock of their own from then on.
    /// Otherwise what scares them would scare the rest again, wherever that is by now.
    fn leave_behind(&mut self, geese: &HashMap<u32, &Animal>, ids: &mut u32, ticks: u32) -> Option<Self> {
        self.flies_to.take()?;
        let flies = |tag: &u32| geese.get(tag).is_some_and(|g| g.flight.is_some());
        let (up, left): (Vec<_>, Vec<_>) = self.geese.iter().partition(|tag| flies(tag));
        if up.is_empty() || left.is_empty() {
            return None;
        }
        let middle = Point::middle_of(left.iter().filter_map(|tag| geese.get(tag)).map(|g| g.pos))?;
        self.geese = up;
        *ids += 1;
        let left = Self::new(*ids, left, middle, ticks);
        Some(Self { fear: self.fear, flees_from: self.flees_from, flies_again: self.flies_again, ..left })
    }

    /// Of those of it that there are.
    fn mood(&self, geese: &HashMap<u32, &Animal>, threats: &[Creature], hour: f32) -> Option<Mood> {
        let its: Vec<&Animal> = self.geese.iter().filter_map(|tag| geese.get(tag).copied()).collect();
        let middle = Point::middle_of(its.iter().map(|g| g.pos))?;
        let down = || its.iter().filter(|g| g.flight.is_none());
        // One that notices something is enough. What's nearest is worse than what any of them only remembers.
        let heard = down().filter_map(|g| {
            let threat = g.hears_any(threats)?;
            Some((threat.pos.distance(g.pos), (WARY.max(g.fear), threat.pos)))
        });
        let heard = heard.min_by(|a, b| a.0.total_cmp(&b.0)).map(|h| h.1);
        let fears = || down().filter(|g| g.fear > 0.0).map(|g| (g.fear, g.warned_of.unwrap_or(g.flees_from)));
        Some(Mood {
            middle,
            flies: its.iter().any(|g| g.flight.is_some()),
            scared: heard.or_else(|| fears().max_by(|a, b| a.0.total_cmp(&b.0))),
            tired: 2 * its.iter().filter(|g| g.is_tired(hour)).count() > its.len(),
        })
    }

    fn decide(&mut self, mood: &Mood, world: &World, ticks: u32, random: &mut Random) {
        (self.middle, self.flies_to) = (mood.middle, None);
        self.fear -= TICK;
        if let Some((fear, from)) = mood.scared {
            (self.fear, self.flees_from) = (self.fear.max(fear), from);
        }
        self.asleep = mood.tired && self.fear <= 0.0;
        if self.fear > 0.0 {
            if mood.scared.is_some() && ticks >= self.flies_again {
                self.flies_again = ticks + in_ticks(TRIES_AGAIN);
                let water = world.water_to_land_on(self.middle, self.flees_from, || random.next());
                let land = || world.landing(Kind::Goose, self.middle, Some(self.flees_from), false, random);
                self.flies_to = water.or_else(land);
                self.at = self.flies_to.unwrap_or(self.middle);
            }
            self.moves_on = ticks + in_ticks(STAYS.0);
        } else if !mood.flies && self.at.xz().distance(self.middle.xz()) > JOINS {
            // It swam off, or couldn't get there.
            self.at = self.middle;
        } else if ticks >= self.moves_on && !self.asleep && !mood.flies {
            self.moves_on = ticks + in_ticks(random.between(STAYS.0, STAYS.1));
            self.at = world.next_for_geese(self.middle, random).unwrap_or(self.at);
        }
    }

    fn plan(&self) -> Plan {
        Plan {
            at: self.at,
            room: herding::room_for(self.geese.len(), (ROOM, ROOM_EACH)),
            flees_from: (self.fear > 0.0).then_some(self.flees_from),
            flies_to: self.flies_to,
            asleep: self.asleep,
        }
    }
}

impl Plan {
    /// The place of one in its flock, which is another now and then.
    fn place(&self, goose: &Animal, ticks: u32) -> Flat {
        let shift = (ticks as f32 / in_ticks(SHIFTS) as f32 + goose.habit) as i32;
        let [angle, far] = [0, 1].map(|salt| hash01(0x6EE5 + salt, goose.tag as i32, shift));
        self.at.xz() + Vec2::from_angle(angle * TAU) * far.sqrt() * self.room
    }
}

fn in_ticks(seconds: f32) -> u32 {
    (seconds * TICK_RATE as f32) as u32
}

/// Let each be in a flock with those around it. They stay in that, unless they lose it.
fn gather(rafts: &mut Vec<Raft>, geese: &[&Animal], ids: &mut u32, ticks: u32) {
    let by_tag: HashMap<u32, &Animal> = geese.iter().map(|g| (g.tag, *g)).collect();
    let left: Vec<_> = rafts.iter_mut().filter_map(|raft| raft.leave_behind(&by_tag, ids, ticks)).collect();
    rafts.extend(left);
    for raft in rafts.iter_mut() {
        let middle = raft.middle.xz();
        let is_near = |g: &&Animal| g.flight.is_some() || g.pos.xz().distance(middle) < STRAYS;
        raft.geese.retain(|tag| by_tag.get(tag).is_some_and(is_near));
    }
    rafts.retain(|raft| !raft.geese.is_empty());
    let known: HashSet<u32> = rafts.iter().flat_map(|raft| raft.geese.iter().copied()).collect();
    // Those in the air may only be passing over others.
    let is_up = |raft: &Raft| raft.geese.iter().any(|tag| by_tag.get(tag).is_some_and(|g| g.flight.is_some()));
    for goose in geese.iter().filter(|g| !known.contains(&g.tag)) {
        let far = |raft: &Raft| raft.middle.xz().distance(goose.pos.xz());
        match rafts
            .iter_mut()
            .filter(|r| r.fear <= 0.0 && r.geese.len() < MOST && !is_up(r) && far(r) < JOINS)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
        {
            Some(raft) => raft.geese.push(goose.tag),
            None => {
                *ids += 1;
                rafts.push(Raft::new(*ids, vec![goose.tag], goose.pos, ticks));
            }
        }
    }
    if Job::Rafts.is_due(ticks) {
        let mut i = 0;
        while i < rafts.len() {
            let raft = &rafts[i];
            let meets = |other: &Raft| {
                raft.fear.max(other.fear) <= 0.0
                    && !is_up(raft)
                    && !is_up(other)
                    && raft.geese.len() + other.geese.len() <= MOST
                    && raft.middle.xz().distance(other.middle.xz()) < MEETS
            };
            match rafts[..i].iter().position(meets) {
                Some(into) => {
                    let geese = rafts.remove(i).geese;
                    rafts[into].geese.extend(geese);
                }
                None => i += 1,
            }
        }
    }
}

impl World {
    /// The first of these places that's on water, and the first ashore.
    fn water_or_land(&self, places: &[Flat]) -> (Option<Point>, impl Fn() -> Option<Point>) {
        let stand = || places.iter().find_map(|at| self.place_to_stand(at.with_y(0.0)));
        (places.iter().find_map(|at| self.place_to_float(*at)), stand)
    }

    /// Where a flock that's here goes next: mostly on water.
    fn next_for_geese(&self, from: Point, random: &mut Random) -> Option<Point> {
        let mut near = || {
            let way = Vec2::from_angle(random.between(0.0, TAU));
            from.xz() + way * random.between(MOVES.0, MOVES.1)
        };
        let places: Vec<Flat> = (0..LOOKS).map(|_| near()).collect();
        let (float, stand) = self.water_or_land(&places);
        float.filter(|_| random.next() < WET).or_else(stand)
    }
}

impl Animal {
    /// Where it goes instead of its place in its flock, if that's too far from its nest: its eggs would get cold.
    fn by_its_nest(&self, place: Flat) -> Flat {
        let nest = self.nest.filter(|_| !self.is_chick()).map(|p| nests::middle(p).xz());
        nest.filter(|nest| nest.distance(place) > BY_NEST).unwrap_or(place)
    }

    /// To its place in its flock, as far as it sees a way from where it is. It needn't get there.
    fn swim_to_place(&mut self, world: &World, ticks: u32, place: Flat) -> Vec3 {
        if self.pos.xz().distance(place) < THERE {
            return Vec3::ZERO;
        }
        let is_on_it = self.is_under_way(Aim::Flock) && self.route.as_ref().is_some_and(|r| ticks < r.until);
        // Something may be in its way by now.
        let goes_on = is_on_it && !self.blocked;
        if !goes_on && ticks >= self.looked[Aim::Flock as usize] && !self.is_in_the_air() {
            let gait = self.gait();
            let far = |p: IVec3| paths::center(p).xz().distance(place);
            // To the end, as looking takes long, and its place is seldom another by then.
            self.pick(world, &gait, Aim::Flock, ticks + in_ticks(SHIFTS), |p, way| -far(p) - 0.3 * way);
            let waits = if self.is_under_way(Aim::Flock) { paths::LOOKS } else { paths::LOOKS_FOR_OTHERS };
            // Not all at once.
            self.looked[Aim::Flock as usize] = ticks + waits + (self.habit * waits as f32) as u32;
        }
        // It may still have the way on which it fled.
        if self.is_under_way(Aim::Flock) { self.walk(world, SWIMS) } else { Vec3::ZERO }
    }
}

impl Sim {
    /// Let flocks that are down decide what they do. `threats` is what geese may be afraid of.
    pub(crate) fn tick_rafts(&mut self, threats: &[Creature]) {
        let hour = self.hour();
        let (all, Animals { rafts, raft_ids, random, plans, .. }) =
            (&mut self.entities.animals, &mut self.around.animals);
        let is_wild = |a: &&Animal| a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
        let geese: Vec<&Animal> = all.iter().filter(is_wild).collect();
        gather(rafts, &geese, raft_ids, self.around.ticks);
        let by_tag: HashMap<u32, &Animal> = geese.iter().map(|g| (g.tag, *g)).collect();
        plans.clear();
        for raft in rafts {
            if let Some(mood) = raft.mood(&by_tag, threats, hour) {
                raft.decide(&mood, &self.around.world, self.around.ticks, random);
            }
            plans.extend(raft.geese.iter().map(|tag| (*tag, raft.plan())));
        }
    }
}

impl Turn<'_> {
    pub(crate) fn tick_goose(&mut self, goose: &mut Animal, threats: &[Creature]) {
        if goose.flight.is_some() {
            return goose.fly(&self.world);
        }
        if goose.life.tame {
            return self.tick_tame_goose(goose, threats);
        }
        // It may have been tame, and idle.
        goose.skipped = 0;
        goose.fear -= goose.since_it_decided();
        if goose.fear <= 0.0 {
            goose.warned_of = None;
        }
        let Some(&plan) = self.animals.plans.get(&goose.tag) else {
            return goose.step(&self.world, Vec3::ZERO, false);
        };
        let place = plan.place(goose, self.ticks);
        // One on its eggs only leaves them for what it's afraid of itself.
        let sits = goose.nest.is_some_and(|p| goose.pos.distance(nests::middle(p)) < nests::IN);
        let stays = sits && goose.fear <= 0.0 && goose.hears_any(threats).is_none();
        if let Some(from) = plan.flees_from.filter(|_| !stays) {
            goose.asleep = false;
            if let Some(to) = plan.flies_to.filter(|_| !goose.is_chick()) {
                let its = self.world.place_to_float(place).or_else(|| self.world.place_to_stand(place.with_y(0.0)));
                if its.is_some_and(|to| self.fly_to(goose, to, 0.0, true)) || self.fly_to(goose, to, 0.0, true) {
                    return self.make_noise(Sound::Honk, goose.pos);
                }
            }
            let away = goose.pos - from;
            let wanted = goose.flee_to_water(&self.around.world, away, SWIMS_OFF, &mut self.around.animals.random);
            return goose.step(&self.world, wanted, goose.hops);
        }
        if self.tick_nesting(goose, plan.asleep) {
            return;
        }
        goose.until_flight = goose.until_flight.min(0.0);
        goose.asleep = plan.asleep;
        if goose.asleep {
            return goose.step(&self.world, Vec3::ZERO, false);
        }
        goose.until_voice -= goose.since_it_decided();
        let calls = goose.until_voice <= 0.0;
        let wanted = match self.follow(goose) {
            Some(wanted) => wanted,
            None => goose.swim_to_place(&self.world, self.ticks, goose.by_its_nest(place)),
        };
        goose.step(&self.world, wanted, goose.hops);
        if calls {
            goose.until_voice = self.animals.voices.between(CALLS.0, CALLS.1);
            if !self.is_hushed(goose) {
                self.make_noise(Sound::Honk, goose.pos);
            }
        }
    }
}

impl Sim {
    pub(crate) fn tick_flocks(&mut self) {
        if self.animals.spawning && self.is_due(Job::Geese) {
            self.send_off();
            self.pass_geese();
        }
        let players = self.entities.me.whereabouts();
        let mut flocks = std::mem::take(&mut self.animals.flocks);
        for flock in &mut flocks {
            if self.is_due(Job::FlockHeight) {
                flock.cruise = self.flock_height(flock.lead.xz());
            }
            flock.tick();
            flock.until_call -= TICK;
            if flock.until_call <= 0.0 && !flock.geese.is_empty() {
                let voices = &mut self.animals.voices;
                flock.until_call = voices.between(FLOCK_CALLS.0, FLOCK_CALLS.1);
                let i = (voices.next() * flock.geese.len() as f32) as usize;
                let at = flock.geese.get(i).map_or(flock.lead, |g| g.pos);
                self.make_noise(Sound::Honk, at);
            }
        }
        // All of one may have been shot.
        flocks.retain(|flock| !flock.geese.is_empty());
        for flock in std::mem::take(&mut flocks) {
            let off = players.distance(flock.lead.xz()) > SEEN * 1.2;
            match flock.goal {
                Some(goal) if off || goal.xz().distance(flock.lead.xz()) < LANDS => self.land_flock(flock.geese, goal),
                None if off && flock.lives_here => {
                    for goose in &flock.geese {
                        self.animals.ecology.tally.note(goose.kind, Why::Left);
                        self.populations.leave(goose);
                    }
                }
                None if off => {}
                _ => flocks.push(flock),
            }
        }
        self.animals.flocks = flocks;
    }

    /// They each fly the rest of the way. Any that can't are there right away, which isn't seen from afar.
    fn land_flock(&mut self, geese: Vec<Animal>, goal: Point) {
        let first = self.entities.animals.len();
        for mut goose in geese {
            let random = &mut self.around.animals.random;
            let mut spot = || {
                let aside = Vec2::from_angle(random.between(0.0, TAU)) * random.between(0.0, 7.0);
                let at = goal + Vec3::new(aside.x, 0.0, aside.y);
                // It may have frozen again.
                self.around.world.place_to_float(at.xz()).or_else(|| self.around.world.place_to_stand(at))
            };
            match (0..8).find_map(|_| goose.plan_flight(&self.around.world, spot()?)) {
                Some(flight) => {
                    goose.flight = Some(flight);
                    self.entities.animals.push(goose);
                }
                None => {
                    goose.pos = (0..8).find_map(|_| spot()).unwrap_or(goal);
                    self.entities.animals.push(goose);
                }
            }
        }
        // They're still one flock.
        let tags = (first..self.entities.animals.len()).map(|i| self.tagged(i).tag).collect();
        self.animals.raft_ids += 1;
        self.around.animals.rafts.push(Raft::new(self.around.animals.raft_ids, tags, goal, self.around.ticks));
    }

    /// A flock that comes from somewhere and flies south, or north, or to land on some water.
    pub fn add_flock(&mut self, from: Point, count: usize, south: bool, goal: Option<Point>) {
        let heading = if south { Vec2::Y } else { Vec2::NEG_Y };
        let mut flock = Flock::new(Vec::new(), from, heading, SPEED, goal);
        if let Some(goal) = goal {
            flock.heading = (goal.xz() - from.xz()).normalize_or(heading);
        }
        let geese = (0..count).map(|i| {
            let mut goose = Animal::at(Kind::Goose, flock.place(i));
            (goose.food, goose.life.rested) = (0.9, Life::rested_at(Kind::Goose, goose.pos.xz()));
            goose.yaw = heading::yaw(Vec3::new(flock.heading.x, 0.0, flock.heading.y));
            goose
        });
        let geese = geese.collect();
        self.animals.flocks.push(Flock::new(geese, from, flock.heading, SPEED, goal));
    }

    /// How high a flock flies in a column.
    fn flock_height(&self, p: Flat) -> f32 {
        let IVec3 { x, z, .. } = p.with_y(0.0).floor().as_ivec3();
        self.world.land.ground(x, z).max(self.world.land.level(x, z)) as f32 + HIGH
    }

    /// Where a flock lands about a place: on water, or else on land. Each has its own, or a big herd would be in a heap.
    fn landing_place(&mut self, about: Flat) -> Point {
        let random = &mut self.animals.random;
        let mut near = || about + Vec2::new(random.between(-APART, APART), random.between(-APART, APART));
        let places: Vec<Flat> = (0..LOOKS).map(|_| near()).collect();
        let (float, stand) = self.world.water_or_land(&places);
        let above = || places[0].with_y(self.flock_height(places[0]) - HIGH + 1.0).into();
        float.or_else(stand).unwrap_or_else(above)
    }

    /// Let some of a herd fly in to where it is now.
    pub(crate) fn welcome_geese(&mut self, back: &[Head]) {
        let Some(first) = back.first() else { return };
        let herd = first.herd.zip(self.populations.regions());
        let at = herd.and_then(|(tag, regions)| regions.herd_spot(tag)).unwrap_or(first.at);
        let was = herd.and_then(|(tag, regions)| regions.herd_from(tag)).unwrap_or(at);
        let back_there = (was - at).normalize_or(Vec2::Y);
        let player = self.entities.me.whereabouts().nearest(at).unwrap_or(at);
        let aside = self.animals.random.between(-60.0, 60.0);
        let from = player + starts(at - player + back_there.perp() * aside, back_there);
        let goal = self.landing_place(at);
        self.add_flock(from.with_y(self.flock_height(from)), back.len(), false, Some(goal));
        let geese = self.animals.flocks.last_mut().into_iter().flat_map(|flock| &mut flock.geese);
        for (goose, head) in geese.zip(back) {
            goose.herd = head.herd;
            if let Some(body) = &head.body {
                (goose.life, goose.food, goose.hibernating) = (body.life, body.food, body.hibernating);
                goose.health = goose.life.health(goose.kind);
            }
        }
    }

    /// Those without a herd join that of the nearest goose that has.
    fn join_herds(&mut self) {
        let all = &self.entities.animals;
        let is_wild = |a: &&Animal| a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
        let others: Vec<_> = all.iter().filter(is_wild).filter_map(|a| Some((a.pos, a.herd?))).collect();
        for goose in self.entities.animals.iter_mut().filter(|a| is_wild(&&**a) && a.herd.is_none()) {
            let near = others.iter().map(|(pos, herd)| (pos.distance(goose.pos), herd)).filter(|o| o.0 < TOGETHER);
            goose.herd = near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|o| *o.1);
        }
    }

    /// Let those near players go after their herd, once that's in another region. Chicks can't fly yet, and those with eggs
    /// or chicks wait for them.
    fn send_off(&mut self) {
        if self.is_night() {
            return;
        }
        self.join_herds();
        let Some(regions) = self.around.populations.regions() else { return };
        let nests = self.animals.ecology.nests.iter().filter(|n| !n.eggs.is_empty()).map(|n| n.mother);
        let mut busy = self.entities.with_chicks();
        busy.extend(nests.filter(|id| *id > 0));
        let rafts = self.animals.rafts.iter().flat_map(|raft| raft.geese.iter().map(|tag| (*tag, raft.id)));
        let rafts: HashMap<u32, u32> = rafts.collect();
        let goes_to = |a: &Animal| {
            let is_goose = a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
            let leaves = is_goose && !a.is_chick() && !busy.contains(&a.life.id);
            // Those that were just loaded are in a flock the next time.
            Some((regions.left_behind(a.herd.filter(|_| leaves)?, a.pos.xz())?, *rafts.get(&a.tag)?))
        };
        let mut flocks: BTreeMap<_, (Flat, Vec<Animal>)> = BTreeMap::new();
        let mut stay = Vec::new();
        for animal in std::mem::take(&mut self.entities.animals) {
            match goes_to(&animal) {
                Some((to, raft)) => {
                    flocks.entry((animal.herd, raft)).or_insert((to, Vec::new())).1.push(animal);
                }
                None => stay.push(animal),
            }
        }
        self.entities.animals = stay;
        for (to, geese) in flocks.into_values() {
            let Some(middle) = Point::middle_of(geese.iter().map(|g| g.pos)) else { continue };
            self.make_noise(Sound::Wings, middle);
            let heading = (to - middle.xz()).normalize_or(Vec2::Y);
            let flock = Flock::new(geese, middle, heading, START, None);
            // They climb from the start.
            let cruise = self.flock_height(middle.xz());
            self.animals.flocks.push(Flock { lives_here: true, cruise, ..flock });
        }
    }

    /// Now and then, let a flock from elsewhere fly by.
    fn pass_geese(&mut self) {
        let Some(south) = pass_south(self.time) else { return };
        if self.is_night() || self.storm() > 0.2 {
            return;
        }
        let players = self.entities.me.whereabouts();
        let random = &mut self.animals.random;
        if random.next() > 1.0 / PASSES {
            return;
        }
        let count = random.between(PASSING.0, PASSING.1) as usize;
        let aside = random.between(-ASIDE, ASIDE);
        let seen_by = players.0[(random.next() * players.0.len() as f32) as usize % players.0.len()];
        let from = seen_by + Vec2::new(aside, if south { -SEEN } else { SEEN });
        self.add_flock(from.with_y(self.flock_height(from)), count, south, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::ChunkPos;
    use crate::climate::YEAR;
    use crate::nests::{Egg, Nest};
    use crate::regions::GOOD_LAND;
    use crate::{Block, DAY, Material};

    /// A scared goose that's inside of something, so many blocks high.
    fn scared_in(block: Block, high: i32) -> (Sim, Animal) {
        let mut sim = crate::made::sim(1, 1);
        sim.collapses = false;
        let p = sim.entities.me.player.pos.floor().as_ivec3();
        for off in (-1..=1).flat_map(|x| (-1..=1).flat_map(move |z| (0..high).map(move |y| IVec3::new(x, y, z)))) {
            sim.world.set(p + off, block);
        }
        let mut goose = Animal::at(Kind::Goose, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (goose.fear, goose.until_flight, goose.flees_from) = (2.0, 0.0, goose.pos + Vec3::X * 5.0);
        (sim, goose)
    }

    fn tick_alone(sim: &mut Sim, goose: &mut Animal) {
        goose.tag = 1;
        sim.entities.animals = vec![goose.clone()];
        sim.tick_rafts(&[]);
        sim.entities.animals.clear();
        sim.turn().tick_goose(goose, &[]);
    }

    /// Let them all be in flocks.
    fn gathered(sim: &mut Sim) {
        for i in 0..sim.entities.animals.len() {
            sim.tagged(i);
        }
        sim.tick_rafts(&[]);
    }

    fn goose_at(tag: u32, x: f32) -> Animal {
        let mut goose = Animal::at(Kind::Goose, Vec3::X * x);
        goose.tag = tag;
        goose
    }

    #[test]
    fn they_stay_in_their_flock_unless_they_lose_it() {
        let (mut rafts, mut ids) = (Vec::new(), 0);
        let mut gathered = |xs: &[(u32, f32)]| {
            let geese: Vec<_> = xs.iter().map(|(tag, x)| goose_at(*tag, *x)).collect();
            gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &mut ids, 1);
            rafts.iter().map(|r| r.geese.clone()).collect::<Vec<_>>()
        };
        assert_eq!(gathered(&[(1, 0.0), (2, 10.0), (3, 100.0)]), [vec![1, 2], vec![3]]);
        assert_eq!(gathered(&[(1, 0.0), (2, JOINS + 10.0), (3, 100.0)]), [vec![1, 2], vec![3]], "near enough to stay");
        assert_eq!(gathered(&[(1, 0.0), (2, 90.0), (3, 100.0)]), [vec![1], vec![3, 2]]);
        assert_eq!(gathered(&[(3, 100.0)]), [vec![3]]);
    }

    #[test]
    fn those_that_stay_behind_no_longer_scare_the_rest() {
        let mut geese = [goose_at(1, 0.0), goose_at(2, 2.0), goose_at(3, 4.0)];
        for goose in &mut geese[..2] {
            goose.flight = Some(crate::birds::Flight::along(goose.pos, goose.pos, vec![goose.pos], false));
        }
        let mut rafts =
            vec![Raft { fear: 1.0, flies_to: Some(geese[0].pos), ..Raft::new(1, vec![1, 2, 3], geese[0].pos, 0) }];
        let meets = (0..).find(|&tick| Job::Rafts.is_due(tick)).unwrap();
        for tick in [meets, meets + 1] {
            gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &mut 1, tick);
            assert_eq!(rafts.iter().map(|r| r.geese.clone()).collect::<Vec<_>>(), [vec![1, 2], vec![3]]);
        }
        // Once nothing scares them any more, they meet again.
        rafts.iter_mut().for_each(|raft| raft.fear = 0.0);
        gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &mut 1, meets);
        assert_eq!(rafts.len(), 2, "not while they're in the air");
        geese.iter_mut().for_each(|goose| goose.flight = None);
        gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &mut 1, meets);
        assert_eq!(rafts.len(), 1);
    }

    #[test]
    fn one_that_can_not_get_nearer_does_not_look_again_at_once() {
        let sim = crate::made::sim(1, 1);
        let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        let place = goose.pos.xz() + Vec2::X * 9.0;
        goose.swim_to_place(&sim.world, 100, place);
        let until = goose.looked[Aim::Flock as usize];
        assert!(until >= 100 + paths::LOOKS);
        goose.route = None;
        goose.swim_to_place(&sim.world, 101, place);
        assert!(goose.route.is_none() && goose.looked[Aim::Flock as usize] == until);
    }

    #[test]
    fn one_looks_again_if_something_is_in_its_way_but_not_in_the_air() {
        let sim = crate::made::sim(1, 1);
        let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        let place = goose.pos.xz() + Vec2::X * 9.0;
        let looks = |goose: &mut Animal, ticks| {
            let looked = goose.looked[Aim::Flock as usize];
            goose.swim_to_place(&sim.world, ticks, place);
            goose.looked[Aim::Flock as usize] != looked
        };
        goose.airborne = 0.1;
        assert!(!looks(&mut goose, 100));
        goose.airborne = 0.0;
        assert!(looks(&mut goose, 101));
        let later = goose.looked[Aim::Flock as usize];
        assert!(goose.is_under_way(Aim::Flock) && !looks(&mut goose, later));
        goose.blocked = true;
        assert!(looks(&mut goose, later));
    }

    #[test]
    fn one_that_waits_to_look_does_not_go_on_fleeing() {
        let sim = crate::made::sim(1, 1);
        let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        let place = goose.pos.xz() + Vec2::X * 9.0;
        goose.swim_to_place(&sim.world, 100, place);
        goose.route.as_mut().unwrap().aim = Aim::Away;
        assert_eq!(goose.swim_to_place(&sim.world, 101, place), Vec3::ZERO);
    }

    #[test]
    fn one_looks_for_a_way_to_its_place_once_and_gets_there() {
        let mut sim = crate::made::sim(1, 1);
        let at = sim.world.prepare(0, 0);
        let mut goose = Animal::at(Kind::Goose, at);
        let place = at.xz() + Vec2::X * 6.0;
        let (mut looks, mut ticks) = (0, 100);
        while goose.pos.xz().distance(place) >= THERE && ticks < 100 + in_ticks(SHIFTS) {
            let looked = goose.looked[Aim::Flock as usize];
            let wanted = goose.swim_to_place(&sim.world, ticks, place);
            goose.step(&sim.world, wanted, goose.hops);
            looks += u32::from(goose.looked[Aim::Flock as usize] != looked);
            ticks += 1;
        }
        assert!(goose.pos.xz().distance(place) < THERE, "{}", goose.pos.xz().distance(place));
        assert_eq!(looks, 1);
    }

    #[test]
    fn all_of_a_flock_flee_from_what_one_of_it_is_afraid_of() {
        let mut geese = [goose_at(1, 0.0), goose_at(2, 20.0)];
        let raft = Raft::new(1, vec![1, 2], geese[0].pos, 0);
        let scared = |geese: &[Animal]| {
            let by_tag = geese.iter().map(|g| (g.tag, g)).collect();
            raft.mood(&by_tag, &[], 12.0).unwrap().scared.map(|s| s.0)
        };
        assert_eq!(scared(&geese), None);
        geese[1].fear = 3.0;
        assert_eq!(scared(&geese), Some(3.0));
    }

    #[test]
    fn what_a_flock_notices_is_worse_than_what_it_was_warned_of() {
        let mut geese = [goose_at(1, 0.0), goose_at(2, 5.0)];
        (geese[0].fear, geese[0].warned_of) = (5.0, Some(Point::from(Vec3::X * 40.0)));
        let wolf = Animal::at(Kind::Wolf, geese[1].pos + Vec3::Z * 2.0);
        let raft = Raft::new(1, vec![1, 2], geese[0].pos, 0);
        let by_tag = geese.iter().map(|g| (g.tag, g)).collect();
        let from = |threats: &[Creature]| raft.mood(&by_tag, threats, 12.0).unwrap().scared.unwrap().1;
        assert!(from(&[]).distance(Point::from(Vec3::X * 40.0)) < 0.1);
        assert!(from(&[Creature::animal(0, &wolf)]).distance(wolf.pos) < 2.0);
    }

    #[test]
    fn one_with_a_nest_stays_near_that() {
        let mut goose = goose_at(1, 0.0);
        let (near, far) = (goose.pos.xz() + Vec2::X * 10.0, goose.pos.xz() + Vec2::X * 50.0);
        assert!(goose.by_its_nest(far).distance(far) < 0.1);
        goose.nest = Some(IVec3::ZERO);
        assert!(goose.by_its_nest(near).distance(near) < 0.1);
        assert!(goose.by_its_nest(far).distance(goose.pos.xz()) < 2.0);
    }

    #[test]
    fn geese_that_fly_in_do_not_all_lay_at_once() {
        let mut sim = crate::made::sim(1, 1);
        sim.add_flock(sim.entities.me.player.pos + Vec3::Y * 30.0, 20, false, None);
        let every = Kind::Goose.species().young.every;
        let soon = sim.animals.flocks[0].geese.iter().filter(|g| g.life.rested > every / 2.0).count();
        assert!((4..=16).contains(&soon), "{soon}");
    }

    #[test]
    fn they_burst_out_of_snow() {
        let (mut sim, mut goose) = scared_in(Block::Snow, 2);
        tick_alone(&mut sim, &mut goose);
        assert!(goose.flight.is_some());
        let heard: Vec<_> = sim.noises.iter().map(|n| n.sound).collect();
        assert_eq!(heard, [Sound::Break(Material::Snow), Sound::Wings, Sound::Honk]);
    }

    #[test]
    fn they_stay_where_they_are_if_they_can_not_fly() {
        let (mut sim, mut goose) = scared_in(Block::Stone, 5);
        let start = goose.pos;
        tick_alone(&mut sim, &mut goose);
        assert!(goose.flight.is_none() && sim.noises.is_empty());
        assert_eq!(goose.pos, start);
    }

    #[test]
    fn they_fly_by_only_when_the_seasons_change() {
        let day = |day: f64| pass_south(YEAR + day * DAY);
        assert_eq!([1.0, 7.5, 14.0, 21.0].map(day), [None, Some(true), None, Some(false)]);
    }

    /// Geese on water in winter, whose herd is this many chunks to the south. Returns how many take off, and how many stay.
    fn sent_off(south: i32) -> (usize, usize) {
        let mut sim = crate::made::sim(1, 2);
        sim.time = 9.5 * DAY;
        let mut regions = GOOD_LAND.clone();
        let here = ChunkPos::of_block(
            sim.entities.me.player.pos.x.floor() as i32,
            sim.entities.me.player.pos.z.floor() as i32,
        );
        let tag = regions.add_real_herd(Kind::Goose, ChunkPos::new(here.x, here.z + south), 3);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let mut of_herd = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        of_herd.herd = Some(tag);
        let mut tame = of_herd.clone();
        tame.life.tame = true;
        sim.entities.animals =
            vec![of_herd.clone(), of_herd, tame, Animal::at(Kind::Robin, sim.entities.me.player.pos)];
        gathered(&mut sim);
        sim.send_off();
        assert!(sim.animals.flocks.iter().all(|f| f.lives_here && f.heading.y > 0.9));
        assert!(sim.animals.flocks.iter().all(|f| f.cruise > f.lead.y + HIGH / 2.0), "they climb at once");
        (sim.animals.flocks.iter().map(|f| f.geese.len()).sum(), sim.entities.animals.len())
    }

    #[test]
    fn they_go_after_their_herd_whatever_the_date() {
        assert_eq!(sent_off(100), (2, 2));
        assert_eq!(sent_off(1), (0, 4));
    }

    #[test]
    fn those_with_chicks_or_eggs_wait_and_those_without_a_herd_go_along() {
        let mut sim = crate::made::sim(1, 2);
        sim.time = 9.5 * DAY;
        let mut regions = GOOD_LAND.clone();
        let here = ChunkPos::of_block(
            sim.entities.me.player.pos.x.floor() as i32,
            sim.entities.me.player.pos.z.floor() as i32,
        );
        let tag = regions.add_real_herd(Kind::Goose, ChunkPos::new(here.x, here.z + 100), 5);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let goose = |id: u32, herd: Option<u32>| {
            let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
            (goose.life.id, goose.herd) = (id, herd);
            goose
        };
        let mut chick = goose(0, Some(tag));
        (chick.life.age, chick.life.mother) = (0.0, 1);
        sim.entities.animals =
            vec![goose(1, Some(tag)), chick, goose(2, Some(tag)), goose(3, Some(tag)), goose(4, None)];
        let nest = Nest { eggs: vec![Egg::default()], ..Nest::new(Kind::Goose, 2, sim.entities.me.player.pos.xz()) };
        sim.animals.ecology.nests = vec![nest];
        gathered(&mut sim);
        sim.send_off();
        let gone: Vec<_> = sim.animals.flocks.iter().flat_map(|f| &f.geese).map(|g| (g.life.id, g.herd)).collect();
        assert_eq!(gone, [(3, Some(tag)), (4, Some(tag))]);
    }

    #[test]
    fn a_herd_flies_in_from_where_it_was_and_lands_above_ground() {
        for north in [-1] {
            let mut sim = crate::made::sim(1, 2);
            let here = ChunkPos::of_block(
                sim.entities.me.player.pos.x.floor() as i32,
                sim.entities.me.player.pos.z.floor() as i32,
            );
            let mut regions = GOOD_LAND.clone();
            let tag = regions.add_real_herd(Kind::Goose, here, 0);
            regions.herd_came_from(ChunkPos::new(here.x, here.z + 60 * north));
            sim.around.populations.set(regions, &sim.around.world.chunks);
            sim.welcome_geese(&[Head::number(Kind::Goose, sim.entities.me.player.pos.xz(), Some(tag), 1.0)]);
            let flock = &sim.animals.flocks[0];
            let goal = flock.goal.unwrap();
            assert!(flock.heading.y * (north as f32) < -0.7, "{north}: {}", flock.heading);
            assert!(goal.y > sim.world.land.ground(goal.x.floor() as i32, goal.z.floor() as i32) as f32);
        }
    }

    #[test]
    fn flocks_start_where_they_are_just_seen_wherever_they_land() {
        for lands in [Vec2::ZERO, Vec2::new(0.0, -120.0), Vec2::new(0.0, 120.0), Vec2::new(200.0, 60.0)] {
            let from = starts(lands, Vec2::NEG_Y);
            assert!((from.length() - SEEN).abs() < 0.1, "{lands}: {from}");
            assert!(from.y < lands.y && from.x == lands.x, "{lands}: {from}");
        }
        // It's already out of sight there.
        assert_eq!(starts(Vec2::new(0.0, -300.0), Vec2::NEG_Y), Vec2::new(0.0, -300.0));
    }

    #[test]
    fn flocks_of_a_big_herd_land_apart() {
        let mut sim = crate::made::sim(1, 2);
        let here = ChunkPos::of_block(
            sim.entities.me.player.pos.x.floor() as i32,
            sim.entities.me.player.pos.z.floor() as i32,
        );
        let mut regions = GOOD_LAND.clone();
        let tag = regions.add_real_herd(Kind::Goose, here, 0);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let head = Head::number(Kind::Goose, sim.entities.me.player.pos.xz(), Some(tag), 1.0);
        (0..8).for_each(|_| sim.welcome_geese(std::slice::from_ref(&head)));
        let goals: Vec<Point> = sim.animals.flocks.iter().filter_map(|f| f.goal).collect();
        let far = goals.iter().map(|g| g.distance(goals[0])).fold(0.0, f32::max);
        assert!(goals.len() == 8 && far > 14.0, "{far}");
    }

    #[test]
    fn a_flock_that_was_all_shot_is_gone() {
        let mut sim = crate::made::sim(1, 1);
        sim.add_flock(sim.entities.me.player.pos, 1, true, None);
        sim.animals.flocks[0].geese.clear();
        sim.tick_flocks();
        assert!(sim.animals.flocks.is_empty() && sim.noises.is_empty());
    }
}
