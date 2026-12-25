//! Geese: they live on open water, fly off south in flocks in autumn, and come back in spring. When and
//! where to is up to their herd: see `regions::herds`. Those that are real go after it.

use crate::animals::{Animal, Kind};
use crate::climate::day_of_year;
use crate::hash::HashSet;
use crate::paths::{self, Aim, LOOKS};
use crate::regions::real::Head;
use crate::senses::Creature;
use crate::tally::Why;
use crate::{Flat, Point, Sim, Sound, TICK, TICK_RATE, World, heading};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

/// From which day of the year to which those that live elsewhere fly by to the south, and to the north.
const PASS_SOUTH: (f64, f64) = (6.3, 8.8);
const PASS_NORTH: (f64, f64) = (20.2, 22.5);
/// Those in a square this wide leave together, in blocks.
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
/// How near others are for it to go to them, how near is near enough, and how near it comes once it goes.
const KEEPS_TO: f32 = 30.0;
const CLOSE: f32 = 6.0;
const COMES_CLOSE: f32 = 3.5;
const SWIMS: f32 = 1.0;
const SWIMS_OFF: f32 = 3.5;

/// Where a flock starts, from the player: as far as they're seen, on the way back from where it lands. Any further off, and
/// it would land at once.
fn starts(lands: Vec2, back: Vec2) -> Vec2 {
    let along = lands.dot(back);
    let left = along * along - lands.length_squared() + SEEN * SEEN;
    lands + back * (left.max(0.0).sqrt() - along).max(0.0)
}

