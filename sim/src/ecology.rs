//! Populations of animals: they eat, breed, starve and wander everywhere the player has been near, also while
//! they're away. Far from the player that's simulated simply, in long steps.

use crate::animals::{Kind, Random};
use crate::climate::YEAR;
use crate::generate::{self, WATER_LEVEL};
use crate::snow::{Past, settled};
use crate::{Block, DAY, Weather};
use glam::{Vec2, Vec3};
use std::collections::{BTreeMap, HashMap};

/// Seconds between steps.
const STEP: f64 = DAY / 32.0;
/// How many days that is.
const DAYS: f32 = (STEP / DAY) as f32;
/// Forage is counted in square areas this wide, in blocks.
const AREA: f32 = 64.0;
/// How far around the player land gets animals, in areas.
const KNOWN: i32 = 7;

/// How much forage the richest area has, in what a hare eats in a day.
const RICHEST: f32 = 15.0;
/// How much of that grows in a day when it's warm.
const REGROWS: f32 = 0.2;
/// An animal finds half as much as it could when this much of it is left.
const SCARCE: f32 = 0.15;
/// How many times what it needs an animal eats, at most.
const FEAST: f32 = 3.0;
/// Animals with more food in them than this breed. Being born takes some of it.
const BREEDS: f32 = 0.7;
const BIRTH: f32 = 0.35;
/// Wolves with less food in them than this hunt.
pub(crate) const PECKISH: f32 = 0.85;
/// Those with less than this also go for the player, and smell them from this far away, in blocks.
pub(crate) const HUNGRY: f32 = 0.75;
const SMELLS_PLAYER: f32 = 400.0;
/// How likely a wolf catches each animal around it in a step.
const CATCHES: f32 = 0.0045;
const FEW: f32 = 8.0;
/// How many wolves make a full pack, and how far they follow each other, in blocks.
const PACK: usize = 5;
const FOLLOWS: f32 = 200.0;
/// How many of the animals that get to the edge of the land that's simulated go on.
const LEAVES: f32 = 0.1;
/// How much of its health a fed animal heals in a day.
const HEALS: f32 = 0.5;

/// How land usually is on a day of the year: how many hares, rats, deer and wolves there are in the richest area, how
/// much of its forage is left, and how well fed they are.
const USUAL: [(f32, [f32; 4], f32, f32); 5] = [
    (0.0, [1.1, 1.5, 0.6, 0.1], 0.8, 0.9),
    (3.0, [1.2, 2.0, 0.65, 0.1], 0.8, 0.95),
    (9.0, [0.5, 0.8, 0.55, 0.1], 0.5, 0.5),
    (12.5, [0.25, 0.4, 0.3, 0.1], 0.4, 0.4),
    (16.0, [1.1, 1.5, 0.6, 0.1], 0.8, 0.9),
];

impl Kind {
    /// How many days it lives without eating.
    fn endures(self) -> f32 {
        match self {
            Kind::Hare => 3.0,
            Kind::Rat => 3.0,
            Kind::Deer => 7.0,
            Kind::Wolf => 5.0,
        }
    }

    /// How much forage it needs in a day.
    fn grazes(self) -> f32 {
        match self {
            Kind::Hare => 1.0,
            Kind::Rat => 0.1,
            Kind::Deer => 2.5,
            Kind::Wolf => 0.0,
        }
    }

    /// How many layers of snow keep it from all food on the ground.
    fn digs(self) -> f32 {
        if self == Kind::Deer { 10.0 } else { 7.0 }
    }

    /// Twigs and bark, which snow doesn't bury: how many it can reach in an area each day, of the forage there.
    fn twigs(self) -> f32 {
        match self {
            Kind::Hare => 0.1,
            Kind::Rat => 0.008,
            Kind::Deer => 0.32,
            Kind::Wolf => 0.0,
        }
    }

