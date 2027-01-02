//! Ice dragons that no player could see. There are so few of them that each is still itself, and not part of a number like
//! others: it flies out to hunt what lives in `Regions`, carries it home, has young, and meets others: see `territory`.
//!
//! It goes wherever it finds something to eat the soonest, counting the way there and back. So it hunts close to home, and
//! farther and farther only once there's too little left there. It never goes where it'd get too warm for it.

use super::territory::which;
use super::{FLIES, HUNTS, WARMEST, melts, territory};
use crate::List;
use crate::animals::{Animal, Kind};
use crate::climate::{Weather, YEAR};
use crate::death::Death;
use crate::eating::{Mouthful, eat_prey};
use crate::ecology::{self, Ecology, HUNTS_FROM, feast};
use crate::lairs::Lair;
use crate::latitude::{latitude, latitude_warmth};
use crate::newcomers::{Body, newcomer};
use crate::noise::Random;
use crate::ranks::Sorts;
use crate::regions::Regions;
use crate::young::Life;
use crate::{DAY, Flat, Land, Origin, TICK};
use std::sync::Arc;

/// How much of what it flies over it sees, 0 to 1: most hides under trees.
const FINDS: f32 = 0.2;
/// How many blocks of land there are for each large animal that's real, as far as it knows: it doesn't know where they are.
const LONE: f32 = 450.0 * 450.0;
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

/// Whether it's cold enough for it to go where it's usually this warm.
fn suits(usual: f32) -> bool {
    usual < WARMEST - SPARE
}

/// Whether it's usually cold enough on the way to a place, while it hunts there, and on the way back, if it leaves now.
/// `usual` tells how warm it is so many seconds later at a z.
fn is_cold(from: Flat, ground: &Ground, usual: impl Fn(f32, f32) -> f32) -> bool {
    let (to, whole) = (ground.at - from, trip(from, ground));
    let flies = from.distance(ground.at) / FLIES;
    (0..=STOPS).all(|i| {
        let share = i as f32 / STOPS as f32;
        let z = (from + to * share).z.raw();
        [share * flies, whole - share * flies].into_iter().all(|after| suits(usual(after, z)))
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

    /// Whether it's cold enough here for it to leave now. If not, it can't go anywhere: see `is_cold`.
    fn lets_leave(&self, from: Flat) -> bool {
        suits(self.usual(0.0, from.z.raw()))
    }

    fn outdoors(&self, at: Flat, height: f32) -> f32 {
        self.0[0].outdoors(at.with_y(height))
    }
}

/// All that they live in.
pub(super) struct Wilds<'a> {
    pub regions: Option<&'a mut Regions>,
    /// Animals that are real.
    pub real: &'a mut List<Animal>,
    pub players: &'a [Flat],
    pub forecast: &'a Forecast,
    pub time: f64,
    pub random: &'a mut Random,
    /// Whether one may still think about where to hunt. It's slow, so they don't all do so at once.
    pub may_choose: bool,
    /// Those that were real, and that they caught.
    pub caught: Vec<Animal>,
}

fn is_game(animal: &Animal) -> bool {
    !animal.is_dead() && animal.kind.is_hunted_by(Kind::IceDragon)
}

impl Wilds<'_> {
    pub fn choose(&self, dragon: &Animal) -> Option<Flat> {
        let from = dragon.pos.xz();
        // Going over all there is takes long.
        if !self.forecast.lets_leave(from) {
            return None;
        }
        let mut grounds = self.regions.as_ref().map_or(Vec::new(), |r| r.grounds());
        let real = self.real.iter().filter(|a| is_game(a)).map(|a| a.pos.xz());
        // It leaves players alone while it only eats its fill.
        let players = self.players.iter().copied().filter(|_| dragon.food < HUNTS_FROM);
        grounds.extend(real.chain(players).map(|at| Ground { at, dense: 1.0 / LONE }));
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
            Some(i) => {
                let mut caught = self.real.remove(i);
                (caught.health, caught.died_of) = (0.0, Some((Death::Animal(Kind::IceDragon), None)));
                self.caught.push(caught.clone());
                caught
            }
            None => {
                let kind = self.regions.as_mut()?.lose_game(at)?;
                newcomer(kind, &Body::usual(kind, self.random), at)
            }
        };
        (caught.health, caught.asleep, caught.hibernating) = (0.0, false, false);
        // It's not one that just died if players get to see it.
        caught.dead_for = TICK;
        Some(Some(caught))
    }
}

