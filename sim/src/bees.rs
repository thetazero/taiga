//! Wild bees. They nest on the trunks of big trees near flowers, and make honey of those while they bloom. They live off
//! it in winter, and if there isn't enough left by then, they die. Others may move in, from a nest that does well.
//! Players can build hives, which bees move into if there are enough flowers near.
//!
//! Nests go on while nobody's there. The blocks of wild ones aren't saved: they're put there again. Bees that fly around are only
//! drawn.

use crate::FLAT_SIDES;
use crate::climate::{self, Season, WINTER, withers};
use crate::damage::Damage;
use crate::fires::Fire;
use crate::flowers::{self, bloom};
use crate::food::Batch;
use crate::forage::{FINDS_BERRIES, FINDS_BERRIES_UP};
use crate::generate::{Species, Tree};
use crate::noise::{hash01, place_hash01};
use crate::paths::center;
use crate::places::same;
use crate::players::chunks_from;
use crate::torus::{near, off};
use crate::{Block, DAY, Item, Point, Sim, Sound, TICK, TICK_RATE, Weather, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// The most combs of honey in a nest.
pub const COMBS: u8 = 3;
/// How many seconds of good weather a comb takes, with enough flowers.
const COMB_TAKES: f32 = 0.6 * DAY as f32;
/// How many flowers that is, and how far off they can be, in blocks.
const ENOUGH: f32 = 20.0;
const REACH: i32 = 16;
/// How many flowers they're seen at.
const SEEN_AT: usize = 24;
/// How many combs they eat in a winter.
const WINTER_TAKES: f32 = 1.0;
/// Which share of the trees that bees could nest in they do.
const SHARE: f32 = 0.05;
/// How few columns where flowers may grow are too few to nest near.
const FEW: usize = 30;
/// How far over the ground nests are, in blocks: in reach.
const HIGH: (i32, i32) = (2, 4);
/// How far apart they are, in blocks.
const APART: f32 = 48.0;
/// How cold it is when they stay in, and don't sting.
const COLD: f32 = 1.0;
/// How many seconds they're angry for, how far they follow the player, and how often and how badly they sting.
const ANGRY: f32 = 12.0;
const FOLLOW: f32 = 16.0;
const STING_INTERVAL: f32 = 1.0;
const STING: f32 = 3.0;
/// How far below a nest smoke that calms them can come out of a fire, and how far to its side, in blocks.
const SMOKE_BELOW: i32 = 6;
const SMOKE_ASIDE: i32 = 2;
/// Some move to a nest without any this near, in blocks, in about so many seconds of spring.
const SWARM_REACH: f32 = 300.0;
const SWARM: f32 = 2.0 * DAY as f32;
/// How many combs there have to be, and how many they take along.
const SWARM_FROM: f32 = 2.0;
const SWARM_TAKES: f32 = 1.0;
/// About how many seconds of good weather it takes until bees move into a hive that was built near enough flowers.
const MOVE_IN: f32 = 0.5 * DAY as f32;
/// Ticks between seeing to all of them, and how many of those until their flowers are counted again.
const TICKS: u32 = TICK_RATE as u32;
const COUNT: u32 = 20;
/// How many chunks are searched for them at a time.
const CHUNKS: usize = 16;
/// How far they're heard, in blocks, and how often, in seconds.
const HEARD: f32 = 20.0;
const BUZZ_INTERVAL: u32 = 3;

pub(crate) const STUNG: &str = "Bees stung you to death.";

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Hive {
    pub place: IVec3,
    /// From there to the trunk. 0 if it was built, and isn't on one.
    pub side: IVec3,
    /// In combs.
    pub honey: f32,
    /// Whether any bees are left.
    pub bees: bool,
    /// Whether it's been destroyed. It's remembered, so that it isn't there again.
    pub gone: bool,
    /// How many flowers were near when that was last seen.
    pub flowers: f32,
    /// Some of those.
    pub blossoms: Vec<IVec3>,
    /// Whether they're flying.
    pub out: bool,
    /// For how many more seconds they're angry.
    pub angry: f32,
    /// Whether its block is in the world.
    pub(crate) shown: bool,
}

/// What so many combs give.
pub(crate) fn out_of_combs(combs: u32) -> [(Item, u32); 2] {
    [(Item::Honey, combs), (Item::Wax, combs)]
}

impl Hive {
    pub fn new(place: IVec3, side: IVec3, honey: f32) -> Self {
        Self {
            place,
            side,
            honey,
            bees: true,
            gone: false,
            flowers: ENOUGH,
            blossoms: Vec::new(),
            out: false,
            angry: 0.0,
            shown: false,
        }
    }

    /// One that someone built, without bees.
    pub fn built(place: IVec3) -> Self {
        Self { bees: false, flowers: 0.0, ..Self::new(place, IVec3::ZERO, 0.0) }
    }

    pub fn is_built(&self) -> bool {
        self.side == IVec3::ZERO
    }

    pub fn middle(&self) -> Point {
        Point::from(self.place.as_vec3() + 0.5 + self.side.as_vec3() * 0.2)
    }

    /// Whole combs.
    fn combs(&self) -> u8 {
        (self.honey.max(0.0) as u8).min(COMBS)
    }

    /// Whether bees would fly there.
    fn suits(&self, weather: &Weather, time: f64) -> bool {
        let here = weather.at(self.middle());
        let good = here.temperature > COLD && here.rain < 0.1 && !climate::is_night(time);
        good && bloom(time, self.place.z as f32)
    }

    /// Let some seconds pass, at a time.
    fn live(&mut self, weather: &Weather, time: f64, seconds: f32) {
        let z = self.place.z as f32;
        self.out = self.bees && !self.gone && self.suits(weather, time);
        if !self.bees || self.gone {
            return;
        }
        if self.out {
            let made = seconds / COMB_TAKES * (self.flowers / ENOUGH).min(1.0);
            self.honey = (self.honey + made).min(COMBS.into());
        } else if climate::season(time) == Season::Winter && withers(z) {
            self.honey -= seconds / (climate::SPRING - WINTER) as f32 * WINTER_TAKES;
            if self.honey <= 0.0 {
                (self.honey, self.bees) = (0.0, false);
            }
        }
    }
}

impl Block {
    /// How many combs of honey are in it, if it's a nest of bees or a hive for them.
    pub fn combs(self) -> Option<u8> {
        self.nth(Block::Hive, Block::Hive3).or_else(|| self.nth(Block::Beehive, Block::Beehive3))
    }

    /// Whether it's a nest of wild bees.
    pub fn is_hive(self) -> bool {
        self.nth(Block::Hive, Block::Hive3).is_some()
    }

    /// Whether it's a hive that someone built.
    pub fn is_beehive(self) -> bool {
        self.nth(Block::Beehive, Block::Beehive3).is_some()
    }

    /// The same nest or hive with this many combs.
    fn with_combs(self, combs: u8) -> Self {
        let first = if self.is_beehive() { Block::Beehive } else { Block::Hive };
        first.plus(combs.min(COMBS))
    }
}

/// The columns around a place where flowers count for a nest.
fn columns_near(p: IVec3) -> impl Iterator<Item = (i32, i32)> {
    let near = || -REACH..=REACH;
    near().flat_map(move |x| near().map(move |z| (p.x + x, p.z + z)))
}

impl World {
    fn show_hive(&mut self, p: IVec3, block: Block) {
        if block.is_beehive() {
            return self.set(p, block);
        }
        self.set_snow(p, block);
        self.log_change(p, false);
    }

    /// Where one that's beside a nest gets at it if it reaches so far up, with nothing solid in between.
    pub(crate) fn below_nest(&self, p: IVec3, reach: i32) -> Vec<IVec3> {
        let is_open = |p: &IVec3| self.at(*p).is_some_and(|b| !b.is_solid());
        let down = |side: IVec3| (0..=reach).map(move |y| p + side - IVec3::Y * y).take_while(is_open);
        // Or from a step up.
        let up = FLAT_SIDES.map(|side| p + side + IVec3::Y);
        FLAT_SIDES.into_iter().flat_map(down).chain(up).collect()
    }

    /// Whether one that stands in a cell gets at a nest.
    pub(crate) fn gets_at_nest(&self, p: IVec3, from: IVec3, reach: i32) -> bool {
        self.below_nest(p, reach).into_iter().any(|cell| same(cell, from))
    }

    /// Where bees would nest on a tree, and which way its trunk is from there.
    fn hive_site(&self, tree: &Tree) -> Option<(IVec3, IVec3)> {
        if !matches!(tree.species, Species::Spruce | Species::Pine | Species::Larch | Species::Dead) {
            return None;
        }
        let trunk = IVec3::new(tree.x, tree.y, tree.z);
        let first = (place_hash01(0xBEE, tree.x, tree.z) * 4.0) as usize;
        let sides = || (0..4).map(move |i| FLAT_SIDES[(first + i) % 4]);
        let air = |p: IVec3| self.at(p) == Some(Block::Air);
        (HIGH.0 + 1..=HIGH.1).rev().flat_map(|y| sides().map(move |side| (y, side))).find_map(|(y, side)| {
            let log = trunk + IVec3::Y * y;
            let p = log + side;
            // With room to fly, and to be seen.
            let free = air(p) && air(p - IVec3::Y) && air(p + side);
            let grew = self.at(log).is_some_and(Block::is_full_log);
            (free && grew).then_some((p, -side))
        })
    }

    /// Whether enough flowers can grow near a place.
    fn is_flowery(&self, p: IVec3) -> bool {
        let seed = self.seed();
        let grassy = |x, z| self.ground(x, z).is_some_and(|y| self.block(x, y, z).is_some_and(Block::is_grassy));
        let grows = columns_near(p).filter(|&(x, z)| grassy(x, z));
        grows.map(|(x, z)| crate::grass::density(seed, x, z) * flowers::share(seed, x, z)).sum::<f32>() >= FEW as f32
    }

    /// The flowers near a place.
    fn flowers_near(&self, p: IVec3) -> Vec<IVec3> {
        let found = columns_near(p).filter_map(|(x, z)| {
            let y = self.ground(x, z)?;
            let on = IVec3::new(x, y + 1, z);
            ((y - p.y).abs() <= REACH && self.at(on)?.is_flower()).then_some(on)
        });
        found.collect()
    }
}

impl Sim {
    /// Whether smoke gets to a place.
    pub(crate) fn is_smoked(&self, p: IVec3) -> bool {
        let gets_there = |fire: Fire| fire.smoke_to(p).is_some_and(|(up, by)| up <= SMOKE_BELOW && by <= SMOKE_ASIDE);
        self.heat.smoke_at(p) > 0.0 || self.all_fires().any(gets_there)
    }

    pub(crate) fn tick_bees(&mut self) {
        self.sting();
        if !self.ticks.is_multiple_of(TICKS) {
            return;
        }
        self.find_hives();
        let (weather, seconds) = (self.weather(), TICKS as f32 * TICK);
        let mut hives = std::mem::take(&mut self.hives);
        for (i, hive) in hives.iter_mut().enumerate() {
            hive.live(&weather, self.time, seconds);
            let turn = (self.ticks / TICKS).wrapping_add(i as u32);
            self.tick_hive(hive, turn);
            self.move_in(hive, &weather, seconds);
        }
        // Whoever took one apart may still be stung.
        hives.retain(|h| !(h.is_built() && h.gone && h.angry <= 0.0));
        self.swarm(&mut hives, seconds);
        self.hives = hives;
    }

    /// Bees that are angry sting players.
    fn sting(&mut self) {
        let mut stinging = Vec::new();
        for hive in self.hives.iter_mut().filter(|h| h.angry > 0.0) {
            hive.angry = (hive.angry - TICK).max(0.0);
            let due = (hive.angry / STING_INTERVAL).floor() != ((hive.angry + TICK) / STING_INTERVAL).floor();
            stinging.extend(due.then(|| hive.middle()));
        }
        if stinging.is_empty() {
            return;
        }
        self.each_up(|sim| {
            let player = sim.player.pos + Vec3::Y;
            let stung = stinging.iter().any(|hive| hive.distance(player) < FOLLOW);
            // Nor do they follow anyone under water.
            if stung && !sim.world.is_in_water(sim.player.eye(1.0)) {
                sim.damage_player(Damage::Physical, STING, STUNG);
                sim.make_noise(Sound::Buzz, player);
            }
        });
    }

    /// Find the nests in chunks that weren't searched yet.
    fn find_hives(&mut self) {
        let (world, centers) = (&self.world, self.centers());
        let new = world.chunks.loaded().filter(|p| !self.searched.contains(*p) && world.is_surrounded(**p));
        let mut new: Vec<_> = new.copied().collect();
        // The same whichever were loaded first.
        new.sort_unstable_by_key(|pos| (chunks_from(&centers, *pos), pos.x, pos.z));
        for pos in new.into_iter().take(CHUNKS) {
            self.searched.insert(pos);
            for tree in self.world.trees_in_chunk(pos) {
                let random = |salt: u32| place_hash01(self.world.seed() ^ salt, tree.x, tree.z);
                if random(0xBEE5) >= SHARE || !self.world.stands(&tree) {
                    continue;
                }
                let Some((p, side)) = self.world.hive_site(&tree) else { continue };
                // Also of those that are gone, so that there isn't another by the same tree.
                let near = self.hives.iter().any(|h| !h.is_built() && off(h.place, p).as_vec3().length() < APART);
                if !near && self.world.is_flowery(p) {
                    self.hives.push(Hive::new(p, side, 1.2 + 1.5 * random(0xBEE6)));
                }
            }
        }
    }

    /// Show a nest as it is, if that's loaded.
    fn tick_hive(&mut self, hive: &mut Hive, turn: u32) {
        let p = hive.place;
        let (Some(block), Some(trunk)) = (self.world.at(p), self.world.at(p + hive.side)) else {
            hive.shown = false;
            return;
        };
        if hive.gone {
            return;
        }
        let is_free = block.is_hive() || block == Block::Air || block.is_snow();
        if hive.is_built() {
            if !block.is_beehive() {
                (hive.gone, hive.out) = (true, false);
                return;
            }
        } else if !trunk.is_full_log() || !is_free || (hive.shown && !block.is_hive()) {
            if block.is_hive() {
                // It comes down with its tree.
                let count = hive.combs().into();
                self.world.show_hive(p, self.world.left_without(p));
                for (item, count) in out_of_combs(count).into_iter().filter(|given| given.1 > 0) {
                    self.drop_item(item, Batch { rot: 0.0, count }, hive.middle());
                }
            }
            (hive.gone, hive.out) = (true, false);
            return;
        }
        let looks = if hive.is_built() { Block::Beehive } else { Block::Hive }.with_combs(hive.combs());
        if block != looks {
            self.world.show_hive(p, looks);
        }
        hive.shown = true;
        if turn.is_multiple_of(COUNT) || hive.blossoms.is_empty() {
            let mut flowers = self.world.flowers_near(p);
            hive.flowers = flowers.len() as f32;
            let every = flowers.len().div_ceil(SEEN_AT).max(1);
            flowers = flowers.into_iter().step_by(every).collect();
            hive.blossoms = flowers;
        }
        let heard = hive.out && self.far_from_players(hive.middle()) < HEARD;
        if heard && turn.is_multiple_of(BUZZ_INTERVAL) {
            self.make_noise(Sound::Buzz, hive.middle());
        }
    }

    /// Wild bees move into a hive that someone built, from wherever they are, if there are enough flowers.
    fn move_in(&mut self, hive: &mut Hive, weather: &Weather, seconds: f32) {
        let wanted = hive.is_built() && !hive.bees && !hive.gone && hive.flowers >= ENOUGH;
        if wanted && hive.suits(weather, self.time) && self.animals.random.next() < seconds / MOVE_IN {
            hive.bees = true;
        }
    }

    /// Someone put a hive here.
    pub(crate) fn put_beehive(&mut self, p: IVec3) {
        self.hives.retain(|h| !(h.is_built() && same(h.place, p)));
        self.hives.push(Hive::built(p));
    }

    /// In spring, some of the bees of a nest that does well move to one that's empty.
    fn swarm(&self, hives: &mut [Hive], seconds: f32) {
        if self.season() != Season::Spring {
            return;
        }
        for i in 0..hives.len() {
            let random = hash01(self.world.seed() ^ 0xBEE7, (self.time / f64::from(seconds)) as i32, i as i32);
            let from = &hives[i];
            if !from.out || from.honey < SWARM_FROM || random > seconds / SWARM {
                continue;
            }
            let place = from.place;
            let distance = |h: &Hive| off(h.place, place).as_vec3().length();
            // If the tree is gone, that's known once they've begun.
            let empty = (0..hives.len()).filter(|&j| !hives[j].bees || hives[j].gone);
            let trunk = |h: &Hive| match h.is_built() {
                true => !h.gone && h.flowers >= ENOUGH,
                false => self.world.at(h.place + h.side).is_none_or(Block::is_full_log),
            };
            let empty = empty.filter(|&j| distance(&hives[j]) < SWARM_REACH && trunk(&hives[j]));
            let Some(to) = empty.min_by(|&a, &b| distance(&hives[a]).total_cmp(&distance(&hives[b]))) else { continue };
            hives[i].honey -= SWARM_TAKES;
            (hives[to].bees, hives[to].gone, hives[to].shown) = (true, false, false);
            hives[to].honey = hives[to].honey.max(0.0);
        }
    }

    /// Bees mind what's done to their nest, unless it's smoky or cold.
    pub(crate) fn anger_bees(&mut self, p: IVec3) {
        let smoked = self.is_smoked(p);
        let warm = self.weather().at(p.as_vec3()).temperature > COLD;
        if let Some(hive) = self.hives.iter_mut().find(|h| same(h.place, p) && h.bees && !h.gone)
            && warm
            && !smoked
        {
            hive.angry = ANGRY;
        }
    }

    /// The nests and hives around here with honey in them, which bears go far for.
    pub(crate) fn combs_near(&self, at: Point) -> Vec<IVec3> {
        let here = at.floor().as_ivec3();
        let places = self.hives.iter().filter(|h| !h.gone).map(|h| near(h.place, here));
        let is_near = |p: &IVec3| {
            let to = center(*p) - at;
            to.with_y(0.0).length() < FINDS_BERRIES && to.y.abs() < FINDS_BERRIES_UP
        };
        places.filter(|p| is_near(p) && self.world.at(*p).and_then(Block::combs).is_some_and(|n| n > 0)).collect()
    }

    /// Take a comb of honey out of a nest, which stays. Returns how many were taken. Its bees only mind players: see
    /// `anger_bees`.
    pub(crate) fn take_comb(&mut self, p: IVec3) -> u32 {
        let block = self.world.at(p).unwrap_or_default();
        let combs = block.combs().unwrap_or(0);
        if combs == 0 {
            return 0;
        }
        if let Some(hive) = self.hives.iter_mut().find(|h| same(h.place, p) && !h.gone) {
            hive.honey = (hive.honey - 1.0).max(0.0);
        }
        self.world.show_hive(p, block.with_combs(combs - 1));
        1
    }

    /// A nest is destroyed.
    pub(crate) fn break_hive(&mut self, p: IVec3) {
        self.anger_bees(p);
        if let Some(hive) = self.hives.iter_mut().find(|h| same(h.place, p) && !h.gone) {
            (hive.gone, hive.out, hive.bees, hive.honey) = (true, false, false, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::{Animal, Kind, Meal};
    use crate::made;

    /// A hive with honey in it, and a bear a few blocks from below it.
    fn bear_by_a_hive(up: i32, honey: f32) -> (Sim, Animal, IVec3) {
        let mut sim = made::sim(1, 1);
        (sim.animals.spawning, sim.time) = (false, 1.5 * DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        let p = top + IVec3::new(5, up, 0);
        sim.world.set(p, Block::Beehive.with_combs(honey as u8));
        sim.hives.push(Hive { honey, bees: true, ..Hive::built(p) });
        let mut bear = Animal::at(Kind::Bear, center(top));
        bear.food = 0.5;
        (sim, bear, p)
    }

    #[test]
    fn bears_go_for_honey_that_they_can_reach() {
        for (up, honey, goes) in [(0, 2.0, true), (3, 1.0, true), (4, 2.0, false), (0, 0.5, false)] {
            let (sim, mut bear, p) = bear_by_a_hive(up, honey);
            assert_eq!(sim.find_meal(&mut bear) == Some((p, Meal::Nest)), goes, "{up} up, {honey} combs");
        }
        let (sim, bear, _) = bear_by_a_hive(0, 2.0);
        let mut deer = Animal::at(Kind::Deer, bear.pos);
        assert_ne!(sim.find_meal(&mut deer).map(|m| m.1), Some(Meal::Nest));
    }

    #[test]
    fn a_bear_doesnt_get_at_honey_through_a_floor() {
        let (mut sim, mut bear, p) = bear_by_a_hive(3, 2.0);
        for x in -2..=2 {
            (-2..=2).for_each(|z| sim.world.set(p + IVec3::new(x, -1, z), Block::Planks));
        }
        assert_ne!(sim.find_meal(&mut bear).map(|m| m.1), Some(Meal::Nest));
    }

    #[test]
    fn a_bear_takes_honey_only_once_it_is_up_on_the_floor_with_the_hive() {
        let (mut sim, mut bear, p) = bear_by_a_hive(3, 1.0);
        let mut put = |x: i32, y: i32, z: i32| sim.world.set(p + IVec3::new(x, y - 3, z), Block::Planks);
        for z in -1..=1 {
            (-2..=2).for_each(|x| put(x, 2, z));
            // Steps up to it, on the far side.
            [(3, 0), (3, 1), (4, 0)].into_iter().for_each(|(x, y)| put(x, y, z));
        }
        for _ in 0..60 * TICK_RATE as u32 {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.tick_prey(&mut bear, &[]);
            if sim.hives[0].honey == 0.0 {
                break;
            }
        }
        assert!(sim.hives[0].honey == 0.0 && bear.pos.y > p.y as f32 - 0.5, "{} {}", sim.hives[0].honey, bear.pos.y);
    }

    #[test]
    fn of_two_hives_over_each_other_a_bear_takes_the_one_it_gets_at() {
        let (mut sim, mut bear, upper) = bear_by_a_hive(3, 2.0);
        for x in -2..=2 {
            (-2..=2).for_each(|z| sim.world.set(upper + IVec3::new(x, -1, z), Block::Planks));
        }
        let lower = upper - IVec3::Y * 3;
        sim.world.set(lower, Block::Beehive2);
        sim.hives.push(Hive { honey: 2.0, bees: true, ..Hive::built(lower) });
        assert!(
            !sim.world.gets_at_nest(upper, lower - IVec3::X, 3) && sim.world.gets_at_nest(lower, lower - IVec3::X, 3)
        );
        assert_eq!(sim.find_meal(&mut bear), Some((lower, Meal::Nest)));
    }

    #[test]
    fn a_bear_finds_other_food_if_it_cant_reach_honey() {
        let (mut sim, mut bear, p) = bear_by_a_hive(4, 2.0);
        let bush = p - IVec3::new(2, 4, 0);
        sim.world.set(bush, crate::Berry::Blueberry.bush(crate::Bush::Ripe));
        sim.world.find_plants(crate::ChunkPos::of_block(bush.x, bush.z));
        let mut finds = || {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.find_meal(&mut bear)
        };
        assert!((0..3).any(|_| finds() == Some((bush, Meal::Plant))));
    }

    #[test]
    fn a_bear_eats_the_combs_of_a_hive_and_leaves_the_bees() {
        let (mut sim, mut bear, p) = bear_by_a_hive(3, 2.0);
        let mut seen = 0.0_f32;
        for _ in 0..60 * TICK_RATE as u32 {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.tick_prey(&mut bear, &[]);
            let elsewhere = Animal::of_row(&bear.row()).unwrap();
            assert_eq!(elsewhere.reaches(1.0).is_some(), bear.reaches(1.0).is_some());
            seen = elsewhere.reaches(1.0).map_or(seen, |(up, _)| seen.max(up));
            if sim.world.at(p) == Some(Block::Beehive) {
                break;
            }
        }
        assert_eq!(seen, 1.0, "it's seen to stand up for it");
        assert_eq!(sim.world.at(p), Some(Block::Beehive));
        assert!(sim.hives[0].bees && sim.hives[0].honey == 0.0);
        assert_eq!(sim.hives[0].angry, 0.0, "players nearby didn't do it");
        let fed = 0.5 + 2.0 * Kind::Bear.filled_by(Item::Honey.feeds());
        assert!((bear.food - fed).abs() < 1e-4, "{}", bear.food);
    }

    #[test]
    fn bees_only_move_into_a_hive_with_enough_flowers() {
        let mut sim = crate::made::sim(1, 1);
        (sim.time, sim.forced_weather) = (1.5 * DAY, crate::Forced::named("clear"));
        for (flowers, moves) in [(ENOUGH - 1.0, false), (ENOUGH, true)] {
            let mut hive = Hive { flowers, ..Hive::built(sim.player.pos.floor().as_ivec3()) };
            // For so long that they surely would.
            sim.move_in(&mut hive, &sim.weather(), 2.0 * MOVE_IN);
            assert_eq!(hive.bees, moves, "{flowers}");
        }
    }
}
