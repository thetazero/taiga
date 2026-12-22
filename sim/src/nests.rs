//! Birds' nests, and the chicks in them. Nests and eggs are part of the populations in `ecology`: a bird that's fat
//! enough lays an egg, and if it's kept warm and nobody takes it, it hatches. A bird of its kind that sits on it keeps it
//! warm, whichever that is, and so does a warm room. One that got too cold never hatches, and goes bad.
//!
//! Until a nest has its place, nobody is seen to sit in it: its eggs are warm if any of their kind live around them.
//!
//! A wild egg counts as a bird from when it's laid. On land that isn't loaded there are no eggs, only numbers of birds: see
//! `populations`. Only those of tame geese aren't part of that, and wait there until it's loaded.
//!
//! Ice dragons have one egg at a time in their lairs, which takes a year, and hatches if its mother lives.
//!
//! Where a nest is exactly is only found once that's loaded. Its block isn't saved: it's put there again.

use crate::FLAT_SIDES;
use crate::animals::{Animal, Animals, Kind, RESTLESS};
use crate::ecology::{Ecology, Newborn};
use crate::hash::{HashMap, HashSet};
use crate::lairs::Lair;
use crate::paths::{Aim, Through};
use crate::places::{PlaceSet, same};
use crate::populations::is_number;
use crate::raptors;
use crate::senses::Creature;
use crate::species::{Eggs, Site};
use crate::tally::Why;
use crate::young::Life;
use crate::{Block, ChunkPos, DAY, Flat, Item, Point, Sim, TICK, World, dragons, tame};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};

/// The most eggs in a nest.
pub const CLUTCH: u8 = 4;
/// Seconds that a bird's egg has to be warm to hatch, after how many in the cold it never will, and after how many it has
/// gone bad.
pub const HATCHES: f64 = 1.25 * DAY;
const DIES: f64 = 0.5 * DAY;
const KEEPS: f64 = 1.75 * DAY;
/// How many seconds eggs stay warm after a bird sat on them: longer than one is away.
const STAYS_WARM: f64 = 150.0;
/// How warm a room has to be to do without, in degrees.
const WARM: f32 = 20.0;
/// How many days old chicks are that get to fly, and how long those that leave the nest at once are in it.
pub const FLEDGES: f32 = 1.5;
/// Seconds between a bird's visits to its nest, and that it stays.
const RETURNS: (f32, f32) = (40.0, 100.0);
const SITS: (f32, f32) = (25.0, 60.0);
/// The same until it's there to sleep.
const TURNS_IN: f32 = 15.0;
/// How fast a tame one walks to it, in blocks per second.
const WALKS: f32 = 1.5;
/// How far it flies to it, in blocks.
const FARTHEST: f32 = 70.0;
/// How far around where it laid the place for a nest is, in blocks, and how far from a bird on water.
const LOOKS: f32 = 16.0;
const LOOKS_ASHORE: f32 = 40.0;
/// How many places it considers at a time.
const PLACES: u32 = 16;
/// How far apart nests are, and how far from the player one is begun, in blocks.
const APART: f32 = 6.0;
const SHUNS_PLAYER: f32 = 8.0;
/// How far over the ground nests on branches are, in blocks: the least and the most.
const ON_BRANCH: (i32, i32) = (2, 8);
/// How far from water nests on the shore are, in blocks.
const ASHORE: i32 = 4;
/// Ticks between seeing to all of them.
const TICKS: u32 = 30;
/// How far from its middle a bird is in it.
const IN: f32 = 0.7;
/// How close to its nest a dragon is to see to it, and how much higher or lower than where it lies that may be, in blocks.
const BESIDE: f32 = 4.0;
const UNEVEN: i32 = 3;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Egg {
    /// For how many seconds it has been warm, and for how many it's been cold since it last was.
    pub warmed: f64,
    pub cold: f64,
    /// Whether who laid it was tame, so that what hatches is.
    pub tame: bool,
}

impl Egg {
    pub(crate) fn of(tame: bool) -> Self {
        Self { tame, ..Self::default() }
    }

    /// One that has been warm for so many seconds.
    pub fn warmed(seconds: f64) -> Self {
        Self { warmed: seconds, ..Self::default() }
    }

    /// Let some seconds pass. One that's dead stays cold.
    pub(crate) fn pass(&mut self, warm: bool, seconds: f64) {
        if warm && self.is_alive() {
            (self.warmed, self.cold) = (self.warmed + seconds, 0.0);
        } else {
            self.cold += seconds;
        }
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.cold < DIES
    }

    pub(crate) fn hatches(&self, kind: Kind) -> bool {
        self.is_alive() && self.warmed >= kind.species().young.hatches
    }

