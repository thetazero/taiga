//! Animals across the whole world, as groups: a herd of deer, a pack of wolves, a school of perch, or a bear on its own.
//!
//! Energy goes from the land into what grows on it, into those that eat that, and into hunters. How many there are follows
//! from how much of it gets to them. Nothing here sets it. Every group does the same in each step:
//!
//! - It looks at what's near. It remembers nothing.
//! - It goes to the best food that it sees, or wanders on, to the south when it freezes.
//! - It eats, from as much ground as it still gets to in the step. The denser the food, the faster. Prey is food that runs away.
//! - It lives: it gets fatter or thinner, and starves without fat. The well fed have young, and the old die. Big groups split,
//!   and small ones join.
//!
//! Hunters that meet others of their kind avoid them or fight. Kinds only differ in facts about them: see `kinds`. None come
//! from nowhere: where all were killed, there are none until others come.

pub mod country;
pub mod kinds;
pub mod record;

use crate::animals::Random;
use crate::ways::CHUNKS;
use country::{Country, PART, PARTS, Spot};
use glam::Vec2;
use kinds::{Food, KINDS, Life};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// How much of a day a step is.
pub const STEP: f32 = 0.25;
/// The day of the year that young are born on.
const BORN: f32 = 21.0;
/// How fat one is that has as many young as it can, of the most. Hunters that are this fat don't fight.
const WELL_FED: f32 = 0.5;
/// How fat one is that leaves its lair to hunt, and that goes back.
const LEAVES_LAIR: f32 = 0.6;
const GOES_HOME: f32 = 0.85;
/// How many times what it burns an animal can eat, where food is as dense as it gets.
const EATS: f32 = 4.0;
/// How many of those without any fat left die in a step.
const STARVES: f32 = 0.3;
/// How many places it looks at for what grows.
const LOOKS: usize = 5;
/// How many of the hunts work that would if the prey was much weaker.
const WORKS: f32 = 0.05;
/// How close groups are that meet, in chunks.
const MEETS: f32 = 3.0;
/// How strong others have to be, next to a group, for it to have no chance against them.
const STRONGER: f32 = 1.4;
/// How many of a group die in a fight with one that's as strong, and how much fat it costs those that flee hurt.
const DIE: f32 = 0.2;
const HURT: f32 = 0.2;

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
    /// Where its lair is, if it has one.
    pub home: Vec2,
}

impl Group {
    pub fn new(kind: usize, at: Vec2, count: u32) -> Self {
        Self { kind, at, count, fat: 0.8, heading: 0.0, home: at }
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

    /// How much they weigh together, in kg.
    fn weight(&self) -> f32 {
        self.count as f32 * self.life().lean
    }

    /// How well they do in a fight.
    fn strength(&self) -> f32 {
        self.weight() * (0.5 + self.fat)
    }

    /// The most that they can eat in a step, in kcal.
    fn pace(&self) -> f32 {
        self.life().burns() * STEP * EATS * self.count as f32
    }

    /// How much more they could eat, in kcal.
    fn hunger(&self) -> f32 {
        let life = self.life();
        (life.holds() * (1.0 - self.fat) + life.burns() * STEP) * self.count as f32
    }

    fn hunts(&self, other: &Group) -> bool {
        self.life().hunts.contains(&other.life().name)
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
    /// Died in fights with their own kind.
    pub fought: u32,
}

/// What hunters of a kind do about others of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Meets {
    Leaves,
    Fights,
    Stays,
}

pub struct Groups {
    pub all: Vec<Group>,
    /// How many days have passed.
    pub day: f32,
    random: Random,
    /// The groups in each part of the world.
    parts: Vec<Vec<u32>>,
    pub tally: Vec<Tally>,
    /// What each kind ate: the name of a food or an animal. In kcal, and how many animals that was.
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
        let tally = vec![Tally::default(); KINDS.len()];
        Self { all, day: 0.0, random, parts: Vec::new(), tally, eaten: BTreeMap::new() }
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