/// How high up one is: at a nest, its own or one that it's after, that's on its peak. Elsewhere it may be over lowlands.
fn height(dragon: &Animal) -> f32 {
    let nests = [dragon.lair, dragon.drives_out].into_iter().flatten().map(|l| l.middle());
    let here = nests.filter(|nest| nest.xz().distance(dragon.pos.xz()) <= THERE);
    here.map(|nest| nest.y).fold(0.0, f32::max)
}

/// What a dragon does for some time. Returns what there is to eat of what it brought home, if it did.
fn live(dragon: &mut Animal, seconds: f64, wilds: &mut Wilds) -> Option<Mouthful> {
    let home = dragon.lair?.middle().xz();
    let mut left = seconds;
    let mut brought: Option<Mouthful> = None;
    while left > 0.0 {
        let step = left.min(STEP) as f32;
        left -= STEP;
        dragon.until_meal -= step;
        dragon.gives_way -= step;
        let here = dragon.pos.xz();
        let warm = wilds.forecast.outdoors(here, height(dragon));
        if warm > WARMEST {
            dragon.health -= dragon.life.health(dragon.kind) * melts(warm, dragon.life.size(dragon.kind), step);
            (dragon.hunts_at, dragon.drives_out) = (None, None);
        }
        let is_hungry = dragon.would_hunt(wilds.time);
        if is_hungry {
            dragon.drives_out = None;
        }
        if dragon.gives_way > 0.0 || dragon.carcass.is_some() || dragon.is_young() || !is_hungry {
            dragon.hunts_at = None;
        } else if dragon.hunts_at.is_none() && dragon.until_meal <= 0.0 && std::mem::take(&mut wilds.may_choose) {
            dragon.hunts_at = wilds.choose(dragon);
            dragon.until_meal = WAITS;
        }
        let to = dragon.hunts_at.or(dragon.drives_out.map(|l| l.middle().xz())).unwrap_or(home);
        let way = to - here;
        dragon.pos = (here + way.clamp_length_max(FLIES * step)).with_y(dragon.pos.y);
        dragon.hold_still();
        if way.length() > THERE {
            continue;
        }
        if dragon.hunts_at.is_some() {
            match wilds.hunt(to, step) {
                Some(caught) => dragon.carcass = caught.map(Box::new),
                None => (dragon.hunts_at, dragon.until_meal) = (None, 0.0),
            }
        } else if dragon.drives_out.is_none()
            && let Some(mut carcass) = dragon.carcass.take()
        {
            brought = Some(brought.unwrap_or_default().and(eat_prey(&mut carcass)));
        }
    }
    brought
}

/// What became of some of them: how many melted, how many fights there were, and how many died in those.
#[derive(Default)]
pub(super) struct Became {
    melted: usize,
    fights: usize,
    killed: usize,
}

/// What all of them do for some time, and with each other: see `territory`.
pub(super) fn live_all(away: &mut Vec<Animal>, seconds: f64, wilds: &mut Wilds, land: &Land) -> Became {
    let mut left = seconds;
    let mut became = Became::default();
    while left > 0.0 {
        let step = left.min(STEP);
        left -= STEP;
        for i in 0..away.len() {
            if let Some(eaten) = live(&mut away[i], step, wilds) {
                bring(away, i, eaten);
            }
        }
        became.melted += away.extract_if(.., |d| d.is_dead()).count();
        became.fights += territory::meet_away(away, wilds.random);
        became.killed += away.extract_if(.., |d| d.is_dead()).count();
        territory::drive_out(away, wilds.real, land, wilds.random);
    }
    became
}