    pub(crate) fn is_bad(&self) -> bool {
        self.cold >= KEEPS
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Nest {
    /// Of the bird.
    pub kind: Kind,
    /// What the bird that lays and sits in it is known by: see `Life`. 0 if it left it for good.
    pub mother: u32,
    /// Its x and z, or about where it'll be, and its cell, once that's known.
    pub pos: Flat,
    pub place: Option<IVec3>,
    /// Whether it's more than a place.
    pub built: bool,
    pub eggs: Vec<Egg>,
    /// When its eggs were last seen to be kept warm.
    pub(crate) warm_at: f64,
    /// Whether its block is in the world.
    pub(crate) shown: bool,
}

impl Nest {
    pub fn new(kind: Kind, mother: u32, pos: Flat) -> Self {
        Self {
            kind,
            mother,
            pos,
            place: None,
            built: false,
            eggs: Vec::new(),
            warm_at: f64::NEG_INFINITY,
            shown: false,
        }
    }

    /// Whether a bird sat on it not long ago, or it's in a warm room.
    pub(crate) fn is_warm(&self, time: f64) -> bool {
        time - self.warm_at < STAYS_WARM
    }

    /// Whether there are eggs in it that become numbers once its land isn't loaded, or that died.
    pub(crate) fn is_wild(&self) -> bool {
        is_number(self.kind) && self.eggs.iter().any(|egg| !egg.tame)
    }

    /// How many birds its eggs count as.
    pub(crate) fn birds(&self) -> usize {
        if self.is_wild() { self.eggs.iter().filter(|egg| !egg.tame && egg.is_alive()).count() } else { 0 }
    }

    /// Empty it. Returns how many wild eggs were in it.
    fn take_all(&mut self) -> usize {
        self.eggs.drain(..).filter(|egg| !egg.tame).count()
    }

    /// How many eggs are seen in it.
    fn looks(&self) -> u8 {
        self.eggs.len().min(self.kind.clutch().into()) as u8
    }
}

impl Block {
    /// How many eggs are in it, if it's a nest, or the bed of a goose.
    pub fn eggs(self) -> Option<u8> {
        let nest = self.nth(Block::Nest, Block::Nest4).or(self.nth(Block::DragonNest, Block::DragonNest1));
        nest.or(self.nth(Block::SmallBed, Block::SmallBed4))
    }

    /// What's in it, if there can be eggs in it.
    pub fn laid(self) -> Option<Item> {
        let is_dragons = matches!(self, Block::DragonNest | Block::DragonNest1);
        self.eggs().map(|_| if is_dragons { Item::DragonEgg } else { Item::Egg })
    }

    /// Whether it's one that a bird made.
    pub fn is_nest(self) -> bool {
        self.eggs().is_some() && !self.is_small_bed()
    }

    fn holds_eggs(self) -> bool {
        self.eggs().is_some()
    }

    /// The same nest without eggs.
    fn emptied(self) -> Self {
        match self.laid() {
            Some(Item::DragonEgg) => Block::DragonNest,
            _ if self.is_small_bed() => Block::SmallBed,
            _ => Block::Nest,
        }
    }
}

impl Kind {
    /// Where it nests, if it does.
    pub fn nests(self) -> Option<Site> {
        match self.species().young.eggs {
            Eggs::Nest(site) => Some(site),
            Eggs::None | Eggs::Faked => None,
        }
    }

    /// The most eggs in its nest.
    pub(crate) fn clutch(self) -> u8 {
        if self.nests() == Some(Site::Lair) { 1 } else { CLUTCH }
    }

    /// Its nest, with so many eggs in it.
    pub(crate) fn nest_with(self, eggs: u8) -> Block {
        let empty = if self.nests() == Some(Site::Lair) { Block::DragonNest } else { Block::Nest };
        empty.plus(eggs.min(self.clutch()))
    }

    /// Whether its chicks stay in the nest, and don't walk after their mother.
    fn chicks_stay(self) -> bool {
        matches!(self.nests(), Some(Site::Branch | Site::Treetop))
    }

    /// Whether one is a chick, which can't fly yet. Young dragons can.
    pub(crate) fn is_chick(self, life: &Life) -> bool {
        self.nests().is_some_and(|site| site != Site::Lair) && life.age < FLEDGES
    }
}

impl Animal {
    pub fn is_chick(&self) -> bool {
        self.kind.is_chick(&self.life)
    }

    /// Whether it's where it has to be to see to its nest.
    fn is_at_nest(&self, world: &World, p: IVec3) -> bool {
        match self.kind.nests() {
            Some(Site::Lair) => self.away_from(middle(p)) < BESIDE,
            _ => self.pos.distance(world.way_to_nest(p)) < IN,
        }
    }

    /// Stay in a nest for a tick.
    fn nestle(&mut self) {
        (self.previous_pos, self.velocity) = (self.pos, Vec3::ZERO);
        (self.flight, self.airborne, self.fear, self.warned_of) = (None, 0.0, 0.0, None);
        self.since_hit += TICK;
        self.in_nest = true;
    }
}

/// One that hatched in a lair lies where its nest was, beside its mother. In a cave there's only room in the middle.
pub(crate) fn lair_of_young(nests: &[Nest], life: &Life, lair: Lair) -> Lair {
    let is_its = |n: &&Nest| life.mother > 0 && n.mother == life.mother && lair.mouth.is_none();
    let nest = nests.iter().find(is_its).and_then(|n| n.place);
    Lair { at: nest.unwrap_or(lair.at), ..lair }
}

/// The middle of a nest, where a bird sits.
fn middle(p: IVec3) -> Point {
    Point::from(p.as_vec3() + Vec3::new(0.5, 0.06, 0.5))
}

/// Whether there's nothing else in a cell. `World::is_loose_snow` also goes for one where something stands in it, like grass,
/// and birds don't clear that away.
fn is_only_loose_snow(block: Block) -> bool {
    block.snow().is_some_and(|(_, packed)| !packed)
}

impl World {
    fn is(&self, p: IVec3, what: impl Fn(Block) -> bool) -> bool {
        self.at(p).is_some_and(what)
    }

    /// A free place for a nest in a column. A bird digs away the loose snow in it before she builds.
    fn nest_site(&self, site: Site, x: i32, z: i32) -> Option<IVec3> {
        let free = |p: IVec3| self.is(p, |b| b == Block::Air || is_only_loose_snow(b));
        let ground = self.ground(x, z)?;
        let p = IVec3::new(x, ground + 1, z);
        // On top of the snow too, where a bird lands before it digs that away.
        let lands = |p: IVec3, high: i32| {
            let on = self.way_to_nest(p).floor().as_ivec3();
            (0..high).all(|y| !self.stops_birds(on + IVec3::Y * y))
        };
        let on_ground = || free(p) && free(p + IVec3::Y) && lands(p, 2) && self.is(p - IVec3::Y, Block::is_soft_ground);
        let in_tree = |p: IVec3| self.is(p, |b| b.is_leaves() || b.is_log());
        match site {
            Site::Ground => {
                // Hidden beside something.
                let hides = |b: Block| b.is_log() || b.is_bush() || b == Block::Shrub;
                (on_ground() && FLAT_SIDES.iter().any(|&side| self.is(p + side, hides))).then_some(p)
            }
            Site::Shore => {
                let wet = |d: IVec3| (0..=2).any(|down| self.is(p + d - IVec3::Y * down, Block::is_water));
                let by_water = || FLAT_SIDES.iter().any(|&side| (1..=ASHORE).any(|i| wet(side * i)));
                (on_ground() && by_water()).then_some(p)
            }
            // Against the rest of the tree.
            Site::Branch => (ground + ON_BRANCH.0..=ground + ON_BRANCH.1).map(|y| p.with_y(y)).find(|&p| {
                let branch = p - IVec3::Y;
                let sturdy = self.is(branch, |b| b.is_leaves() && !b.is_shed()) && in_tree(branch);
                free(p) && lands(p, 1) && sturdy && FLAT_SIDES.iter().any(|&side| in_tree(p + side))
            }),
            Site::Treetop => {
                let top = self.treetop(Vec2::new(x as f32 + 0.5, z as f32 + 0.5).into())?.floor().as_ivec3();
                (free(top) && self.is(top - IVec3::Y, |b| b.is_solid() && !b.is_shed() && !b.is_snow())).then_some(top)
            }
            // See `lair_site`.
            Site::Lair => None,
        }
    }

    /// A place for a nest in a lair: beside the dragon, and within the ice around it. It's where there's the least snow.
    fn lair_site(&self, lair: &Lair) -> Option<IVec3> {
        let snow = |p: &IVec3| (0..).take_while(|&y| self.snow_at(p + IVec3::Y * y).is_some()).count();
        let gives_way = |b: Block| b.has_room() || b.is_snow();
        let fits = |p: &IVec3| {
            let on_ground = self.is(p - IVec3::Y, Block::is_solid) && self.snow_at(p - IVec3::Y).is_none();
            on_ground && self.is(*p, gives_way) && self.is(p + IVec3::Y, gives_way)
        };
        let ways = (0..16).map(|i| Vec2::from_angle(i as f32 * std::f32::consts::TAU / 16.0) * lair.beside());
        let columns = ways.map(|way| lair.at + way.round().as_ivec2().extend(0).xzy());
        let places = columns.filter_map(|at| (-UNEVEN..=UNEVEN).rev().map(|y| at + IVec3::Y * y).find(fits));
        places.min_by_key(|p| ((p.y - lair.at.y).abs(), snow(p)))
    }

    /// Where a bird lands to sit in a nest: on the loose snow there, if it has yet to dig that away.
    fn way_to_nest(&self, p: IVec3) -> Point {
        middle(p) + Vec3::Y * (self.loose_snow_from(p) as f32 / 8.0)
    }

    /// How many layers of loose snow there are in a cell, also around what stands in it, and right on top of that.
    fn loose_snow_from(&self, p: IVec3) -> u32 {
        let layers = |y: i32| self.snow_at(p + IVec3::Y * y).filter(|snow| !snow.1).map_or(0, |snow| snow.0);
        let full = (0..).take_while(|&y| layers(y) == 8).count() as i32;
        full as u32 * 8 + u32::from(layers(full))
    }

    /// The cell with the top layer of that snow, if there's any.
    fn top_of_loose_snow(&self, p: IVec3) -> Option<IVec3> {
        let under = self.loose_snow_from(p).checked_sub(1)?;
        Some(p + IVec3::Y * (under / 8) as i32)
    }

    /// Take away the snow in and over a cell.
    fn shovel_out(&mut self, p: IVec3) {
        let deep = (0..).map(|y| p + IVec3::Y * y).take_while(|&p| self.is(p, Block::is_snow)).count() as i32;
        (0..deep).rev().for_each(|y| self.set_snow(p + IVec3::Y * y, Block::Air));
    }

    /// Put a nest somewhere, or take it away, loaded or not. The loose snow there stays around it.
    fn show_nest(&mut self, p: IVec3, nest: Option<Block>) {
        // A bed is someone's, and stays.
        let is_bed = self.at(p).is_some_and(Block::is_small_bed);
        let block = nest.unwrap_or_else(|| if is_bed { Block::SmallBed } else { self.left_without(p) });
        let snow = self.snow_at(p).filter(|snow| nest.is_some() && !snow.1).map_or(0, |snow| snow.0);
        self.set_snow(p, block);
        self.bury(p, snow);
        self.log_change(p, false);
    }
}

impl Sim {
    /// A place for a nest.
    fn find_place(&mut self, nest: &Nest, others: &[IVec3]) -> Option<IVec3> {
        let site = nest.kind.nests()?;
        let (x, z) = (nest.pos.x.floor() as i32, nest.pos.z.floor() as i32);
        self.world.chunk(ChunkPos::of_block(x, z))?;
        let players = self.positions_up();
        if site == Site::Lair {
            let lair = self.world.land.lair_near(nest.pos, dragons::RANGE).or_else(|| {
                let mother = self.animals.living().find(|a| a.life.id == nest.mother);
                mother.and_then(|m| m.lair)
            })?;
            return self.world.lair_site(&lair);
        }
        let (world, random) = (&self.world, &mut self.animals.random);
        let fits = |p: &IVec3| {
            let at = middle(*p);
            players.iter().all(|p| at.distance(*p) > SHUNS_PLAYER)
                && others.iter().all(|o| middle(*o).distance(at) > APART)
        };
        if site == Site::Treetop {
            let mut trees = world.trees_around(x, z, LOOKS as i32);
            // The highest is best.
            trees.retain(|t| nest.kind != Kind::Owl || raptors::is_old(t));
            trees.sort_by_key(|t| -(t.y + t.height));
            return trees.iter().filter_map(|t| world.nest_site(site, t.x, t.z)).find(fits);
        }
        let looks = if site == Site::Shore { LOOKS_ASHORE } else { LOOKS };
        (0..PLACES).find_map(|_| {
            let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU)) * random.between(0.0, looks);
            let at = (nest.pos + way).floor().as_ivec2();
            world.nest_site(site, at.x, at.y).filter(fits)
        })
    }

