//! Birds: they fly up into trees, to sleep and from whatever scares them, and come down to eat. Jays warn of danger.

use crate::animals::{Animal, FEARS_WOLF, Kind, RESTLESS, Random};
use crate::body::GAP;
use crate::chunk::SIZE;
use crate::hands::march;
use crate::{ChunkPos, Sim, Sound, TICK, World};
use glam::{IVec3, Vec2, Vec3};

/// How far it flies, in blocks: the least and the most, and the same if it's scared.
const FLIES: (f32, f32) = (6.0, 20.0);
const FLEES: (f32, f32) = (14.0, 32.0);
/// How far to a side of straight away from what scared it, in radians.
const ASIDE: f32 = 0.9;
/// How many places it considers.
const PLACES: u32 = 40;
/// How many blocks over the ground a bird in a tree is, at least.
const ALOFT: i32 = 3;
/// Seconds after which it comes down wherever it is.
const LONGEST: f32 = 12.0;
/// How fast it climbs when something is in its way, in blocks per second.
const CLIMBS: f32 = 5.0;
/// Seconds that it stays in a tree, and on the ground.
const SITS: (f32, f32) = (8.0, 30.0);
const FEEDS: (f32, f32) = (30.0, 90.0);
/// The most seconds until a bird that just turned up first flies.
pub(crate) const UNTIL_FLIGHT: f32 = 30.0;
/// With this much food in it, it goes from tree to tree.
const CONTENT: f32 = 0.9;
/// Seconds between the calls of a bird.
const CALLS: (f32, f32) = (8.0, 30.0);
/// The most seconds until a bird that just turned up first calls.
pub(crate) const UNTIL_CALL: f32 = 20.0;
/// How far off jays see danger, and how far off their scream alarms others, in blocks.
const SEES: f32 = 20.0;
const ALARMS: f32 = 30.0;
/// Seconds that it alarms them for.
const ALARMED: f32 = 5.0;
/// Seconds between the screams of a jay while it sees a wolf or a bear.
const SCREAMS: (f32, f32) = (8.0, 15.0);
/// It screams once at the player, and again only if it hasn't seen them for this many seconds.
const USED_TO_PLAYER: f32 = 120.0;

/// A jay's scream.
pub(crate) struct Alarm {
    at: Vec3,
    /// Where the danger is.
    danger: Vec3,
}

#[derive(Clone, Copy)]
pub(crate) struct Flight {
    to: Vec3,
    /// Seconds since it took off.
    time: f32,
}

impl Kind {
    pub fn flies(self) -> bool {
        matches!(self, Kind::Grouse | Kind::Jay)
    }
}

impl World {
    /// Whether a bird can't fly through a cell. It gets through the leaves of trees.
    fn stops_birds(&self, p: IVec3) -> bool {
        self.at(p).is_none_or(|b| b.is_solid() && (!b.is_leaves() || self.is_placed(p)))
    }

    /// Whether a bird sees something: leaves of trees don't keep it from that either.
    fn bird_sees(&self, from: Vec3, to: Vec3) -> bool {
        let distance = from.distance(to);
        distance < SEES && !march(from, (to - from).normalize_or_zero(), distance).any(|s| self.stops_birds(s.pos))
    }

    fn is_aloft(&self, pos: Vec3) -> bool {
        let p = pos.floor().as_ivec3();
        self.ground(p.x, p.z).is_none_or(|y| p.y > y + ALOFT)
    }

    /// Where to sit on the tree in a column, if there's one.
    fn treetop(&self, at: Vec2) -> Option<Vec3> {
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        let top = self.chunk(ChunkPos::of_block(x, z))?.top(x.rem_euclid(SIZE), z.rem_euclid(SIZE));
        // Under snow.
        let on = (0..=top).rev().find(|&y| self.block(x, y, z).is_some_and(|b| !b.is_snow()))?;
        let is_tree = self.block(x, on, z).is_some_and(|b| b.is_leaves() || b.is_log());
        let tall = on >= self.ground(x, z)? + ALOFT;
        let y = top as f32 + 1.0 + self.standing_height(x, top + 1, z);
        (is_tree && tall && !self.is_placed(IVec3::new(x, on, z))).then(|| Vec3::new(x as f32 + 0.5, y, z as f32 + 0.5))
    }

    /// Somewhere for a bird to go, in a tree or on the ground, and away from something if need be.
    pub(crate) fn landing(&self, pos: Vec3, from: Option<Vec3>, in_tree: bool, random: &mut Random) -> Option<Vec3> {
        let (least, most) = if from.is_some() { FLEES } else { FLIES };
        (0..PLACES).find_map(|_| {
            let angle = match from {
                Some(from) => (pos.z - from.z).atan2(pos.x - from.x) + random.between(-ASIDE, ASIDE),
                None => random.between(0.0, std::f32::consts::TAU),
            };
            let at = Vec2::new(pos.x, pos.z) + Vec2::from_angle(angle) * random.between(least, most);
            if in_tree { self.treetop(at) } else { self.place_to_stand(Vec3::new(at.x, 0.0, at.y)) }
        })
    }
}

impl Animal {
    /// Fish, and those deep asleep or in their lodge, don't hear it, and wolves and bears don't mind.
    pub(crate) fn hear_alarm(&mut self, alarm: &Alarm) {
        let deaf = self.kind.swims() || self.kind.fights() || self.hibernating || self.den.is_some();
        if deaf || self.is_dead() || self.pos.distance(alarm.at) > ALARMS * self.hears() {
            return;
        }
        // What it already runs from is worse.
        if self.fear <= 0.0 {
            self.warned_of = Some(alarm.danger);
        }
        self.fear = self.fear.max(ALARMED);
    }