    /// How many young it has in a day, if it's fed, when animals breed.
    fn births(self) -> f32 {
        match self {
            Kind::Hare => 0.6,
            Kind::Rat => 0.9,
            Kind::Deer => 0.55,
            Kind::Wolf => 0.08,
        }
    }

    /// With more of them than this around, it has no young.
    fn crowd(self) -> usize {
        match self {
            Kind::Hare | Kind::Deer => usize::MAX,
            Kind::Rat => 40,
            Kind::Wolf => PACK,
        }
    }

    /// How far it gets in a step, in blocks.
    fn roams(self) -> f32 {
        match self {
            Kind::Hare => 8.0,
            Kind::Rat => 5.0,
            Kind::Deer => 12.0,
            Kind::Wolf => 40.0,
        }
    }

    /// Whether wolves hunt it. Rats aren't worth it.
    pub(crate) fn is_game(self) -> bool {
        matches!(self, Kind::Hare | Kind::Deer)
    }

    /// How full it makes wolves, all together.
    fn feeds(self) -> f32 {
        match self {
            Kind::Hare => 0.35,
            Kind::Rat => 0.0,
            Kind::Deer => 1.3,
            Kind::Wolf => 0.0,
        }
    }
}

/// Share what wolves caught.
pub(crate) fn feast<'a>(caught: Kind, eaters: impl Iterator<Item = &'a mut f32>) {
    let mut left = caught.feeds();
    for food in eaters {
        let eats = left.min(1.0 - *food);
        *food += eats;
        left -= eats;
    }
}

/// An animal that's too far away to be seen, or a stand-in for one that isn't.
#[derive(Clone, Debug)]
pub struct Roamer {
    pub kind: Kind,
    /// Its x and z.
    pub pos: Vec2,
    /// How well fed it is, 0 to 1. At 0 it starves.
    pub food: f32,
    pub health: f32,
    /// If it's near the player, where it moves and hunts by itself: which of those it is.
    pub(crate) near: Option<usize>,
}

type AreaPos = (i32, i32);

fn area_of(p: Vec2) -> AreaPos {
    ((p.x / AREA).floor() as i32, (p.y / AREA).floor() as i32)
}

fn around((x, z): AreaPos, by: i32) -> impl Iterator<Item = AreaPos> {
    (-by..=by).flat_map(move |dx| (-by..=by).map(move |dz| (x + dx, z + dz)))
}

pub(crate) struct Area {
    /// The middle of it, on the ground.
    middle: Vec3,
    /// How much forage fits.
    most: f32,
    pub forage: f32,
    /// Layers of snow on open ground.
    pub snow: f32,
}

impl Area {
    fn new(seed: u32, (x, z): AreaPos) -> Self {
        let corner = Vec2::new(x as f32, z as f32) * AREA;
        let spots = (0..16).map(|i| corner + (Vec2::new((i % 4) as f32, (i / 4) as f32) + 0.5) * AREA / 4.0);
        let grows = spots.map(|p| match generate::top(seed, p.x as i32, p.y as i32) {
            (y, _) if y < WATER_LEVEL => 0.0,
            (_, Block::Grass) => 1.0,
            (_, Block::Moss | Block::Lichen | Block::BogMoss) => 0.8,
            (_, Block::Needles) => 0.5,
            _ => 0.1,
        });
        let most = RICHEST * grows.sum::<f32>() / 16.0;
        let (x, z) = (corner.x + AREA / 2.0, corner.y + AREA / 2.0);
        let y = generate::ground(seed, x as i32, z as i32).max(WATER_LEVEL);
        let middle = Vec3::new(x, y as f32, z);
        Self { middle, most, forage: 0.0, snow: 0.0 }
    }

    /// How much of its forage an animal finds, 0 to 1.
    fn finds(&self, kind: Kind) -> f32 {
        let reach = (1.0 - self.snow / kind.digs()).max(0.0);
        let left = self.forage / self.most.max(0.1);
        reach * left / (left + SCARCE)
    }
}