    /// See to all nests, and which birds near players have one.
    pub(crate) fn tick_nests(&mut self) {
        if !self.ticks.is_multiple_of(TICKS) {
            return;
        }
        for p in std::mem::take(&mut self.animals.ecology.old_nests) {
            if self.world.at(p).is_none_or(Block::holds_eggs) {
                self.world.show_nest(p, None);
            }
        }
        let mut nests = std::mem::take(&mut self.animals.ecology.nests);
        let places: Vec<_> = nests.iter().filter_map(|n| n.place).collect();
        nests.retain_mut(|nest| self.tick_nest(nest, &places));
        // Those that doze sit on their eggs, even if they weren't when they fell asleep.
        let sits = |a: &&Animal| !a.is_chick() && (a.in_nest || a.dozes && a.nest.is_some());
        let sitting: Vec<_> = self.animals.living().filter(sits).collect();
        nests.iter_mut().filter(|n| self.keeps_warm(n, &sitting)).for_each(|n| n.warm_at = self.time);
        self.settle_in_beds(&mut nests);
        self.adopt_nests(&mut nests);
        let chicks = self.animals.all.iter().filter(|a| a.is_chick() && !a.is_dead());
        let chicks: HashSet<_> = chicks.map(|a| a.life.mother).collect();
        // The first that each has.
        let nest_of: HashMap<_, _> = nests.iter().rev().filter(|n| n.mother > 0).map(|n| (n.mother, n)).collect();
        for bird in self.animals.all.iter_mut().filter(|a| a.kind.nests().is_some()) {
            let (id, chick) = (bird.life.id, bird.is_chick());
            let has_chicks = id > 0 && chicks.contains(&id);
            let mother = if chick { bird.life.mother } else { id };
            let nest = nest_of.get(&mother).copied();
            let busy = |n: &&Nest| !n.built || !n.eggs.is_empty() || (has_chicks && bird.kind.chicks_stay());
            bird.nest = nest.filter(|n| chick || busy(n)).and_then(|n| n.place);
            bird.leads_chicks = has_chicks && !bird.kind.chicks_stay();
            if bird.kind.nests() == Some(Site::Lair) {
                bird.nest = None;
                // It may only have turned out now where it lies.
                let lair = bird.lair.map(|lair| lair_of_young(&nests, &bird.life, lair));
                bird.lair = lair;
            }
        }
        self.animals.ecology.nests = nests;
    }

