//! Ice dragons that no player could see. There are so few of them that each is still itself, and not part of a number like
//! others: it flies out to hunt what lives in `Regions`, carries it home, has young, and fights over lairs.
//!
//! It goes wherever it finds something to eat the soonest, counting the way there and back. So it hunts close to home, and
//! farther and farther only once there's too little left there. It never goes where it'd get too warm for it.

use super::{FLIES, HUNTS, WARMEST, fits_in, melts, size};
use crate::animals::{Animal, Kind, Random};
use crate::climate::{Weather, YEAR, latitude, latitude_warmth};
use crate::ecology::{feast, newcomer, would_hunt};
use crate::lairs::{Lair, NORTH};
use crate::regions::Regions;
use crate::young::Life;
use crate::{DAY, Flat, Land};
use glam::{IVec3, Vec2};
use std::f32::consts::TAU;

/// How much of what it flies over it sees, 0 to 1: most hides under trees.
const FINDS: f32 = 0.1;
/// How many blocks of land there are for each large animal that's real, as far as it knows: it doesn't know where they are.
const LONE: f32 = 320.0 * 320.0;
/// How close to where it hunts it starts to look around, in blocks, and how far from there it finds something.
const THERE: f32 = 30.0;
pub(super) const LOOKS: f32 = 300.0;
/// How much colder than what hurts it a place has to be usually, in degrees, for it to go there: days differ.
const SPARE: f32 = 3.0;
/// At how many places on the way there, and as many on the way back, it's told whether it's cold enough.
const STOPS: u32 = 6;
/// Seconds until it thinks again about where to hunt, if there's nowhere to.
const WAITS: f32 = 30.0;
/// Seconds that it lives in at a time.
const STEP: f64 = 5.0;

/// How old the young are when their mother drives them out, in years.
const DRIVEN_OUT: f32 = 5.0;
/// How far from where they were they stay then, in blocks, and how far from all lairs, if there's such a place.
const STAYS: (f32, f32) = (700.0, 2500.0);
const SHUNS: f32 = 450.0;
/// How likely one without a lair gets in the way of one that has one in a day.
const MEETS: f32 = 0.15;
/// How big it has to be, next to the other, to fight for it, and how likely it does then, and otherwise.
const DARES: f32 = 0.85;
const FIGHTS: (f32, f32) = (0.5, 0.15);
/// How much of all of its health a fight takes from who loses it and from who wins, at least and at most.
const LOSES: (f32, f32) = (0.4, 1.3);
const WINS: (f32, f32) = (0.0, 0.4);

/// Somewhere to hunt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Ground {
    pub at: Flat,
    /// How many large animals there are in a square block.
    pub dense: f32,
}

/// How long it takes to find one of so many in a square block, in seconds.
fn search_time(dense: f32) -> f32 {
    1.0 / (dense * 2.0 * HUNTS * FLIES * FINDS)
}

/// Whether there's enough to look for one there: it takes no more than a day to find.
fn is_worth_it(dense: f32) -> bool {
    search_time(dense) <= DAY as f32
}

/// How long it takes to get something from there.
fn trip(from: Flat, ground: &Ground) -> f32 {
    2.0 * from.distance(ground.at) / FLIES + search_time(ground.dense)
}

/// Where to hunt: what takes the least time, if it's cold enough and there's enough.
fn choose(from: Flat, grounds: &[Ground], is_cold: impl Fn(&Ground) -> bool) -> Option<Flat> {
    let nearer = |best: Option<(f32, Flat)>, ground: &Ground| {
        let trip = trip(from, ground);
        // Whether it's cold enough takes longer to tell, and there are many.
        if best.is_none_or(|(least, _)| trip < least) && is_cold(ground) { Some((trip, ground.at)) } else { best }
    };
    grounds.iter().filter(|g| is_worth_it(g.dense)).fold(None, nearer).map(|best| best.1)
}