    /// The groups within so many chunks, and how far they are. Those that split off in this step aren't in there yet.
    fn near(&self, at: Vec2, far: f32) -> impl Iterator<Item = (usize, f32)> {
        let reach = (far / PART as f32).ceil() as i32;
        let parts = (-reach..=reach).flat_map(move |x| (-reach..=reach).map(move |z| part(at, x, z)));
        let groups = parts.flat_map(|p| &self.parts[p]).map(|&i| i as usize);
        groups
            .map(move |i| (i, off(self.all[i].at, at).length()))
            .filter(move |g| g.1 <= far && self.all[g.0].count > 0)
    }

    /// What passes for all of them in a part of a day.
    pub fn step(&mut self, country: &mut Country) {
        self.day += STEP;
        self.look_up();
        let are_born = (BORN..BORN + STEP).contains(&self.day.rem_euclid(24.0));
        for i in 0..self.all.len() {
            if self.all[i].count == 0 {
                continue;
            }
            if !self.all[i].is_asleep(country, self.day) {
                let from = self.all[i].at;
                if !self.meet(i, country) {
                    self.go(i, country);
                }
                let left = self.all[i].life().speed - off(self.all[i].at, from).length();
                self.eat(i, left, country);
            }
            self.burn(i, country);
            self.grow_old(i);
            if are_born {
                self.breed(i);
            }
            self.split_or_join(i);
        }
        self.all.retain(|g| g.count > 0);
    }

    /// Avoid or fight others of its kind, if it hunts. Returns whether that's what it did in this step.
    fn meet(&mut self, i: usize, country: &Country) -> bool {
        let group = self.all[i].clone();
        if group.life().hunts.is_empty() {
            return false;
        }
        let others = self.near(group.at, group.life().finds).filter(|&(o, _)| {
            // Those that fit in one group join.
            let other = &self.all[o];
            o != i && other.kind == group.kind && other.count + group.count > group.life().group.1
        });
        let Some((other, far)) = others.min_by(|a, b| a.1.total_cmp(&b.1)) else { return false };
        match meets(&group, &self.all[other]) {
            Meets::Leaves => self.flee(i, self.all[other].at, country),
            Meets::Fights if far <= MEETS => self.fight(i, other, country),
            Meets::Fights => self.walk(i, Some(self.all[other].at), group.life().speed, country),
            Meets::Stays => return false,
        }
        true
    }

    /// Both lose some, and the loser runs.
    fn fight(&mut self, a: usize, b: usize, country: &Country) {
        let strengths = [a, b].map(|i| self.all[i].strength());
        let wins = strengths[0] / (strengths[0] + strengths[1]);
        for (i, share) in [(a, 1.0 - wins), (b, wins)] {
            let (kind, count) = (self.all[i].kind, self.all[i].count);
            if self.all[i].life().lair {
                self.all[i].fat = (self.all[i].fat - HURT * 2.0 * share).max(0.0);
            } else {
                let die = self.about(count as f32 * DIE * 2.0 * share).min(count);
                self.all[i].count -= die;
                self.tally[kind].fought += die;
            }
        }
        let (loser, winner) = if self.random.next() < wins { (b, a) } else { (a, b) };
        self.flee(loser, self.all[winner].at, country);
    }

    /// Run from somewhere, as far as it gets.
    fn flee(&mut self, i: usize, from: Vec2, country: &Country) {
        let group = &self.all[i];
        let away = off(group.at, from).try_normalize().unwrap_or(Vec2::from_angle(group.heading));
        let far = group.life().speed;
        self.walk(i, Some(group.at + away * far), far, country);
    }

    /// Go to the best food that it sees, or on until it sees some.
    fn go(&mut self, i: usize, country: &mut Country) {
        let life = self.all[i].life();
        let is_home = off(self.all[i].home, self.all[i].at).length() < 1.0;
        if life.lair && self.all[i].fat >= if is_home { LEAVES_LAIR } else { GOES_HOME } {
            return self.walk(i, Some(self.all[i].home), life.speed, country);
        }
        let mut left = life.speed;
        loop {
            if let Some(to) = self.best_food(i, country) {
                return self.walk(i, Some(to), left, country);
            }
            if left <= 0.0 {
                return;
            }
            let group = self.all[i].clone();
            let turned = group.heading + self.random.between(-0.5, 0.5);
            let freezes = country.growing(group.spot(), self.day) == 0.0;
            self.all[i].heading = if freezes { warmer(group.at, country, self.day) } else { turned };
            let hop = life.finds.min(left);
            self.walk(i, None, hop, country);
            left -= hop;
        }
    }

