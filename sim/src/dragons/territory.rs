//! How ice dragons keep away from each other, where players are and where none are.
//!
//! - Two that come close to each other meet: either they fight, or the weaker one gives way and flies home.
//! - One whose nest is too close to another's flies there now and then, to drive the other one out. Who gives way there
//!   loses the nest, and moves to a free one farther off. So the more there are, the farther south some have to live, where
//!   it's too warm for them.
//!
//! What they decide is the same everywhere. Only the fights differ: those that are real fight for real, and of the others,
//! it's told by the same blows how a fight ends.

use super::{Strike, WEAK, damage};
use crate::animals::{Animal, Kind};
use crate::lairs::{Lair, NORTH};
use crate::latitude::latitude;
use crate::nests::Nest;
use crate::noise::Random;
use crate::ranks::Sorts;
use crate::senses::Who;
use crate::young::Life;
use crate::{ChunkPos, Flat, Land, Sim};
use glam::{IVec2, IVec3, Vec2, Vec3Swizzles};
use std::f32::consts::TAU;

/// How close two have to come to meet, in blocks.
pub(super) const CLOSE: f32 = 250.0;
/// How close nests are too close, in blocks: farther than the closest that there are, see `lairs`.
pub(super) const TOO_CLOSE: f32 = 2500.0;
/// How likely one sets off in a day to drive another out, if their nests are too close, or if it has none.
const SETS_OFF: f32 = 0.1;
/// How strong the weaker one has to be, next to the other, to dare to fight, and how likely they do then, and otherwise.
const DARES: f32 = 0.6;
const FIGHTS: (f32, f32) = (0.4, 0.05);
/// How likely they do for a nest, if the weaker one dares to.
const FIGHTS_FOR_NEST: f32 = 0.9;
/// With less of its health than this, one gives way without a fight.
const FIT: f32 = 0.6;
/// For how many seconds one keeps out of the way of others.
const GIVES_WAY: f32 = 120.0;
/// For how many seconds those that are real are angry at each other at first.
const ANGRY: f32 = 60.0;

/// How close a real one and one that no player could see have to be to meet, in blocks.
const TOGETHER: f32 = 40.0;
/// How far from the middle of a nest the young and the eggs are at most, in blocks.
const BESIDE: f32 = 16.0;
/// How old the young are when their mother drives them out, in years.
const DRIVEN_OUT: f32 = 5.0;
/// If no nest is free: how far from where they were they stay then, in blocks, and how far from all nests, if there's such
/// a place.
const STAYS: (f32, f32) = (700.0, 2500.0);
const SHUNS: f32 = 450.0;

fn share_of_health(dragon: &Animal) -> f32 {
    dragon.health / dragon.life.health(dragon.kind)
}

/// How strong one is: it goes by what it weighs, and how healthy it is.
fn strength(dragon: &Animal) -> f32 {
    dragon.life.size(dragon.kind).powi(3) * share_of_health(dragon)
}

/// Whether one lives with the other.
pub(super) fn is_family(a: &Life, b: &Life) -> bool {
    let is_of = |young: &Life, mother: &Life| young.mother > 0 && young.mother == mother.id;
    is_of(a, b) || is_of(b, a) || (a.mother > 0 && a.mother == b.mother)
}

/// How likely two fight that meet, by how strong they are, for a nest or not.
fn how_likely(strengths: [f32; 2], for_nest: bool) -> f32 {
    let [a, b] = strengths;
    match a.min(b) >= DARES * a.max(b) {
        true if for_nest => FIGHTS_FOR_NEST,
        true => FIGHTS.0,
        false => FIGHTS.1,
    }
}

/// Whether two nests are one. The young lie beside their mother.
fn is_same(a: &Lair, b: &Lair) -> bool {
    a.middle().xz().distance(b.middle().xz()) < BESIDE
}

/// Which of all nests one is. One that's nowhere near any is only where one without a nest stays.
pub(super) fn which(lairs: &[Lair], lair: &Lair) -> Option<usize> {
    lairs.iter().position(|l| is_same(l, lair))
}

