//! Birds' nests, and the chicks in them. Nests and eggs are part of the populations in `ecology`: a bird that's fat
//! enough lays an egg, and if it's kept warm and nobody takes it, it hatches. A bird of its kind that sits on it keeps it
//! warm, whichever that is, and so does a warm room. One that got too cold never hatches, and goes bad. One
//! that a tame goose laid only hatches once there's a free bed near for the gosling: see `beds`.
//!
//! A bird that finds no place for a nest, as where snow lies, lays no egg.
//!
//! Chicks live in the nest until they can fly, and their mother feeds them there: see `young`. So do those that are there as
//! land loads. Only those of tame geese walk after her, and have beds.
//!
//! A wild egg counts as a bird from when it's laid. On land that isn't loaded there are no eggs, only numbers of birds: see
//! `populations`. Only those of tame geese aren't part of that, and wait there until it's loaded.
//!
//! Ice dragons have one egg at a time in their lairs, which takes a year, and hatches if its mother lives.
//!
//! The block of a nest isn't saved: it's put there again.

use crate::FLAT_SIDES;
use crate::animals::{Animal, Animals, Kind, RESTLESS, TURNS_UP};
use crate::chunk::SIZE;
use crate::ecology::{Ecology, Newborn};
use crate::hash::{HashMap, HashSet};
use crate::lairs::Lair;
use crate::noise::Random;
use crate::paths::{Aim, Through};
use crate::places::{PlaceSet, same};
use crate::populations::is_number;
use crate::ranks::Sorts;
use crate::raptors;
use crate::senses::Creature;
use crate::species::{Eggs, Site};
use crate::tally::Why;
use crate::young::Life;
use crate::{Block, ChunkPos, DAY, Flat, Item, PlayerId, Point, Setting, Sim, TICK, Turn, World, dragons, tame};
use glam::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};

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
/// How many days old chicks are that get to fly, and leave the nest.
pub const FLEDGES: f32 = 1.5;
/// Seconds between a bird's visits to its nest, and that it stays.
const RETURNS: (f32, f32) = (40.0, 100.0);
const SITS: (f32, f32) = (25.0, 60.0);
/// The same until it's there to sleep.
const TURNS_IN: f32 = 15.0;
/// How far it flies to it, in blocks.
const FARTHEST: f32 = 70.0;
/// How far around where it laid the place for a nest is, in blocks, and how far from a bird on water.
const LOOKS: i32 = 16;
const LOOKS_ASHORE: i32 = 40;
/// How many columns further it looks next, in the square around it: so it gets to each once, in no order that's seen.
const STRIDE: i32 = 7919;
/// How far apart nests are, and how far from the player one is begun, in blocks.
const APART: f32 = 6.0;
const SHUNS_PLAYER: f32 = 8.0;
/// How far over the ground nests on branches are, in blocks: the least and the most.
const ON_BRANCH: (i32, i32) = (2, 8);
/// How far from water nests on the shore are, in blocks.
const ASHORE: i32 = 4;
/// How far from its middle a bird is in it.
pub(crate) const IN: f32 = 0.7;
/// How close to its nest a dragon is to see to it, and how much higher or lower than where it lies that may be, in blocks.
const BESIDE: f32 = 4.0;
const UNEVEN: i32 = 3;

/// How far from players a nest is to be.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Keeps {
    /// Not right beside them.
    Away,
    /// The same, but if there's no other place, it may be.
    AwayIfItCan,
    /// So far that they don't see it appear.
    Unseen,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Egg {
    /// For how many seconds it has been warm, and for how many it's been cold since it last was.
    pub warmed: f64,
    pub cold: f64,
    /// Whether who laid it was tame, so that what hatches is.
    pub tame: bool,
    /// Whose that one was, and what hatches is.
    pub owner: Option<PlayerId>,
}