    /// Whether a bird sits on the eggs in a nest, of all that sit, or it's warm enough there without.
    fn keeps_warm(&self, nest: &Nest, sitting: &[&Animal]) -> bool {
        let Some(p) = nest.place.filter(|p| !nest.eggs.is_empty() && self.world.at(*p).is_some()) else { return false };
        let is_there = |a: &Animal| match a.dozes {
            true => a.nest.is_some_and(|its| same(its, p)),
            false => a.pos.distance(middle(p)) < IN,
        };
        sitting.iter().any(|a| a.kind == nest.kind && is_there(a)) || self.temperature(p) >= WARM
    }

    /// Eggs in a bed are for the goose that has it now, unless it has others.
    fn settle_in_beds(&mut self, nests: &mut [Nest]) {
        let Animals { all, ecology, .. } = &mut self.animals;
        for goose in all.iter_mut().filter(|a| a.life.tame && !a.is_dead() && !a.is_young()) {
            let Some(i) = goose.bed.and_then(|bed| nests.iter().position(|n| n.place.is_some_and(|p| same(p, bed))))
            else {
                continue;
            };
            let has_others = |n: &Nest| goose.life.id > 0 && n.mother == goose.life.id && !n.eggs.is_empty();
            if nests[i].eggs.is_empty() || nests.iter().any(has_others) {
                continue;
            }
            let id = ecology.name(&mut goose.life);
            // It's done with the one it had.
            nests.iter_mut().filter(|n| n.mother == id).for_each(|n| n.mother = 0);
            nests[i].mother = id;
        }
    }