    /// Where a group gets the most to eat for the time that it takes to get there, if it sees any that's worth it.
    fn best_food(&mut self, i: usize, country: &mut Country) -> Option<Vec2> {
        let group = self.all[i].clone();
        let life = group.life();
        // It has to get at least what it burns from what grows, or it's better off elsewhere.
        let mut best = (1.0 / EATS, None);
        if !life.eats.is_empty() {
            for look in 0..=LOOKS {
                let far = if look == 0 { 0.0 } else { self.random.next().sqrt() * life.finds };
                let at = group.at + Vec2::from_angle(self.random.between(0.0, TAU)) * far;
                if country.lives(spot(at), life.goes) {
                    let gets = country.food(spot(at), group.kind, self.day).1;
                    let worth = gets / (1.0 + far / life.speed);
                    if gets >= 1.0 / EATS && (worth > best.0 || best.1.is_none()) {
                        best = (worth, Some(at));
                    }
                }
            }
        }
        let prey = self.near(group.at, life.finds).filter(|p| group.hunts(&self.all[p.0]));
        for (p, far) in prey {
            // All that are there count, whichever group they're in.
            let gives = |p: &Group| catches(&group, p) * p.life().gives(p.fat);
            let there = self.near(self.all[p].at, MEETS).map(|p| &self.all[p.0]).filter(|p| group.hunts(p));
            let gets = there.map(gives).sum::<f32>().min(group.hunger()) / group.pace();
            let worth = gets / (1.0 + far / life.speed);
            if gets > 0.0 && (worth > best.0 || best.1.is_none()) {
                best = (worth, Some(self.all[p].at));
            }
        }
        best.1
    }

    /// Walk toward a place, or on, up to this far, around what's in the way.
    fn walk(&mut self, i: usize, to: Option<Vec2>, far: f32, country: &Country) {
        let group = self.all[i].clone();
        let life = group.life();
        let (mut left, mut at, mut heading) = (far, group.at, group.heading);
        // One way around it or the other.
        let side = if self.random.next() < 0.5 { 1.0 } else { -1.0 };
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
            let turns = [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, -0.5, -1.0, -1.5].map(|turn| turn * side);
            let mut next = turns.iter().map(|&turn| at + Vec2::from_angle(turn).rotate(way) * step);
            let Some(next) = next.find(|&p| country.goes(spot(p), life.goes)) else { break };
            heading = (next - at).to_angle();
            at = next;
        }
        if !country.lives(spot(at), life.goes) {
            // Birds don't stay over water.
            heading += 2.0;
            at = group.at;
        }
        let group = &mut self.all[i];
        (group.at, group.heading) = (within(at), heading);
    }

    /// Eat what's here, and then what's around it, as far as they still get in this step.
    fn eat(&mut self, i: usize, far: f32, country: &mut Country) {
        // What it could get by eating what grows, next to by hunting, is how it shares its time between them.
        let grazes = self.all[i].pace() * country.food(self.all[i].spot(), self.all[i].kind, self.day).1;
        let mut got = self.hunt(i, grazes, country);
        let group = &self.all[i];
        let (kind, spot, pace) = (group.kind, group.spot(), group.pace());
        let squares = if group.life().eats.is_empty() { &[] } else { country::around(far) };
        // How much of the step is left. The denser the food, the less of it eating takes.
        let mut left = 1.0;
        for (x, z) in squares {
            let at = (spot.0 + x, spot.1 + z);
            let wants = group.hunger() - got;
            if left <= 0.0 || wants <= 0.0 {
                break;
            }
            let (there, density) = country.food(at, kind, self.day);
            // They pass by what isn't worth it.
            if there <= 0.0 || (density < 1.0 / EATS && (*x, *z) != (0, 0)) {
                continue;
            }
            let gets = (pace * density * left).min(there).min(wants);
            left -= gets / (pace * density);
            let eaten = &mut self.eaten;
            got += country.eat(at, kind, self.day, gets, |food, kcal| {
                eaten.entry((kind, Food::ALL[food as usize].1)).or_default().0 += f64::from(kcal);
            });
        }
        let group = &mut self.all[i];
        // What they just ate can be more than they hold, as they burn some of it in this step.
        group.fat += got / (group.life().holds() * group.count as f32);
    }