impl Egg {
    /// Of a tame one that belongs to this player.
    pub(crate) fn tame(owner: Option<PlayerId>) -> Self {
        Self { tame: true, owner, ..Self::default() }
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
    /// Its x and z, and its cell. A dragon's is only known once that's loaded.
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

    /// One that a bird is going to build here.
    pub(crate) fn at(kind: Kind, mother: u32, place: IVec3) -> Self {
        Self { place: Some(place), ..Self::new(kind, mother, middle(place).xz()) }
    }

    /// Whether a bird sat on it not long ago, or it's in a warm room.
    pub(crate) fn is_warm(&self, time: f64) -> bool {
        time - self.warm_at < STAYS_WARM
    }

    /// Whether any of its eggs still has to be kept warm to be ready to hatch.
    fn needs_warmth(&self) -> bool {
        self.eggs.iter().any(|egg| egg.is_alive() && !egg.hatches(self.kind))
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

    /// Whether it nests where its chicks can walk after it, if they have no nest any more.
    fn nests_low(self) -> bool {
        matches!(self.nests(), Some(Site::Ground | Site::Shore))
    }

    /// Whether one is a chick, which can't fly yet. Young dragons can.
    pub(crate) fn is_chick(self, life: &Life) -> bool {
        self.nests().is_some_and(|site| site != Site::Lair) && life.grew_for() < FLEDGES
    }
}

impl Animal {
    pub fn is_chick(&self) -> bool {
        self.kind.is_chick(&self.life)
    }

    /// Whether it's a chick that lives in a nest, if it's still there.
    fn is_nestling(&self) -> bool {
        self.is_chick() && !self.life.tame
    }

    /// Whether it sits in the nest, where it only gets what its mother brings.
    pub(crate) fn is_fed_in_nest(&self) -> bool {
        self.in_nest && self.is_nestling()
    }

    /// Whether it's where it has to be to see to its nest.
    fn is_at_nest(&self, p: IVec3) -> bool {
        match self.kind.nests() {
            Some(Site::Lair) => self.away_from(middle(p)) < BESIDE,
            _ => self.pos.distance(middle(p)) < IN,
        }
    }

    /// Be in this nest from now on, as a chick.
    pub(crate) fn settle_in(&mut self, nest: IVec3) {
        self.pos = middle(nest);
        (self.previous_pos, self.nest, self.in_nest) = (self.pos, Some(nest), true);
    }

    /// Stay in a nest for a tick.
    fn nestle(&mut self) {
        (self.previous_pos, self.velocity) = (self.pos, Vec3::ZERO);
        (self.flight, self.airborne, self.fear, self.warned_of) = (None, 0.0, 0.0, None);
        self.since_hit += TICK;
        self.in_nest = true;
    }
}

impl crate::Entities {
    /// The `Life::id` of each that has chicks. Those don't leave them.
    pub(crate) fn with_chicks(&self) -> HashSet<u32> {
        self.living().filter(|a| a.is_chick()).map(|a| a.life.mother).filter(|&id| id > 0).collect()
    }
}

/// One that hatched in a lair lies where its nest was, beside its mother.
pub(crate) fn lair_of_young(nests: &[Nest], life: &Life, lair: Lair) -> Lair {
    let is_its = |n: &&Nest| life.mother > 0 && n.mother == life.mother;
    let nest = nests.iter().find(is_its).and_then(|n| n.place);
    Lair { at: nest.unwrap_or(lair.at), ..lair }
}

/// How far around a bird of this kind the place for its nest is, in blocks.
fn reach(kind: Kind) -> i32 {
    if kind.nests() == Some(Site::Shore) { LOOKS_ASHORE } else { LOOKS }
}

/// The middle of a nest, where a bird sits.
pub(crate) fn middle(p: IVec3) -> Point {
    Point::from(p.as_vec3() + Vec3::new(0.5, 0.06, 0.5))
}

impl World {
    fn is(&self, p: IVec3, what: impl Fn(Block) -> bool) -> bool {
        self.at(p).is_some_and(what)
    }

    /// Whether a place is loaded, and all chunks this far around it are like this.
    fn is_all_around(&self, at: Flat, reach: i32, is_so: impl Fn(ChunkPos) -> bool) -> bool {
        let chunk = |p: Flat| ChunkPos::of_block(p.x.floor() as i32, p.z.floor() as i32);
        if !self.chunks.is_loaded(&chunk(at)) {
            return false;
        }
        // No wider apart than chunks.
        let steps = reach / SIZE + 1;
        let ways = (-steps..=steps).flat_map(|x| (-steps..=steps).map(move |z| IVec2::new(x, z)));
        ways.map(|way| at + way.as_vec2() * reach as f32 / steps as f32).all(|p| is_so(chunk(p)))
    }

    /// Whether a place is loaded, and all land this far around it has the snow it should have, or won't get it.
    fn is_there_around(&self, at: Flat, reach: i32) -> bool {
        self.is_all_around(at, reach, |pos| self.is_snowed_if_ever(pos))
    }

    /// A free place for a nest in a column, once that has the snow it should.
    fn nest_site(&self, site: Site, x: i32, z: i32) -> Option<IVec3> {
        if !self.is_snowed(ChunkPos::of_block(x, z)) {
            return None;
        }
        let free = |p: IVec3| self.is(p, |b| b == Block::Air);
        let ground = self.ground(x, z)?;
        let p = IVec3::new(x, ground + 1, z);
        let on_ground = || free(p) && free(p + IVec3::Y) && self.is(p - IVec3::Y, Block::is_soft_ground);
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
                free(p) && sturdy && FLAT_SIDES.iter().any(|&side| in_tree(p + side))
            }),
            Site::Treetop => {
                let top = self.treetop(Vec2::new(x as f32 + 0.5, z as f32 + 0.5).into())?.floor().as_ivec3();
                (free(top) && self.is(top - IVec3::Y, |b| b.is_solid() && !b.is_shed())).then_some(top)
            }
            // See `lair_site`.
            Site::Lair => None,
        }
    }

    /// A place for a bird's nest around here, away from `others`, and as far from players as it `keeps`, if there's any.
    pub(crate) fn place_for_nest(
        &self,
        kind: Kind,
        at: Flat,
        others: &[IVec3],
        players: &[Point],
        keeps: Keeps,
        random: &mut Random,
    ) -> Option<IVec3> {
        let site = kind.nests()?;
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let mut by_player = None;
        let mut fits = |p: &IVec3| {
            let at = middle(*p);
            if others.iter().any(|o| middle(*o).distance(at) <= APART) {
                return false;
            }
            let far = if keeps == Keeps::Unseen { TURNS_UP } else { SHUNS_PLAYER };
            let is_away = players.iter().all(|p| at.distance(*p) > far);
            if keeps == Keeps::AwayIfItCan && !is_away {
                by_player.get_or_insert(*p);
            }
            is_away
        };
        if site == Site::Treetop {
            let mut trees = self.trees_around(x, z, reach(kind));
            // The highest is best.
            trees.retain(|t| kind != Kind::Owl || raptors::is_old(t));
            trees.sort_by_rank(|t| -(t.y + t.height));
            return trees.iter().filter_map(|t| self.nest_site(site, t.x, t.z)).find(&mut fits).or(by_player);
        }
        let reach = reach(kind);
        let side = 2 * reach + 1;
        let first = (random.next() * (side * side) as f32) as i32;
        let columns = (0..side * side).map(|i| (first + i * STRIDE) % (side * side));
        let ways = columns.map(|i| IVec2::new(i % side - reach, i / side - reach));
        let columns = ways.filter(|way| way.length_squared() <= reach * reach).map(|way| at + way.as_vec2());
        columns
            .filter_map(|at| self.nest_site(site, at.x.floor() as i32, at.z.floor() as i32))
            .find(&mut fits)
            .or(by_player)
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

    /// Take away the snow in and over a cell.
    fn shovel_out(&mut self, p: IVec3) {
        let deep = (0..).map(|y| p + IVec3::Y * y).take_while(|&p| self.is(p, Block::is_snow)).count() as i32;
        (0..deep).rev().for_each(|y| self.set_snow(p + IVec3::Y * y, Block::Air));
    }

    /// Put a nest somewhere, or take it away, loaded or not.
    fn show_nest(&mut self, p: IVec3, nest: Option<Block>) {
        // A bed is someone's, and stays.
        let is_bed = self.at(p).is_some_and(Block::is_small_bed);
        let block = nest.unwrap_or_else(|| if is_bed { Block::SmallBed } else { self.left_without(p) });
        self.set_snow(p, block);
        self.log_change(p, false);
    }
}

