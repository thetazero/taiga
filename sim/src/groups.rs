//! Animals across the whole world, as groups: a herd of deer, a pack of wolves, a school of perch, or a bear on its own.
//!
//! All of them live by the same rules. A group goes where there's food, eats, and gets fatter or thinner. Those without any
//! fat left starve. Those that eat well have young. One that's too big splits, and small ones join. What differs by kind is
//! only in `kinds`: what they weigh and eat, where they can go, and how many there are together.
//!
//! Nothing here steers how many there are. What grows feeds those that eat plants, and they feed the hunters, who only know
//! of prey that they come across. None come from nowhere: where all were killed, there are none until others come. Only
//! frost walkers form out of cold.

pub mod country;
pub mod kinds;
pub mod record;

use crate::animals::Random;
use crate::ways::CHUNKS;
use country::{Country, PART, PARTS, Spot};
use glam::Vec2;
use kinds::{KINDS, Life};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// How much of a day a step is.
pub const STEP: f32 = 0.25;
/// The day of the year that young are born on.
const BORN: f32 = 21.0;
/// How fat one is that has as many young as it can, that starts to look for prey, and that leaves its lair, of the most.
const WELL_FED: f32 = 0.5;
const HUNGRY: f32 = 0.85;
const LEAVES_LAIR: f32 = 0.6;
/// How many times what it burns an animal can eat.
const EATS: f32 = 4.0;
/// How many of those without any fat left die in a step.
const STARVES: f32 = 0.3;
/// How cold it has to be for what eats cold, in °C, and how much colder for it to get all it can.
const COLD: f32 = -10.0;
const COLDER: f32 = 8.0;
/// How many share the cold around them, within so many chunks, for each to get half of it.
const SHARE: f32 = 80.0;
const SHARED: f32 = 10.0;
/// How many times each hunter tries to catch something in a step, and from how far away, in chunks.
const TRIES: f32 = 2.0;
const STRIKES: f32 = 3.0;
/// How many steps those that leave a group go on for.
const LEAVING: u32 = 12;
/// How well things have to grow at home for those that left to go back, and how badly for them to be gone for the winter.
const THAWED: f32 = 0.3;
const WINTRY: f32 = 0.1;

#[derive(Clone, Debug)]
pub struct Group {
    /// Which of `KINDS`.
    pub kind: usize,
    /// In chunks.
    pub at: Vec2,
    pub count: u32,
    /// How fat they are, of the most, 0 to 1.
    pub fat: f32,
    /// Which way it's going.
    heading: f32,
    /// Which way it goes around what's in the way: 1 or -1.
    side: f32,
    /// Where its lair is, or it spends the summer.
    pub home: Vec2,
    /// Whether it's been winter there since it was there.
    away: bool,
    /// Where hunters last caught something.
    ate: Option<Vec2>,
    /// How many more steps it goes on for, away from the group that it left.
    leaving: u32,
    bred: bool,
}

impl Group {
    pub fn new(kind: usize, at: Vec2, count: u32) -> Self {
        Self {
            kind,
            at,
            count,
            fat: 0.8,
            heading: 0.0,
            side: 1.0,
            home: at,
            away: false,
            ate: None,
            leaving: 0,
            bred: false,
        }
    }

    pub fn life(&self) -> &'static Life {
        &KINDS[self.kind]
    }

    pub fn spot(&self) -> Spot {
        spot(self.at)
    }

    fn is_asleep(&self, country: &Country, day: f32) -> bool {
        self.life().sleeps() && country.growing(self.spot(), day) == 0.0
    }
}

fn spot(at: Vec2) -> Spot {
    (at.x.floor() as i32, at.y.floor() as i32)
}

/// The same place, within the world.
fn within(at: Vec2) -> Vec2 {
    at.rem_euclid(Vec2::splat(CHUNKS as f32))
}

/// The way from one place to another, the short way around the world.
fn off(to: Vec2, from: Vec2) -> Vec2 {
    let around = CHUNKS as f32;
    let short = |v: f32| v - (v / around).round() * around;
    Vec2::new(short(to.x - from.x), short(to.y - from.y))
}