/// Whether it's usually cold enough on the way to a place, while it hunts there, and on the way back, if it leaves now.
/// `usual` tells how warm it is so many seconds later at a z.
fn is_cold(from: Flat, ground: &Ground, usual: impl Fn(f32, f32) -> f32) -> bool {
    let (to, whole) = (ground.at - from, trip(from, ground));
    let flies = from.distance(ground.at) / FLIES;
    (0..=STOPS).all(|i| {
        let share = i as f32 / STOPS as f32;
        let z = (from + to * share).z.raw();
        [share * flies, whole - share * flies].into_iter().all(|after| usual(after, z) < WARMEST - SPARE)
    })
}

/// The weather of the next day, by the hour.
pub(super) struct Forecast(Vec<Weather>);

impl Forecast {
    /// From what it's like now, at this time.
    pub fn new(now: &Weather, time: f64) -> Self {
        Self((0..24).map(|hour| now.by(time + f64::from(hour) * DAY / 24.0)).collect())
    }

    /// How warm it usually is so many seconds later, by z.
    fn usual(&self, after: f32, z: f32) -> f32 {
        let hour = (after / DAY as f32 * 24.0).round() as usize % 24;
        self.0[hour].typical_of(latitude_warmth(z)).temperature
    }

    fn outdoors(&self, at: Flat) -> f32 {
        self.0[0].outdoors(at.with_y(0.0))
    }
}

/// All that they live in.
pub(super) struct Wilds<'a> {
    pub regions: Option<&'a mut Regions>,
    /// Animals that are real.
    pub real: &'a mut Vec<Animal>,
    pub players: &'a [Flat],
    pub forecast: &'a Forecast,
    pub time: f64,
    pub random: &'a mut Random,
    /// Whether one may still think about where to hunt. It's slow, so they don't all do so at once.
    pub may_choose: bool,
}

fn is_game(animal: &Animal) -> bool {
    !animal.is_dead() && Kind::IceDragon.preys_on(animal.kind, &animal.life).is_some()
}

impl Wilds<'_> {
    pub fn choose(&self, from: Flat) -> Option<Flat> {
        let mut grounds = self.regions.as_ref().map_or(Vec::new(), |r| r.grounds());
        let real = self.real.iter().filter(|a| is_game(a)).map(|a| a.pos.xz());
        grounds.extend(real.chain(self.players.iter().copied()).map(|at| Ground { at, dense: 1.0 / LONE }));
        choose(from, &grounds, |g| is_cold(from, g, |after, z| self.forecast.usual(after, z)))
    }

    /// Look for something to eat at a place for some seconds. None is if there's too little.
    fn hunt(&mut self, at: Flat, seconds: f32) -> Option<Option<Animal>> {
        let near = self.real.iter().position(|a| is_game(a) && a.pos.xz().distance(at) < LOOKS);
        let dense = self.regions.as_ref().map_or(0.0, |r| r.game_at(at));
        let dense = dense + if near.is_some() { 1.0 / LONE } else { 0.0 };
        if !is_worth_it(dense) {
            return None;
        }
        if self.random.next() >= seconds / search_time(dense) {
            return Some(None);
        }
        let mut caught = match near {
            Some(i) => self.real.remove(i),
            None => {
                let kind = self.regions.as_mut()?.lose_game(at)?;
                newcomer(kind, at, self.time, self.random)
            }
        };
        (caught.health, caught.asleep, caught.hibernating) = (0.0, false, false);
        Some(Some(caught))
    }
}