/// Whether it's one of those that dragons live in, and not only a place to stay.
pub(crate) fn is_lair(land: &Land, lair: &Lair) -> bool {
    land.lair_near(lair.middle().xz(), 16.0).is_some()
}

impl Animal {
    /// Keep out of the way of others for a while. If this is to one that's after its nest, it gives that up.
    pub(super) fn give_way(&mut self, after: Option<Lair>) {
        self.gives_up_nest = after.is_some_and(|nest| self.owns(&nest));
        self.gives_way = GIVES_WAY;
        (self.hunts_at, self.drives_out, self.foe, self.attack) = (None, None, None, None);
    }

    /// Have it live here, and another one that lives so far to the east set off to drive it out: to look at that.
    pub fn be_raided_by(&mut self, other: &mut Animal, east: i32) {
        let nest = Lair { at: self.pos.floor().as_ivec3(), age: 0.0 };
        self.lair = Some(nest);
        (other.lair, other.drives_out) = (Some(Lair { at: nest.at + IVec3::X * east, ..nest }), Some(nest));
    }

    fn is_living_dragon(&self) -> bool {
        self.kind == Kind::IceDragon && !self.is_dead()
    }

    /// Whether a nest is its own, and not only its mother's.
    fn owns(&self, lair: &Lair) -> bool {
        self.life.mother == 0 && self.lair.is_some_and(|l| is_same(&l, lair))
    }

    /// Whether it's here to drive the other one out.
    fn is_after_nest_of(&self, other: &Animal) -> bool {
        self.drives_out.is_some_and(|nest| other.owns(&nest))
    }
}

/// Whether two meet that come close to each other now, and if so, whether they fight. Otherwise, the weaker one gives way.
fn meet(a: &mut Animal, b: &mut Animal, random: &mut Random) -> bool {
    let is_out_for_it = |d: &Animal| !d.is_dead() && !d.is_young() && d.gives_way <= 0.0;
    let meets = is_out_for_it(a) && is_out_for_it(b) && !is_family(&a.life, &b.life);
    if !meets || a.pos.xz().distance(b.pos.xz()) > CLOSE {
        return false;
    }
    let for_nest = a.is_after_nest_of(b) || b.is_after_nest_of(a);
    let is_fit = |d: &Animal| share_of_health(d) >= FIT;
    let strengths = [strength(a), strength(b)];
    if is_fit(a) && is_fit(b) && random.next() < how_likely(strengths, for_nest) {
        return true;
    }
    // A hurt one gives way, however big it is.
    let a_goes = if is_fit(a) == is_fit(b) { strengths[0] < strengths[1] } else { is_fit(b) };
    let (goes, stays) = if a_goes { (a, b) } else { (b, a) };
    goes.give_way(stays.drives_out);
    false
}

/// Fight where nobody sees it: they hit each other until one is so weak that it flees, or dead.
fn fight(a: &mut Animal, b: &mut Animal, random: &mut Random) {
    loop {
        let (hits, hit) = if random.next() < 0.5 { (&*a, &mut *b) } else { (&*b, &mut *a) };
        hit.health -= damage(Strike::Claws, hits.life.size(hits.kind));
        if share_of_health(hit) < WEAK {
            return hit.give_way(hits.drives_out);
        }
    }
}

/// Let those meet that no player could see. Returns how many fights there were.
pub(super) fn meet_away(away: &mut [Animal], random: &mut Random) -> usize {
    let mut fights = 0;
    for i in 1..away.len() {
        let (others, rest) = away.split_at_mut(i);
        for other in others {
            if meet(other, &mut rest[0], random) {
                fight(other, &mut rest[0], random);
                fights += 1;
            }
        }
    }
    fights
}

/// Let real ones meet those that no player could see, if they're as good as at the same place, as at a nest that's only
/// just too far from a player to see. Nobody is close enough to see that fight.
pub(super) fn meet_across(away: &mut [Animal], real: &mut [Animal], random: &mut Random) {
    for one in real.iter_mut().filter(|a| a.is_living_dragon()) {
        for other in &mut *away {
            if one.pos.xz().distance(other.pos.xz()) < TOGETHER && meet(one, other, random) {
                fight(one, other, random);
            }
        }
    }
}