impl Sim {
    /// A place for a dragon's nest.
    fn place_in_lair(&self, nest: &Nest) -> Option<IVec3> {
        // Any other peak that is near is not its own.
        let lair = self.world.land.lair_near(nest.pos, 16.0).or_else(|| {
            let mother = self.entities.living().find(|a| a.life.id == nest.mother);
            mother.and_then(|m| m.lair)
        })?;
        self.world.lair_site(&self.world.raised(lair))
    }

    /// See to all nests, and which birds near players have one.
    pub(crate) fn tick_nests(&mut self) {
        // Which eggs were in those that broke goes by whose nests they were.
        self.drop_broken();
        for p in std::mem::take(&mut self.animals.ecology.old_nests) {
            if self.world.at(p).is_none_or(Block::holds_eggs) {
                self.world.show_nest(p, None);
            }
        }
        let mut nests = std::mem::take(&mut self.animals.ecology.nests);
        let places: Vec<_> = nests.iter().filter_map(|n| n.place).collect();
        let mut may_look = true;
        nests.retain_mut(|nest| self.tick_nest(nest, &places, &mut may_look));
        // Those that doze sit on their eggs, even if they weren't when they fell asleep.
        let sits = |a: &&Animal| !a.is_chick() && (a.in_nest || a.dozes && a.nest.is_some());
        let sitting: Vec<_> = self.entities.living().filter(sits).collect();
        nests.iter_mut().filter(|n| self.keeps_warm(n, &sitting)).for_each(|n| n.warm_at = self.time);
        self.leave_ready_eggs(&mut nests);
        self.settle_in_beds(&mut nests);
        self.adopt_nests(&mut nests);
        let chicks = self.entities.animals.iter().filter(|a| a.is_nestling() && !a.is_dead());
        let (in_nest, on_ground): (Vec<_>, Vec<_>) = chicks.partition(|a| a.in_nest);
        let [in_nest, on_ground] =
            [in_nest, on_ground].map(|all| all.iter().map(|a| a.life.mother).collect::<HashSet<_>>());
        // The first that each has.
        let nest_of: HashMap<_, _> = nests.iter().rev().filter(|n| n.mother > 0).map(|n| (n.mother, n)).collect();
        for bird in self.entities.animals.iter_mut().filter(|a| a.kind.nests().is_some()) {
            let (id, chick) = (bird.life.id, bird.is_chick());
            // An empty nest is nothing to those whose chicks walk.
            let has_chicks = id > 0 && in_nest.contains(&id);
            let mother = if chick { bird.life.mother } else { id };
            let nest = nest_of.get(&mother).copied();
            let busy = |n: &&Nest| !n.built || !n.eggs.is_empty() || has_chicks;
            bird.nest = nest.filter(|n| chick || busy(n)).and_then(|n| n.place);
            bird.leads_chicks = on_ground.contains(&id) && id > 0 && bird.kind.nests_low();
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

    /// Let geese leave eggs that only wait for a bed for the gosling: tame ones for a bed of their own, or they could never
    /// sleep in it, and wild ones for good, or they could never go after their herd.
    fn leave_ready_eggs(&self, nests: &mut [Nest]) {
        let waits = |n: &&mut Nest| n.mother > 0 && n.eggs.iter().any(|egg| egg.tame) && !n.needs_warmth();
        for nest in nests.iter_mut().filter(waits) {
            let is_elsewhere = |bed: IVec3| nest.place.is_some_and(|p| !same(p, bed));
            let leaves = |a: &Animal| !a.life.tame || a.bed.is_some_and(is_elsewhere);
            if self.entities.living().any(|a| a.life.id == nest.mother && leaves(a)) {
                nest.mother = 0;
            }
        }
    }

    /// Eggs in a bed are for the goose that has it now, unless it has others.
    fn settle_in_beds(&mut self, nests: &mut [Nest]) {
        let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        for goose in all.iter_mut().filter(|a| a.life.tame && !a.is_dead() && !a.is_young()) {
            let Some(bed) = goose.bed else { continue };
            let Some(i) = nests.iter().position(|n| n.place.is_some_and(|p| same(p, bed))) else { continue };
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
        let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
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
                let is_near = a.kind == nest.kind && a.pos.distance(middle(p)) < tame::NEST_LEFT;
                is_near && has_none(a.life.id) && (a.bed.is_none() || nest.needs_warmth())
            };
            if let Some(goose) = tame.iter_mut().find(adopts) {
                nests[i].mother = ecology.name(&mut goose.life);
            }
        }
    }

    /// Look once for a place for a nest that has eggs already, and move it there. Looking everywhere takes long, so it waits
    /// until all of the land around is there with its snow, and only one nest `may_look` at a time. Returns whether there's
    /// a place, if it looked.
    fn find_place(&mut self, nest: &mut Nest, others: &[IVec3], may_look: &mut bool) -> Option<bool> {
        if !*may_look || !self.world.is_there_around(nest.pos, reach(nest.kind)) {
            return None;
        }
        *may_look = false;
        let players = self.entities.me.positions_up();
        let random = &mut self.around.animals.random;
        let place = self.around.world.place_for_nest(nest.kind, nest.pos, others, &players, Keeps::AwayIfItCan, random);
        if let Some(p) = place {
            (nest.place, nest.pos) = (place, middle(p).xz());
        }
        Some(place.is_some())
    }

    /// Give a nest without a place one: a dragon's, or one in a world from when those were laid first. If there's none, its
    /// eggs are gone. Returns whether there still is a nest.
    fn settle_nest(&mut self, nest: &mut Nest, others: &[IVec3], may_look: &mut bool) -> bool {
        if nest.kind.nests() == Some(Site::Lair) {
            nest.place = self.place_in_lair(nest);
            nest.pos = nest.place.map_or(nest.pos, |p| middle(p).xz());
            return true;
        }
        if self.find_place(nest, others, may_look) != Some(false) {
            return true;
        }
        self.animals.ecology.tally.note_some(nest.kind, Why::Taken, nest.take_all());
        false
    }

    /// Build one elsewhere that was only going to be here. If there's no place, its eggs are gone. Returns whether there
    /// still is a nest.
    fn move_nest(&mut self, nest: &mut Nest, from: IVec3, others: &[IVec3], may_look: &mut bool) -> bool {
        if nest.kind.nests() == Some(Site::Lair) {
            nest.place = None;
            return true;
        }
        let others: Vec<_> = others.iter().copied().filter(|p| !same(*p, from)).collect();
        if self.find_place(nest, &others, may_look) != Some(false) {
            return true;
        }
        self.animals.ecology.tally.note_some(nest.kind, Why::Taken, nest.take_all());
        false
    }

    /// Show a nest as it is. Returns whether there still is one.
    fn tick_nest(&mut self, nest: &mut Nest, others: &[IVec3], may_look: &mut bool) -> bool {
        let is_lair = nest.kind.nests() == Some(Site::Lair);
        let Some(p) = nest.place else {
            return self.settle_nest(nest, others, may_look);
        };
        let (Some(block), Some(under)) = (self.world.at(p), self.world.at(p - IVec3::Y)) else {
            nest.shown = false;
            return true;
        };
        let is_free = block.holds_eggs() || block.has_room() || is_lair && block.is_snow();
        if !under.is_solid() || !is_free || (nest.shown && !block.holds_eggs()) {
            if block.holds_eggs() {
                self.world.show_nest(p, None);
            }
            if !nest.built {
                return self.move_nest(nest, p, others, may_look);
            }
            nest.place = None;
            self.animals.ecology.tally.note_some(nest.kind, Why::Taken, nest.take_all());
            return false;
        }
        // If its mother is seen, she does it.
        let mother = self.entities.animals.iter().find(|a| a.life.id == nest.mother && !a.is_dead());
        let done = mother.is_none_or(|m| m.life.tame || m.is_at_nest(p));
        nest.built |= done;
        if !nest.built {
            return true;
        }
        let (eggs, seen) = (nest.looks(), block.eggs());
        if !nest.shown || seen.is_none_or(|seen| eggs < seen || (eggs > seen && done)) {
            if is_lair {
                self.world.shovel_out(p);
            }
            let in_bed = block.is_small_bed();
            self.world.show_nest(p, Some(if in_bed { Block::SmallBed.plus(eggs) } else { nest.kind.nest_with(eggs) }));
            nest.shown = true;
        }
        true
    }
}

impl Setting {
    /// What the eggs in a block here are, if there can be any in it: nests of all birds look the same.
    pub(crate) fn egg_in(&self, p: IVec3, block: Block) -> Option<Item> {
        let nest = self.animals.ecology.nests.iter().find(|n| n.place.is_some_and(|place| same(place, p)));
        block.laid().map(|egg| nest.and_then(|n| n.kind.egg()).unwrap_or(egg))
    }

