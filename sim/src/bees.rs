//! Wild bees. They nest on the trunks of big trees near flowers, and make honey of those while they bloom. They live off
//! it in winter, and if there isn't enough left by then, they die. Others may move in, from a nest that does well.
//! Players can build hives, which bees move into if there are enough flowers near.
//!
//! Nests go on while nobody's there. The blocks of wild ones aren't saved: they're put there again. Bees that fly around are only
//! drawn.
//!
//! Far away, honey is a number, like berries: as much as is in the nests that are likely there, see `honey_on_new_land`. Where
//! land is loaded, that's read from the nests: see `regions::reading`.

use crate::FLAT_SIDES;
use crate::chunk::ChunkPos;
#[cfg(test)]
use crate::chunk::SIZE;
use crate::climate::{self, Season, WINTER, withers};
use crate::damage::{Damage, Harm, Victim};
use crate::fires::Fire;
use crate::flowers::{self, bloom};
use crate::food::Batch;
use crate::forage::{FINDS_BERRIES, FINDS_BERRIES_UP};
use crate::generate::{Species, Tree};
use crate::hands::march;
use crate::hash::HashMap;
use crate::noise::{hash01, place_hash01};
use crate::paths::center;
use crate::places::same;
use crate::players::chunks_from;
use crate::torus::{near, off};
use crate::{Block, DAY, Item, Point, Sim, Sound, TICK, TICK_RATE, Weather, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// The most combs of honey in a hive that someone built, and how many steps nests and hives look fuller in.
pub const COMBS: u8 = 3;
/// The most in a nest of wild bees. Nests are rare, and bears all over the world live off them: how many bears there are far
/// away goes by this.
const NEST_COMBS: f32 = 26.0;
/// How many days of good weather it would take to fill an empty one if they always made as much as at first, with enough
/// flowers. The fuller it is, the less they make, as far away: see `regrown`.
const NEST_TAKES: f32 = 2.1;
/// How many seconds of good weather a comb takes in one that was built, with enough flowers.
const COMB_TAKES: f32 = 0.6 * DAY as f32;
/// How many flowers that is, and how far off they can be, in blocks.
const ENOUGH: f32 = 20.0;
const REACH: i32 = 16;
/// How many flowers they're seen at.
const SEEN_AT: usize = 24;
/// How many combs they eat in a winter. It's few for a nest, as the numbers far away have none of that.
const WINTER_TAKES: f32 = 1.0;
/// Which share of the trees that bees could nest in they do.
const SHARE: f32 = 0.05;
/// How few columns where flowers may grow are too few to nest near.
const FEW: usize = 30;
/// How far over the ground nests are, in blocks: in reach.
const HIGH: (i32, i32) = (2, 4);
/// How far apart they are, in blocks.
const APART: f32 = 48.0;
/// How many nests there are per chunk on new land at most, how many flowers there have to be per column for that, and how
/// many trees per tree cell for half of that. That's what fits real land best: see `report_nests`.
const NESTS: f32 = 0.066;
const NESTS_FLOWERS: f32 = 0.048;
const NESTS_TREES: f32 = 0.157;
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
/// How full it has to be, 0 to 1, and how many combs they take along.
const SWARM_FROM: f32 = 2.0 / 3.0;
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
    /// Whether its flowers were counted since its land was loaded.
    pub(crate) counted: bool,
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
            counted: false,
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

    /// The most combs that fit.
    fn holds(&self) -> f32 {
        if self.is_built() { COMBS.into() } else { NEST_COMBS }
    }

    /// Whole combs.
    fn combs(&self) -> u32 {
        self.honey.clamp(0.0, self.holds()) as u32
    }

    /// Whether some of its bees may move out.
    fn does_well(&self) -> bool {
        self.honey >= SWARM_FROM * self.holds()
    }

    /// How full it looks, up to `COMBS`. It only looks empty if there's no whole comb.
    fn looks(&self) -> u8 {
        (self.combs() as f32 / self.holds() * f32::from(COMBS)).ceil() as u8
    }

    /// That of its trunk, which is where nests are looked for. It may hang over the next one.
    fn chunk(&self) -> ChunkPos {
        let trunk = self.place + self.side;
        ChunkPos::of_block(trunk.x, trunk.z)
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
            let made = match self.is_built() {
                true => seconds / COMB_TAKES,
                false => (NEST_COMBS - self.honey).max(0.0) * seconds / (NEST_TAKES * DAY as f32),
            };
            self.honey = (self.honey + made * (self.flowers / ENOUGH).min(1.0)).min(self.holds());
        } else if climate::season(time) == Season::Winter && withers(z) {
            self.honey -= seconds / (climate::SPRING - WINTER) as f32 * WINTER_TAKES;
            if self.honey <= 0.0 {
                (self.honey, self.bees) = (0.0, false);
            }
        }
    }
}