/// What became of animals of a kind.
#[derive(Clone, Copy, Default, Debug)]
pub struct Tally {
    pub born: u32,
    pub starved: u32,
    pub hunted: u32,
    pub old: u32,
    /// Out of cold.
    pub formed: u32,
}

pub struct Groups {
    pub all: Vec<Group>,
    /// How many days have passed.
    pub day: f32,
    random: Random,
    /// The groups in each part of the world.
    parts: Vec<Vec<u32>>,
    pub tally: Vec<Tally>,
    /// What each kind ate: the name of an animal, of what grows, or cold. In kcal, and how many animals that was.
    pub eaten: BTreeMap<(usize, &'static str), (f64, u32)>,
}

impl Groups {
    /// Those of a new world.
    pub fn new(seed: u32, country: &Country) -> Self {
        let mut groups = Self::of(seed, Vec::new());
        for (kind, life) in KINDS.iter().enumerate() {
            let (mut left, mut tries) = (life.many, life.many * 100 + 100_000);
            while left > 0 && tries > 0 {
                tries -= 1;
                let at = Vec2::new(groups.random.next(), groups.random.next()) * CHUNKS as f32;
                let (least, most) = life.group;
                if groups.random.next() < country.suits(kind, spot(at)) {
                    let count = (groups.random.between(least as f32, most as f32 + 1.0) as u32).clamp(1, left);
                    let heading = groups.random.between(0.0, TAU);
                    groups.all.push(Group { heading, ..Group::new(kind, at, count) });
                    left -= count;
                }
            }
        }
        groups
    }

    pub fn of(seed: u32, all: Vec<Group>) -> Self {
        let random = Random(seed.wrapping_mul(0x9E37_79B9));
        Self {
            all,
            day: 0.0,
            random,
            parts: Vec::new(),
            tally: vec![Tally::default(); KINDS.len()],
            eaten: BTreeMap::new(),
        }
    }

    pub fn count(&self, kind: usize) -> u32 {
        self.all.iter().filter(|g| g.kind == kind).map(|g| g.count).sum()
    }

    /// A number that's this on average.
    fn about(&mut self, n: f32) -> u32 {
        (n + self.random.next()) as u32
    }

    fn look_up(&mut self) {
        self.parts.resize_with((PARTS * PARTS) as usize, Vec::new);
        self.parts.iter_mut().for_each(Vec::clear);
        for (i, group) in self.all.iter().enumerate() {
            self.parts[part(group.at, 0, 0)].push(i as u32);
        }
    }

    /// The groups within so many chunks, and how far they are, by where they were when this step began.
    fn near(&self, at: Vec2, far: f32) -> impl Iterator<Item = (usize, f32)> {
        let reach = (far / PART as f32).ceil() as i32;
        let parts = (-reach..=reach).flat_map(move |x| (-reach..=reach).map(move |z| part(at, x, z)));
        // Those that split off in this step aren't in there yet.
        let groups = parts.flat_map(|p| &self.parts[p]).map(|&i| i as usize);
        groups
            .map(move |i| (i, off(self.all[i].at, at).length()))
            .filter(move |g| g.1 <= far && self.all[g.0].count > 0)
    }

    /// What passes for all of them in a part of a day.
    pub fn step(&mut self, country: &mut Country) {
        self.day += STEP;
        self.look_up();
        for i in 0..self.all.len() {
            if self.all[i].count > 0 {
                self.go(i, country);
                self.eat(i, country);
                self.grow_old(i);
                self.breed(i);
                self.split_or_join(i);
            }
        }
        self.all.retain(|g| g.count > 0);
        self.form(country);
    }

    /// Those that cold makes.
    fn form(&mut self, country: &Country) {
        for (kind, life) in KINDS.iter().enumerate().filter(|k| k.1.forms > 0.0) {
            for _ in 0..self.about(life.forms * STEP) {
                let at = Vec2::new(self.random.next(), self.random.next()) * CHUNKS as f32;
                let is_cold = self.random.next() < cold(country.warmth(spot(at), self.day));
                if is_cold && country.lives(spot(at), life.goes) {
                    self.all.push(Group { fat: 0.5, ..Group::new(kind, at, 1) });
                    self.tally[kind].formed += 1;
                }
            }
        }
    }