    /// Catch prey on the ground that they cover in this step: the more there is of it, the more, until they're full. Returns how
    /// much food that was. Those that lost some run.
    fn hunt(&mut self, i: usize, grazes: f32, country: &Country) -> f32 {
        let hunters = self.all[i].clone();
        if hunters.life().hunts.is_empty() {
            return 0.0;
        }
        let near = self.near(hunters.at, covers(hunters.life())).map(|p| p.0);
        let prey: Vec<_> = near.filter(|&p| hunters.hunts(&self.all[p])).collect();
        let could =
            prey.iter().map(|&p| &self.all[p]).map(|p| catches(&hunters, p) * p.life().gives(p.fat)).sum::<f32>();
        let share = (hunters.hunger() / (could + grazes).max(f32::MIN_POSITIVE)).min(1.0);
        let mut got = 0.0;
        for p in prey {
            let killed = self.about(catches(&hunters, &self.all[p]) * share).min(self.all[p].count);
            if killed > 0 {
                let prey = &mut self.all[p];
                let gives = killed as f32 * prey.life().gives(prey.fat);
                prey.count -= killed;
                self.tally[prey.kind].hunted += killed;
                let ate = self.eaten.entry((hunters.kind, prey.life().name)).or_default();
                *ate = (ate.0 + f64::from(gives), ate.1 + killed);
                got += gives;
                self.flee(p, hunters.at, country);
            }
        }
        got
    }

    /// Living takes fat, and those without any starve.
    fn burn(&mut self, i: usize, country: &Country) {
        let group = self.all[i].clone();
        let life = group.life();
        let warm = country.warmth(group.spot(), self.day);
        let freezes = country.growing(group.spot(), self.day) == 0.0;
        let hurt = if life.melts { warm.max(0.0) } else { 0.0 };
        let burns = life.burns() * STEP * if freezes { life.winter } else { 1.0 } * (1.0 + hurt);
        let fat = group.fat - burns / life.holds();
        if fat <= 0.0 {
            let die = self.about(group.count as f32 * STARVES).min(group.count);
            self.all[i].count -= die;
            self.tally[group.kind].starved += die;
        }
        self.all[i].fat = fat.clamp(0.0, 1.0);
    }

    fn grow_old(&mut self, i: usize) {
        let group = &self.all[i];
        let (kind, dies) = (group.kind, group.count as f32 * STEP / (24.0 * group.life().lives));
        let die = self.about(dies).min(self.all[i].count);
        self.all[i].count -= die;
        self.tally[kind].old += die;
    }

    /// Have young: the better fed, the more.
    fn breed(&mut self, i: usize) {
        let group = self.all[i].clone();
        let life = group.life();
        let mothers = group.count as f32 / 2.0;
        let mothers = if life.one_mother { mothers.min(1.0) } else { mothers };
        let born = self.about(mothers * life.young * (group.fat / WELL_FED).min(1.0));
        self.all[i].count += born;
        self.tally[group.kind].born += born;
    }