/// The dragon that has always lived in a lair.
pub(super) fn dragon_of(lair: &Lair, food: f32, time: f64) -> Animal {
    let rested = Life::rested_at(Kind::IceDragon, lair.middle().xz());
    let life = Life { rested, ..Life::aged(lair.age + (time / YEAR) as f32) };
    let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
    (dragon.food, dragon.health, dragon.life) = (food, life.health(Kind::IceDragon), life);
    dragon.lair = Some(*lair);
    dragon
}

/// All dragons of a new world without players, for reports on what becomes of animals: see `regions::record`.
pub(crate) struct Colony {
    ecology: Ecology,
    land: Arc<Land>,
    became: Became,
    born: usize,
    starved: usize,
}

impl Colony {
    /// The columns of `row`.
    pub const COLUMNS: &str = "dragons,nests,born,starved or old,melted,killed,fights,farthest south";

    pub fn new(origin: Origin) -> Self {
        let land = Arc::new(Land::new(origin));
        let mut ecology = Ecology::on(land.clone());
        ecology.dragons = land.lairs().iter().filter(|l| l.is_first()).map(|l| dragon_of(l, 0.8, 0.0)).collect();
        Self { ecology, land, became: Became::default(), born: 0, starved: 0 }
    }

    pub fn all(&self) -> &[Animal] {
        &self.ecology.dragons
    }

    /// How many there are, and what became of them since the last time.
    pub fn row(&mut self) -> String {
        let lairs = self.land.lairs();
        let own = self.all().iter().filter(|d| d.life.mother == 0).filter_map(|d| d.lair);
        let nests: Vec<_> = own.filter(|l| which(&lairs, l).is_some()).collect();
        let south = nests.iter().map(|l| latitude(l.at.z as f32)).fold(-1.0, f32::max);
        let Became { melted, fights, killed } = std::mem::take(&mut self.became);
        let (born, starved) = (std::mem::take(&mut self.born), std::mem::take(&mut self.starved));
        format!("{},{},{born},{starved},{melted},{killed},{fights},{south:.2}", self.all().len(), nests.len())
    }

    /// Let a day pass for them, among all other animals.
    pub fn pass(&mut self, regions: &mut Regions, seed: u32, day: usize) {
        let steps = (DAY / ecology::STEP) as u32;
        (0..steps).for_each(|step| self.step(regions, seed, day as f64 * DAY + f64::from(step) * ecology::STEP));
    }

    fn step(&mut self, regions: &mut Regions, seed: u32, time: f64) {
        let forecast = Forecast::new(&Weather::new(seed, time), time);
        // One at a time thinks about where to hunt.
        for _ in 0..(ecology::STEP / STEP) as u32 {
            let mut wilds = Wilds {
                regions: Some(&mut *regions),
                real: &mut List::default(),
                players: &[],
                forecast: &forecast,
                time,
                random: &mut self.ecology.random,
                may_choose: true,
                caught: Vec::new(),
            };
            let more = live_all(&mut self.ecology.dragons, STEP, &mut wilds, &self.land);
            self.became.melted += more.melted;
            self.became.fights += more.fights;
            self.became.killed += more.killed;
        }
        let before = self.all().len();
        let born = self.ecology.step_away(time);
        self.born += born;
        self.starved += before + born - self.all().len();
        let Ecology { dragons, nests, random, .. } = &mut self.ecology;
        territory::contend(dragons, &mut [], (&self.land, &self.land.lairs()), random, ecology::DAYS);
        territory::take_eggs_along(nests, dragons.iter());
    }
}