    /// Fly for a tick.
    fn fly(&mut self, world: &World, flight: Flight) {
        self.previous_pos = self.pos;
        self.since_hit += TICK;
        self.airborne += TICK;
        let to = flight.to - self.pos;
        let far = to.with_y(0.0).length();
        // In an arc.
        let aim = to + Vec3::Y * (far * 0.35).min(4.0);
        let speed = self.kind.speed().min(1.5 + to.length() * 1.5);
        let wanted = aim.normalize_or_zero() * speed;
        self.velocity += (wanted - self.velocity) * (1.0 - (-5.0 * TICK).exp());
        for axis in [1, 0, 2] {
            let mut body = self.body();
            body.pos[axis] += self.velocity[axis] * TICK;
            let (lo, hi) = (body.min().floor().as_ivec3(), body.max().floor().as_ivec3());
            let mut cells = (lo.x..=hi.x)
                .flat_map(|x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))));
            if !cells.any(|p| world.stops_birds(p)) {
                self.pos = body.pos;
                continue;
            }
            self.velocity[axis] = 0.0;
            if axis != 1 {
                self.velocity.y = CLIMBS;
            }
        }
        if self.velocity.with_y(0.0).length() > 0.5 {
            self.turn_to(self.velocity);
        }
        self.flight = Some(Flight { time: flight.time + TICK, ..flight });
        if to.length() < 0.4 {
            (self.pos, self.velocity) = (flight.to + Vec3::Y * GAP, Vec3::ZERO);
            (self.flight, self.airborne) = (None, 0.0);
        } else if flight.time > LONGEST {
            self.flight = None;
        }
    }
}

impl Sim {
    /// Set off to somewhere, if there's anywhere to go. Returns whether there is.
    fn take_off(&mut self, bird: &mut Animal, from: Option<Vec3>, in_tree: bool) -> bool {
        let random = &mut self.animals.random;
        let mut to = self.world.landing(bird.pos, from, in_tree, random);
        if from.is_some() {
            to = to.or_else(|| self.world.landing(bird.pos, from, !in_tree, random));
        }
        let Some(to) = to else { return false };
        bird.flight = Some(Flight { to, time: 0.0 });
        let (least, most) = if in_tree { SITS } else { FEEDS };
        bird.until_flight = random.between(least, most);
        (bird.asleep, bird.fear, bird.warned_of) = (false, 0.0, None);
        // Of snow that fell on it.
        bird.climb_out(&self.world);
        bird.velocity.y = 3.0;
        let at = bird.pos;
        self.make_noise(Sound::Wings, at);
        true
    }

    /// `noise` is how far off birds that are awake hear the player.
    pub(crate) fn tick_bird(&mut self, bird: &mut Animal, noise: f32, wolves: &[Vec3]) {
        if let Some(flight) = bird.flight {
            return bird.fly(&self.world, flight);
        }
        // Whatever it sat on is gone.
        if bird.airborne > 0.3 {
            bird.asleep = false;
            return bird.step(&self.world, Vec3::ZERO, false);
        }
        let aloft = self.world.is_aloft(bird.pos);
        let hears = bird.hears();
        let wolf = wolves.iter().copied().find(|w| !aloft && w.distance(bird.pos) < FEARS_WOLF * hears);
        let player = self.player.pos;
        // A warning only makes those on the ground fly up.
        if aloft && bird.warned_of.take().is_some() {
            (bird.asleep, bird.fear) = (false, 0.0);
        }
        let heard = bird.fear > 0.0 || player.distance(bird.pos) < noise * hears * bird.kind.wary();
        if let Some(from) = wolf.or(bird.warned_of).or(heard.then_some(player))
            && self.take_off(bird, Some(from), true)
        {
            return;
        }
        let tired = bird.food > RESTLESS && bird.kind.sleeps(self.hour(), bird.habit);
        if tired {
            if !aloft && !bird.asleep && self.take_off(bird, None, true) {
                return;
            }
            // Here, then.
            return self.tick_prey(bird, noise, wolves);
        }
        self.call(bird);
        bird.until_flight -= TICK;
        if bird.until_flight <= 0.0 {
            let in_tree = !aloft || bird.food > CONTENT;
            if self.take_off(bird, None, in_tree) {
                return;
            }
            bird.until_flight = SITS.0;
        }
        if aloft {
            bird.asleep = false;
            bird.step(&self.world, Vec3::ZERO, false);
        } else {
            self.tick_prey(bird, noise, wolves);
        }
    }

    /// Now and then.
    fn call(&mut self, bird: &mut Animal) {
        bird.until_voice -= TICK;
        if bird.until_voice <= 0.0 {
            bird.until_voice = self.animals.voices.between(CALLS.0, CALLS.1);
            let sound = if bird.kind == Kind::Jay { Sound::JayCall } else { Sound::GrouseCall };
            self.make_noise(sound, bird.pos);
        }
    }

    /// A jay screams if it sees one of `hunters`, or the player.
    pub(crate) fn keep_watch(&mut self, jay: &mut Animal, hunters: &[Vec3]) {
        jay.until_scream = jay.until_scream.map(|t| t - TICK);
        if jay.asleep {
            return;
        }
        let eye = jay.middle();
        let mut danger = None;
        let player = self.player.eye(1.0);
        if self.world.bird_sees(eye, player) {
            if jay.until_scream[1] <= 0.0 {
                danger = Some(player);
            }
            jay.until_scream[1] = USED_TO_PLAYER;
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
