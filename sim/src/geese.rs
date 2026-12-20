//! Geese: they live on open water, fly off south in flocks in autumn, and come back in spring. Most songbirds leave and
//! come back as they do, but at night, and not in a V that's heard from afar.

use crate::animals::{Animal, Kind};
use crate::climate::{YEAR, day_of_year, latitude};
use crate::ecology::Roamer;
use crate::noise::place_hash01;
use crate::paths::Aim;
use crate::senses::Creature;
use crate::{Flat, Point, Sim, Sound, TICK, TICK_RATE, World, heading};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

/// From which day of the year to which they leave, and come back, when lakes have thawed.
const LEAVE: (f64, f64) = (6.0, 8.0);
const RETURN: (f64, f64) = (20.9, 22.5);
/// The same for those that live elsewhere, and are only seen flying by.
const PASS_SOUTH: (f64, f64) = (6.3, 8.8);
const PASS_NORTH: (f64, f64) = (20.2, 22.5);
/// When in the day flocks leave, of 1.
const SETS_OFF: (f64, f64) = (0.35, 0.7);
/// The same for songbirds.
const SETS_OFF_LATE: (f64, f64) = (0.86, 0.99);
/// Those in a square this wide leave together, in blocks.
const TOGETHER: f32 = 128.0;
/// From this `latitude` on, they stay for the winter.
const WARM: f32 = 0.65;
/// About how many seconds it is from one that flies by to the next, and how many geese those have.
const PASSES: f32 = 130.0;
const PASSING: (f32, f32) = (7.0, 15.0);
/// How far to a side of the player they do, in blocks.
const ASIDE: f32 = 70.0;
/// How many live together.
pub(crate) const FLOCK: usize = 6;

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
/// How near others are for it to go to them, how near is near enough, and how near it comes once it goes.
const KEEPS_TO: f32 = 30.0;
const CLOSE: f32 = 6.0;
const COMES_CLOSE: f32 = 3.5;
const SWIMS: f32 = 1.0;
const SWIMS_OFF: f32 = 3.5;

/// How many of those that live here in summer are here, 0 to 1.
pub(crate) fn share(time: f64) -> f32 {
    let day = day_of_year(time);
    let along = |(from, to): (f64, f64)| ((day - from) / (to - from)).clamp(0.0, 1.0);
    (1.0 - along(LEAVE) + along(RETURN)) as f32
}

/// Whether some may be on their way back.
pub(crate) fn return_at(time: f64) -> bool {
    day_of_year(time) >= RETURN.0
}

fn square(p: Flat) -> (i32, i32) {
    let p = (p.raw() / TOGETHER).floor().as_ivec2();
    (p.x, p.y)
}

/// Whether those that live here stay all year: that's where others fly to.
pub(crate) fn winters_here(p: Flat) -> bool {
    latitude(p.z.raw()) > WARM
}

/// Whether those that live here have left.
pub(crate) fn have_left(seed: u32, kind: Kind, p: Flat, time: f64) -> bool {
    if winters_here(p) {
        return false;
    }
    let (x, z) = square(p);
    let year = time.div_euclid(YEAR) as u32;
    let when =
        f64::from(place_hash01(seed ^ 0x6005E ^ year ^ kind.seed() << 16, x * TOGETHER as i32, z * TOGETHER as i32));
    let when = LEAVE.0 + when * (LEAVE.1 - LEAVE.0);
    let (from, to) = if kind.is_songbird() { SETS_OFF_LATE } else { SETS_OFF };
    let when = when.floor() + from + when.fract() * (to - from);
    (when..RETURN.0).contains(&day_of_year(time))
}

/// Whether all have.
pub(crate) fn all_left(time: f64) -> bool {
    (LEAVE.1..RETURN.0).contains(&day_of_year(time))
}

/// Whether those from elsewhere fly by to the south, or to the north, if they do.
fn pass_south(time: f64) -> Option<bool> {
    let day = day_of_year(time);
    let within = |(from, to): (f64, f64)| (from..to).contains(&day);
    if within(PASS_SOUTH) { Some(true) } else { within(PASS_NORTH).then_some(false) }
}