/// Let those meet that are real, and start to fight.
pub(super) fn meet_real(real: &mut [Animal], random: &mut Random) {
    let mut dragons: Vec<_> = real.iter_mut().filter(|a| a.is_living_dragon()).collect();
    for i in 1..dragons.len() {
        let (others, rest) = dragons.split_at_mut(i);
        let one = &mut *rest[0];
        for other in others {
            let whom = |d: &Animal| Who::Animal(d.tag);
            let fights = |a: &Animal, b: &Animal| a.foe.is_some_and(|f| f.who == whom(b));
            if !fights(one, other) && !fights(other, one) && meet(one, other, random) {
                one.anger_at(whom(other), other.pos, ANGRY);
                other.anger_at(whom(one), one.pos, ANGRY);
                (one.asleep, other.asleep) = (false, false);
            }
        }
    }
}

/// Those of all nests that a living dragon has.
fn lived_in<'a>(lairs: &'a [Lair], dragons: &'a [&Animal]) -> impl Iterator<Item = &'a Lair> {
    lairs.iter().filter(|lair| dragons.iter().any(|dragon| dragon.owns(lair)))
}

impl Sim {
    /// Where dragons live, on land that's on the map, along x and z.
    pub(crate) fn dragon_nests_on_map(&self) -> Vec<IVec2> {
        let Some(lairs) = self.world.land.known_lairs() else { return Vec::new() };
        let everyone = self.animals.ecology.dragons.iter().chain(&self.entities.animals);
        let dragons: Vec<_> = everyone.filter(|a| a.is_living_dragon()).collect();
        let is_on_map = |lair: &&Lair| self.world.chunks.atlas.has(ChunkPos::of_block(lair.at.x, lair.at.z));
        lived_in(&lairs, &dragons).filter(is_on_map).map(|lair| lair.at.xz()).collect()
    }
}

/// All dragons there are, wherever they are.
fn everyone<'a>(away: &'a mut [Animal], real: &'a mut [Animal]) -> Vec<&'a mut Animal> {
    away.iter_mut().chain(real).filter(|a| a.is_living_dragon()).collect()
}

/// One lives there from now on, and so do its young.
fn settle(all: &mut [&mut Animal], i: usize, lair: Lair) {
    let id = all[i].life.id;
    all[i].lair = Some(lair);
    all.iter_mut().filter(|a| id > 0 && a.life.mother == id).for_each(|young| young.lair = Some(lair));
}

/// Which nest is the closest that nobody has, of those that are like this.
fn closest_free(all: &[&mut Animal], lairs: &[Lair], from: Flat, is: impl Fn(&Lair) -> bool) -> Option<Lair> {
    let far = |l: &Lair| l.middle().xz().distance(from);
    let free = lairs.iter().filter(|l| is(l) && !all.iter().any(|a| a.owns(l)));
    free.min_by(|a, b| far(a).total_cmp(&far(b))).copied()
}

/// Those that gave way at their nest, to who came to drive them out, lose it.
pub(super) fn drive_out(away: &mut [Animal], real: &mut [Animal], land: &Land, random: &mut Random) {
    if !away.iter().chain(&*real).any(|a| a.drives_out.is_some()) {
        return;
    }
    let lairs = &land.lairs()[..];
    let mut all = everyone(away, real);
    for i in 0..all.len() {
        let Some(nest) = all[i].drives_out else { continue };
        let at = nest.middle().xz();
        let owner = (0..all.len()).find(|&other| other != i && all[other].owns(&nest));
        let has_one = all[i].lair.is_some_and(|l| which(lairs, &l).is_some());
        if let Some(owner) = owner {
            // One that's too young to fight can't keep it.
            let gives_up = all[owner].gives_way > 0.0 && all[owner].gives_up_nest;
            let holds = !gives_up && !all[owner].is_young();
            if holds || all[i].pos.xz().distance(at) > CLOSE {
                continue;
            }
            // It goes where the other one lets it be.
            let winner = all[i].lair.filter(|_| has_one).unwrap_or(nest).middle().xz();
            let is_far = |l: &Lair| l.middle().xz().distance(winner) > TOO_CLOSE;
            let to = closest_free(&all, lairs, at, is_far);
            let to = to.unwrap_or_else(|| place_to_stay(land, lairs, at, random));
            settle(&mut all, owner, to);
        }
        all[i].drives_out = None;
        if !has_one {
            settle(&mut all, i, nest);
        }
    }
}