/// How many flowers grow in a column on average, if this is its ground.
pub(crate) fn flowers_on(seed: u32, (x, z): (i32, i32), ground: Block) -> f32 {
    if ground.is_grassy() { crate::grass::density(seed, x, z) * flowers::share(seed, x, z) } else { 0.0 }
}

/// How many kcal of honey fit in the nests in a chunk of new land, on average, where so many flowers grow per column, and
/// there are so many trees per tree cell.
pub(crate) fn honey_on_new_land(flowers: f32, trees: f32) -> f32 {
    let nests = NESTS * (flowers / NESTS_FLOWERS).min(1.0) * trees / (trees + NESTS_TREES);
    nests * NEST_COMBS * Item::Honey.feeds()
}

/// How many combs are in a nest that's just found, by chance, if so much of the honey there was left by those far away.
fn honey_at_first(random: f32, left: f32) -> f32 {
    NEST_COMBS * (0.4 + 0.5 * random).min(left)
}

/// How much honey there is in the wild nests in each chunk that has any, and how much fits, in kcal.
pub(crate) fn honey_by_chunk(hives: &[Hive]) -> HashMap<ChunkPos, (f32, f32)> {
    let mut all: HashMap<_, (f32, f32)> = HashMap::default();
    for hive in hives.iter().filter(|h| !h.is_built() && !h.gone) {
        let (has, holds) = all.entry(hive.chunk()).or_default();
        *has += hive.honey * Item::Honey.feeds();
        *holds += NEST_COMBS * Item::Honey.feeds();
    }
    all
}

impl Block {
    /// How full of honey it looks, up to `COMBS`, if it's a nest of bees or a hive for them. In one that was built, that's
    /// how many combs there are.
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

    /// The same nest or hive, looking this full.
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

    /// Where bees would nest on a tree, and which way its trunk is from there.
    fn hive_site(&self, tree: &Tree) -> Option<(IVec3, IVec3)> {
        let nested = matches!(tree.species, Species::Spruce | Species::Pine | Species::Larch | Species::Dead);
        if !nested && !tree.species.is_giant() {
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
        let on =
            |(x, z)| flowers_on(seed, (x, z), self.ground(x, z).and_then(|y| self.block(x, y, z)).unwrap_or_default());
        columns_near(p).map(on).sum::<f32>() >= FEW as f32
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

/// Whether the flowers near a hive are counted now: once its land is loaded, and then every `COUNT` turns, also if there were none.
/// That takes long. While animals live `alone`, more time than that goes by from one step to the next, so it's in each.
fn counts_flowers(turn: u32, was_counted: bool, alone: bool) -> bool {
    alone || !was_counted || turn.is_multiple_of(COUNT)
}

/// How many flowers a hive has near, as far as that's known, if so many were counted. If not all land in reach `is_there`, there
/// may be more: a nest has enough then, as when it isn't loaded, and one that was built at least as many as were known.
fn flowers_known(counted: f32, is_there: bool, hive: &Hive) -> f32 {
    match (is_there, hive.is_built()) {
        (true, _) => counted,
        (false, true) => counted.max(hive.flowers),
        (false, false) => ENOUGH,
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
        self.live_bees(TICKS as f32 * TICK);
    }

    /// Let some seconds pass for all bees.
    pub(crate) fn live_bees(&mut self, seconds: f32) {
        let weather = self.weather();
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

    /// Bees that are angry sting whoever is the closest of those they can fly straight to.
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
        for hive in stinging {
            if let Some((who, at)) = self.closest_to_bees(hive) {
                self.harm(who, Harm::accident(Damage::Physical, STING, STUNG, Some(hive)));
                self.make_noise(Sound::Buzz, at);
            }
        }
    }

    /// Whom angry bees go for, and where that is: the closest that nothing solid is in the way to. They don't get into burrows
    /// and lodges, and don't follow anyone under water.
    fn closest_to_bees(&self, hive: Point) -> Option<(Victim, Point)> {
        let animals = self.animals.all.iter().enumerate().filter(|(_, a)| !a.is_dead() && !a.is_underground());
        let animals = animals.map(|(i, a)| (Victim::Animal(i), a.middle(), a.middle()));
        let players = self.those_up().map(|p| {
            // In bed, that's right over them, as the bed fills its cell.
            let at = p.body().pos + Vec3::Y;
            (Victim::Player(p.id), at, if p.sleep.is_some() { at } else { p.player.eye(1.0) })
        });
        let in_reach = animals
            .chain(players)
            .filter(|(_, at, head)| hive.distance(*at) < FOLLOW && !self.world.is_in_water(*head))
            .filter(|(_, at, _)| self.bees_get_to(hive, *at));
        let closest = in_reach.min_by(|a, b| hive.distance(a.1).total_cmp(&hive.distance(b.1)));
        closest.map(|(who, at, _)| (who, at))
    }

    /// Whether bees can fly straight from their hive to someone. The hive itself isn't in the way, nor what they're on part of,
    /// like a slab.
    fn bees_get_to(&self, hive: Point, at: Point) -> bool {
        let ends = [hive, at].map(|end| end.floor().as_ivec3());
        let is_solid = |p: IVec3| self.world.at(p).is_none_or(Block::is_solid);
        let is_end = |p: IVec3| ends.iter().any(|end| same(*end, p));
        let stops = |p: IVec3| !is_end(p) && is_solid(p);
        let mut cells = march(hive, (at - hive).normalize_or_zero(), hive.distance(at));
        !cells.any(|step| stops(step.pos)) && self.world.ice_between(hive, at).is_none()
    }

    /// Find the nests in some of the chunks that weren't searched yet. Returns whether there were any.
    pub(crate) fn find_hives(&mut self) -> bool {
        let (world, centers) = (&self.world, self.centers());
        let new = world.chunks.loaded().filter(|p| !self.searched.contains(*p) && world.is_surrounded(**p));
        let mut new: Vec<_> = new.copied().collect();
        // The same whichever were loaded first.
        new.sort_unstable_by_key(|pos| (chunks_from(&centers, *pos), pos.x, pos.z));
        let any = !new.is_empty();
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
                    let honey = honey_at_first(random(0xBEE6), self.populations.honey_left(pos));
                    self.hives.push(Hive::new(p, side, honey));
                }
            }
        }
        any
    }

