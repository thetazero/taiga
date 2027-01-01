//! Why songbirds sing, and what. A song isn't one of a few sounds: each bird has a voice and a few tunes of its own, and
//! the game makes every song from who sings it, and why. Nobody is told any of it. It's only there to be heard:
//!
//! - They sing to keep their place, and to be chosen: the most at dawn and in spring, and only when they've eaten.
//! - They wait until others are done. Another of their kind near them may answer, with the same tune if it knows it.
//!   When one comes too close, they sing faster and longer, until one gives up.
//! - They fall silent when a bird of prey flies by, when someone walks under them, or when a tree falls; and scold
//!   whoever it is from where they're safe.
//! - Those that live near each other sing alike. Over the land and the years, how they do changes bit by bit.

use crate::animals::{Animal, Kind};
use crate::climate::{YEAR, daylight, hour, season};
use crate::noise::Random;
use crate::noise::{hash01, noise_over, place_hash, smoothstep};
use crate::senses::{Creature, WALK_NOISE};
use crate::{DAY, Material, Point, Season, Setting, Sound, TICK};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// How many tunes a kind has in one place, and in how many ways each of them differs from place to place.
const TUNES: u32 = 6;
const WAYS: usize = 4;
/// How far apart tunes differ, in blocks, and after how many years they have nothing in common with what they were.
const DIALECT: f32 = 900.0;
const CHANGES: f64 = 3.0;
/// The width of the squares that a bird gets its voice from, in blocks. It's the one that's always there.
const PLACE: f32 = 32.0;

/// About how many seconds a bird that does nothing else is silent between songs, and how much that varies.
const PAUSE: f32 = 6.0;
const PAUSES: (f32, f32) = (0.7, 1.4);
/// A bird that hardly wants to sing doesn't at all.
const LEAST_URGE: f32 = 0.01;
/// How many seconds until one that can't sing right now tries again.
const TRIES: (f32, f32) = (1.0, 4.0);
/// How far off they hear each other, in blocks, and what's too close.
const HEARS: f32 = 40.0;
const TOO_CLOSE: f32 = 9.0;
/// How likely a bird lets another kind finish first, and answers its own kind, and does that with the same tune.
const WAITS: f32 = 0.6;
const ANSWERS: f32 = 0.5;
const MATCHES: f32 = 0.5;
/// How much more heated a bird gets with each song of another, far off and too close, of 1; and how many seconds it takes
/// to calm down.
const HEATS: (f32, f32) = (0.04, 0.25);
const CALMS: f32 = 60.0;

/// Ticks between looking for danger.
const LOOKS: u32 = 30;
/// Seconds that they sit still after a bird of prey flew by, and are silent after something else.
const FREEZES: f32 = 40.0;
const HUSHES: f32 = 8.0;
/// How far from a bird of prey that sits they scold it, and how far off others hear that and join in, in blocks.
const MOBS: f32 = 14.0;
const JOINS: f32 = 15.0;
const JOINING: f32 = 0.3;
/// How far off they hear that one saw a bird of prey fly.
const WARNS: f32 = 30.0;
/// How often one scolds until it's used to it, and how many seconds later it would once more.
const SCOLDS: f32 = 4.0;
const USED_TO: f32 = 25.0;
/// Seconds between that, and when it's worse.
const SCOLD_EVERY: (f32, f32) = (4.0, 8.0);
const RATTLED_EVERY: (f32, f32) = (2.0, 4.0);

/// All that a song is made from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Song {
    pub kind: Kind,
    /// Whose voice it is.
    pub who: u32,
    /// Which of the tunes of its kind, and how that goes around here: from -100 to 100, each.
    pub tune: u8,
    pub way: [i8; WAYS],
    /// How heated the bird is, 0 to 100.
    pub heat: u8,
}

/// What a songbird remembers.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Singer {
    /// What its voice and its tunes come from. 0 until it first sings.
    who: u32,
    tune: u8,
    /// How many more times it sings that.
    again: u32,
    /// How heated it is, 0 to 1.
    heat: f32,
    /// Seconds that it stays silent.
    pub quiet: f32,
    until_scold: f32,
    /// How often it has scolded, less what it has forgotten.
    scolded: f32,
    /// Whether another just did.
    joins: bool,
    /// One that sang so close that it leaves.
    yields_to: Option<Point>,
}

/// A song that's being sung.
pub(crate) struct Sung {
    song: Song,
    at: Point,
    /// Of who sings it.
    id: u32,
    /// Seconds until it's over.
    left: f32,
    /// Whether the others have yet to hear it.
    new: bool,
}