    /// How much of the cold each in a group gets, 0 to 1: those around share it.
    fn share(&self, group: &Group) -> f32 {
        let near = self.near(group.at, SHARED).map(|p| &self.all[p.0]);
        let many: u32 = near.filter(|g| g.kind == group.kind).map(|g| g.count).sum();
        SHARE / (SHARE + many as f32)
    }

    /// Go where it's better.
    fn go(&mut self, i: usize, country: &mut Country) {
        let group = self.all[i].clone();
        let life = group.life();
        if group.is_asleep(country, self.day) {
            return;
        }
        if group.leaving > 0 {
            self.all[i].leaving -= 1;
            self.walk(i, None, life.speed, country);
            if group.leaving == 1 && life.lair && country.suits(group.kind, self.all[i].spot()) > 0.0 {
                self.all[i].home = self.all[i].at;
            }
            return;
        }
        let from_home = off(group.home, group.at).length();
        if life.lair && group.fat >= if from_home < 1.0 { LEAVES_LAIR } else { HUNGRY } {
            return self.walk(i, Some(group.home), life.speed, country);
        }
        if life.eats.is_none() && !life.eats_cold {
            if group.fat < HUNGRY {
                self.look_for_prey(i, country);
            }
            return;
        }
        if life.migrates {
            let grows = country.growing(spot(group.home), self.day);
            if from_home < life.finds {
                self.all[i].away = false;
            } else if grows < WINTRY {
                self.all[i].away = true;
            }
            if group.away && grows > THAWED {
                return self.walk(i, Some(group.home), life.speed, country);
            }
        }
        // Some places that it can see.
        let mut best = (self.worth(&group, group.at, country) + 0.1, group.at);
        for _ in 0..5 {
            let far = self.random.next().sqrt() * life.finds;
            let at = group.at + Vec2::from_angle(self.random.between(0.0, TAU)) * far;
            if country.lives(spot(at), life.goes) {
                let worth = self.worth(&group, at, country) - 0.2 * far / life.finds;
                if worth > best.0 {
                    best = (worth, at);
                }
            }
        }
        let fed = life.eats_cold || self.around(&group, best.1, country) >= needs(&group);
        let to = if life.migrates && !fed { warmer(group.at, life.speed, country, self.day) } else { best.1 };
        self.walk(i, Some(to), life.speed, country);
    }

    /// How much there is to eat in the squares that a group would go over.
    fn around(&self, group: &Group, at: Vec2, country: &mut Country) -> f32 {
        squares(group, at).map(|s| country.food(s, group.kind, self.day)).sum()
    }

    /// How good a place is for a group, up to 1.
    fn worth(&self, group: &Group, at: Vec2, country: &mut Country) -> f32 {
        let life = group.life();
        let feeds = if life.eats_cold {
            cold(country.warmth(spot(at), self.day))
        } else {
            (self.around(group, at, country) / needs(group)).min(1.0)
        };
        let rival =
            |&(i, _): &(usize, f32)| self.all[i].kind == group.kind && off(self.all[i].at, group.at).length() > 0.01;
        let is_crowded = life.apart > 0.0 && self.near(at, life.apart).any(|o| rival(&o));
        feeds - if is_crowded { 0.4 } else { 0.0 }
    }