/// Mothers that moved take their eggs along. Returns the cells where those were.
pub(super) fn take_eggs_along<'a>(nests: &mut [Nest], dragons: impl Iterator<Item = &'a Animal>) -> Vec<IVec3> {
    let mut theirs: Vec<_> = nests.iter_mut().filter(|n| n.kind == Kind::IceDragon && n.mother > 0).collect();
    if theirs.is_empty() {
        return Vec::new();
    }
    let mut left = Vec::new();
    for dragon in dragons.filter(|a| a.is_living_dragon()) {
        let Some(at) = dragon.lair.map(|l| l.middle().xz()) else { continue };
        for nest in theirs.iter_mut().filter(|n| n.mother == dragon.life.id && n.pos.distance(at) >= BESIDE) {
            left.extend(nest.place.take());
            (nest.pos, nest.built, nest.shown) = (at, false, false);
        }
    }
    left
}

/// Somewhere in the far north to stay, not too close to where others live.
pub(super) fn place_to_stay(land: &Land, lairs: &[Lair], from: Flat, random: &mut Random) -> Lair {
    let mut place = || from + Vec2::from_angle(random.between(0.0, TAU)) * random.between(STAYS.0, STAYS.1);
    let is_free = |at: &Flat| {
        let is_north = latitude(at.z.raw()) < -NORTH;
        is_north && lairs.iter().all(|l| l.middle().xz().distance(*at) > SHUNS)
    };
    let first = place();
    let at = std::iter::repeat_with(place).take(40).find(is_free).unwrap_or(first).floor().as_ivec2();
    Lair { at: IVec3::new(at.x, land.rough_ground(at.x, at.y) + 1, at.y), age: 0.0 }
}