    /// What a block here gives when it breaks, with the eggs of whose nest it is.
    pub(crate) fn with_its_eggs(&self, p: IVec3, block: Block, mut given: Vec<(Item, u32)>) -> Vec<(Item, u32)> {
        let egg = self.egg_in(p, block);
        given
            .iter_mut()
            .filter(|(item, _)| Some(*item) == block.laid())
            .for_each(|(item, _)| *item = egg.unwrap_or(*item));
        given
    }
}

impl Sim {
    /// Take the eggs out of a nest, which stays. Returns how many, and how many feathers were around them: geese pluck
    /// some to keep each warm.
    pub(crate) fn take_eggs(&mut self, p: IVec3) -> (u32, u32) {
        let Some(block) = self.world.at(p) else { return (0, 0) };
        let Some(eggs) = block.eggs() else { return (0, 0) };
        let mut feathers = 0;
        if let Some(nest) =
            self.around.animals.ecology.nests.iter_mut().find(|n| n.place.is_some_and(|place| same(place, p)))
        {
            feathers = if nest.kind == Kind::Goose { eggs.into() } else { 0 };
            self.around.animals.ecology.tally.note_some(nest.kind, Why::Taken, nest.take_all());
        }
        self.world.show_nest(p, Some(block.emptied()));
        (eggs.into(), feathers)
    }
}

impl Setting {
    /// What was in a nest or a bed that broke isn't there any more.
    pub(crate) fn lose_eggs(&mut self, p: IVec3) {
        let is_there = |n: &&mut Nest| n.place.is_some_and(|place| same(place, p));
        let Ecology { nests, tally, .. } = &mut self.animals.ecology;
        nests.iter_mut().filter(is_there).for_each(|n| tally.note_some(n.kind, Why::Taken, n.take_all()));
    }