/// What songbirds warn each other of.
pub(crate) enum Warning {
    /// Something flies there.
    Seet(Point),
    Scold(Point),
}

impl Kind {
    /// About how long a song is, in seconds.
    fn sings_for(self) -> f32 {
        match self {
            Kind::Warbler => 3.0,
            Kind::Chaffinch => 2.6,
            _ => 2.3,
        }
    }

    /// How many tunes one has. Warblers and robins never sing the same twice anyway.
    fn tunes(self, who: u32) -> u32 {
        match self {
            Kind::GreatTit => 3 + who % 2,
            Kind::Chaffinch => 2 + who % 2,
            _ => 1,
        }
    }

    /// How many hours after sunrise one starts to sing, and after sunset it stops. Those with bigger eyes are first.
    fn sings(self) -> (f32, f32) {
        match self {
            Kind::Robin => (-0.9, 0.7),
            Kind::GreatTit => (-0.3, -0.5),
            Kind::Warbler => (-0.1, -0.3),
            _ => (0.1, -0.6),
        }
    }

    /// How much it sings in a season, of what it does in spring.
    fn in_season(self, time: f64) -> f32 {
        match (season(time), self) {
            (Season::Spring, _) => 1.0,
            (Season::LateSummer, _) => 0.6,
            // Robins keep a place for themselves in autumn, too.
            (Season::Autumn, Kind::Robin) => 0.5,
            (Season::Autumn, _) => 0.25,
            (Season::Winter, _) => 0.04,
        }
    }
}

/// Which of the tunes of its kind is a bird's nth.
fn tune_of(who: u32, n: u32) -> u8 {
    (place_hash(who, n as i32, 1) % TUNES) as u8
}

/// How a tune goes in a place. That's nowhere written down: it's the same everywhere near, and later, until it isn't.
fn way(seed: u32, kind: Kind, tune: u8, at: Point, time: f64) -> [i8; WAYS] {
    let along = time / (YEAR * CHANGES);
    let (before, part) = (along.floor(), along.fract() as f32);
    std::array::from_fn(|i| {
        let then = |age: f64| {
            let salt = kind.seed() << 16 | u32::from(tune) << 8 | i as u32;
            let seed = seed ^ 0x50_4615 ^ salt.wrapping_mul(0x9E37_79B1).wrapping_add(age as u32);
            // Noise is 0 at its corners, which would be in the same places for all of them.
            let aside = [1, 2].map(|n| hash01(seed, n, 0) * DIALECT);
            noise_over(seed, at.x.raw() + aside[0], at.z.raw() + aside[1], DIALECT)
        };
        let way = then(before) * (1.0 - part) + then(before + 1.0) * part;
        (way * 200.0).clamp(-100.0, 100.0) as i8
    })
}

impl Sound {
    /// How far off songbirds fall silent from it, in blocks, and for how many seconds.
    fn hushes(self) -> Option<(f32, f32)> {
        Some(match self {
            Sound::Break(Material::Wood) => (30.0, 20.0),
            Sound::Dig(Material::Wood | Material::Stone) | Sound::Break(Material::Stone) => (20.0, 10.0),
            Sound::JayScream | Sound::Bite => (30.0, 15.0),
            Sound::Howl | Sound::Growl | Sound::BearGrowl => (40.0, 25.0),
            _ => return None,
        })
    }
}

/// How much birds want to sing so many hours after they begin, and before they stop: the most at dawn, and once more in the
/// evening.
fn by_hour(since: f32, left: f32) -> f32 {
    let dawn = 1.0 - smoothstep(1.5, 4.0, since);
    let evening = 0.6 * (1.0 - smoothstep(0.5, 2.0, left));
    dawn.max(evening).max(0.45)
}

/// How much a bird wants to sing, 0 to 1.
fn urge(bird: &Animal, time: f64) -> f32 {
    let (sunrise, sunset) = daylight(time);
    let (from, to) = (sunrise + bird.kind.sings().0, sunset + bird.kind.sings().1);
    let hour = hour(time);
    if !(from..to).contains(&hour) {
        return 0.0;
    }
    let day = by_hour(hour - from, to - hour);
    // It has no time to while it's hungry, or looks after its eggs and chicks.
    let fed = smoothstep(0.2, 0.7, bird.food);
    let busy = if bird.nest.is_some() { 0.4 } else { 1.0 };
    day * fed * busy * bird.kind.in_season(time)
}