/// What a dragon does for some time. Returns how many kcal what it brought home is worth, if it did.
pub(super) fn live(dragon: &mut Animal, seconds: f64, wilds: &mut Wilds) -> Option<f32> {
    let home = dragon.lair?.middle().xz();
    let mut left = seconds;
    let mut brought = None;
    while left > 0.0 {
        let step = left.min(STEP) as f32;
        left -= STEP;
        dragon.until_meal -= step;
        let here = dragon.pos.xz();
        let warm = wilds.forecast.outdoors(here);
        if warm > WARMEST && here.distance(home) > THERE {
            // At home, it knows where to lie.
            dragon.health -= dragon.life.health(dragon.kind) * melts(warm, dragon.life.size(dragon.kind), step);
            dragon.hunts_at = None;
        }
        if dragon.carcass.is_some() || dragon.is_young() || !would_hunt(dragon.kind, dragon.food, wilds.time) {
            dragon.hunts_at = None;
        } else if dragon.hunts_at.is_none() && dragon.until_meal <= 0.0 && std::mem::take(&mut wilds.may_choose) {
            dragon.hunts_at = wilds.choose(here);
            dragon.until_meal = WAITS;
        }
        let to = dragon.hunts_at.unwrap_or(home);
        let way = to - here;
        dragon.pos = (here + way.clamp_length_max(FLIES * step)).with_y(dragon.pos.y);
        dragon.previous_pos = dragon.pos;
        if way.length() > THERE {
            continue;
        }
        if dragon.hunts_at.is_some() {
            match wilds.hunt(to, step) {
                Some(caught) => dragon.carcass = caught.map(Box::new),
                None => (dragon.hunts_at, dragon.until_meal) = (None, 0.0),
            }
        } else if let Some(carcass) = dragon.carcass.take() {
            *brought.get_or_insert(0.0) += carcass.kind.worth(&carcass.life);
        }
    }
    brought
}

/// What comes of it when one is where another lives.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Meeting {
    /// It leaves before there's a fight, as it mostly does.
    Avoids,
    /// Whether it wins, and how much of all of its health it loses, and how much the other.
    Fights { wins: bool, hurts: (f32, f32) },
}

/// Given how big it is, and how big who lives there is. `luck` is 3 numbers from 0 to 1.
fn meet(comes: f32, lives: f32, luck: [f32; 3]) -> Meeting {
    let between = |(least, most): (f32, f32), luck: f32| least + (most - least) * luck;
    if luck[0] >= if comes > DARES * lives { FIGHTS.0 } else { FIGHTS.1 } {
        return Meeting::Avoids;
    }
    let [a, b] = [comes, lives].map(|size| size.powi(3));
    let wins = luck[1] < a / (a + b);
    let (loser, winner) = (between(LOSES, luck[2]), between(WINS, luck[2]));
    Meeting::Fights { wins, hurts: if wins { (winner, loser) } else { (loser, winner) } }
}

/// Which of all lairs one is. One that's nowhere near any is only where one without a lair stays.
fn which(lairs: &[Lair], lair: &Lair) -> Option<usize> {
    // The young lie beside their mother.
    lairs.iter().position(|l| l.middle().xz().distance(lair.middle().xz()) < 16.0)
}

/// Whether it's one of those that dragons live in, and not only a place to stay.
pub(crate) fn is_lair(land: &Land, lair: &Lair) -> bool {
    land.lair_near(lair.middle().xz(), 16.0).is_some()
}

fn suits(lair: &Lair, dragon: &Animal) -> bool {
    lair.mouth.is_none() || fits_in(size(dragon.life.years()))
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
    Lair { at: IVec3::new(at.x, land.ground(at.x, at.y) + 1, at.y), mouth: None, age: 0.0 }
}

/// One lives there from now on, and so do its young.
fn settle(all: &mut [Animal], i: usize, lair: Lair) {
    let id = all[i].life.id;
    all[i].lair = Some(lair);
    all.iter_mut().filter(|a| id > 0 && a.life.mother == id).for_each(|young| young.lair = Some(lair));
}