/// How land usually is at a time of year.
fn usual(time: f64) -> ([f32; 4], f32, f32) {
    let day = (time.rem_euclid(YEAR) / DAY) as f32;
    let i = USUAL.iter().rposition(|u| u.0 <= day).unwrap_or(0).min(USUAL.len() - 2);
    let (a, b) = (USUAL[i], USUAL[i + 1]);
    let mix = |from: f32, to: f32| from + (to - from) * (day - a.0) / (b.0 - a.0);
    ([0, 1, 2, 3].map(|k| mix(a.1[k], b.1[k])), mix(a.2, b.2), mix(a.3, b.3))
}

/// Whether animals have young: in spring and summer, and wolves only in spring.
fn breeds(kind: Kind, time: f64) -> bool {
    let day = time.rem_euclid(YEAR) / DAY;
    day > 12.8 || (day < 2.5 && kind != Kind::Wolf)
}

pub struct Ecology {
    seed: u32,
    /// When the last step was.
    pub(crate) time: Option<f64>,
    pub(crate) areas: BTreeMap<AreaPos, Area>,
    pub roamers: Vec<Roamer>,
    /// Whether animals come from land that the player was never near.
    open: bool,
    random: Random,
}

impl Ecology {
    pub fn new(seed: u32) -> Self {
        let random = Random(seed.wrapping_mul(0x9E37_79B1));
        Self { seed, time: None, areas: BTreeMap::new(), roamers: Vec::new(), open: true, random }
    }

    /// For loading.
    pub(crate) fn add_area(&mut self, pos: AreaPos, forage: f32, snow: f32) {
        self.areas.insert(pos, Area { forage, snow, ..Area::new(self.seed, pos) });
    }

    /// Let time pass, with the player here. `hunted` is whether wolves that are hungry go for them.
    pub fn advance(&mut self, player: Vec2, time: f64, hunted: bool) {
        self.discover(player, time);
        let last = self.time.get_or_insert(time);
        if time < *last || time > *last + YEAR {
            *last = time;
        }
        let mut last = *last;
        while last + STEP <= time {
            last += STEP;
            self.step(player, last, hunted);
        }
        self.time = Some(last);
    }

    /// Whether `advance` has something to do.
    pub(crate) fn is_due(&self, time: f64) -> bool {
        self.time.is_none_or(|last| time < last || time >= last + STEP)
    }

    /// Give land around the player its animals, if it's new.
    fn discover(&mut self, player: Vec2, time: f64) {
        let (x, z) = area_of(player);
        let within = (-KNOWN..=KNOWN).flat_map(|dx| (-KNOWN..=KNOWN).map(move |dz| (dx, dz)));
        let within = within.filter(|(dx, dz)| dx * dx + dz * dz <= KNOWN * KNOWN).map(|(dx, dz)| (x + dx, z + dz));
        let new: Vec<_> = within.filter(|pos| !self.areas.contains_key(pos)).collect();
        if new.is_empty() {
            return;
        }
        let past = Past::new(self.seed, time);
        let (counts, left, food) = usual(time);
        let mut owed = Kind::ALL.map(|_| self.random.next());
        for pos in new {
            let mut area = Area::new(self.seed, pos);
            area.snow = past.cover(area.middle);
            area.forage = area.most * left;
            let rich = area.most / RICHEST;
            self.areas.insert(pos, area);
            for (kind, count) in Kind::ALL.into_iter().zip(counts) {
                // Wolves come in packs.
                let group = if kind == Kind::Wolf { 3.0 } else { 1.0 };
                // Spread evenly, so that no land has none by chance.
                let owed = &mut owed[kind as usize];
                *owed += count * rich / group;
                while *owed >= 1.0 {
                    *owed -= 1.0;
                    let within = Vec2::new(self.random.next(), self.random.next());
                    let at = (Vec2::new(pos.0 as f32, pos.1 as f32) + within) * AREA;
                    for _ in 0..group as u32 {
                        let food = (food + self.random.between(-0.2, 0.2)).clamp(0.1, 1.0);
                        self.arrive(kind, at, food);
                    }
                }
            }
        }
    }