/// This was eaten of what one brought home: its young get some too.
fn bring(all: &mut [Animal], i: usize, eaten: Mouthful) {
    let life = all[i].life;
    let mut eat: Vec<_> = all.iter_mut().filter(|a| a.kind.shares(&life, &a.life)).collect();
    eat.sort_by_rank(|a| a.food);
    feast(Kind::IceDragon, eaten, eat.into_iter());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::WINTER;
    use crate::tally::Why;
    use glam::IVec3;

    fn dragon(years: f32, food: f32, lair: Lair) -> Animal {
        let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
        dragon.life = Life::aged(years);
        (dragon.food, dragon.health, dragon.lair) = (food, dragon.life.health(dragon.kind), Some(lair));
        dragon
    }

    fn lair(x: i32) -> Lair {
        Lair { at: IVec3::new(x, 70, -8000), age: 100.0 }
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
    fn where_it_is_too_warm_to_leave_nowhere_is_cold_enough() {
        let all = [0.0, 0.5, WINTER / DAY + 4.0].map(|day| Forecast::new(&Weather::new(1, day * DAY), day * DAY));
        let zs = || (-9..=0).map(|z| z as f32 * 1000.0);
        let starts = all.iter().flat_map(|forecast| zs().map(move |z| (forecast, at(0.0, z))));
        let (cold, warm): (Vec<_>, Vec<_>) = starts.partition(|(forecast, from)| forecast.lets_leave(*from));
        assert!(!cold.is_empty() && !warm.is_empty());
        for (forecast, from) in warm {
            let usual = |after, z| forecast.usual(after, z);
            assert!(!zs().any(|z| is_cold(from, &Ground { at: at(500.0, z), dense: 1e-3 }, usual)));
        }
    }

    #[test]
    fn it_only_sets_off_to_players_when_it_is_quite_hungry() {
        let time = WINTER + 4.0 * DAY;
        let forecast = Forecast::new(&Weather::new(1, time), time);
        let player = lair(500).middle().xz();
        let wilds = Wilds {
            regions: None,
            real: &mut List::default(),
            players: &[player],
            forecast: &forecast,
            time,
            random: &mut Random(1),
            may_choose: true,
            caught: Vec::new(),
        };
        assert_eq!([0.4, 0.6].map(|food| wilds.choose(&dragon(100.0, food, lair(0)))), [Some(player), None]);
    }

    #[test]
    fn it_carries_home_what_it_catches_and_eats_it_there() {
        let mut one = dragon(100.0, 0.4, lair(0));
        let prey = Animal::at(Kind::Deer, one.pos + glam::Vec3::X * 1500.0);
        let forecast = Forecast::new(&Weather::new(1, WINTER + 4.0 * DAY), WINTER + 4.0 * DAY);
        let mut real = [prey].into();
        let mut random = Random(1);
        let (mut far, mut caught) = (0.0f32, Vec::new());
        let brought = (0..200).find_map(|_| {
            let mut wilds = Wilds {
                regions: None,
                real: &mut real,
                players: &[],
                forecast: &forecast,
                time: WINTER + 4.0 * DAY,
                random: &mut random,
                may_choose: true,
                caught: Vec::new(),
            };
            let brought = live(&mut one, 10.0, &mut wilds);
            caught.append(&mut wilds.caught);
            // It'd be told of twice.
            assert!(one.carcass.as_ref().is_none_or(|c| Why::died(c).is_none()));
            far = far.max(one.pos.distance(lair(0).middle()));
            brought
        });
        assert!(brought.is_some_and(|eaten| eaten.kcal() > 0.0) && real.is_empty() && far > 1200.0, "{far}");
        assert!(one.pos.distance(lair(0).middle()) < 2.0 * THERE && one.carcass.is_none());
        let [deer] = &caught[..] else { panic!("it caught {}", caught.len()) };
        assert_eq!(Why::died(deer), Some(Why::Killed));
        assert_eq!(deer.died_of, Some((Death::Animal(Kind::IceDragon), None)));
    }

    #[test]
    fn it_is_as_cold_for_it_at_a_nest_as_it_is_on_that_peak() {
        let high = |x: i32| Lair { at: IVec3::new(x, 260, -8000), age: 100.0 };
        let mut one = dragon(100.0, 1.0, high(0));
        assert!(height(&one) > 250.0);
        one.pos.x += 1000.0;
        assert_eq!(height(&one), 0.0, "it's over the lowlands");
        one.drives_out = Some(high(1000));
        assert!(height(&one) > 250.0, "nor is it any warmer at a nest that it's after");
        let forecast = Forecast::new(&Weather::new(1, 0.0), 0.0);
        let [low, high] = [0.0, 260.0].map(|y| forecast.outdoors(at(0.0, 0.0), y));
        assert!(high < low - 5.0);
    }
}