/// The young leave, those without a lair look for one, and some fight over them, in some days. `real` are those that
/// players could see, who only fight for real, among all other animals.
pub(super) fn contend(
    away: &mut [Animal],
    real: &mut [Animal],
    (land, lairs): (&Land, &[Lair]),
    random: &mut Random,
    days: f32,
) {
    let is_dragon = |a: &&mut Animal| a.kind == Kind::IceDragon && !a.is_dead();
    let mothers: Vec<u32> =
        away.iter().chain(real.iter()).filter(|a| !a.is_dead()).map(|a| a.life.id).filter(|id| *id > 0).collect();
    for young in away.iter_mut().chain(real.iter_mut().filter(is_dragon)) {
        let Some(lair) = young.lair.filter(|_| young.life.mother > 0) else { continue };
        // If its mother died, the lair is its own now.
        let has_mother = mothers.contains(&young.life.mother);
        if has_mother && young.life.years() >= DRIVEN_OUT {
            young.lair = Some(place_to_stay(land, lairs, lair.middle().xz(), random));
        }
        if !has_mother || young.life.years() >= DRIVEN_OUT {
            young.life.mother = 0;
        }
    }
    let mut held = vec![false; lairs.len()];
    let holds = |a: &Animal| a.lair.and_then(|l| which(lairs, &l)).filter(|_| a.life.mother == 0);
    real.iter().filter(|a| a.kind == Kind::IceDragon && !a.is_dead()).filter_map(holds).for_each(|i| held[i] = true);
    // Who of those away lives in each.
    let mut owners: Vec<Option<usize>> = vec![None; lairs.len()];
    away.iter().enumerate().for_each(|(i, a)| {
        if let Some(lair) = holds(a) {
            (held[lair], owners[lair]) = (true, Some(i));
        }
    });
    let mut seek: Vec<usize> = (0..away.len())
        .filter(|&i| {
            let dragon = &away[i];
            dragon.life.mother == 0
                && !dragon.is_young()
                && dragon.lair.is_none_or(|l| which(lairs, &l).is_none() || !suits(&l, dragon))
        })
        .collect();
    // The biggest choose first.
    seek.sort_by(|a, b| away[*b].life.age.total_cmp(&away[*a].life.age));
    for i in seek {
        let from = away[i].lair.map_or(away[i].pos.xz(), |l| l.middle().xz());
        let far = |l: &usize| lairs[*l].middle().xz().distance(from);
        let good = (0..lairs.len()).filter(|&l| suits(&lairs[l], &away[i]));
        let old = holds(&away[i]);
        let mut moves_to = good.clone().filter(|&l| !held[l]).min_by(|a, b| far(a).total_cmp(&far(b)));
        if moves_to.is_none() && random.next() < MEETS * days {
            let others = good.filter(|&l| owners[l].is_some_and(|owner| owner != i));
            let Some(lair) = others.min_by(|a, b| far(a).total_cmp(&far(b))) else { continue };
            let Some(owner) = owners[lair] else { continue };
            let sizes = [i, owner].map(|i| away[i].life.size(Kind::IceDragon));
            let luck = [random.next(), random.next(), random.next()];
            let Meeting::Fights { wins, hurts } = meet(sizes[0], sizes[1], luck) else { continue };
            away[i].health -= hurts.0 * away[i].life.health(Kind::IceDragon);
            away[owner].health -= hurts.1 * away[owner].life.health(Kind::IceDragon);
            if wins {
                let stays = place_to_stay(land, lairs, from, random);
                settle(away, owner, stays);
                moves_to = Some(lair);
            }
        }
        if let Some(lair) = moves_to {
            settle(away, i, lairs[lair]);
            (held[lair], owners[lair]) = (true, Some(i));
            if let Some(old) = old {
                (held[old], owners[old]) = (false, None);
            }
        }
    }
}

/// The dragon that has always lived in a lair.
pub(super) fn dragon_of(lair: &Lair, food: f32, time: f64) -> Animal {
    let at = lair.middle().xz();
    let life = Life { rested: Life::grown(Kind::IceDragon, at).rested, ..Life::aged(lair.age + (time / YEAR) as f32) };
    let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
    (dragon.food, dragon.health, dragon.life) = (food, life.health(Kind::IceDragon), life);
    dragon.lair = Some(*lair);
    dragon
}