    /// Walk toward a place, or on, up to this far, around what's in the way.
    fn walk(&mut self, i: usize, to: Option<Vec2>, far: f32, country: &Country) {
        let group = self.all[i].clone();
        let life = group.life();
        // It doesn't go where it's too warm, unless it's out of somewhere that's even warmer.
        let warm = |at: Vec2| country.warmth(spot(at), self.day);
        let stands = |at: Vec2, from: Vec2| warm(at) <= life.warmest.max(warm(from));
        let (mut left, mut at, mut heading) = (far, group.at, group.heading);
        while left > 0.0 {
            let step = left.min(1.0);
            left -= 1.0;
            let way = match to {
                Some(to) if off(to, at).length() <= step => {
                    at = to;
                    break;
                }
                Some(to) => off(to, at).normalize(),
                None => Vec2::from_angle(heading),
            };
            let turns = [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, -0.5, -1.0, -1.5].map(|turn| turn * group.side);
            let mut next = turns.iter().map(|&turn| at + Vec2::from_angle(turn).rotate(way) * step);
            let Some(next) = next.find(|&p| country.goes(spot(p), life.goes) && stands(p, at)) else { break };
            heading = (next - at).to_angle();
            at = next;
        }
        if !country.lives(spot(at), life.goes) {
            // Birds don't stay over water.
            heading += 2.0;
            at = group.at;
        }
        let group = &mut self.all[i];
        // It didn't get there this way.
        if to.is_some_and(|to| off(to, at).length() > 1.0) && off(at, group.at).length() < far * 0.3 {
            group.side = -group.side;
        }
        (group.at, group.heading) = (within(at), heading);
    }

    /// Go to prey that it can see, or where it last caught some, or on until it sees some.
    fn look_for_prey(&mut self, i: usize, country: &Country) {
        let life = self.all[i].life();
        self.all[i].heading += self.random.between(-0.5, 0.5);
        let mut left = life.speed;
        loop {
            let group = self.all[i].clone();
            let prey = self.near(group.at, life.finds).filter(|p| self.is_prey(&group, p.0));
            let prey = prey.filter(|p| country.warmth(self.all[p.0].spot(), self.day) <= life.warmest);
            // What's worth the most for the time that it takes to get there.
            let worth = |(p, far): (usize, f32)| self.catches(&group, p, hunger(&group)).1 / (1.0 + far / life.speed);
            let best = prey.map(|p| (p.0, worth(p))).max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((prey, _)) = best {
                return self.walk(i, Some(self.all[prey].at), left, country);
            }
            if left <= 0.0 {
                return;
            }
            if group.ate.is_some_and(|ate| off(ate, group.at).length() < life.finds) {
                self.all[i].ate = None;
            }
            let hop = life.finds.min(left);
            self.walk(i, self.all[i].ate, hop, country);
            left -= hop;
        }
    }

    fn is_prey(&self, hunters: &Group, prey: usize) -> bool {
        hunters.life().hunts.contains(&self.all[prey].life().name)
    }

    fn eat(&mut self, i: usize, country: &mut Country) {
        let group = self.all[i].clone();
        let life = group.life();
        let many = group.count as f32;
        let warm = country.warmth(group.spot(), self.day);
        let freezes = country.growing(group.spot(), self.day) == 0.0;
        // What doesn't stand warmth suffers from it.
        let burns =
            life.burns() * STEP * if freezes { life.winter } else { 1.0 } * (1.0 + (warm - life.warmest).max(0.0));
        let holds = life.holds();
        let mut has = holds * group.fat;
        if !group.is_asleep(country, self.day) {
            let room = (holds - has + burns).min(burns * EATS);
            let mut eaten = if life.eats_cold { room * cold(warm) * self.share(&group) } else { 0.0 };
            if !life.hunts.is_empty() && group.fat < HUNGRY {
                eaten += self.hunt(i, country) / many;
            }
            let wants = (room - eaten).max(0.0) * many;
            let mut got = 0.0;
            for square in squares(&group, group.at) {
                got += country.eat(square, group.kind, self.day, wants - got);
            }
            has += eaten + got / many;
            if life.eats_cold {
                self.ate(group.kind, "cold", eaten * many, 0);
            }
            if let Some(on) = life.eats {
                self.ate(group.kind, on.name(), got, 0);
            }
        }
        has -= burns;
        if has <= 0.0 {
            let die = self.about(many * STARVES).min(group.count);
            self.all[i].count -= die;
            self.tally[group.kind].starved += die;
        }
        self.all[i].fat = (has / holds).clamp(0.0, 1.0);
    }