/// Geese that fly together, high up, or songbirds.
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
    goal: Option<Point>,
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

    /// Where it lands, along x and z.
    pub(crate) fn lands(&self) -> Option<Flat> {
        self.goal.map(|g| g.xz())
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
            goose.previous_pos = goose.pos;
            goose.velocity = velocity + ((place - goose.pos) * 0.8).clamp_length_max(5.0);
            goose.pos += goose.velocity * TICK;
            goose.airborne += TICK;
            goose.since_hit += TICK;
            goose.turn_to(goose.velocity);
        }
    }

    pub(crate) fn hold_still(&mut self) {
        self.geese.iter_mut().for_each(|g| g.previous_pos = g.pos);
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

impl Sim {
    /// `others` is where geese are.
    pub(crate) fn tick_goose(&mut self, goose: &mut Animal, threats: &[Creature], others: &[Point]) {
        if goose.flight.is_some() {
            return goose.fly(&self.world);
        }
        if goose.life.tame {
            return self.tick_tame_goose(goose, threats);
        }
        let threat = goose.hears_any(threats, goose.hears());
        if let Some(threat) = threat {
            goose.flees_from = threat.pos;
            goose.fear = goose.fear.max(2.0);
        }
        goose.fear -= TICK;
        if threat.is_some() || goose.fear <= 0.0 {
            goose.warned_of = None;
        }
        let tired = goose.is_tired(self.hour());
        let random = &mut self.animals.random;
        if goose.fear > 0.0 {
            goose.asleep = false;
            goose.until_flight -= TICK;
            let from = goose.warned_of.unwrap_or(goose.flees_from);
            if goose.until_flight <= 0.0 && !goose.is_chick() {
                let water = self.world.water_to_land_on(goose.pos, from, || random.next());
                let to = water.or_else(|| self.world.landing(goose.kind, goose.pos, Some(from), false, random));
                if to.is_some_and(|to| self.fly_to(goose, to, TRIES_AGAIN, true)) {
                    self.make_noise(Sound::Honk, goose.pos);
                    return;
                }
                goose.until_flight = TRIES_AGAIN;
            }
            let away = goose.pos - from;
            let wanted = goose.flee_to_water(&self.world, away, SWIMS_OFF, &mut self.animals.random);
            return goose.step(&self.world, wanted, goose.hops);
        }
        if self.tick_nesting(goose, tired) {
            return;
        }
        goose.until_flight = goose.until_flight.min(0.0);
        goose.asleep = tired;
        if goose.asleep {
            return goose.step(&self.world, Vec3::ZERO, false);
        }
        goose.until_voice -= TICK;
        let calls = goose.until_voice <= 0.0;
        // Not itself.
        let distance = |p: &Point| p.xz().distance(goose.pos.xz());
        let near: Vec<_> = others.iter().filter(|p| (0.01..KEEPS_TO).contains(&distance(p))).collect();
        // To all of them, so that they don't part in pairs.
        let middle = Point::middle_of(near.iter().map(|p| **p));
        let close = if goose.following { COMES_CLOSE } else { CLOSE };
        let flock = middle.filter(|to| distance(to) > close);
        let follows = self.follow(goose);
        goose.following |= flock.is_some() && !goose.is_young();
        let wanted = match flock {
            _ if let Some(wanted) = follows => wanted,
            Some(to) if self.gets_to(goose, Aim::Flock, to) => goose.walk(&self.world, SWIMS),
            _ => goose.wander_by_water(&self.world, self.ticks, SWIMS, &mut self.animals.random),
        };
        goose.step(&self.world, wanted, goose.hops);
        if calls {
            goose.until_voice = self.animals.voices.between(CALLS.0, CALLS.1);
            if !self.is_hushed(goose) {
                self.make_noise(Sound::Honk, goose.pos);
            }
        }
    }

    pub(crate) fn tick_flocks(&mut self) {
        if self.animals.spawning && self.ticks.is_multiple_of(TICK_RATE as u32) {
            self.welcome_geese();
            self.send_off();
            self.pass_geese();
        }
        let players = self.whereabouts();
        let mut flocks = std::mem::take(&mut self.animals.flocks);
        for flock in &mut flocks {
            if self.ticks.is_multiple_of(TICK_RATE as u32) {
                flock.cruise = self.flock_height(flock.lead.xz());
            }
            flock.tick();
            flock.until_call -= TICK;
            let honks = flock.geese.first().is_some_and(|g| g.kind == Kind::Goose);
            if honks && flock.until_call <= 0.0 {
                let voices = &mut self.animals.voices;
                flock.until_call = voices.between(FLOCK_CALLS.0, FLOCK_CALLS.1);
                let i = (voices.next() * flock.geese.len() as f32) as usize;
                let at = flock.geese.get(i).map_or(flock.lead, |g| g.pos);
                self.make_noise(Sound::Honk, at);
            }
        }
        for flock in std::mem::take(&mut flocks) {
            let off = players.distance(flock.lead.xz()) > SEEN * 1.2;
            match flock.goal {
                Some(goal) if off || goal.xz().distance(flock.lead.xz()) < LANDS => self.land_flock(flock.geese, goal),
                None if off && flock.lives_here => {
                    flock.geese.iter().for_each(|goose| self.populations.leave(goose));
                }
                None if off => {}
                _ => flocks.push(flock),
            }
        }
        self.animals.flocks = flocks;
    }

    /// They each fly the rest of the way. Any that can't are there right away, which isn't seen from afar.
    fn land_flock(&mut self, geese: Vec<Animal>, goal: Point) {
        for mut goose in geese {
            let random = &mut self.animals.random;
            let mut spot = || {
                let aside = Vec2::from_angle(random.between(0.0, TAU)) * random.between(0.0, 7.0);
                let at = goal + Vec3::new(aside.x, 0.0, aside.y);
                // It may have frozen again.
                self.world.place_to_float(at.xz()).or_else(|| self.world.place_to_stand(at))
            };
            match (0..8).find_map(|_| goose.plan_flight(&self.world, spot()?)) {
                Some(flight) => {
                    goose.flight = Some(flight);
                    self.animals.all.push(goose);
                }
                None => {
                    goose.pos = goal;
                    self.animals.ecology.roamers.push(goose.roamer());
                }
            }
        }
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
            goose.food = 0.9;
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

    /// Let those fly in that come back to water near a player.
    fn welcome_geese(&mut self) {
        for at in std::mem::take(&mut self.animals.ecology.arriving) {
            let player = self.whereabouts().nearest(at).unwrap_or(at);
            let aside = self.animals.random.between(-60.0, 60.0);
            // From out of sight.
            let from = at + Vec2::new(aside, (player.z - at.z).max(0.0) + SEEN * 0.8);
            let level = self.world.land.level(at.x.floor() as i32, at.z.floor() as i32);
            let goal = at.with_y(level as f32 + 1.0);
            self.add_flock(from.with_y(self.flock_height(from)), FLOCK, false, Some(goal.into()));
        }
    }

    /// Let those near players leave, when it's time.
    fn send_off(&mut self) {
        let (seed, time) = (self.world.seed(), self.time);
        let (night, late) = (self.is_night(), all_left(time));
        let leaves = |kind: Kind, p: Vec2, tame: bool| {
            let now = late || night == kind.is_songbird();
            kind.species().migrates && now && !tame && have_left(seed, kind, p.into(), time)
        };
        let mut flocks: BTreeMap<_, Vec<Animal>> = BTreeMap::new();
        let near = self.animals.all.extract_if(.., |a| !a.is_dead() && leaves(a.kind, a.pos.xz().raw(), a.life.tame));
        near.for_each(|goose| flocks.entry((goose.kind as u32, square(goose.pos.xz()))).or_default().push(goose));
        let players = self.whereabouts();
        // Songbirds that are farther off aren't seen.
        let far = |r: &mut Roamer| {
            r.kind == Kind::Goose && leaves(r.kind, r.pos.raw(), r.life.tame) && players.distance(r.pos) < SEEN
        };
        for r in self.animals.ecology.roamers.extract_if(.., far) {
            let level = self.world.land.level(r.pos.x.floor() as i32, r.pos.z.floor() as i32);
            let mut goose = Animal::at(Kind::Goose, r.pos.with_y(level as f32 + 1.0));
            (goose.food, goose.health, goose.life) = (r.food, r.health, r.life);
            flocks.entry((r.kind as u32, square(r.pos))).or_default().push(goose);
        }
        for geese in flocks.into_values() {
            let Some(middle) = Point::middle_of(geese.iter().map(|g| g.pos)) else { continue };
            if geese[0].kind == Kind::Goose {
                self.make_noise(Sound::Wings, middle);
            }
            let flock = Flock::new(geese, middle, Vec2::Y, START, None);
            self.animals.flocks.push(Flock { lives_here: true, ..flock });
        }
    }

    /// Now and then, let a flock from elsewhere fly by.
    fn pass_geese(&mut self) {
        let Some(south) = pass_south(self.time) else { return };
        if self.is_night() || self.storm() > 0.2 {
            return;
        }
        let players = self.whereabouts();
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
    use crate::climate::{AUTUMN, SPRING, WINTER};
    use crate::{Block, DAY, Material};

    /// A scared goose that's inside of something, so many blocks high.
    fn scared_in(block: Block, high: i32) -> (Sim, Animal) {
        let mut sim = crate::made::sim(1, 1);
        sim.collapses = false;
        let p = sim.player.pos.floor().as_ivec3();
        for off in (-1..=1).flat_map(|x| (-1..=1).flat_map(move |z| (0..high).map(move |y| IVec3::new(x, y, z)))) {
            sim.world.set(p + off, block);
        }
        let mut goose = Animal::at(Kind::Goose, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (goose.fear, goose.until_flight, goose.flees_from) = (2.0, 0.0, goose.pos + Vec3::X * 5.0);
        (sim, goose)
    }

    #[test]
    fn they_burst_out_of_snow() {
        let (mut sim, mut goose) = scared_in(Block::Snow, 2);
        sim.tick_goose(&mut goose, &[], &[]);
        assert!(goose.flight.is_some());
        let heard: Vec<_> = sim.noises.iter().map(|n| n.sound).collect();
        assert_eq!(heard, [Sound::Break(Material::Snow), Sound::Wings, Sound::Honk]);
    }

    #[test]
    fn they_stay_where_they_are_if_they_can_not_fly() {
        let (mut sim, mut goose) = scared_in(Block::Stone, 5);
        let start = goose.pos;
        sim.tick_goose(&mut goose, &[], &[]);
        assert!(goose.flight.is_none() && sim.noises.is_empty());
        assert_eq!((goose.pos, goose.until_flight), (start, TRIES_AGAIN));
    }

    #[test]
    fn they_fly_by_only_when_the_seasons_change() {
        let day = |day: f64| pass_south(YEAR + day * DAY);
        assert_eq!([1.0, 7.5, 14.0, 21.0].map(day), [None, Some(true), None, Some(false)]);
    }

    #[test]
    fn they_are_here_but_in_winter() {
        let year = |time: f64| YEAR + time;
        assert_eq!([0.0, WINTER, SPRING, YEAR - 1.0].map(|t| share(year(t))), [1.0, 0.0, 0.0, 1.0]);
        assert!((0.0..1.0).contains(&share(year((AUTUMN + WINTER) / 2.0))));
        assert_eq!([0.0, WINTER, SPRING, YEAR - 1.0].map(|t| return_at(year(t))), [false, false, false, true]);
    }
}