    /// See to a bird's nest. Returns whether it's busy with that.
    pub(crate) fn tick_nesting(&mut self, bird: &mut Animal, tired: bool) -> bool {
        let Some(p) = bird.nest.filter(|_| !bird.is_chick()) else { return false };
        let at = middle(p);
        let distance = bird.pos.distance(at);
        if distance < IN {
            bird.until_flight -= bird.since_it_decided();
            if bird.until_flight > 0.0 || tired {
                bird.asleep = tired;
                bird.step(&self.world, Vec3::ZERO, false);
                bird.in_nest = true;
                return true;
            }
            return false;
        }
        bird.until_nest -= bird.since_it_decided();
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
}

impl Turn<'_> {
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
        goose.until_nest =
            (goose.until_nest - goose.since_it_decided()).min(if tired { TURNS_IN } else { f32::INFINITY });
        let is_there = goose.pos.distance(at) < IN;
        let random = &mut self.animals.random;
        if is_there && goose.until_nest <= 0.0 {
            goose.until_flight = random.between(SITS.0, SITS.1);
            goose.until_nest = goose.until_flight + random.between(RETURNS.0, RETURNS.1);
        }
        goose.until_flight = (goose.until_flight - goose.since_it_decided()).max(0.0);
        let sits = is_there && (tired || goose.until_flight > 0.0);
        if !sits && (is_there || goose.until_nest > 0.0) {
            return false;
        }
        if goose.hears_any(others).is_some() {
            return false;
        }
        if sits {
            (goose.asleep, goose.in_nest) = (tired, true);
            goose.step(&self.world, Vec3::ZERO, false);
            return true;
        }
        if self.finds_way(goose, Aim::Nest, (Through::Nothing, false), || PlaceSet::from_iter([p])) != Some(true) {
            return false;
        }
        goose.asleep = false;
        let wanted = goose.walk(&self.world, goose.heads_on(&self.world));
        goose.step(&self.world, wanted, goose.hops);
        true
    }
}

impl Setting {
    /// A chick sits in its nest, if that's still there. Returns whether it does.
    pub(crate) fn stays_in_nest(&self, chick: &mut Animal) -> bool {
        let is_there = |p: IVec3| self.world.is(p, Block::holds_eggs) && middle(p).distance(chick.pos) < IN;
        if !chick.is_nestling() || !chick.nest.is_some_and(is_there) {
            return false;
        }
        chick.nestle();
        chick.asleep = chick.kind.sleeps(self.hour(), chick.habit);
        true
    }
}

impl Sim {
    /// Whether it can be told by now if there's a place for a nest around here: all of the land is there, with its snow.
    /// At the edge of what's loaded, that's only once a player comes closer.
    pub(crate) fn knows_nest_sites(&self, kind: Kind, at: Flat) -> bool {
        self.world.is_all_around(at, reach(kind), |pos| self.world.is_snowed(pos))
    }

    /// Where a chick is that turns up here with its mother: in her nest, or in a new one if she has none here. `None` if
    /// there's no place for that, or a player would see it appear.
    pub(crate) fn nest_for_chick(&mut self, kind: Kind, mother: u32, at: Flat) -> Option<IVec3> {
        let players = self.entities.me.positions_up();
        let is_unseen = |p: IVec3| players.iter().all(|player| player.distance(middle(p)) >= TURNS_UP);
        let mut nests = std::mem::take(&mut self.animals.ecology.nests);
        let others: Vec<_> = nests.iter().filter_map(|n| n.place).collect();
        let is_here = |n: &Nest| n.place.is_some_and(|p| self.world.at(p).is_some());
        let nest = if let Some(i) = nests.iter().position(|n| n.mother == mother && is_here(n)) {
            Some(nests.remove(i))
        } else {
            nests.iter_mut().filter(|n| n.mother == mother).for_each(|n| n.mother = 0);
            let random = &mut self.around.animals.random;
            let place = self.around.world.place_for_nest(kind, at, &others, &players, Keeps::Unseen, random);
            place.map(|p| Nest { built: true, ..Nest::at(kind, mother, p) })
        };
        // Its block has to be there at once, or the chick would walk off.
        let nest = nest.and_then(|mut nest| self.tick_nest(&mut nest, &others, &mut false).then_some(nest));
        let place =
            nest.as_ref().and_then(|n| n.place).filter(|p| is_unseen(*p) && self.world.is(*p, Block::holds_eggs));
        nests.extend(nest);
        self.animals.ecology.nests = nests;
        place
    }
}

impl Setting {
    /// Where a dragon lives, given somewhere that it gets to from there.
    pub(crate) fn home_of(&self, life: &Life, at: Flat) -> Option<Lair> {
        let lair = self.world.land.lair_near(at, 2.0 * dragons::RANGE)?;
        Some(lair_of_young(&self.animals.ecology.nests, life, lair))
    }
}