    /// Show a nest as it is, if that's loaded.
    fn tick_hive(&mut self, hive: &mut Hive, turn: u32) {
        let p = hive.place;
        let (Some(block), Some(trunk)) = (self.world.at(p), self.world.at(p + hive.side)) else {
            (hive.shown, hive.counted) = (false, false);
            if !hive.is_built() {
                // As far as the numbers know. The last that were seen may have been those of a winter.
                hive.flowers = ENOUGH;
            }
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
                let count = hive.combs();
                self.world.show_hive(p, self.world.left_without(p));
                for (item, count) in out_of_combs(count).into_iter().filter(|given| given.1 > 0) {
                    self.drop_item(item, Batch { rot: 0.0, count }, hive.middle());
                }
            }
            // Bees may move in again once there's a trunk.
            (hive.gone, hive.out, hive.honey) = (true, false, 0.0);
            return;
        }
        let looks = if hive.is_built() { Block::Beehive } else { Block::Hive }.with_combs(hive.looks());
        if block != looks {
            self.world.show_hive(p, looks);
        }
        hive.shown = true;
        let is_there = self.world.is_surrounded(ChunkPos::of_block(p.x, p.z));
        // While not all that's in reach is there, there's no hurry.
        if counts_flowers(turn, hive.counted || !is_there, self.animals.alone) {
            hive.counted |= is_there;
            let mut flowers = self.world.flowers_near(p);
            hive.flowers = flowers_known(flowers.len() as f32, is_there, hive);
            let every = flowers.len().div_ceil(SEEN_AT).max(1);
            flowers = flowers.into_iter().step_by(every).collect();
            hive.blossoms = flowers;
        }
        let heard = !self.animals.alone && hive.out && self.far_from_players(hive.middle()) < HEARD;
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
            if !from.out || !from.does_well() || random > seconds / SWARM {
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
        let looks = block.combs().unwrap_or(0);
        if looks == 0 {
            return 0;
        }
        let hive = self.hives.iter_mut().find(|h| same(h.place, p) && !h.gone);
        let (taken, looks) = hive.map_or((1, looks - 1), |hive| {
            // It may look fuller than it is.
            let taken = hive.combs().min(1);
            hive.honey -= taken as f32;
            (taken, hive.looks())
        });
        self.world.show_hive(p, block.with_combs(looks));
        taken
    }

    /// A nest is destroyed. Returns how many combs were in it, if that's known.
    pub(crate) fn break_hive(&mut self, p: IVec3) -> Option<u32> {
        self.anger_bees(p);
        let hive = self.hives.iter_mut().find(|h| same(h.place, p) && !h.gone)?;
        let combs = hive.combs();
        (hive.gone, hive.out, hive.bees, hive.honey) = (true, false, false, 0.0);
        Some(combs)
    }