    fn is_land(&self, p: Vec2) -> bool {
        generate::ground(self.seed, p.x.floor() as i32, p.y.floor() as i32) >= WATER_LEVEL
    }

    fn arrive(&mut self, kind: Kind, pos: Vec2, food: f32) {
        if self.is_land(pos) {
            self.roamers.push(Roamer { kind, pos, food, health: kind.health(), near: None });
        }
    }

    fn step(&mut self, player: Vec2, time: f64, hunted: bool) {
        let weather = Weather::new(self.seed, time);
        for area in self.areas.values_mut() {
            let here = weather.at(area.middle);
            area.snow = settled(area.snow, &here, STEP as f32);
            if here.temperature > 0.0 && area.snow < 1.0 {
                area.forage = (area.forage + area.most * REGROWS * DAYS).min(area.most);
            }
        }
        // The strong eat first, so that when there's too little, it's enough for some.
        self.roamers.sort_by(|a, b| b.food.total_cmp(&a.food));
        self.graze();
        self.hunt();
        // Those near the player are seen to starve.
        self.roamers.retain(|r| r.near.is_some() || r.food > 0.0);
        self.breed(time);
        self.wander(player, hunted);
        if self.open {
            self.immigrate(time);
        }
    }

    fn graze(&mut self) {
        let mut twigs: HashMap<(AreaPos, Kind), f32> = HashMap::new();
        for r in &mut self.roamers {
            let mut change = -1.0;
            if r.kind != Kind::Wolf
                && let Some(area) = self.areas.get_mut(&area_of(r.pos))
            {
                let needs = r.kind.grazes() * DAYS;
                let wanted = needs * (1.0 + (1.0 - r.food) / DAYS * r.kind.endures()).min(FEAST);
                let grazed = (wanted * area.finds(r.kind)).min(area.forage);
                area.forage -= grazed;
                let twigs = twigs.entry((area_of(r.pos), r.kind)).or_insert(area.most * r.kind.twigs() * DAYS);
                let nibbled = (wanted - grazed).min(*twigs);
                *twigs -= nibbled;
                change += (grazed + nibbled) / needs;
            }
            r.food = (r.food + change * DAYS / r.kind.endures()).clamp(0.0, 1.0);
            if r.food > HUNGRY && r.health > 0.0 {
                r.health = (r.health + r.kind.health() * HEALS * DAYS).min(r.kind.health());
            }
        }
    }

    /// Wolves that aren't near the player catch what isn't either.
    fn hunt(&mut self) {
        let mut prey: HashMap<AreaPos, Vec<usize>> = HashMap::new();
        for (i, r) in self.roamers.iter().enumerate().filter(|(_, r)| r.near.is_none() && r.kind.is_game()) {
            prey.entry(area_of(r.pos)).or_default().push(i);
        }
        let mut caught = vec![false; self.roamers.len()];
        for i in 0..self.roamers.len() {
            let Roamer { kind, pos, food, near, .. } = self.roamers[i];
            if kind != Kind::Wolf || near.is_some() || food <= 0.0 || food > PECKISH {
                continue;
            }
            let here = around(area_of(pos), 1).flat_map(|a| prey.get(&a).into_iter().flatten().copied());
            let here: Vec<_> = here.filter(|&p| !caught[p]).collect();
            // Few are hard to find.
            let many = here.len() as f32;
            if self.random.next() >= CATCHES * many * many / (many + FEW) {
                continue;
            }
            let pick = here[(self.random.next() * here.len() as f32) as usize];
            caught[pick] = true;
            let kind = self.roamers[pick].kind;
            let fed = |r: &&mut Roamer| r.kind == Kind::Wolf && r.near.is_none() && r.pos.distance(pos) < AREA;
            // Those who need it most first.
            let mut pack: Vec<_> = self.roamers.iter_mut().filter(fed).collect();
            pack.sort_by(|a, b| a.food.total_cmp(&b.food));
            feast(kind, pack.into_iter().map(|r| &mut r.food));
        }
        let mut caught = caught.into_iter();
        self.roamers.retain(|_| !caught.next().unwrap_or(false));
    }