impl Sim {
    /// Where one that just hatched is in its nest, if that's loaded.
    pub(crate) fn in_nest(&self, chick: &Newborn) -> Option<Point> {
        chick.kind.nests()?;
        // Not only its mother may have sat on it, and she may have another.
        let nests = &self.animals.ecology.nests;
        let is_mothers = |n: &&Nest| n.mother > 0 && n.mother == chick.life.mother;
        let nest = nests.iter().find(|n| n.pos.distance(chick.pos) < 0.1).or_else(|| nests.iter().find(is_mothers))?;
        let p = nest.place.filter(|p| self.world.is(*p, Block::holds_eggs))?;
        let there = self.entities.animals.iter().filter(|a| a.is_chick() && a.pos.distance(middle(p)) < IN).count();
        let aside = Vec2::from_angle(there as f32 * 2.1) * 0.13;
        Some(middle(p) + Vec3::new(aside.x, 0.0, aside.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EggOf;
    use crate::{Player, made};
    use std::sync::Arc;

    #[test]
    fn a_nest_gives_the_eggs_of_its_bird_whichever_way_it_breaks() {
        for (kind, egg) in [(Kind::Jay, EggOf::Jay), (Kind::Chaffinch, EggOf::Songbird), (Kind::Eagle, EggOf::Eagle)] {
            let ways: [fn(&mut Sim, IVec3); 3] = [
                |sim, p| {
                    let nest = sim.world.at(p).unwrap();
                    sim.turn().break_block(p, nest)
                },
                |sim, p| sim.turn().break_block(p - IVec3::Y, Block::Planks),
                |sim, p| {
                    sim.world.set(p, Block::Planks);
                    sim.tick_nests();
                },
            ];
            for (way, breaks) in ways.into_iter().enumerate() {
                let mut sim = made::sim(1, 1);
                sim.world.prepare(0, 0);
                let p = IVec3::Y * (made::GROUND + 20);
                sim.world.set(p - IVec3::Y, Block::Planks);
                sim.world.set(p, kind.nest_with(3));
                let mut nest = Nest::new(kind, 1, Flat::default());
                (nest.place, nest.eggs) = (Some(p), vec![Egg::default(); 3]);
                sim.animals.ecology.nests = vec![nest];
                breaks(&mut sim, p);
                let eggs = sim.entities.drops.iter().filter(|d| matches!(d.item, Item::Egg(_)));
                let lying: Vec<_> = eggs.map(|d| (d.item, d.batch.count)).collect();
                assert_eq!(lying, [(Item::Egg(egg), 3)], "{kind:?} {way}");
            }
        }
    }

    #[test]
    fn wild_chicks_of_all_birds_stay_in_their_nest_until_they_can_fly_or_it_is_gone() {
        for kind in Kind::ALL.into_iter().filter(|k| k.nests().is_some_and(|site| site != Site::Lair)) {
            let mut sim = made::sim(1, 1);
            sim.world.prepare(0, 0);
            let p = IVec3::Y * (made::GROUND + 20);
            sim.world.set(p, kind.nest_with(0));
            let mut chick = Animal::at(kind, Vec3::ZERO);
            chick.settle_in(p);
            chick.life = Life::born(1, false, None);
            assert!(sim.stays_in_nest(&mut chick) && chick.is_fed_in_nest(), "{kind:?}");
            let grown = Life { age: FLEDGES, ..chick.life };
            let tame = Life { tame: true, ..chick.life };
            for life in [grown, tame] {
                let mut other = chick.clone();
                other.life = life;
                assert!(!sim.stays_in_nest(&mut other), "{kind:?}");
            }
            sim.world.set(p, Block::Air);
            assert!(!sim.stays_in_nest(&mut chick), "{kind:?}");
        }
    }

    #[test]
    fn a_grouse_stays_with_chicks_on_the_ground_and_only_goes_to_a_nest_with_some_in_it() {
        for (in_nest, leads) in [(true, false), (false, true)] {
            let mut sim = made::sim(1, 1);
            let mut both = [(); 2].map(|_| Animal::at(Kind::Grouse, Vec3::ZERO));
            both[0].life.id = 1;
            (both[1].life, both[1].in_nest) = (Life::born(1, false, None), in_nest);
            sim.entities.animals = both.into();
            sim.world.prepare(0, 0);
            let p = IVec3::Y * (made::GROUND + 20);
            sim.world.set(p - IVec3::Y, Block::Planks);
            sim.animals.ecology.nests = vec![Nest { built: true, ..Nest::at(Kind::Grouse, 1, p) }];
            sim.tick_nests();
            let mother = &sim.entities.animals[0];
            assert_eq!((mother.leads_chicks, mother.nest), (leads, in_nest.then_some(p)));
        }
    }

    #[test]
    fn a_nest_that_is_picked_gives_the_eggs_of_its_bird() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        sim.entities.me.player.pitch = -1.5;
        let p = sim.target().unwrap().pos;
        sim.world.set(p, Kind::Eagle.nest_with(3));
        let mut nest = Nest::new(Kind::Eagle, 1, Flat::default());
        nest.place = Some(p);
        sim.animals.ecology.nests = vec![nest];
        [EggOf::Grouse, EggOf::Eagle].into_iter().for_each(|egg| _ = sim.entities.me.inventory.add(Item::Egg(egg), 1));
        sim.pick_block();
        assert_eq!(sim.entities.me.inventory.held(), Some(Item::Egg(EggOf::Eagle)));
    }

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
        let lair = Lair { at: home, age: 100.0 };
        // Or it'd pick all those of the world.
        world.land.have_lairs(vec![lair]);
        let mut sim = Sim::empty(world, Player::at(middle(home + IVec3::X * 60)));
        let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
        (dragon.life, dragon.lair) = (Life { id: 1, ..Life::aged(lair.age) }, Some(lair));
        sim.entities.animals.push(dragon);
        let mut nest = Nest { eggs: vec![Egg::default(); 2], ..Nest::new(Kind::IceDragon, 1, lair.middle().xz()) };
        assert!((0..2).all(|_| sim.tick_nest(&mut nest, &[], &mut true)));
        let p = nest.place.expect("there's room");
        assert_eq!(
            (p.y, sim.world.at(p), sim.world.at(p + IVec3::Y)),
            (100, Some(Block::DragonNest1), Some(Block::Air))
        );
        let far = middle(p).distance(lair.middle());
        assert!(far > sim.entities.animals[0].size().0 / 2.0 + 0.5 && far < lair.beside() + 1.0, "{far}");

        // Its young lies there once it has hatched.
        let young = Life { age: 0.0, mother: 1, ..Life::default() };
        assert_eq!(lair_of_young(std::slice::from_ref(&nest), &young, lair).at, p);
        sim.animals.ecology.nests.push(nest);
        assert_eq!(sim.take_eggs(p), (1, 0));
        assert_eq!((sim.world.at(p), &sim.animals.ecology.nests[0].eggs[..]), (Some(Block::DragonNest), &[][..]));
    }

    #[test]
    fn a_grouse_finds_the_only_place_for_a_nest_unless_snow_lies_there() {
        let home = IVec3::new(8, 100, 8);
        let mut world = World::new(1, 2);
        ChunkPos::of_block(8, 8).within(2).into_iter().for_each(|pos| world.chunks.load(pos, Arc::default()));
        for (x, z) in (-20..=20).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            (1..=3).for_each(|down| world.set(home + IVec3::new(x, -down, z), Block::Dirt));
            world.set(home + IVec3::new(x, 0, z), Block::of_snow(3));
        }
        let p = home + IVec3::new(9, 0, -7);
        world.set(p + IVec3::X, Block::Shrub);
        world.set(p, Block::Air);
        let snowed: Vec<_> = world.chunks.loaded().copied().collect();
        let find = |world: &World, others: &[IVec3], players: &[Point]| {
            world.place_for_nest(Kind::Grouse, middle(home).xz(), others, players, Keeps::Away, &mut Random(1))
        };
        assert_eq!(find(&world, &[], &[]), None, "its snow isn't there yet");
        world.caught_up.extend(snowed);
        assert_eq!(find(&world, &[], &[]), Some(p));
        assert_eq!(find(&world, &[p + IVec3::Z * 3], &[]), None, "it's by another");
        assert_eq!(find(&world, &[], &[middle(p) + Vec3::X * 5.0]), None, "a player is near");
        let near = [middle(p) + Vec3::X * 5.0];
        let needed =
            world.place_for_nest(Kind::Grouse, middle(home).xz(), &[], &near, Keeps::AwayIfItCan, &mut Random(1));
        assert_eq!(needed, Some(p), "eggs that are there take it anyway");
        let seen = [middle(p) + Vec3::X * 15.0];
        let unseen = |world: &World| {
            world.place_for_nest(Kind::Grouse, middle(home).xz(), &[], &seen, Keeps::Unseen, &mut Random(1))
        };
        assert_eq!((find(&world, &[], &seen), unseen(&world)), (Some(p), None), "a player would see it appear");
        let other = home + IVec3::new(-4, 0, 4);
        world.set(other + IVec3::X, Block::Shrub);
        world.set(other, Block::Air);
        assert_eq!(unseen(&world), Some(other), "it looks on");
        world.set(other, Block::of_snow(3));
        world.set(p, Block::of_snow(1));
        assert_eq!(find(&world, &[], &[]), None, "snow lies there");
    }