    /// Bears far away ate for a step: nests that were found, on land that isn't loaded now, lose as big a share as the numbers
    /// there.
    pub(crate) fn rob_nests(&mut self) {
        let Some(regions) = self.populations.regions() else { return };
        for hive in self.hives.iter_mut().filter(|h| !h.is_built() && !self.world.chunks.is_loaded(&h.chunk())) {
            hive.honey *= 1.0 - regions.robbed(hive.chunk());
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
            !sim.world.gets_at(Meal::Nest, upper, lower - IVec3::X, 3)
                && sim.world.gets_at(Meal::Nest, lower, lower - IVec3::X, 3)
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
    fn flowers_are_counted_once_a_hive_is_loaded_and_then_only_in_turn() {
        assert!(counts_flowers(1, false, false) && counts_flowers(1, true, true));
        let counted = (0..2 * COUNT).filter(|&turn| counts_flowers(turn, true, false)).count();
        assert_eq!(counted, 2);
    }

    #[test]
    fn at_the_edge_of_the_land_a_hive_forgets_no_flowers_but_notices_new_ones() {
        let known = |hive: Hive, is_there: bool, counted: f32| {
            flowers_known(counted, is_there, &Hive { flowers: 10.0, ..hive })
        };
        let (built, wild) = (Hive::built(IVec3::ZERO), Hive::new(IVec3::ZERO, IVec3::X, 1.0));
        assert_eq!([0.0, 15.0].map(|counted| known(built.clone(), false, counted)), [10.0, 15.0]);
        assert_eq!([0.0, 15.0].map(|counted| known(wild.clone(), false, counted)), [ENOUGH; 2]);
        assert_eq!([built, wild].map(|hive| known(hive, true, 0.0)), [0.0; 2]);
    }

    #[test]
    fn a_partial_count_replaces_none_when_a_hive_is_loaded() {
        let (mut sim, _, p) = bear_by_a_hive(0, 1.0);
        let mut hive = Hive { flowers: 60.0, ..Hive::built(p) };
        let count = |sim: &mut Sim, hive: &mut Hive| {
            sim.tick_hive(hive, 1);
            (hive.counted, hive.flowers == 60.0)
        };
        let here = ChunkPos::of_block(p.x, p.z);
        assert!(sim.world.is_surrounded(here));
        let (mut far, edge) = (hive.clone(), IVec3::new(p.x + crate::chunk::SIZE, p.y, p.z));
        sim.world.set(edge, Block::Beehive.with_combs(0));
        far.place = edge;
        assert!(!sim.world.is_surrounded(ChunkPos::of_block(edge.x, edge.z)));
        assert_eq!(count(&mut sim, &mut far), (false, true), "land in reach isn't there");
        assert_eq!(count(&mut sim, &mut hive), (true, false));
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

    #[test]
    fn a_nest_looks_as_full_as_it_is_and_only_empty_without_a_comb() {
        let looks = |honey: f32| Hive::new(IVec3::ZERO, IVec3::X, honey).looks();
        assert_eq!([0.0, 0.9, 1.0, 0.5 * NEST_COMBS, NEST_COMBS].map(looks), [0, 0, 1, 2, COMBS]);
        let built = |honey: f32| Hive { honey, ..Hive::built(IVec3::ZERO) }.looks();
        assert_eq!([0.9, 1.0, 2.5, 3.0].map(built), [0, 1, 2, 3], "there, it's how many there are");
    }

    #[test]
    fn what_was_eaten_before_a_nest_is_found_is_missing_in_it() {
        assert_eq!([0.0, 0.1].map(|left| honey_at_first(0.5, left)), [0.0, 0.1 * NEST_COMBS]);
        assert_eq!(honey_at_first(0.5, 0.9), honey_at_first(0.5, 1.0), "enough was left");
        assert!(honey_at_first(1.0, 1.0) < NEST_COMBS);
    }

    #[test]
    fn bees_only_move_out_of_a_nest_or_hive_thats_two_thirds_full() {
        let nest = |honey: f32| Hive::new(IVec3::ZERO, IVec3::X, honey);
        assert!(!nest(0.6 * NEST_COMBS).does_well() && nest(0.7 * NEST_COMBS).does_well());
        let built = |honey: f32| Hive { honey, ..Hive::built(IVec3::ZERO) };
        assert!(!built(1.9).does_well() && built(2.0).does_well());
    }

    #[test]
    fn a_nest_left_in_winter_makes_honey_again_in_summer() {
        let mut sim = made::sim(1, 1);
        // A day in summer without rain.
        (sim.time, sim.forced_weather) = (1.5 * DAY, crate::Forced::named("clear"));
        let far = sim.player.pos.floor().as_ivec3() + IVec3::X * 2000;
        sim.hives = vec![Hive { flowers: 0.0, ..Hive::new(far, IVec3::X, 5.0) }];
        (0..2).for_each(|_| sim.live_bees(60.0));
        assert!(sim.hives[0].honey > 5.0, "{}", sim.hives[0].honey);
    }

    #[test]
    fn a_nest_that_hangs_over_the_next_chunk_counts_where_its_trunk_is() {
        let nest = Hive::new(IVec3::new(SIZE, 70, 3), IVec3::NEG_X, 5.0);
        assert_eq!(nest.chunk(), ChunkPos::new(0, 0));
    }

    #[test]
    fn a_nest_makes_about_as_much_honey_in_a_year_as_the_numbers_have_far_away() {
        for z in [0.0, 2000.0, -2000.0] {
            let mut hive = Hive::new(IVec3::new(0, 70, z as i32), IVec3::X, 0.0);
            let (step, mut made) = (30.0, 0.0);
            for i in 0..(climate::YEAR / f64::from(step)) as u32 {
                let time = f64::from(i) * f64::from(step);
                (hive.honey, hive.bees) = (0.0, true);
                hive.live(&Weather::new(1, time), time, step);
                made += hive.honey / NEST_COMBS;
            }
            let far = crate::regions::regrows_in_a_year(z);
            assert!((made / far - 1.0).abs() < 0.2, "{z}: {made} near, {far} far");
        }
    }

    #[test]
    fn honey_counts_by_chunk_but_not_in_hives_that_were_built_or_nests_that_are_gone() {
        let nest = |x: i32, honey: f32| Hive::new(IVec3::new(x, 70, 0), IVec3::X, honey);
        let gone = Hive { gone: true, ..nest(40, 5.0) };
        let hives = [nest(1, 2.0), nest(9, 3.0), nest(20, 1.0), gone, Hive { honey: 3.0, ..Hive::built(IVec3::ZERO) }];
        let (all, comb) = (honey_by_chunk(&hives), Item::Honey.feeds());
        assert_eq!(all.len(), 2);
        assert_eq!(all[&ChunkPos::new(0, 0)], (5.0 * comb, 2.0 * NEST_COMBS * comb));
        assert_eq!(all[&ChunkPos::new(1, 0)].0, comb);
    }

    /// How many nests there are all over a real world, and how many the numbers have there:
    /// `PLACES=1 cargo test --release report_nests -- --ignored --nocapture`, with other places for each number.
    #[test]
    #[ignore = "it's a report"]
    fn report_nests() {
        const WIDE: i32 = 4;
        let mut sim = Sim::new(1, 5);
        let places = std::env::var("PLACES").map_or(1, |places| places.parse().expect("it's a number"));
        let mut random = crate::animals::Random(places);
        let (mut real, mut guess, mut chunks) = (0, 0.0, 0);
        for _ in 0..80 {
            let [x, z] = [0, 1].map(|_| random.next() * crate::torus::AROUND as f32);
            (sim.player.pos.x, sim.player.pos.z) = (x.into(), z.into());
            for _ in 0..3 {
                sim.stream();
                while !sim.world.is_settled() {
                    sim.stream();
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            sim.hives.clear();
            while sim.find_hives() {}
            let corner = ChunkPos::containing(sim.player.pos);
            let its: Vec<_> = (0..WIDE).flat_map(|x| (0..WIDE).map(move |z| (x - WIDE / 2, z - WIDE / 2))).collect();
            let its: Vec<_> = its.into_iter().map(|(x, z)| ChunkPos::new(corner.x + x, corner.z + z)).collect();
            real += sim.hives.iter().filter(|h| its.contains(&h.chunk())).count();
            let columns = its.iter().map(|pos| (pos.x * SIZE + SIZE / 2, pos.z * SIZE + SIZE / 2));
            let looks: Vec<_> = columns.filter_map(|(x, z)| crate::forage::new_land(1, x, z)).collect();
            let mean = |all: f32| all / looks.len().max(1) as f32;
            let honey = honey_on_new_land(
                mean(looks.iter().map(|l| l.flowers).sum()),
                mean(looks.iter().map(|l| l.trees).sum()),
            );
            guess += honey * looks.len() as f32 / (NEST_COMBS * Item::Honey.feeds());
            chunks += its.len();
        }
        println!("{real} nests in {chunks} chunks, and the numbers have {guess:.1}");
    }
}