    fn breed(&mut self, time: f64) {
        let mut counts: HashMap<(AreaPos, Kind), usize> = HashMap::new();
        for r in &self.roamers {
            *counts.entry((area_of(r.pos), r.kind)).or_default() += 1;
        }
        let mut born = Vec::new();
        for r in &mut self.roamers {
            if r.food < BREEDS || r.health <= 0.0 || !breeds(r.kind, time) {
                continue;
            }
            let others = around(area_of(r.pos), 2).filter_map(|a| counts.get(&(a, r.kind))).sum::<usize>();
            let crowded = others > r.kind.crowd();
            if others >= 2 && !crowded && self.random.next() < r.kind.births() * DAYS {
                r.food -= BIRTH;
                born.push(Roamer { food: 0.6, health: r.kind.health(), near: None, ..r.clone() });
            }
        }
        self.roamers.extend(born);
    }

    fn wander(&mut self, player: Vec2, hunted: bool) {
        let mut prey: HashMap<AreaPos, f32> = HashMap::new();
        for r in self.roamers.iter().filter(|r| r.kind.is_game()) {
            *prey.entry(area_of(r.pos)).or_default() += r.kind.feeds();
        }
        // No more than a pack goes for the player.
        let mut after_player = self.roamers.iter().filter(|r| r.kind == Kind::Wolf && r.near.is_some()).count();
        // Where each pack's leader is, and how many follow.
        let mut packs: Vec<(Vec2, usize)> = Vec::new();
        let mut left = vec![false; self.roamers.len()];
        for (i, gone) in left.iter_mut().enumerate() {
            let Roamer { kind, pos, food, near, .. } = self.roamers[i];
            if near.is_some() {
                continue;
            }
            let mut to = None;
            let mut leads = false;
            if kind == Kind::Wolf {
                let pack = packs.iter_mut().find(|p| p.1 < PACK && p.0.distance(pos) < FOLLOWS);
                if hunted && food < HUNGRY && pos.distance(player) < SMELLS_PLAYER && after_player < PACK {
                    after_player += 1;
                    to = Some(player);
                } else if let Some(pack) = pack {
                    pack.1 += 1;
                    to = Some(pack.0);
                } else {
                    leads = true;
                }
            }
            // The best of a few places, if it's on dry land.
            let mut places = [0; 3].map(|_| {
                let way = Vec2::from_angle(self.random.between(0.0, std::f32::consts::TAU));
                let next = match to {
                    Some(to) => pos + (to - pos).clamp_length_max(kind.roams()) + way * 5.0,
                    None => pos + way * kind.roams(),
                };
                let score = match kind {
                    Kind::Wolf => {
                        let rivals = packs.iter().filter(|p| p.0.distance(next) < FOLLOWS).count();
                        let prey = around(area_of(next), 1).filter_map(|a| prey.get(&a)).sum::<f32>();
                        prey - rivals as f32 * 2.0
                    }
                    _ => self.areas.get(&area_of(next)).map_or(0.0, |a| a.finds(kind)) * 4.0,
                };
                (score + self.random.next(), next)
            });
            places.sort_by(|a, b| b.0.total_cmp(&a.0));
            let next = places.into_iter().map(|p| p.1).find(|&p| self.is_land(p));
            if let Some(next) = next {
                let known = self.areas.contains_key(&area_of(next));
                if known {
                    self.roamers[i].pos = next;
                }
                *gone = !known && self.open && self.random.next() < LEAVES;
            }
            if leads {
                packs.push((self.roamers[i].pos, 1));
            }
        }
        let mut left = left.into_iter();
        self.roamers.retain(|_| !left.next().unwrap_or(false));
    }