/// In some days, the young leave, those without a nest take one that's free, and some set off to drive others out.
pub(super) fn contend(
    away: &mut [Animal],
    real: &mut [Animal],
    (land, lairs): (&Land, &[Lair]),
    random: &mut Random,
    days: f32,
) {
    let mut all = everyone(away, real);
    let mothers: Vec<u32> = all.iter().map(|a| a.life.id).filter(|id| *id > 0).collect();
    for i in 0..all.len() {
        let has_mother = mothers.contains(&all[i].life.mother);
        if all[i].life.mother == 0 || has_mother && all[i].life.years() < DRIVEN_OUT {
            continue;
        }
        // If its mother died, the nest is its own now, unless someone else took it.
        let leaves = |lair: &Lair| has_mother || all.iter().any(|a| a.owns(lair));
        if let Some(lair) = all[i].lair.filter(leaves) {
            all[i].lair = Some(place_to_stay(land, lairs, lair.middle().xz(), random));
        }
        all[i].life.mother = 0;
    }
    let mut each: Vec<usize> = (0..all.len()).filter(|&i| all[i].life.mother == 0 && !all[i].is_young()).collect();
    // The biggest choose first.
    each.sort_by_rank(|a| std::cmp::Reverse(all[*a].life.age));
    for i in each {
        let home = all[i].lair.and_then(|l| which(lairs, &l)).map(|which| lairs[which]);
        // It may have moved a bit, once the real ground there was known.
        if let Some(home) = home.filter(|home| all[i].lair != Some(*home)) {
            settle(&mut all, i, home);
        }
        let from = all[i].lair.map_or(all[i].pos.xz(), |l| l.middle().xz());
        if home.is_none()
            && let Some(free) = closest_free(&all, lairs, from, |_| true)
        {
            settle(&mut all, i, free);
            continue;
        }
        let one = &all[i];
        let is_free = one.drives_out.is_none() && one.gives_way <= 0.0 && one.foe.is_none() && one.carcass.is_none();
        if !is_free || one.kill.is_some() || share_of_health(one) < FIT || random.next() >= SETS_OFF * days {
            continue;
        }
        let others = all.iter().enumerate().filter(|(j, a)| *j != i && a.life.mother == 0).filter_map(|(_, a)| {
            let nest = a.lair.filter(|l| which(lairs, l).is_some())?;
            let far = nest.middle().xz().distance(from);
            let is_too_close = home.is_none() || far < TOO_CLOSE;
            (is_too_close && strength(one) >= DARES * strength(a)).then_some((far, nest))
        });
        all[i].drives_out = others.min_by(|a, b| a.0.total_cmp(&b.0)).map(|other| other.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    fn lair(x: i32) -> Lair {
        Lair { at: IVec3::new(x, 70, -8000), age: 100.0 }
    }

    /// One that's so many years old, and lies at home.
    fn dragon(years: f32, lair: Lair) -> Animal {
        let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
        dragon.life = Life::aged(years);
        (dragon.health, dragon.lair) = (dragon.life.health(dragon.kind), Some(lair));
        dragon
    }

    #[test]
    fn they_fight_most_for_a_nest_and_hardly_if_one_is_far_weaker() {
        let [nest, chance, weaker] =
            [([3.0, 3.0], true), ([3.0, 3.0], false), ([1.0, 3.0], true)].map(|(s, n)| how_likely(s, n));
        assert!(nest > chance && chance > weaker && weaker > 0.0);
    }

    #[test]
    fn of_two_that_come_close_the_weaker_gives_way_or_they_fight() {
        let mut random = Random(3);
        let (mut avoided, mut fought) = (0, 0);
        for _ in 0..200 {
            let mut all = [dragon(100.0, lair(0)), dragon(90.0, lair(1300))];
            all[1].pos = all[0].pos + glam::Vec3::X * (CLOSE - 10.0);
            all[1].hunts_at = Some(Flat::new(0.0, 0.0));
            let fights = meet_away(&mut all, &mut random);
            if fights == 0 {
                avoided += 1;
                assert!(all[1].gives_way > 0.0 && all[1].hunts_at.is_none() && all[0].gives_way <= 0.0);
            } else {
                fought += 1;
                let lost: Vec<_> = all.iter().filter(|d| d.gives_way > 0.0).collect();
                assert!(lost.len() == 1 && share_of_health(lost[0]) < WEAK);
            }
            assert_eq!(meet_away(&mut all, &mut random), 0, "one keeps out of the way now");
        }
        assert!(avoided > 50 && fought > 50, "{avoided} {fought}");
        let mut apart = [dragon(100.0, lair(0)), dragon(90.0, lair(1300))];
        meet_away(&mut apart, &mut random);
        assert!(apart.iter().all(|d| d.gives_way <= 0.0));
    }

    #[test]
    fn a_big_one_that_is_hurt_gives_way_to_a_small_healthy_one() {
        let mut all = [dragon(200.0, lair(0)), dragon(20.0, lair(0))];
        all[0].health *= 0.9 * FIT;
        assert!(strength(&all[0]) > strength(&all[1]));
        assert_eq!(meet_away(&mut all, &mut Random(1)), 0);
        assert!(all[0].gives_way > 0.0 && all[1].gives_way <= 0.0);
    }

    #[test]
    fn a_mother_and_her_young_do_not_mind_each_other() {
        let mut all = [dragon(100.0, lair(0)), dragon(4.0, lair(0)), dragon(3.0, lair(0))];
        all[0].life.id = 7;
        all[1..].iter_mut().for_each(|young| young.life.mother = 7);
        assert_eq!(meet_away(&mut all, &mut Random(1)), 0);
        assert!(all.iter().all(|d| d.gives_way <= 0.0));
    }

    #[test]
    fn who_gives_way_at_its_nest_moves_farther_off_with_its_young() {
        let land = made::land(1);
        land.have_lairs(vec![lair(0), lair(1300), lair(-1300), lair(4000)]);
        let mut all = [dragon(200.0, lair(0)), dragon(100.0, lair(1300)), dragon(2.0, lair(1303))];
        (all[1].life.id, all[2].life.mother) = (7, 7);
        all[0].drives_out = Some(lair(1300));
        all[1].give_way(Some(lair(1300)));
        let go = |all: &mut [Animal]| drive_out(all, &mut [], &land, &mut Random(1));
        go(&mut all);
        assert!(all[1].lair == Some(lair(1300)) && all[0].drives_out.is_some(), "it isn't there yet");
        all[0].pos = lair(1300).middle();
        go(&mut all);
        assert_eq!(all.each_ref().map(|d| d.lair.unwrap()), [lair(0), lair(4000), lair(4000)]);
        assert_eq!(all[0].drives_out, None);
    }

    #[test]
    fn one_without_a_nest_takes_the_one_it_drives_another_out_of() {
        let land = made::land(1);
        land.have_lairs(vec![lair(0)]);
        let mut all = [dragon(200.0, lair(5000)), dragon(100.0, lair(0))];
        (all[0].drives_out, all[0].pos) = (Some(lair(0)), lair(0).middle());
        all[1].give_way(Some(lair(0)));
        drive_out(&mut all, &mut [], &land, &mut Random(1));
        assert_eq!(all[0].lair, Some(lair(0)));
        assert!(!is_lair(&land, &all[1].lair.unwrap()));
    }

    #[test]
    fn no_two_own_the_same_nest_even_if_its_owner_dies() {
        let land = made::land(1);
        land.have_lairs(vec![lair(0)]);
        // One without a nest comes, whose owner just died, and left her young there.
        let mut all = [dragon(200.0, lair(5000)), dragon(2.0, lair(3)), dragon(1.0, lair(3))];
        (all[0].drives_out, all[0].pos) = (Some(lair(0)), lair(0).middle());
        all[1..].iter_mut().for_each(|young| young.life.mother = 7);
        drive_out(&mut all, &mut [], &land, &mut Random(1));
        let owners = |all: &[Animal]| all.iter().filter(|d| d.owns(&lair(0))).count();
        contend(&mut all, &mut [], (&land, &[lair(0)]), &mut Random(1), 0.0);
        assert!(all[0].owns(&lair(0)) && owners(&all) == 1);
        // If nobody came, only one of the young has it.
        let mut young = [dragon(2.0, lair(3)), dragon(1.0, lair(3))];
        young.iter_mut().for_each(|young| young.life.mother = 7);
        contend(&mut young, &mut [], (&land, &[lair(0)]), &mut Random(1), 0.0);
        assert_eq!(owners(&young), 1);
    }

    #[test]
    fn nests_are_on_the_map_where_land_is_explored_and_a_dragon_lives() {
        let mut sim = made::sim(1, 1);
        // The last one is on land that nobody saw.
        let here = |x: i32| Lair { at: IVec3::new(x, 60, 8), age: 0.0 };
        let lairs = [here(8), here(-8), here(9000)];
        sim.world.land.have_lairs(lairs.to_vec());
        assert!(sim.dragon_nests_on_map().is_empty(), "nobody lives there");
        sim.animals.ecology.dragons = vec![dragon(100.0, lairs[0]), dragon(100.0, lairs[2])];
        assert_eq!(sim.dragon_nests_on_map(), [lairs[0].at.xz()]);
        // Also a real one, until it dies.
        sim.entities.animals.push(dragon(100.0, lairs[1]));
        assert_eq!(sim.dragon_nests_on_map(), [lairs[0].at.xz(), lairs[1].at.xz()]);
        sim.entities.animals.last_mut().unwrap().health = 0.0;
        assert_eq!(sim.dragon_nests_on_map(), [lairs[0].at.xz()]);
    }

    #[test]
    fn a_real_one_and_one_out_of_sight_meet_at_a_nest() {
        for who_is_real in 0..2 {
            let mut both = [dragon(100.0, lair(0)), dragon(100.0, lair(2000))];
            (both[1].drives_out, both[1].pos) = (Some(lair(0)), lair(0).middle() + glam::Vec3::X * 10.0);
            let (first, second) = both.split_at_mut(1);
            let (real, away) = if who_is_real == 0 { (first, second) } else { (second, first) };
            meet_across(away, real, &mut Random(1));
            assert_ne!(real[0].gives_way > 0.0, away[0].gives_way > 0.0);
        }
        // Not from farther off, where a player could see one of them.
        let (mut real, mut away) = ([dragon(100.0, lair(0))], [dragon(100.0, lair(100))]);
        meet_across(&mut away, &mut real, &mut Random(1));
        assert!(real[0].gives_way <= 0.0 && away[0].gives_way <= 0.0);
    }

    #[test]
    fn who_gives_way_to_someone_else_keeps_its_nest() {
        let land = made::land(1);
        land.have_lairs(vec![lair(0), lair(2000), lair(5000)]);
        // One waits at its nest, but the owner is far off, and gives way to a third.
        let mut all = [dragon(100.0, lair(0)), dragon(100.0, lair(2000))];
        (all[1].drives_out, all[1].pos) = (Some(lair(0)), lair(0).middle());
        all[0].give_way(None);
        drive_out(&mut all, &mut [], &land, &mut Random(1));
        assert!(all[0].owns(&lair(0)) && all[1].drives_out.is_some());
        all[0].give_way(all[1].drives_out);
        drive_out(&mut all, &mut [], &land, &mut Random(1));
        assert!(all[0].owns(&lair(5000)));
    }

    #[test]
    fn an_orphan_too_young_to_fight_loses_its_nest() {
        let land = made::land(1);
        land.have_lairs(vec![lair(0), lair(2000), lair(5000)]);
        let mut all = [dragon(0.5, lair(0)), dragon(100.0, lair(2000))];
        (all[1].drives_out, all[1].pos) = (Some(lair(0)), lair(0).middle());
        drive_out(&mut all, &mut [], &land, &mut Random(1));
        assert!(all[0].owns(&lair(5000)) && all[1].owns(&lair(2000)) && all[1].drives_out.is_none());
    }

    #[test]
    fn a_mother_that_moves_takes_her_egg_along() {
        let mut mother = dragon(100.0, lair(0));
        mother.life.id = 7;
        let place = lair(4).at;
        let mut nests = [Nest::at(Kind::IceDragon, 7, place)];
        nests[0].eggs.push(Default::default());
        let mut moves =
            |mother: &Animal| (take_eggs_along(&mut nests, [mother].into_iter()), nests[0].place, nests[0].pos);
        assert!(moves(&mother).0.is_empty(), "she's still there");
        mother.lair = Some(lair(4000));
        let (left, now, pos) = moves(&mother);
        assert!(left == [place] && now.is_none() && pos == lair(4000).middle().xz());
        assert_eq!(nests[0].eggs.len(), 1);
    }

    #[test]
    fn they_set_off_to_those_who_live_too_close() {
        let land = made::land(1);
        let sets_off = |x: i32| {
            let mut all = [dragon(100.0, lair(0)), dragon(100.0, lair(x))];
            contend(&mut all, &mut [], (&land, &[lair(0), lair(x)]), &mut Random(1), 100.0);
            all[0].drives_out
        };
        assert_eq!(sets_off(1300), Some(lair(1300)));
        assert_eq!(sets_off(TOO_CLOSE as i32 + 10), None);
    }

    #[test]
    fn the_young_are_driven_out_and_take_nests_that_are_free() {
        let land = made::land(1);
        let mut mother = dragon(100.0, lair(0));
        mother.life.id = 7;
        let mut young = dragon(DRIVEN_OUT + 0.1, lair(3));
        young.life.mother = 7;
        let leaves = |lairs: &[Lair]| {
            let mut all = [mother.clone(), young.clone()];
            contend(&mut all, &mut [], (&land, lairs), &mut Random(1), 0.0);
            assert_eq!((all[0].lair, all[1].life.mother), (Some(lair(0)), 0));
            all[1].lair.unwrap()
        };
        assert_eq!(leaves(&[lair(0), lair(1300)]), lair(1300));
        let stays = leaves(&[lair(0)]);
        let far = stays.middle().xz().distance(lair(0).middle().xz());
        assert!(far > SHUNS && latitude(stays.at.z as f32) < -NORTH, "{far}");
        let mut small = young.clone();
        small.life.age = 1.0;
        let mut all = [mother.clone(), small];
        contend(&mut all, &mut [], (&land, &[lair(0), lair(1300)]), &mut Random(1), 0.0);
        assert_eq!(all[1].life.mother, 7, "it's too young");
    }
}