impl Singer {
    /// Have the voice of who lives here, and a tune. It sings that over and over before it goes on to another.
    fn pick_tune(&mut self, kind: Kind, seed: u32, at: Point, voices: &mut Random) {
        if self.who == 0 {
            let place = (at.raw() / PLACE).floor() * PLACE;
            self.who = place_hash(seed ^ 0x0516E ^ kind.seed() << 20, place.x as i32, place.z as i32).max(1);
        }
        if self.again == 0 {
            self.again = voices.between(4.0, 12.0) as u32;
            self.tune = tune_of(self.who, (voices.next() * kind.tunes(self.who) as f32) as u32);
        }
        self.again -= 1;
    }
}

impl Setting {
    /// From a tree, if it's time to.
    pub(crate) fn sing(&mut self, bird: &mut Animal, aloft: bool) {
        bird.until_voice -= bird.since_it_decided();
        if bird.until_voice > 0.0 {
            return;
        }
        let voices = &mut self.animals.voices;
        bird.until_voice = voices.between(TRIES.0, TRIES.1);
        if !aloft || bird.singer.quiet > 0.0 || bird.is_young() {
            return;
        }
        // Not into another's song, above all of its own kind.
        let mut sung = self.animals.sung.iter().filter(|s| s.at.distance(bird.pos) < HEARS);
        if let Some(other) = sung.find(|s| s.song.kind == bird.kind || voices.next() < WAITS) {
            bird.until_voice = other.left + voices.between(0.3, 1.5);
            return;
        }
        let urge = urge(bird, self.time);
        if urge < LEAST_URGE || self.is_hushed(bird) {
            bird.until_voice = PAUSE;
            return;
        }
        let song = self.next_song(bird);
        let (length, heat) = (song.kind.sings_for(), bird.singer.heat);
        let pause = PAUSE / urge * (1.0 - 0.6 * heat);
        bird.until_voice = length + pause * self.animals.voices.between(PAUSES.0, PAUSES.1);
        self.animals.sung.push(Sung { song, at: bird.pos, id: bird.id, left: length, new: true });
        self.make_noise(Some(bird.who()), Sound::Song(song), bird.pos + Vec3::Y * 0.3);
    }

    fn next_song(&mut self, bird: &mut Animal) -> Song {
        let (kind, at, seed, singer) = (bird.kind, bird.pos, self.world.seed(), &mut bird.singer);
        singer.pick_tune(kind, seed, at, &mut self.animals.voices);
        let way = way(seed, kind, singer.tune, at, self.time);
        Song { kind, who: singer.who, tune: singer.tune, way, heat: (singer.heat * 100.0) as u8 }
    }

    /// Look out for birds of prey, those that fly and those that sit, and for who else is near.
    pub(crate) fn watch_out(
        &mut self,
        bird: &mut Animal,
        threats: &[Creature],
        flying: &[Creature],
        sitting: &[Creature],
    ) {
        let (since, went_on) = (bird.since_it_decided(), bird.went_on());
        let singer = &mut bird.singer;
        singer.quiet = (singer.quiet - since).max(0.0);
        singer.until_scold -= since;
        singer.scolded = (singer.scolded - since / USED_TO).max(0.0);
        singer.heat = (singer.heat - since / CALMS).max(0.0);
        // Each at another time, or as soon as it decides after that.
        let looks = self.ticks.wrapping_add(bird.id) % LOOKS <= went_on;
        if !looks || bird.asleep || bird.flight.is_some() {
            return;
        }
        let eye = bird.middle();
        if flying.iter().any(|c| bird.notices(c)) {
            // The others know by now.
            if bird.singer.quiet < FREEZES / 2.0 {
                self.make_noise(Some(bird.who()), Sound::Seet, eye);
                self.animals.warnings.push(Warning::Seet(eye));
            }
            return bird.freeze();
        }
        let minds = |c: &Creature| !c.offers_to(bird.kind) && bird.notices(c);
        let near = bird.nearest(threats, minds);
        let moves = |c: &Creature| c.noise >= WALK_NOISE;
        if near.as_ref().is_some_and(moves) {
            bird.singer.quiet = bird.singer.quiet.max(HUSHES);
        }
        let joins = std::mem::take(&mut bird.singer.joins);
        let mobs = || sitting.iter().any(|c| c.seen_at.distance(eye) < MOBS);
        let can = bird.singer.until_scold <= 0.0 && bird.singer.scolded < SCOLDS - 1.0 && self.world.is_aloft(bird.pos);
        if !can || !(joins || near.is_some() || mobs()) {
            return;
        }
        // Those that hunt, and who runs.
        let rattled = near.is_some_and(|c| c.kind.is_some() || c.noise > WALK_NOISE);
        let (least, most) = if rattled { RATTLED_EVERY } else { SCOLD_EVERY };
        bird.singer.until_scold = self.animals.voices.between(least, most);
        bird.singer.scolded += 1.0;
        bird.singer.quiet = bird.singer.quiet.max(HUSHES);
        self.make_noise(Some(bird.who()), Sound::Scold(bird.kind, rattled), eye);
        if !joins {
            self.animals.warnings.push(Warning::Scold(eye));
        }
    }
}