    /// From land that the player was never near, about as many come as leave.
    fn immigrate(&mut self, time: f64) {
        let (counts, _, food) = usual(time);
        let mut coming = Vec::new();
        for (&(x, z), area) in &self.areas {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if self.areas.contains_key(&(x + dx, z + dz)) {
                    continue;
                }
                for (kind, count) in Kind::ALL.into_iter().zip(counts) {
                    // How many of those in an area cross one side of it in a step.
                    let cross =
                        LEAVES * count * area.most / RICHEST * kind.roams().min(12.0) / (AREA * std::f32::consts::PI);
                    if self.random.next() < cross {
                        let (along, inside) = (self.random.between(-0.5, 0.5), self.random.between(0.4, 0.5));
                        let side = Vec2::new(dx as f32, dz as f32);
                        let at = Vec2::new(area.middle.x, area.middle.z) + (side * inside + side.perp() * along) * AREA;
                        coming.push((kind, at));
                    }
                }
            }
        }
        for (kind, at) in coming {
            self.arrive(kind, at, food);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::{SPRING, WINTER};

    fn count(e: &Ecology) -> [usize; 4] {
        Kind::ALL.map(|k| e.roamers.iter().filter(|r| r.kind == k).count())
    }

    #[test]
    fn animals_neither_die_out_nor_overrun_the_land() {
        // Even if none come from elsewhere.
        for (seed, open) in [(1, true), (2, true), (1, false), (2, false)] {
            let mut e = Ecology { open, ..Ecology::new(seed) };
            e.advance(Vec2::ZERO, 0.0, false);
            for year in 0..20 {
                let [summer, midwinter, spring] = [3.0 * DAY, WINTER + 3.0 * DAY, SPRING].map(|at| {
                    e.advance(Vec2::ZERO, f64::from(year) * YEAR + at, false);
                    count(&e)
                });
                for [hares, rats, deer, wolves] in [summer, midwinter, spring] {
                    assert!(
                        (3..600).contains(&hares)
                            && (3..600).contains(&rats)
                            && (3..300).contains(&deer)
                            && (2..80).contains(&wolves)
                    );
                }
                assert!(spring[..3].iter().sum::<usize>() < summer[..3].iter().sum(), "winter starves them");
            }
        }
    }

    #[test]
    fn hunted_land_fills_up_again_slowly() {
        let left = |hunted: bool, days: f64| {
            let mut e = Ecology::new(1);
            e.advance(Vec2::ZERO, 0.0, false);
            let near = |r: &Roamer| r.kind.is_game() && r.pos.length() < 200.0;
            if hunted {
                e.roamers.retain(|r| !near(r));
            }
            e.advance(Vec2::ZERO, days * DAY, false);
            e.roamers.iter().filter(|r| near(r)).count()
        };
        assert!(left(true, 1.0) * 2 < left(false, 1.0), "{} {}", left(true, 1.0), left(false, 1.0));
        let year = YEAR / DAY;
        assert!(left(true, year) * 2 > left(false, year), "{} {}", left(true, year), left(false, year));
    }

    #[test]
    fn hungry_wolves_come_for_the_player() {
        let mut e = Ecology::new(1);
        e.advance(Vec2::ZERO, 0.0, false);
        let wolf = Roamer { kind: Kind::Wolf, pos: Vec2::ZERO, food: 0.4, health: 50.0, near: None };
        e.roamers = (0..8)
            .map(|i| Vec2::from_angle(i as f32) * 250.0)
            .filter(|&p| e.is_land(p))
            .take(1)
            .map(|pos| Roamer { pos, ..wolf.clone() })
            .collect();
        let from = e.roamers[0].pos;
        e.open = false;
        e.advance(Vec2::ZERO, 0.3 * DAY, true);
        assert!(e.roamers[0].pos.length() < from.length() / 2.0, "{:?}", e.roamers);
    }
}