    fn ate(&mut self, kind: usize, food: &'static str, kcal: f32, animals: u32) {
        let ate = self.eaten.entry((kind, food)).or_default();
        *ate = (ate.0 + f64::from(kcal), ate.1 + animals);
    }

    /// Catch prey that's here, if there is any. Returns how much food that was. The rest of them run.
    fn hunt(&mut self, i: usize, country: &Country) -> f32 {
        let hunters = self.all[i].clone();
        let mut got = 0.0;
        let near = self.near(hunters.at, STRIKES).map(|p| p.0);
        let prey: Vec<_> = near.filter(|&p| self.is_prey(&hunters, p)).collect();
        for p in prey {
            let wants = hunger(&hunters) - got;
            if wants <= 0.0 {
                break;
            }
            let catches = self.catches(&hunters, p, wants).0;
            let killed = self.about(catches).min(self.all[p].count);
            if killed > 0 {
                let gives = killed as f32 * self.all[p].life().gives(self.all[p].fat);
                got += gives;
                self.ate(hunters.kind, self.all[p].life().name, gives, killed);
                self.all[p].count -= killed;
                self.tally[self.all[p].kind].hunted += killed;
                self.all[i].ate = Some(hunters.at);
            }
            let away = off(self.all[p].at, hunters.at).try_normalize().unwrap_or(Vec2::from_angle(hunters.heading));
            let far = self.all[p].life().speed;
            self.walk(p, Some(self.all[p].at + away * far), far, country);
        }
        got
    }

    /// How many of a group of prey hunters catch in a step, on average, if they want this much food, and how much it is.
    fn catches(&self, hunters: &Group, prey: usize, wants: f32) -> (f32, f32) {
        let prey = &self.all[prey];
        let gives = prey.life().gives(prey.fat);
        let tries = (hunters.count as f32 * TRIES).min(prey.count as f32);
        let catches = tries * overpowers(hunters.count as f32 * hunters.life().lean, prey.life().lean);
        let catches = catches.min(wants / gives);
        (catches, catches * gives)
    }

    fn grow_old(&mut self, i: usize) {
        let group = &self.all[i];
        let (kind, dies) = (group.kind, group.count as f32 * STEP / (24.0 * group.life().lives));
        let die = self.about(dies).min(self.all[i].count);
        self.all[i].count -= die;
        self.tally[kind].old += die;
    }

    /// Have young, once a year.
    fn breed(&mut self, i: usize) {
        let group = self.all[i].clone();
        let life = group.life();
        if self.day.rem_euclid(24.0) < BORN {
            self.all[i].bred = false;
        } else if !group.bred {
            self.all[i].bred = true;
            let rival = |p: usize| p != i && self.all[p].kind == group.kind;
            if life.keeps_territory() && self.near(group.at, life.apart / 2.0).any(|p| rival(p.0)) {
                return;
            }
            let mothers = group.count as f32 / 2.0;
            let mothers = if life.one_mother { mothers.min(1.0) } else { mothers };
            let born = self.about(mothers * life.young * (group.fat / WELL_FED).min(1.0));
            self.all[i].count += born;
            self.tally[group.kind].born += born;
        }
    }