impl Setting {
    /// What songbirds make of what they heard.
    pub(crate) fn hear_songs(&mut self, all: &mut [Animal]) {
        let mut sung = std::mem::take(&mut self.animals.sung);
        for song in &mut sung {
            if std::mem::take(&mut song.new) {
                self.hear_song(all, song);
            }
        }
        sung.iter_mut().for_each(|s| s.left -= TICK);
        sung.retain(|s| s.left > 0.0);
        self.animals.sung = sung;

        let songbirds = |all: &mut [Animal], at: Point, reach: f32, hear: &mut dyn FnMut(&mut Animal)| {
            let hears = |a: &&mut Animal| a.kind.is_songbird() && !a.is_dead() && a.pos.distance(at) < reach;
            all.iter_mut().filter(hears).for_each(hear);
        };
        for warning in std::mem::take(&mut self.animals.warnings) {
            match warning {
                Warning::Seet(at) => songbirds(all, at, WARNS, &mut Animal::freeze),
                Warning::Scold(at) => songbirds(all, at, JOINS, &mut |bird| {
                    bird.singer.joins |= self.animals.voices.next() < JOINING;
                }),
            }
        }
        for noise in &self.heard {
            if let Some((reach, seconds)) = noise.sound.hushes() {
                songbirds(all, noise.at, noise.carries(reach), &mut |bird| {
                    bird.singer.quiet = bird.singer.quiet.max(seconds)
                });
            }
        }
    }

    /// The nearest of the same kind may answer, and gets more heated, above all if that's too close. The weaker one leaves
    /// then.
    fn hear_song(&mut self, all: &mut [Animal], sung: &Sung) {
        let far = |a: &Animal| a.pos.distance(sung.at);
        let hears = |a: &&mut Animal| {
            a.kind == sung.song.kind && a.id != sung.id && far(a) < HEARS && !a.is_dead() && !a.asleep && !a.is_young()
        };
        let food = all.iter().find(|a| a.id == sung.id).map_or(0.0, |a| a.food);
        let Some(bird) = all.iter_mut().filter(hears).min_by(|a, b| far(a).total_cmp(&far(b))) else { return };
        let close = far(bird) < TOO_CLOSE;
        // One that wouldn't sing now hardly answers either.
        let answers = ANSWERS * urge(bird, self.time).sqrt();
        let (voices, singer) = (&mut self.animals.voices, &mut bird.singer);
        singer.heat = (singer.heat + if close { HEATS.1 } else { HEATS.0 }).min(1.0);
        if close && singer.heat >= 1.0 && bird.food <= food {
            (singer.heat, singer.yields_to) = (0.0, Some(sung.at));
            return;
        }
        if singer.quiet > 0.0 || voices.next() >= answers {
            return;
        }
        bird.until_voice = sung.left + voices.between(0.3, 1.5);
        let knows = (0..bird.kind.tunes(singer.who)).any(|n| tune_of(singer.who, n) == sung.song.tune);
        if singer.who != 0 && knows && voices.next() < MATCHES {
            (singer.tune, singer.again) = (sung.song.tune, singer.again.max(1));
        }
    }
}

impl Animal {
    /// Sit still and be silent, until the bird of prey is gone.
    fn freeze(&mut self) {
        self.singer.quiet = FREEZES;
        self.until_flight = self.until_flight.max(FREEZES / 4.0);
    }

    /// Whom it has to leave its place to, if it has just lost it.
    pub(crate) fn yields(&mut self) -> Option<Point> {
        self.singer.yields_to.take()
    }
}