/// One brought home something worth this many kcal: its young eat too.
pub(super) fn bring(all: &mut [Animal], i: usize, kcal: f32) {
    let life = all[i].life;
    let mut eat: Vec<_> = all.iter_mut().filter(|a| a.kind.shares(&life, &a.life)).collect();
    eat.sort_by(|a, b| a.food.total_cmp(&b.food));
    feast(Kind::IceDragon, kcal, eat.into_iter().map(|a| &mut a.food));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::WINTER;
    use crate::made;
    use crate::regions::real::number;

    fn dragon(years: f32, food: f32, lair: Lair) -> Animal {
        let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
        dragon.life = Life::aged(years);
        (dragon.food, dragon.health, dragon.lair) = (food, dragon.life.health(dragon.kind), Some(lair));
        dragon
    }

    fn lair(x: i32) -> Lair {
        Lair { at: IVec3::new(x, 70, -8000), mouth: None, age: 100.0 }
    }

    fn at(x: f32, z: f32) -> Flat {
        Flat::new(x, z)
    }

    #[test]
    fn it_hunts_close_by_until_there_is_too_little_left() {
        let ground = |x: f32, dense: f32| Ground { at: at(x, 0.0), dense };
        let chosen = |near: f32| choose(at(0.0, 0.0), &[ground(6000.0, 1e-3), ground(500.0, near)], |_| true);
        assert_eq!(chosen(1e-4), Some(at(500.0, 0.0)));
        assert_eq!(chosen(1e-7), Some(at(6000.0, 0.0)), "it'd take forever to find one there");
        let grounds = [6000.0, 500.0, 7000.0].map(|x| ground(x, 1.0));
        let cold = choose(at(0.0, 0.0), &grounds, |g| g.at.x.raw() > 1000.0);
        assert_eq!(cold, Some(at(6000.0, 0.0)), "the nearest that is cold enough");
        assert_eq!(choose(at(0.0, 0.0), &[ground(500.0, 1.0)], |_| false), None, "it's too warm");
    }

    #[test]
    fn it_looks_for_one_that_is_alone_but_leaves_where_there_is_hardly_any() {
        let part = |of_one: f32| of_one / LONE;
        assert_eq!([1.0, 0.05, 0.0].map(|one| is_worth_it(part(one))), [true, false, false]);
        let ground = Ground { at: at(500.0, 0.0), dense: part(0.05) };
        assert_eq!(choose(at(0.0, 0.0), &[ground], |_| true), None, "or it'd go right back");
    }

    #[test]
    fn it_gets_far_south_in_winter_but_not_in_summer() {
        let gets_to_start = |time: f64| {
            let forecast = Forecast::new(&Weather::new(1, time), time);
            let ground = Ground { at: at(0.0, 0.0), dense: 1e-3 };
            is_cold(at(0.0, -6000.0), &ground, |after, z| forecast.usual(after, z))
        };
        assert!(gets_to_start(WINTER + 4.0 * DAY));
        assert!(!gets_to_start(2.0 * DAY + DAY / 2.0));
    }

    #[test]
    fn it_carries_home_what_it_catches_and_eats_it_there() {
        let mut one = dragon(100.0, 0.5, lair(0));
        let prey = Animal::at(Kind::Deer, one.pos + glam::Vec3::X * 1500.0);
        let forecast = Forecast::new(&Weather::new(1, WINTER + 4.0 * DAY), WINTER + 4.0 * DAY);
        let mut real = vec![prey];
        let mut random = Random(1);
        let mut far = 0.0f32;
        let brought = (0..200).find_map(|_| {
            let mut wilds = Wilds {
                regions: None,
                real: &mut real,
                players: &[],
                forecast: &forecast,
                time: WINTER + 4.0 * DAY,
                random: &mut random,
                may_choose: true,
            };
            let brought = live(&mut one, 10.0, &mut wilds);
            far = far.max(one.pos.distance(lair(0).middle()));
            brought
        });
        assert!(brought.is_some_and(|kcal| kcal > 0.0) && real.is_empty() && far > 1200.0, "{far}");
        assert!(one.pos.distance(lair(0).middle()) < 2.0 * THERE && one.carcass.is_none());
    }

    #[test]
    fn they_mostly_avoid_each_other_and_the_bigger_one_mostly_wins() {
        let mut random = Random(3);
        let mut share = |comes: f32, lives: f32, what: fn(&Meeting) -> bool| {
            let met = (0..2000).map(|_| meet(comes, lives, [random.next(), random.next(), random.next()]));
            met.filter(what).count() as f32 / 2000.0
        };
        assert!(share(1.3, 3.0, |m| *m == Meeting::Avoids) > 0.75);
        assert!(share(3.0, 3.0, |m| *m != Meeting::Avoids) > 0.4);
        let wins = |m: &Meeting| matches!(m, Meeting::Fights { wins: true, .. });
        assert!(share(3.5, 3.0, wins) > 2.0 * share(2.0, 3.0, wins));
    }

    #[test]
    fn the_young_are_driven_out_and_take_lairs_that_are_free() {
        let land = made::land(1);
        let mut mother = dragon(100.0, 1.0, lair(0));
        mother.life.id = 7;
        let mut young = dragon(DRIVEN_OUT + 0.1, 1.0, lair(3));
        young.life.mother = 7;
        let settle = |lairs: &[Lair]| {
            let mut all = [mother.clone(), young.clone()];
            contend(&mut all, &mut [], (&land, lairs), &mut Random(1), 0.0);
            assert_eq!((all[0].lair, all[1].life.mother), (Some(lair(0)), 0));
            all[1].lair.unwrap()
        };
        assert_eq!(settle(&[lair(0), lair(1300)]), lair(1300));
        let stays = settle(&[lair(0)]);
        let far = stays.middle().xz().distance(lair(0).middle().xz());
        assert!(far > SHUNS && latitude(stays.at.z as f32) < -NORTH, "{far}");
        let mut small = young.clone();
        small.life.age = 1.0;
        let mut all = [mother.clone(), small];
        contend(&mut all, &mut [], (&land, &[lair(0), lair(1300)]), &mut Random(1), 1.0);
        assert_eq!(all[1].life.mother, 7, "it's too young");
    }

    #[test]
    fn no_two_have_the_same_lair() {
        let land = made::land(1);
        let lairs = [lair(0), lair(1300)];
        let mut random = Random(1);
        // A big one without a lair, and two that have one, with young.
        let mut all = vec![dragon(300.0, 1.0, lair(5000)), dragon(60.0, 1.0, lair(0)), dragon(50.0, 1.0, lair(1300))];
        let ids = [1, 2, 3];
        all.iter_mut().zip(ids).for_each(|(a, id)| a.life.id = id);
        for mother in [2, 3] {
            let mut young = dragon(2.0, 1.0, all[mother as usize - 1].lair.unwrap());
            young.life.mother = mother;
            all.push(young);
        }
        for _ in 0..200 {
            contend(&mut all, &mut [], (&land, &lairs), &mut random, 1.0);
            all.retain(|a| !a.is_dead());
            for l in &lairs {
                let has = |a: &&Animal| a.life.mother == 0 && a.lair.unwrap().at == l.at;
                assert!(all.iter().filter(has).count() <= 1);
            }
        }
        assert!(all.iter().any(|a| a.life.id == 1 && which(&lairs, &a.lair.unwrap()).is_some()), "it never took one");
    }

    /// What becomes of all dragons, and of what they hunt, in 33 years:
    /// `cargo test --release report_dragons -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_dragons() {
        const TURN: f64 = DAY / 32.0;
        let land = Land::new(1);
        let mut regions = Regions::new(&land);
        let lairs = land.lairs();
        let mut random = Random(5);
        let mut all: Vec<_> = lairs.iter().map(|l| dragon_of(l, 0.8, 0.0)).collect();
        (0..).zip(&mut all).for_each(|(i, d)| d.life.id = i + 1);
        let mut eggs: Vec<(f64, u32)> = Vec::new();
        let (mut time, mut last_id) = (0.0, all.len() as u32);
        let mut south = 0.0f32;
        // How far from its lair each was caught, in blocks.
        let mut trips: Vec<(f32, i32)> = Vec::new();
        let (mut meals, mut born, mut lost) = (0, 0, [0; 3]);
        let turns = (YEAR / TURN) as u32;
        for turn in 0..33 * turns {
            time += TURN;
            if turn % 4 == 0 {
                let passed = regions.next_step(Weather::new(1, time)).work_out();
                regions.pass_step(&passed);
            }
            let days = (TURN / DAY) as f32;
            let forecast = Forecast::new(&Weather::new(1, time), time);
            for i in 0..all.len() {
                let mut wilds = Wilds {
                    regions: Some(&mut regions),
                    real: &mut Vec::new(),
                    players: &[],
                    forecast: &forecast,
                    time,
                    random: &mut random,
                    may_choose: true,
                };
                let (was, had) = (all[i].health, all[i].carcass.is_some());
                let brought = live(&mut all[i], TURN, &mut wilds);
                if !had && all[i].carcass.is_some() {
                    let far = all[i].pos.xz().distance(all[i].lair.unwrap().middle().xz());
                    trips.push((far, crate::climate::day_of_year(time) as i32));
                }
                if was > 0.0 && all[i].health <= 0.0 {
                    lost[0] += 1;
                }
                south = south.max(latitude(all[i].pos.z.raw()));
                if let Some(kcal) = brought {
                    meals += 1;
                    bring(&mut all, i, kcal);
                }
            }
            for d in &mut all {
                let most = d.life.health(d.kind);
                (d.life.age, d.life.rested) = (d.life.age + days, d.life.rested + days);
                d.food -= days / d.kind.species().endures;
                if d.food > 0.75 {
                    d.health = (d.health + 0.5 * days * most).min(most);
                }
                if d.food <= 0.0 || d.life.is_over(d.kind) {
                    (d.health, lost[1]) = (0.0, lost[1] + 1);
                }
            }
            all.retain(|d| !d.is_dead());
            let young = &Kind::IceDragon.species().young;
            for i in 0..all.len() {
                let id = all[i].life.id;
                let busy = eggs.iter().any(|e| e.1 == id) || all.iter().any(|d| d.life.mother == id);
                let may = all[i].may_have_young() && which(&lairs, &all[i].lair.unwrap()).is_some();
                if may && !busy {
                    all[i].had_young();
                    eggs.push((time + young.hatches, id));
                }
            }
            for (_, mother) in eggs.extract_if(.., |e| e.0 <= time) {
                if let Some(lair) = all.iter().find(|d| d.life.id == mother).and_then(|d| d.lair) {
                    last_id += 1;
                    let mut new = dragon(0.0, 0.6, lair);
                    (new.life.mother, new.life.id) = (mother, last_id);
                    all.push(new);
                    born += 1;
                }
            }
            contend(&mut all, &mut [], (&land, &lairs), &mut random, days);
            lost[2] += all.extract_if(.., |d| d.is_dead()).count();
            if turn % (4 * turns) == 0 {
                let homes = all.iter().filter(|d| which(&lairs, &d.lair.unwrap()).is_some() && d.life.mother == 0);
                let counts: Vec<_> =
                    [Kind::Deer, Kind::Wolf, Kind::Bear].map(|k| regions.count(number(k).unwrap()) as u32).to_vec();
                println!(
                    "year {:3}: {} dragons, {} of {} lairs, {born} born, {lost:?} melted, starved or old, in fights, {meals} \
                     meals, south to {south:.2}, deer, wolves, bears {counts:?}",
                    turn / turns,
                    all.len(),
                    homes.count(),
                    lairs.len()
                );
                trips.sort_by(|a, b| a.0.total_cmp(&b.0));
                let at = |share: f32| trips.get((trips.len() as f32 * share) as usize).map_or(0, |t| t.0 as i32);
                let far: Vec<_> = (0..24)
                    .map(|day| {
                        let that = trips.iter().filter(|t| t.1 == day);
                        that.clone().filter(|t| t.0 > 3000.0).count() * 100 / that.count().max(1)
                    })
                    .collect();
                println!("  from {} to {} and {} blocks off; % over 3000 by day: {far:?}", at(0.5), at(0.9), at(0.99));
                trips.clear();
                (meals, born, lost, south) = (0, 0, [0; 3], -1.0f32);
            }
        }
    }
}