    /// Some leave a group that's too big, and one that's too small joins another.
    fn split_or_join(&mut self, i: usize) {
        let group = self.all[i].clone();
        let life = group.life();
        let (least, most) = life.group;
        if group.count > most {
            let leave = (group.count / 2).max(1);
            self.all[i].count -= leave;
            let heading = self.random.between(0.0, TAU);
            self.all.push(Group { count: leave, heading, leaving: LEAVING, ate: None, ..group });
        } else if group.count < least.max(2) && most > 1 {
            let joins = |&(p, _): &(usize, f32)| {
                p != i && self.all[p].kind == group.kind && self.all[p].count + group.count <= most
            };
            let near = self.near(group.at, life.finds).filter(joins);
            if let Some((other, _)) = near.min_by(|a, b| a.1.total_cmp(&b.1)) {
                let (a, b) = (self.all[other].count as f32, group.count as f32);
                self.all[other].fat = (self.all[other].fat * a + group.fat * b) / (a + b);
                self.all[other].count += group.count;
                self.all[i].count = 0;
            }
        }
    }
}

fn part(at: Vec2, x: i32, z: i32) -> usize {
    let part = |v: f32, by: i32| (v.floor() as i32).div_euclid(PART).wrapping_add(by).rem_euclid(PARTS);
    (part(at.y, z) * PARTS + part(at.x, x)) as usize
}

/// The squares that a group goes over in a step when it stays around a place: big herds spread out.
fn squares(group: &Group, at: Vec2) -> impl Iterator<Item = Spot> + use<> {
    let roams = group.life().speed / country::SQUARE as f32 / 2.0;
    let wide = roams.max((group.count as f32 / 12.0).sqrt()).min(3.0) as i32;
    let (x, z) = spot(at);
    let by = move |n: i32| n * country::SQUARE;
    (-wide..=wide).flat_map(move |dx| (-wide..=wide).map(move |dz| (x + by(dx), z + by(dz))))
}

/// How much a group wants there to be where it eats, in kcal: enough for two steps.
fn needs(group: &Group) -> f32 {
    group.life().burns() * STEP * group.count as f32 * 2.0
}

/// How much more a group could eat, in kcal.
fn hunger(group: &Group) -> f32 {
    let life = group.life();
    (life.holds() * (1.0 - group.fat) + life.burns() * STEP) * group.count as f32
}

/// How often hunters of this weight together catch prey of that weight, 0 to 1.
fn overpowers(hunters: f32, prey: f32) -> f32 {
    hunters / (hunters + prey)
}

/// This far toward where it's warmer, to the north or the south.
fn warmer(at: Vec2, far: f32, country: &Country, day: f32) -> Vec2 {
    let to = |z: f32| at + Vec2::Y * z * far;
    if country.warmth(spot(to(1.0)), day) > country.warmth(spot(to(-1.0)), day) { to(1.0) } else { to(-1.0) }
}

/// How well what eats cold does when it's this warm, 0 to 1.
fn cold(warm: f32) -> f32 {
    ((COLD - warm) / COLDER).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::kinds::named;
    use super::*;
    use crate::ways::Ways;
    use country::SQUARES;

    /// Meadows all around the world, or nothing at all.
    fn flat(grows: f32) -> Country {
        Country::of(Ways::all_land(), vec![[grows, 0.0, 0.0, 0.0, 0.0]; (SQUARES * SQUARES) as usize])
    }

    fn group(name: &str, at: (f32, f32), count: u32) -> Group {
        Group::new(named(name), at.into(), count)
    }

    fn pass(groups: &mut Groups, country: &mut Country, days: f32) {
        (0..(days / STEP) as u32).for_each(|_| groups.step(country));
    }

    #[test]
    fn hunters_follow_prey_around_the_world() {
        let wolves = Group { fat: 0.3, ..group("wolf", (2.0, 0.0), 6) };
        let mut groups = Groups::of(1, vec![wolves, group("deer", (1990.0, 1995.0), 60)]);
        groups.step(&mut flat(1.0));
        assert!(off(groups.all[0].at, Vec2::new(1990.0, 1995.0)).length() < 5.0, "{:?}", groups.all[0]);
        assert!(groups.all[0].fat > 0.5 && groups.tally[named("deer")].hunted > 0);
    }

    #[test]
    fn hunters_dont_know_of_prey_that_they_cant_see() {
        let mut groups = Groups::of(1, vec![group("pike", (10.0, 10.0), 1), group("perch", (30.0, 10.0), 20)]);
        groups.look_up();
        let sees = groups.near(groups.all[0].at, groups.all[0].life().finds);
        assert!(sees.filter(|p| groups.is_prey(&groups.all[0], p.0)).count() == 0);
    }

    /// All but those that cold makes.
    fn born_ones(groups: &Groups) -> usize {
        groups.all.iter().filter(|g| g.life().forms == 0.0).count()
    }

    #[test]
    fn they_starve_without_food_and_none_come_from_nowhere() {
        let mut groups = Groups::of(1, vec![group("deer", (0.0, 0.0), 50), group("hare", (9.0, 9.0), 5)]);
        let mut country = flat(0.0);
        pass(&mut groups, &mut country, 20.0);
        assert!(born_ones(&groups) == 0 && groups.tally[named("deer")].starved > 30);
        pass(&mut groups, &mut country, 24.0);
        assert_eq!(born_ones(&groups), 0);
    }

    #[test]
    fn what_was_eaten_bare_grows_back_in_summer_only() {
        let (mut country, hare) = (flat(1.0), named("hare"));
        let all = country.food((0, 0), hare, 0.0);
        assert!(all > 0.0 && country.eat((0, 0), hare, 0.0, f32::MAX) == all);
        assert_eq!(country.food((0, 0), hare, 0.1), 0.0);
        assert!(country.food((0, 0), hare, 3.0) > all * 0.2);
        country.eat((0, 0), hare, 11.0, f32::MAX);
        assert_eq!(country.food((0, 0), hare, 17.0), 0.0, "it's winter");
    }

    #[test]
    fn big_groups_split_and_small_ones_join() {
        let hares = |x: f32, n| group("hare", (x, 0.0), n);
        let mut groups = Groups::of(1, vec![hares(0.0, 9), hares(500.0, 1), hares(502.0, 2)]);
        groups.look_up();
        (0..3).for_each(|i| groups.split_or_join(i));
        let counts: Vec<_> = groups.all.iter().map(|g| g.count).filter(|n| *n > 0).collect();
        assert_eq!(counts, [5, 3, 4]);
    }

    #[test]
    fn herds_leave_the_north_for_winter_and_come_back() {
        let home = Vec2::new(0.0, 1800.0);
        let mut groups = Groups::of(1, vec![group("deer", home.into(), 60)]);
        let mut country = flat(1.0);
        let far = |g: &Groups| g.all.iter().map(|g| off(g.at, home).length()).fold(0.0, f32::max);
        pass(&mut groups, &mut country, 17.0);
        assert!(!groups.all.is_empty() && far(&groups) > 60.0, "{:?}", groups.all);
        pass(&mut groups, &mut country, 11.0);
        let near = groups.all.iter().map(|g| off(g.at, home).length()).fold(f32::MAX, f32::min);
        assert!(near < 60.0, "{near}");
    }

    #[test]
    fn dragons_fly_out_when_hungry_and_home_when_fed() {
        let lair = Vec2::new(0.0, 1500.0);
        let dragon = Group { fat: 0.5, ..group("ice dragon", lair.into(), 1) };
        let mut groups = Groups::of(1, vec![dragon, group("deer", (30.0, 1500.0), 90)]);
        let mut country = flat(1.0);
        groups.step(&mut country);
        assert!(groups.tally[named("deer")].hunted > 0 && off(groups.all[0].at, lair).length() > 10.0);
        groups.all[0].fat = 1.0;
        pass(&mut groups, &mut country, 1.0);
        assert!(off(groups.all[0].at, lair).length() < 1.0);
    }

    #[test]
    fn frost_walkers_form_only_where_its_cold() {
        let mut groups = Groups::of(1, Vec::new());
        pass(&mut groups, &mut flat(0.0), 4.0);
        assert!(!groups.all.is_empty() && groups.all.iter().all(|g| g.life().forms > 0.0));
        assert!(groups.all.iter().all(|g| (1100.0..1900.0).contains(&g.at.y)), "it's summer");
    }

    #[test]
    fn frost_walkers_live_off_cold() {
        let fat = |z: f32| {
            let mut groups = Groups::of(1, vec![Group { fat: 0.5, ..group("frost walker", (0.0, z), 1) }]);
            groups.look_up();
            groups.eat(0, &mut flat(0.0));
            groups.all[0].fat
        };
        assert!(fat(1500.0) > 0.5 && fat(0.0) < 0.5);
    }
}