    #[test]
    fn eggs_from_older_worlds_without_a_place_are_gone_if_there_is_none_once_all_of_the_land_is_there() {
        let mut sim = made::sim(1, 2);
        let at = sim.entities.me.player.pos.xz();
        let mut dead = Egg::default();
        dead.pass(false, DIES);
        // Nothing is there to hide beside.
        let mut nest = Nest { eggs: vec![Egg::default(), dead], ..Nest::new(Kind::Grouse, 1, at) };
        sim.world.caught_up.clear();
        assert!(sim.tick_nest(&mut nest, &[], &mut true) && nest.eggs.len() == 2, "its snow isn't there yet");
        sim.around.world.caught_up.extend(sim.around.world.chunks.loaded().copied());
        assert!(!sim.tick_nest(&mut nest, &[], &mut true) && nest.eggs.is_empty());
        let count = |why| sim.animals.ecology.tally.count(Kind::Grouse, why);
        assert_eq!([Why::Hatched, Why::Spoiled, Why::Taken].map(count), [0, 0, 2]);
        assert_eq!(sim.populations.waiting_for_room(Kind::Grouse).count(), 0, "no bird comes of them");
    }

    #[test]
    fn a_nest_whose_place_is_covered_before_it_is_built_moves_if_it_can_or_its_eggs_are_gone() {
        let mut sim = made::sim(1, 2);
        sim.around.world.caught_up.extend(sim.around.world.chunks.loaded().copied());
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 3;
        sim.world.set(p, Block::of_snow(8));
        let unbuilt = || Nest { eggs: vec![Egg::default()], ..Nest::at(Kind::Grouse, 1, p) };
        let taken = |sim: &Sim| sim.animals.ecology.tally.count(Kind::Grouse, Why::Taken);

        sim.world.set(p + IVec3::X * 4, Block::Shrub);
        let mut nest = unbuilt();
        assert!(sim.tick_nest(&mut nest, &[p], &mut true));
        let near = nest.place.expect("it's beside the shrub");
        assert!(near != p && middle(near).distance(middle(p)) < APART);

        sim.world.set(p + IVec3::X * 4, Block::Air);
        sim.world.caught_up.clear();
        let mut nest = unbuilt();
        assert!(sim.tick_nest(&mut nest, &[p], &mut true) && nest.eggs.len() == 1, "there may still be a place");
        sim.around.world.caught_up.extend(sim.around.world.chunks.loaded().copied());
        assert_eq!(taken(&sim), 0);
        assert!(!sim.tick_nest(&mut nest, &[p], &mut true));
        assert_eq!(taken(&sim), 1);

        let mut lair = Nest { kind: Kind::IceDragon, ..unbuilt() };
        sim.world.set(p, Block::Stone);
        assert!(sim.tick_nest(&mut lair, &[], &mut true) && lair.eggs.len() == 1, "a dragon looks again");
    }