    /// Some leave a group that's too big, and those that meet join if they fit in one.
    fn split_or_join(&mut self, i: usize) {
        let group = self.all[i].clone();
        let life = group.life();
        let most = life.group.1;
        if group.count > most {
            let leave = group.count / 2;
            self.all[i].count -= leave;
            let heading = self.random.between(0.0, TAU);
            self.all.push(Group { count: leave, heading, ..group });
        } else if group.count > 0 {
            let joins = |&(p, _): &(usize, f32)| {
                p != i && self.all[p].kind == group.kind && self.all[p].count + group.count <= most
            };
            let near = self.near(group.at, MEETS).filter(joins);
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

/// How far around them hunters look for prey in a step, in chunks.
fn covers(life: &Life) -> f32 {
    life.speed.max(life.finds)
}

/// How many of a group of prey hunters catch in a step, on average, if they're hungry enough. They search a strip as long as they
/// get and as wide as they see, and find as much of the prey around them as that is of the ground. The heavier and healthier it
/// is, the more often it gets away.
fn catches(hunters: &Group, prey: &Group) -> f32 {
    let life = hunters.life();
    let searched = life.speed * life.finds * 2.0 / (covers(life).powi(2) * TAU / 2.0);
    let resists = prey.life().lean * (0.5 + prey.fat);
    let chance = hunters.weight() / (hunters.weight() + resists);
    prey.count as f32 * searched * chance * WORKS
}

/// What hunters do about others of their kind. The clearly weaker leave. If they're about as strong, it's only worth a fight to
/// those that are hungry.
fn meets(group: &Group, other: &Group) -> Meets {
    let (mine, theirs) = (group.strength(), other.strength());
    match () {
        _ if theirs > mine * STRONGER => Meets::Leaves,
        _ if mine > theirs * STRONGER => Meets::Stays,
        _ if group.fat >= WELL_FED => Meets::Leaves,
        _ if other.fat >= WELL_FED => Meets::Stays,
        _ => Meets::Fights,
    }
}

/// Which way it gets warmer, to the north or the south.
fn warmer(at: Vec2, country: &Country, day: f32) -> f32 {
    let warmth = |z: f32| country.warmth(spot(at + Vec2::Y * z), day);
    if warmth(10.0) > warmth(-10.0) { TAU / 4.0 } else { -TAU / 4.0 }
}

#[cfg(test)]
mod tests {
    use super::kinds::{FOODS, named};
    use super::*;
    use crate::ways::Ways;
    use country::SQUARES;

    /// Land all around the world where everything grows this well.
    fn flat(grows: f32) -> Country {
        Country::of(Ways::all_land(), vec![[grows; FOODS]; (SQUARES * SQUARES) as usize])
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
        let mut groups = Groups::of(1, vec![wolves, group("deer", (1990.0, 1995.0), 90)]);
        groups.step(&mut flat(1.0));
        assert!(off(groups.all[0].at, Vec2::new(1990.0, 1995.0)).length() < 5.0, "{:?}", groups.all[0]);
        assert!(groups.all[0].fat > 0.5 && groups.tally[named("deer")].hunted > 0);
    }

    #[test]
    fn hunters_catch_more_where_there_is_more_and_thin_prey() {
        let owl = Group { fat: 0.0, ..group("owl", (0.0, 0.0), 1) };
        let catches = |n, fat| catches(&owl, &Group { fat, ..group("grouse", (0.0, 0.0), n) });
        assert!((catches(12, 0.5) / catches(6, 0.5) - 2.0).abs() < 0.01);
        assert!(catches(6, 0.0) > catches(6, 1.0));
    }

    #[test]
    fn hunters_start_where_their_prey_can_live() {
        let mut country = flat(1.0);
        country.fits[0] = [0.0; FOODS];
        assert_eq!(country.suits(named("wolf"), (0, 0)), 0.0);
        assert!(country.suits(named("wolf"), (100, 0)) > 0.0);
    }

    #[test]
    fn grazers_eat_more_where_food_is_dense() {
        let gets = |grows| {
            let mut country = flat(1.0);
            country.fits[0] = [grows; FOODS];
            let mut groups = Groups::of(1, vec![Group { fat: 0.0, ..group("hare", (0.0, 0.0), 1) }]);
            groups.look_up();
            groups.eat(0, 0.0, &mut country);
            groups.all[0].fat
        };
        assert!((gets(1.0) / gets(0.5) - 2.0).abs() < 0.01);
    }

    #[test]
    fn herds_eat_from_the_ground_around_them() {
        let ate = |far| {
            let mut groups = Groups::of(1, vec![Group { fat: 0.2, ..group("deer", (0.0, 0.0), 1000) }]);
            groups.look_up();
            groups.eat(0, far, &mut flat(1.0));
            groups.all[0].fat - 0.2
        };
        assert!(ate(0.0) > 0.0 && ate(14.0) > ate(0.0) * 2.0);
    }

    #[test]
    fn all_that_eat_something_share_it() {
        let (mut country, deer, hare) = (flat(1.0), named("deer"), named("hare"));
        let before = country.food((0, 0), hare, 0.0).0;
        country.eat((0, 0), deer, 0.0, f32::MAX, |_, _| ());
        assert!(before > 0.0 && country.food((0, 0), hare, 0.0).0 == 0.0);
    }

    #[test]
    fn some_food_is_only_for_a_few() {
        let (mut country, robin, bear) = (flat(1.0), named("robin"), named("bear"));
        country.eat((0, 0), bear, 0.0, f32::MAX, |_, _| ());
        assert!(country.food((0, 0), robin, 0.0).0 > 0.0, "there are worms");
    }

    #[test]
    fn they_starve_without_food_and_none_come_from_nowhere() {
        let mut groups = Groups::of(1, vec![group("deer", (0.0, 0.0), 50), group("hare", (9.0, 9.0), 5)]);
        let mut country = flat(0.0);
        pass(&mut groups, &mut country, 44.0);
        assert!(groups.all.is_empty() && groups.tally[named("deer")].starved > 30);
    }

    #[test]
    fn what_was_eaten_bare_grows_back_in_summer_only() {
        let (mut country, hare) = (flat(1.0), named("hare"));
        let mut eat = |day| country.eat((0, 0), hare, day, f32::MAX, |_, _| ());
        let all = eat(0.0);
        assert!(all > 0.0 && eat(0.1) == 0.0);
        assert!(eat(3.0) > all * 0.2);
        eat(11.0);
        assert_eq!(eat(17.0), 0.0, "it's winter");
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
    fn herds_leave_the_north_when_snow_covers_their_food() {
        // Thin grass everywhere but in one place far away, and nothing above the snow.
        let mut fits = vec![[0.0; FOODS]; (SQUARES * SQUARES) as usize];
        fits.iter_mut().for_each(|f| f[Food::Grass as usize] = 0.5);
        fits[0][Food::Grass as usize] = 1.0;
        let mut country = Country::of(Ways::all_land(), fits);
        let start = Vec2::new(500.0, 1800.0);
        let mut groups = Groups::of(1, vec![group("deer", start.into(), 60)]);
        pass(&mut groups, &mut country, 14.0);
        let warmer = |g: &Group| country.warmth(g.spot(), 0.0) - country.warmth(spot(start), 0.0);
        assert!(!groups.all.is_empty() && groups.all.iter().all(|g| warmer(g) > 1.0), "{:?}", groups.all);
    }

    #[test]
    fn hunters_avoid_the_stronger_and_only_fight_when_hungry() {
        let pack = |n, fat| Group { fat, ..group("wolf", (0.0, 0.0), n) };
        assert_eq!(meets(&pack(3, 0.2), &pack(8, 0.2)), Meets::Leaves);
        assert_eq!(meets(&pack(8, 0.2), &pack(3, 0.2)), Meets::Stays);
        assert_eq!(meets(&pack(5, 0.6), &pack(5, 0.6)), Meets::Leaves);
        assert_eq!(meets(&pack(5, 0.2), &pack(5, 0.2)), Meets::Fights);
    }

    #[test]
    fn fights_cost_lives_but_dragons_flee_hurt() {
        let fight = |name, n| {
            let hungry = Group { fat: 0.45, ..group(name, (0.0, 1500.0), n) };
            let mut groups = Groups::of(1, vec![hungry.clone(), Group { at: Vec2::new(1.0, 1500.0), ..hungry }]);
            groups.fight(0, 1, &flat(0.0));
            groups
        };
        let wolves = fight("wolf", 8);
        assert!(wolves.count(named("wolf")) < 16 && off(wolves.all[0].at, wolves.all[1].at).length() > 20.0);
        let dragons = fight("ice dragon", 1);
        assert!(dragons.count(named("ice dragon")) == 2 && dragons.all.iter().all(|d| d.fat < 0.4));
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
}