fn square(p: Flat) -> (i32, i32) {
    let p = (p.raw() / TOGETHER).floor().as_ivec2();
    (p.x, p.y)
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

impl Animal {
    /// Toward the middle of its flock, as far as it sees a way from where it is. It needn't get there: that may be on land.
    fn swim_to_others(&mut self, world: &World, ticks: u32, to: Point) -> Vec3 {
        if self.route.as_ref().is_none_or(|r| r.aim != Aim::Flock || ticks >= r.until) {
            // Not all at once.
            let until = ticks + LOOKS + (self.habit * LOOKS as f32) as u32;
            let gait = self.gait();
            self.pick(world, &gait, Aim::Flock, until, |p, way| -paths::center(p).distance(to) - 0.3 * way);
        }
        self.walk(world, SWIMS)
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
        let threat = goose.hears_any(threats);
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
            Some(to) => goose.swim_to_others(&self.world, self.ticks, to),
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
                    goose.pos = (0..8).find_map(|_| spot()).unwrap_or(goal);
                    self.animals.all.push(goose);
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

    /// Where a flock lands about a place: on water, or else on land. Each has its own, or a big herd would be in a heap.
    fn landing_place(&mut self, about: Flat) -> Point {
        let random = &mut self.animals.random;
        let mut near = || about + Vec2::new(random.between(-APART, APART), random.between(-APART, APART));
        let places: Vec<Flat> = (0..LOOKS).map(|_| near()).collect();
        let float = places.iter().find_map(|at| self.world.place_to_float(*at));
        let stand = || places.iter().find_map(|at| self.world.place_to_stand(at.with_y(0.0)));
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
        let player = self.whereabouts().nearest(at).unwrap_or(at);
        let aside = self.animals.random.between(-60.0, 60.0);
        let from = player + starts(at - player + back_there.perp() * aside, back_there);
        let goal = self.landing_place(at);
        self.add_flock(from.with_y(self.flock_height(from)), back.len(), false, Some(goal));
        let geese = self.animals.flocks.last_mut().into_iter().flat_map(|flock| &mut flock.geese);
        geese.zip(back).for_each(|(goose, head)| goose.herd = head.herd);
    }

    /// Those without a herd join that of the nearest goose that has.
    fn join_herds(&mut self) {
        let all = &self.animals.all;
        let is_wild = |a: &&Animal| a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
        let others: Vec<_> = all.iter().filter(is_wild).filter_map(|a| Some((a.pos, a.herd?))).collect();
        for goose in self.animals.all.iter_mut().filter(|a| is_wild(&&**a) && a.herd.is_none()) {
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
        let Some(regions) = self.populations.regions() else { return };
        let nests = self.animals.ecology.nests.iter().filter(|n| !n.eggs.is_empty()).map(|n| n.mother);
        let chicks = self.animals.living().filter(|a| a.is_chick()).map(|a| a.life.mother);
        let busy: HashSet<u32> = nests.chain(chicks).filter(|id| *id > 0).collect();
        let goes_to = |a: &Animal| {
            let is_goose = a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
            let leaves = is_goose && !a.is_chick() && !busy.contains(&a.life.id);
            regions.left_behind(a.herd.filter(|_| leaves)?, a.pos.xz())
        };
        let mut flocks: BTreeMap<_, (Flat, Vec<Animal>)> = BTreeMap::new();
        let mut stay = Vec::new();
        for animal in std::mem::take(&mut self.animals.all) {
            match goes_to(&animal) {
                Some(to) => {
                    let together = (animal.herd, square(animal.pos.xz()));
                    flocks.entry(together).or_insert((to, Vec::new())).1.push(animal);
                }
                None => stay.push(animal),
            }
        }
        self.animals.all = stay;
        for (to, geese) in flocks.into_values() {
            let Some(middle) = Point::middle_of(geese.iter().map(|g| g.pos)) else { continue };
            self.make_noise(Sound::Wings, middle);
            let heading = (to - middle.xz()).normalize_or(Vec2::Y);
            let flock = Flock::new(geese, middle, heading, START, None);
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
    use crate::chunk::ChunkPos;
    use crate::climate::YEAR;
    use crate::nests::{Egg, Nest};
    use crate::regions::GOOD_LAND;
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

    /// Geese on water in winter, whose herd is this many chunks to the south. Returns how many take off, and how many stay.
    fn sent_off(south: i32) -> (usize, usize) {
        let mut sim = crate::made::sim(1, 2);
        sim.time = 9.5 * DAY;
        let mut regions = GOOD_LAND.clone();
        let here = ChunkPos::of_block(sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
        let tag = regions.add_real_herd(Kind::Goose, ChunkPos::new(here.x, here.z + south), 3);
        sim.populations.set(regions, &sim.world.chunks);
        let mut of_herd = Animal::at(Kind::Goose, sim.player.pos);
        of_herd.herd = Some(tag);
        let mut tame = of_herd.clone();
        tame.life.tame = true;
        sim.animals.all = vec![of_herd.clone(), of_herd, tame, Animal::at(Kind::Robin, sim.player.pos)];
        sim.send_off();
        assert!(sim.animals.flocks.iter().all(|f| f.lives_here && f.heading.y > 0.9));
        (sim.animals.flocks.iter().map(|f| f.geese.len()).sum(), sim.animals.all.len())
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
        let here = ChunkPos::of_block(sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
        let tag = regions.add_real_herd(Kind::Goose, ChunkPos::new(here.x, here.z + 100), 5);
        sim.populations.set(regions, &sim.world.chunks);
        let goose = |id: u32, herd: Option<u32>| {
            let mut goose = Animal::at(Kind::Goose, sim.player.pos);
            (goose.life.id, goose.herd) = (id, herd);
            goose
        };
        let mut chick = goose(0, Some(tag));
        (chick.life.age, chick.life.mother) = (0.0, 1);
        sim.animals.all = vec![goose(1, Some(tag)), chick, goose(2, Some(tag)), goose(3, Some(tag)), goose(4, None)];
        let nest = Nest { eggs: vec![Egg::of(false)], ..Nest::new(Kind::Goose, 2, sim.player.pos.xz()) };
        sim.animals.ecology.nests = vec![nest];
        sim.send_off();
        let gone: Vec<_> = sim.animals.flocks.iter().flat_map(|f| &f.geese).map(|g| (g.life.id, g.herd)).collect();
        assert_eq!(gone, [(3, Some(tag)), (4, Some(tag))]);
    }

    #[test]
    fn a_herd_flies_in_from_where_it_was_and_lands_above_ground() {
        for north in [-1, 1] {
            let mut sim = crate::made::sim(1, 2);
            let here = ChunkPos::of_block(sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
            let mut regions = GOOD_LAND.clone();
            let tag = regions.add_real_herd(Kind::Goose, here, 0);
            regions.herd_came_from(ChunkPos::new(here.x, here.z + 60 * north));
            sim.populations.set(regions, &sim.world.chunks);
            sim.welcome_geese(&[Head { kind: Kind::Goose, at: sim.player.pos.xz(), herd: Some(tag), grown: 1.0 }]);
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
        let here = ChunkPos::of_block(sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
        let mut regions = GOOD_LAND.clone();
        let tag = regions.add_real_herd(Kind::Goose, here, 0);
        sim.populations.set(regions, &sim.world.chunks);
        let head = Head { kind: Kind::Goose, at: sim.player.pos.xz(), herd: Some(tag), grown: 1.0 };
        (0..8).for_each(|_| sim.welcome_geese(std::slice::from_ref(&head)));
        let goals: Vec<Point> = sim.animals.flocks.iter().filter_map(|f| f.goal).collect();
        let far = goals.iter().map(|g| g.distance(goals[0])).fold(0.0, f32::max);
        assert!(goals.len() == 8 && far > 14.0, "{far}");
    }

    #[test]
    fn a_flock_that_was_all_shot_is_gone() {
        let mut sim = crate::made::sim(1, 1);
        sim.add_flock(sim.player.pos, 1, true, None);
        sim.animals.flocks[0].geese.clear();
        sim.tick_flocks();
        assert!(sim.animals.flocks.is_empty() && sim.noises.is_empty());
    }
}