    /// Let tame geese without a nest have those near them with eggs whose goose is gone.
    fn adopt_nests(&mut self, nests: &mut [Nest]) {
        let Animals { all, ecology, .. } = &mut self.animals;
        let living = || all.iter().filter(|a| !a.is_dead()).map(|a| a.life.id);
        let known: HashSet<u32> = living().filter(|&id| id > 0).collect();
        let is_tame = |a: &&mut Animal| a.life.tame && !a.is_dead() && !a.is_young() && a.kind.nests().is_some();
        // There are far more nests and wild birds.
        let mut tame: Vec<&mut Animal> = all.iter_mut().filter(is_tame).collect();
        if tame.is_empty() {
            return;
        }
        for i in 0..nests.len() {
            let nest = &nests[i];
            let Some(p) = nest.place.filter(|_| !nest.eggs.is_empty() && !known.contains(&nest.mother)) else {
                continue;
            };
            let has_none = |id: u32| id == 0 || nests.iter().all(|n| n.mother != id);
            let adopts = |a: &&mut &mut Animal| {
                a.kind == nest.kind && a.pos.distance(middle(p)) < tame::NEST_LEFT && has_none(a.life.id)
            };
            if let Some(goose) = tame.iter_mut().find(adopts) {
                nests[i].mother = ecology.name(&mut goose.life);
            }
        }
    }

    /// Show a nest as it is. Returns whether there still is one.
    fn tick_nest(&mut self, nest: &mut Nest, others: &[IVec3]) -> bool {
        let Some(p) = nest.place else {
            nest.place = self.find_place(nest, others);
            if let Some(p) = nest.place {
                nest.pos = middle(p).xz();
            }
            return true;
        };
        let (Some(block), Some(under)) = (self.world.at(p), self.world.at(p - IVec3::Y)) else {
            nest.shown = false;
            return true;
        };
        let is_lair = nest.kind.nests() == Some(Site::Lair);
        let is_free = block.holds_eggs() || block.has_room() || is_only_loose_snow(block) || is_lair && block.is_snow();
        if !under.is_solid() || !is_free || (nest.shown && !block.holds_eggs()) {
            if block.holds_eggs() {
                self.world.show_nest(p, None);
            }
            // What was only going to be there is built elsewhere.
            nest.place = None;
            if nest.built {
                self.animals.ecology.tally.note_some(nest.kind, Why::Taken, nest.take_all());
            }
            return !nest.built;
        }
        // If its mother is seen, she does it, once she has dug away the snow: see `digs_out_nest`.
        let mother = self.animals.all.iter().find(|a| a.life.id == nest.mother && !a.is_dead());
        let is_clear = is_lair || self.world.loose_snow_from(p) == 0;
        let done = mother.is_none_or(|m| m.life.tame || (is_clear && m.is_at_nest(&self.world, p)));
        nest.built |= done;
        if !nest.built {
            return true;
        }
        let (eggs, seen) = (nest.looks(), block.eggs());
        if !nest.shown || seen.is_none_or(|seen| eggs < seen || (eggs > seen && done)) {
            if is_lair {
                self.world.shovel_out(p);
                self.world.bury(p, 0);
            }
            let in_bed = block.is_small_bed();
            self.world.show_nest(p, Some(if in_bed { Block::SmallBed.plus(eggs) } else { nest.kind.nest_with(eggs) }));
            nest.shown = true;
        }
        true
    }

    /// Take the eggs out of a nest, which stays. Returns how many, and how many feathers were around them: geese pluck
    /// some to keep each warm.
    pub(crate) fn take_eggs(&mut self, p: IVec3) -> (u32, u32) {
        let Some(block) = self.world.at(p) else { return (0, 0) };
        let Some(eggs) = block.eggs() else { return (0, 0) };
        let mut feathers = 0;
        if let Some(nest) = self.animals.ecology.nests.iter_mut().find(|n| n.place.is_some_and(|place| same(place, p)))
        {
            feathers = if nest.kind == Kind::Goose { eggs.into() } else { 0 };
            self.animals.ecology.tally.note_some(nest.kind, Why::Taken, nest.take_all());
        }
        self.world.show_nest(p, Some(block.emptied()));
        (eggs.into(), feathers)
    }