/// How a song may sound: for listening to them without a world.
impl Song {
    pub fn somewhere(kind: Kind, who: u32, tune: u8, heat: u8) -> Self {
        let at = Vec3::new((who % 97) as f32 * 300.0, 0.0, 0.0);
        Self { kind, who, tune, way: way(who, kind, tune, at.into(), DAY), heat }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::HashSet;
    use glam::Vec2;

    #[test]
    fn they_want_to_sing_twice_as_much_at_dawn_as_at_noon() {
        assert_eq!([(0.5, 14.0), (6.0, 8.0), (14.2, 0.3)].map(|(since, left)| by_hour(since, left)), [1.0, 0.45, 0.6]);
    }

    #[test]
    fn they_sing_most_at_dawn_little_in_winter_and_not_at_night_or_when_hungry() {
        for kind in Kind::SONGBIRDS {
            let on = |day: f64, hour: f64, food| {
                let mut bird = Animal::at(kind, Vec3::ZERO);
                bird.food = food;
                urge(&bird, (day + hour / 24.0) * DAY)
            };
            let urge = |hour, food| on(23.0, hour, food);
            let (dawn, noon, hungry) = (urge(6.5, 0.9), urge(12.0, 0.9), urge(6.5, 0.1));
            assert!(urge(23.0, 0.9) == 0.0 && on(14.0, 12.0, 0.9) * 4.0 < noon, "{kind:?}");
            assert!(dawn > noon && noon > LEAST_URGE && hungry < LEAST_URGE, "{kind:?} {dawn} {noon} {hungry}");
        }
    }

    #[test]
    fn one_voice_has_few_tunes_and_repeats_them() {
        let (mut singer, mut voices) = (Singer::default(), Random(0));
        let mut sing = |i| {
            // Wherever it flies.
            singer.pick_tune(Kind::Chaffinch, 2, Point::from(Vec3::X * i as f32 * 5.0), &mut voices);
            (singer.who, singer.tune)
        };
        let all: Vec<_> = (0..60).map(&mut sing).collect();
        let changes = all.windows(2).filter(|w| w[0] != w[1]).count();
        let tunes: HashSet<_> = all.iter().map(|s| s.1).collect();
        assert!(all.iter().all(|s| s.0 == all[0].0));
        assert!((2..=3).contains(&tunes.len()) && changes * 3 < all.len(), "{tunes:?} {changes}");
    }

    #[test]
    fn rivals_that_are_close_get_heated_until_one_leaves() {
        let mut sim = crate::made::sim(1, 4);
        sim.animals.spawning = false;
        crate::made::settle(&mut sim);
        sim.time = (23.0 + 7.0 / 24.0) * DAY;
        let near = sim.entities.me.player.pos.xz();
        let mut columns = (0..1600).map(|i| near + Vec2::new((i % 40) as f32 - 20.0, (i / 40) as f32 - 20.0));
        let top = columns
            .find_map(|at| sim.world.treetop(at).filter(|t| t.distance(sim.entities.me.player.pos) > 12.0))
            .unwrap();
        for (i, food) in [0.9, 0.8].into_iter().enumerate() {
            let mut bird = Animal::at(Kind::Robin, top);
            (bird.food, bird.id) = (food, 1000 + i as u32);
            sim.entities.animals.push(bird);
        }
        let mut hottest = 0;
        for _ in 0..600 * 60 {
            if sim.entities.animals.iter().any(|b| b.flight.is_some()) {
                break;
            }
            for bird in &mut sim.entities.animals {
                (bird.until_flight, bird.until_nest) = (100.0, 100.0);
            }
            sim.heal();
            sim.tick(&crate::Input::default());
            let heat = |s: Sound| if let Sound::Song(song) = s { song.heat } else { 0 };
            hottest = sim.noises.iter().map(|n| heat(n.sound)).fold(hottest, u8::max);
        }
        assert!(hottest >= 60, "{hottest}");
        // The weaker one.
        assert_eq!(sim.entities.animals.iter().map(|b| b.flight.is_some()).collect::<Vec<_>>(), [false, true]);
    }

    #[test]
    fn neighbours_sing_alike_and_dialects_change() {
        let apart = |a: [i8; WAYS], b: [i8; WAYS]| {
            a.iter().zip(b).map(|(a, b)| (f32::from(*a) - f32::from(b)).abs()).sum::<f32>() / WAYS as f32
        };
        let mean = |by: Vec3, years: f64| {
            let each = (0..200).map(|i| {
                let at = Vec3::new(i as f32 * 777.0, 0.0, i as f32 * 333.0);
                let of = |at, time| way(7, Kind::Chaffinch, (i % 6) as u8, at, time);
                apart(of(at.into(), YEAR), of(Point::from(at + by), YEAR * (1.0 + years)))
            });
            each.sum::<f32>() / 200.0
        };
        let (near, far) = (mean(Vec3::X * 40.0, 0.0), mean(Vec3::X * 4000.0, 0.0));
        assert!(near * 3.0 < far && far > 20.0, "{near} {far}");
        let (soon, late) = (mean(Vec3::ZERO, 0.1), mean(Vec3::ZERO, 6.0));
        assert!(soon * 3.0 < late && late > 20.0, "{soon} {late}");
        // It's the same from all the way around the world.
        assert!(mean(Vec3::X * crate::torus::AROUND as f32, 0.0) < 1.5);
    }
}