    #[test]
    fn only_one_nest_looks_for_a_place_at_a_time_and_two_never_get_the_same() {
        let mut sim = made::sim(1, 2);
        sim.around.world.caught_up.extend(sim.around.world.chunks.loaded().copied());
        let at = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 4;
        sim.world.set(at, Block::Shrub);
        let nest = |mother| Nest { eggs: vec![Egg::default()], ..Nest::new(Kind::Grouse, mother, middle(at).xz()) };
        sim.animals.ecology.nests = vec![nest(1), nest(2)];
        for nests in [2, 1] {
            sim.tick_nests();
            let nests_now = &sim.animals.ecology.nests;
            assert_eq!((nests_now.len(), nests_now.iter().filter(|n| n.place.is_some()).count()), (nests, 1));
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
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 5;
        let nest = Nest { place: Some(p), eggs: vec![Egg::default()], ..Nest::new(Kind::Goose, 1, middle(p).xz()) };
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

    /// Whether there's a place for a nest around here in any column, looked for without `place_for_nest`.
    fn has_place(sim: &Sim, kind: Kind, at: Flat, others: &[IVec3]) -> bool {
        let (site, reach) = (kind.nests().unwrap(), if kind == Kind::Goose { LOOKS_ASHORE } else { LOOKS });
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let fits = |x: i32, z: i32| {
            let place = sim.world.nest_site(site, x, z).filter(|_| sim.world.is_snowed(ChunkPos::of_block(x, z)));
            place.map(middle).is_some_and(|p| {
                others.iter().all(|o| middle(*o).distance(p) > APART)
                    && sim.entities.me.player.pos.distance(p) > SHUNS_PLAYER
            })
        };
        if site == Site::Treetop {
            let trees = sim.world.trees_around(x, z, reach);
            return trees.iter().any(|t| (kind != Kind::Owl || raptors::is_old(t)) && fits(t.x, t.z));
        }
        let mut ways = (-reach..=reach).flat_map(|x| (-reach..=reach).map(move |z| IVec2::new(x, z)));
        ways.any(|way| way.length_squared() <= reach * reach && fits(x + way.x, z + way.y))
    }

    /// Whether birds that have a place for a nest near them have young, and those without don't, in the whole game, with
    /// many well-fed grouse and jays and no other animals. `share` is how many spots all over the land have a place near for
    /// each kind. New eggs are a quarter of a day from hatching, if they're kept warm.
    /// `SEED=1 FROM=12 DAYS=0.5 cargo test --release report_laying -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_laying() {
        let number_of = |name: &str, or: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
        let radius = number_of("RADIUS", 6.0) as i32;
        let mut sim = Sim::new(number_of("SEED", 1.0) as u32, radius);
        sim.time = number_of("FROM", 12.0) * DAY;
        // With the snow there is by then.
        sim = Sim::load(&sim.save(), radius).unwrap();
        sim.goes_on = true;
        while !sim.world.is_settled() {
            sim.stream();
        }
        sim.entities.animals.clear();
        sim.animals.ecology.nests.clear();
        let (home, far) = (sim.entities.me.player.pos.xz(), (radius - 2) * SIZE);
        let along = || (-far..=far).step_by(10);
        let spots = along().flat_map(|x| along().map(move |z| Vec2::new(x as f32, z as f32)));
        let spots: Vec<Flat> = spots.map(|way| home + way).collect();
        for kind in Kind::ALL.into_iter().filter(|k| k.nests().is_some_and(|site| site != Site::Lair)) {
            let with = spots.iter().filter(|at| has_place(&sim, kind, **at, &[])).count();
            println!("share {} {with} of {}", kind.name().replace(' ', "_"), spots.len());
        }
        const KINDS: [Kind; 2] = [Kind::Grouse, Kind::Jay];
        for (i, at) in spots.iter().enumerate() {
            let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
            let Some(ground) = sim.world.ground(x, z) else { continue };
            let mut bird = Animal::at(KINDS[i % 2], at.with_y(ground as f32 + 1.0));
            bird.life.id = sim.animals.ecology.name(&mut bird.life);
            sim.entities.animals.push(bird);
        }
        let birds: HashSet<u32> = sim.entities.animals.iter().map(|a| a.life.id).collect();
        // By kind, then without and with a place: how often a bird was looked at, eggs laid, and chicks.
        let mut counts = [[[0; 3]; 2]; 2];
        let mut laid: HashMap<u32, (usize, bool)> = HashMap::default();
        // Who had a nest with a place already.
        let mut settled: HashSet<u32> = HashSet::default();
        let steps = (number_of("DAYS", 0.5) * DAY * f64::from(crate::TICK_RATE)) as u32;
        for step in 0..steps {
            sim.heal();
            sim.tick(&crate::Input::default());
            let nests = &sim.animals.ecology.nests;
            let places: Vec<_> = nests.iter().filter_map(|n| n.place).collect();
            let of = |kind: Kind| KINDS.iter().position(|k| *k == kind);
            for bird in sim.entities.animals.iter().filter(|a| birds.contains(&a.life.id)) {
                let (kind, id) = (of(bird.kind).unwrap(), bird.life.id);
                let nest = nests.iter().find(|n| n.mother == id);
                let eggs = nest.map_or(0, |n| n.eggs.len());
                let others = || places.iter().copied().filter(|p| nest.and_then(|n| n.place) != Some(*p));
                let is_with = || {
                    settled.contains(&id) || has_place(&sim, bird.kind, bird.pos.xz(), &others().collect::<Vec<_>>())
                };
                let before = laid.get(&id).copied();
                if eggs > before.map_or(0, |b| b.0) {
                    let with = before.filter(|b| b.0 > 0).map_or_else(is_with, |b| b.1);
                    counts[kind][usize::from(with)][1] += eggs - before.map_or(0, |b| b.0);
                    laid.insert(id, (eggs, with));
                } else if let Some(b) = laid.get_mut(&id) {
                    b.0 = eggs;
                }
                if step % (steps / 8) == 0 {
                    counts[kind][usize::from(is_with())][0] += 1;
                }
            }
            settled = nests.iter().filter(|n| n.place.is_some()).map(|n| n.mother).collect();
            for chick in sim.entities.animals.iter().filter(|a| !birds.contains(&a.life.id) && a.life.mother > 0) {
                if let (Some(kind), Some((_, with))) = (of(chick.kind), laid.get(&chick.life.mother)) {
                    counts[kind][usize::from(*with)][2] += 1;
                }
            }
            // Only the first ones stay, and they're always well.
            sim.entities.animals.retain(|a| birds.contains(&a.life.id));
            for bird in &mut sim.entities.animals {
                (bird.food, bird.health) = (0.95, bird.kind.health());
                bird.life.rested = bird.kind.species().young.every;
            }
            for egg in sim.animals.ecology.nests.iter_mut().flat_map(|n| &mut n.eggs) {
                egg.warmed = egg.warmed.max(HATCHES - 0.25 * DAY);
            }
        }
        for (kind, counts) in KINDS.iter().zip(counts) {
            for (what, [seen, eggs, chicks]) in ["without", "with"].iter().zip(counts) {
                println!("nests {} {what} place: {seen} seen, {eggs} eggs, {chicks} chicks", kind.name());
            }
        }
    }
}