    /// What was in a nest or a bed that broke isn't there any more.
    pub(crate) fn lose_eggs(&mut self, p: IVec3) {
        let is_there = |n: &&mut Nest| n.place.is_some_and(|place| same(place, p));
        let Ecology { nests, tally, .. } = &mut self.animals.ecology;
        nests.iter_mut().filter(is_there).for_each(|n| tally.note_some(n.kind, Why::Taken, n.take_all()));
    }

    /// A bird that's at its nest digs for a tick at the loose snow in and over it, from the top. Returns whether there was any.
    fn digs_out_nest(&mut self, bird: &mut Animal, p: IVec3) -> bool {
        let Some(top) = self.world.top_of_loose_snow(p) else { return false };
        self.dig_through(bird, top);
        bird.asleep = false;
        bird.step(&self.world, Vec3::ZERO, false);
        true
    }

    /// See to a bird's nest. Returns whether it's busy with that.
    pub(crate) fn tick_nesting(&mut self, bird: &mut Animal, tired: bool) -> bool {
        let Some(p) = bird.nest.filter(|_| !bird.is_chick()) else { return false };
        let at = self.world.way_to_nest(p);
        let distance = bird.pos.distance(at);
        if distance < IN {
            if self.digs_out_nest(bird, p) {
                return true;
            }
            bird.until_flight -= TICK;
            if bird.until_flight > 0.0 || tired {
                bird.asleep = tired;
                bird.step(&self.world, Vec3::ZERO, false);
                bird.in_nest = true;
                return true;
            }
            return false;
        }
        bird.until_nest -= TICK;
        if tired {
            bird.until_nest = bird.until_nest.min(TURNS_IN);
        }
        if bird.until_nest > 0.0 || distance > FARTHEST {
            return false;
        }
        let random = &mut self.animals.random;
        bird.until_nest = random.between(RETURNS.0, RETURNS.1);
        let sits = random.between(SITS.0, SITS.1);
        self.fly_to(bird, at, sits, false)
    }

    /// Let a tame goose walk to its nest and sit there now and then, and at night. It leaves to eat, for who holds out
    /// something, and when it's afraid. Returns whether it's busy with that.
    pub(crate) fn tend_nest(&mut self, goose: &mut Animal, others: &[Creature]) -> bool {
        let Some(p) = goose.nest.filter(|_| !goose.is_young()) else { return false };
        let is_called = others.iter().any(|c| c.offers_to(goose.kind) && c.pos.distance(goose.pos) < tame::COMES_FROM);
        if goose.fear > 0.0 || goose.food < RESTLESS || is_called {
            goose.until_flight = 0.0;
            return false;
        }
        let is_bedtime = self.is_bedtime(goose);
        if is_bedtime && goose.bed.is_some_and(|bed| same(bed, p)) {
            // It sits on them all the same: see `come_home`.
            return false;
        }
        let at = middle(p);
        let tired = is_bedtime || goose.is_tired(self.hour());
        goose.until_nest = (goose.until_nest - TICK).min(if tired { TURNS_IN } else { f32::INFINITY });
        // In the snow there, or on top of it.
        let is_there = [at, self.world.way_to_nest(p)].iter().any(|at| goose.pos.distance(*at) < IN);
        let random = &mut self.animals.random;
        if is_there && goose.until_nest <= 0.0 {
            goose.until_flight = random.between(SITS.0, SITS.1);
            goose.until_nest = goose.until_flight + random.between(RETURNS.0, RETURNS.1);
        }
        goose.until_flight = (goose.until_flight - TICK).max(0.0);
        let sits = is_there && (tired || goose.until_flight > 0.0);
        if !sits && (is_there || goose.until_nest > 0.0) {
            return false;
        }
        if goose.hears_any(others).is_some() {
            return false;
        }
        if sits {
            if self.digs_out_nest(goose, p) {
                return true;
            }
            (goose.asleep, goose.in_nest) = (tired, true);
            goose.step(&self.world, Vec3::ZERO, false);
            return true;
        }
        if self.finds_way(goose, Aim::Nest, (Through::Nothing, false), || PlaceSet::from_iter([p])) != Some(true) {
            return false;
        }
        goose.asleep = false;
        let wanted = goose.walk(&self.world, WALKS);
        goose.step(&self.world, wanted, goose.hops);
        true
    }

    /// A chick sits in its nest, or is on the ground.
    pub(crate) fn tick_chick(&mut self, chick: &mut Animal, threats: &[Creature]) {
        let nest = chick.nest.filter(|p| self.world.is(*p, Block::holds_eggs) && middle(*p).distance(chick.pos) < IN);
        if chick.kind.chicks_stay() && nest.is_some() {
            chick.nestle();
            chick.asleep = chick.kind.sleeps(self.hour(), chick.habit);
            return;
        }
        chick.flight = None;
        self.tick_prey(chick, threats);
    }

    /// Where a dragon lives, given somewhere that it gets to from there.
    pub(crate) fn home_of(&self, life: &Life, at: Flat) -> Option<Lair> {
        let lair = self.world.land.lair_near(at, 2.0 * dragons::RANGE)?;
        Some(lair_of_young(&self.animals.ecology.nests, life, lair))
    }

    /// Where one that just hatched is in its nest, if that's loaded.
    pub(crate) fn in_nest(&self, chick: &Newborn) -> Option<Point> {
        chick.kind.nests()?;
        // Not only its mother may have sat on it.
        let is_its = |n: &&Nest| (n.mother > 0 && n.mother == chick.life.mother) || n.pos.distance(chick.pos) < 0.1;
        let nest = self.animals.ecology.nests.iter().find(is_its)?;
        let p = nest.place.filter(|p| self.world.is(*p, Block::holds_eggs))?;
        let there = self.animals.all.iter().filter(|a| a.is_chick() && a.pos.distance(middle(p)) < IN).count();
        let aside = Vec2::from_angle(there as f32 * 2.1) * 0.13;
        Some(middle(p) + Vec3::new(aside.x, 0.0, aside.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Player, made};
    use std::sync::Arc;

    #[test]
    fn a_dragon_lays_one_egg_at_a_time_beside_it_in_the_snow() {
        let home = IVec3::new(0, 100, 0);
        let mut world = World::new(1, 2);
        ChunkPos::of_block(0, 0).within(2).into_iter().for_each(|pos| world.chunks.load(pos, Arc::default()));
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
            world.set(home + IVec3::new(x, -1, z), Block::Stone);
            world.set(home + IVec3::new(x, 0, z), Block::Snow);
            world.set(home + IVec3::new(x, 1, z), Block::of_snow(3));
        }
        let lair = Lair { at: home, mouth: None, age: 100.0 };
        let mut sim = Sim::empty(world, Player::at(middle(home + IVec3::X * 60)));
        let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
        (dragon.life, dragon.lair) = (Life { id: 1, ..Life::aged(lair.age) }, Some(lair));
        sim.animals.all.push(dragon);
        let mut nest = Nest { eggs: vec![Egg::default(); 2], ..Nest::new(Kind::IceDragon, 1, lair.middle().xz()) };
        assert!((0..2).all(|_| sim.tick_nest(&mut nest, &[])));
        let p = nest.place.expect("there's room");
        assert_eq!(
            (p.y, sim.world.at(p), sim.world.at(p + IVec3::Y)),
            (100, Some(Block::DragonNest1), Some(Block::Air))
        );
        let far = middle(p).distance(lair.middle());
        assert!(far > sim.animals.all[0].size().0 / 2.0 + 0.5 && far < lair.beside() + 1.0, "{far}");

        // Its young lies there once it has hatched.
        let young = Life { age: 0.0, mother: 1, ..Life::default() };
        assert_eq!(lair_of_young(std::slice::from_ref(&nest), &young, lair).at, p);
        sim.animals.ecology.nests.push(nest);
        assert_eq!(sim.take_eggs(p), (1, 0));
        assert_eq!((sim.world.at(p), &sim.animals.ecology.nests[0].eggs[..]), (Some(Block::DragonNest), &[][..]));
    }

    #[test]
    fn birds_nest_on_the_ground_under_loose_snow_but_not_in_or_right_under_packed_snow() {
        let p = IVec3::new(0, 100, 0);
        let nest_in = |snow: Block, roof: i32| {
            let mut world = World::new(1, 2);
            ChunkPos::of_block(0, 0).within(2).into_iter().for_each(|pos| world.chunks.load(pos, Arc::default()));
            for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
                (1..=3).for_each(|y| world.set(p + IVec3::new(x, -y, z), Block::Dirt));
            }
            world.set(p + IVec3::X, Block::SpruceLog);
            world.set(p, snow);
            world.set(p + IVec3::Y, Block::Snow);
            world.set(p + IVec3::Y * roof, Block::PackedSnow);
            let site = world.nest_site(Site::Ground, p.x, p.z);
            let mut sim = Sim::empty(world, Player::at(middle(p + IVec3::X * 60)));
            let eggs = vec![Egg::default(); 2];
            let mut nest = Nest { eggs, place: site, ..Nest::new(Kind::Grouse, 1, middle(p).xz()) };
            if site.is_some() {
                sim.tick_nest(&mut nest, &[]);
            }
            (site, sim.world.at(p).unwrap(), sim.world.loose_snow_from(p))
        };
        assert_eq!(nest_in(Block::Snow, 4), (Some(p), Block::Nest2, 16), "nobody was there to dig it out");
        assert_eq!(nest_in(Block::PackedSnow, 4).0, None, "someone may have built that");
        assert_eq!(nest_in(Block::Snow, 2).0, None, "no bird gets onto the snow there");
    }

    #[test]
    fn a_hen_digs_out_a_nest_deep_in_snow_as_fast_as_she_can_also_once_its_snowed_in_again() {
        let p = IVec3::new(0, 100, 0);
        let mut world = World::new(1, 2);
        ChunkPos::of_block(0, 0).within(2).into_iter().for_each(|pos| world.chunks.load(pos, Arc::default()));
        for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
            (1..=3).for_each(|y| world.set(p + IVec3::new(x, -y, z), Block::Dirt));
            world.set(p + IVec3::new(x, 0, z), Block::Snow);
            world.set(p + IVec3::new(x, 1, z), Block::of_snow(3));
        }
        let mut sim = Sim::empty(world, Player::at(middle(p + IVec3::X * 60)));
        let hen = || {
            let mut hen = Animal::at(Kind::Grouse, (p + IVec3::new(5, 3, 5)).as_vec3());
            (hen.life.id, hen.nest) = (1, Some(p));
            hen
        };
        sim.animals.all.push(hen());
        let eggs = vec![Egg::default(); 2];
        sim.animals.ecology.nests.push(Nest { eggs, place: Some(p), ..Nest::new(Kind::Grouse, 1, middle(p).xz()) });
        let sits = |sim: &mut Sim| {
            let mut dug = 0;
            let sits = (0..90 * 60).any(|_| {
                let mut hen = sim.animals.all.remove(0);
                if hen.flight.is_some() {
                    hen.fly(&sim.world);
                } else if !sim.tick_nesting(&mut hen, true) {
                    hen.step(&sim.world, Vec3::ZERO, false);
                }
                dug += u32::from(hen.is_digging(sim.ticks));
                sim.animals.all.push(hen);
                sim.ticks += 1;
                sim.time += f64::from(TICK);
                sim.tick_nests();
                sim.animals.ecology.nests[0].is_warm(sim.time)
            });
            sits.then_some(dug as f32 * TICK)
        };
        let layer = Kind::Grouse.claws().time(Block::Snow1).unwrap();
        let check = |seconds: Option<f32>, layers: f32| {
            let seconds = seconds.expect("she gets to sit on them");
            assert!((seconds / (layers * layer) - 1.0).abs() < 0.1, "{layers} layers in {seconds} s");
        };
        check(sits(&mut sim), 11.0);
        assert_eq!((sim.world.at(p), sim.world.loose_snow_from(p)), (Some(Block::Nest2), 0));
        // It's snowed in while she's away, and then she may lay another.
        for (more, nest) in [(0, Block::Nest2), (1, Block::Nest3)] {
            sim.world.bury(p, 8);
            sim.world.set(p + IVec3::Y, Block::Snow);
            sim.world.set(p + IVec3::Y * 2, Block::of_snow(3));
            sim.animals.all[0] = hen();
            sim.animals.ecology.nests[0].warm_at = f64::NEG_INFINITY;
            sim.animals.ecology.nests[0].eggs.extend(vec![Egg::default(); more]);
            check(sits(&mut sim), 19.0);
            assert_eq!((sim.world.at(p), sim.world.at(p + IVec3::Y)), (Some(nest), Some(Block::Air)));
            assert_eq!(sim.world.loose_snow_from(p), 0);
        }
    }

    #[test]
    fn eggs_of_dragons_take_far_longer() {
        let hatches = |kind: Kind| kind.species().young.hatches;
        for kind in Kind::ALL.into_iter().filter(|&k| k != Kind::IceDragon && k.nests().is_some()) {
            assert!(hatches(Kind::IceDragon) > 10.0 * hatches(kind), "{kind:?}");
        }
    }

    #[test]
    fn eggs_hatch_once_they_were_warm_for_long_enough_unless_they_got_too_cold() {
        let kind = Kind::Goose;
        let after = |spells: &[(bool, f64)]| {
            let mut egg = Egg::default();
            spells.iter().for_each(|&(warm, seconds)| egg.pass(warm, seconds));
            (egg.hatches(kind), egg.is_bad())
        };
        assert_eq!(after(&[(true, 0.9 * HATCHES)]), (false, false));
        assert_eq!(after(&[(true, HATCHES)]), (true, false));
        assert_eq!(after(&[(true, 0.5 * HATCHES), (false, 0.9 * DIES), (true, 0.5 * HATCHES)]), (true, false));
        assert_eq!(after(&[(true, 0.5 * HATCHES), (false, DIES), (true, 0.5 * HATCHES)]), (false, false), "it's dead");
        assert_eq!(after(&[(false, KEEPS)]), (false, true));
    }

    #[test]
    fn birds_that_doze_keep_their_eggs_warm_wherever_they_are() {
        let mut sim = made::sim(1, 2);
        let p = sim.player.pos.floor().as_ivec3() + IVec3::X * 5;
        let nest = Nest { place: Some(p), eggs: vec![Egg::of(false)], ..Nest::new(Kind::Goose, 1, middle(p).xz()) };
        // Too cold without a bird.
        sim.time = 0.0;
        let mut goose = Animal::at(Kind::Goose, middle(p) + Vec3::X * 20.0);
        goose.nest = Some(p);
        assert!(!sim.keeps_warm(&nest, &[&goose]));
        goose.dozes = true;
        assert!(sim.keeps_warm(&nest, &[&goose]));
        goose.nest = Some(p + IVec3::Z);
        assert!(!sim.keeps_warm(&nest, &[&goose]));
    }

    #[test]
    fn eggs_stay_warm_while_a_bird_is_away_as_usual() {
        assert!(STAYS_WARM > f64::from(RETURNS.1 + TURNS_IN));
    }
}
