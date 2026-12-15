//! Birds' nests, and the chicks in them. Nests and eggs are part of the populations in `ecology`: a bird that's fat
//! enough lays an egg, and if its mother lives and nobody takes it, it hatches.
//!
//! Where a nest is exactly is only found once that's loaded. Its block isn't saved: it's put there again.

use crate::Flat;
use crate::Point;
use crate::animals::{Animal, Kind};
use crate::ecology::Roamer;
use crate::places::same;
use crate::raptors;
use crate::senses::Creature;
use crate::species::{Eggs, Site};
use crate::young::Life;
use crate::{Block, ChunkPos, DAY, Sim, TICK, World};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};

/// The most eggs in a nest.
pub const CLUTCH: u8 = 4;
/// Seconds that an egg takes to hatch, and after which it's gone if it didn't.
pub const HATCHES: f64 = 1.25 * DAY;
pub(crate) const SPOILS: f64 = 3.0 * DAY;
/// How many days old chicks are that get to fly, and how long those that leave the nest at once are in it.
pub const FLEDGES: f32 = 1.5;
const JUST_HATCHED: f32 = 0.15;
/// Seconds between a bird's visits to its nest, and that it stays.
const RETURNS: (f32, f32) = (40.0, 100.0);
const SITS: (f32, f32) = (25.0, 60.0);
/// The same until it's there to sleep.
const TURNS_IN: f32 = 15.0;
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

const SIDES: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

#[derive(Clone, PartialEq, Debug)]
pub struct Nest {
    /// Of the bird.
    pub kind: Kind,
    /// What its mother is known by: see `Life`.
    pub mother: u32,
    /// Its x and z, or about where it'll be, and its cell, once that's known.
    pub pos: Flat,
    pub place: Option<IVec3>,
    /// Whether it's more than a place.
    pub built: bool,
    /// When each egg in it was laid.
    pub eggs: Vec<f64>,
    /// Whether its block is in the world.
    pub(crate) shown: bool,
}

impl Nest {
    pub fn new(kind: Kind, mother: u32, pos: Flat) -> Self {
        Self { kind, mother, pos, place: None, built: false, eggs: Vec::new(), shown: false }
    }

    /// How many eggs are seen in it.
    fn looks(&self) -> u8 {
        self.eggs.len().min(CLUTCH.into()) as u8
    }
}

impl Block {
    /// How many eggs are in it, if it's a nest.
    pub fn eggs(self) -> Option<u8> {
        (self as u8).checked_sub(Block::Nest as u8).filter(|&eggs| eggs <= CLUTCH)
    }

    pub fn is_nest(self) -> bool {
        self.eggs().is_some()
    }

    fn of_nest(eggs: u8) -> Self {
        Self::ALL[usize::from(Block::Nest as u8 + eggs.min(CLUTCH))]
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

    /// Whether its chicks stay in the nest, and don't walk after their mother.
    fn chicks_stay(self) -> bool {
        matches!(self.nests(), Some(Site::Branch | Site::Treetop))
    }

    /// Whether one is a chick, which can't fly yet.
    pub(crate) fn is_chick(self, life: &Life) -> bool {
        self.nests().is_some() && life.age < FLEDGES
    }
}

impl Roamer {
    /// Whether it's a chick that's in its nest.
    fn nestles(&self) -> bool {
        let until = if self.kind.chicks_stay() { FLEDGES } else { JUST_HATCHED };
        self.kind.nests().is_some() && self.life.age < until
    }
}

impl Animal {
    pub fn is_chick(&self) -> bool {
        self.kind.is_chick(&self.life)
    }

    /// Stay in a nest for a tick.
    fn nestle(&mut self) {
        (self.previous_pos, self.velocity) = (self.pos, Vec3::ZERO);
        (self.flight, self.airborne, self.fear, self.warned_of) = (None, 0.0, 0.0, None);
        self.since_hit += TICK;
        self.in_nest = true;
    }
}

/// The middle of a nest, where a bird sits.
fn middle(p: IVec3) -> Point {
    Point::from(p.as_vec3() + Vec3::new(0.5, 0.06, 0.5))
}

impl World {
    fn is(&self, p: IVec3, what: impl Fn(Block) -> bool) -> bool {
        self.at(p).is_some_and(what)
    }

    /// A free place for a nest in a column.
    fn nest_site(&self, site: Site, x: i32, z: i32) -> Option<IVec3> {
        let free = |p: IVec3| self.is(p, |b| b == Block::Air);
        let ground = self.ground(x, z)?;
        let p = IVec3::new(x, ground + 1, z);
        let on_ground = || free(p) && free(p + IVec3::Y) && self.is(p - IVec3::Y, Block::is_soft_ground);
        let in_tree = |p: IVec3| self.is(p, |b| b.is_leaves() || b.is_log());
        match site {
            Site::Ground => {
                // Hidden beside something.
                let hides = |b: Block| b.is_log() || b.is_bush() || b == Block::Shrub;
                (on_ground() && SIDES.iter().any(|&side| self.is(p + side, hides))).then_some(p)
            }
            Site::Shore => {
                let wet = |d: IVec3| (0..=2).any(|down| self.is(p + d - IVec3::Y * down, Block::is_water));
                let by_water = || SIDES.iter().any(|&side| (1..=ASHORE).any(|i| wet(side * i)));
                (on_ground() && by_water()).then_some(p)
            }
            // Against the rest of the tree.
            Site::Branch => (ground + ON_BRANCH.0..=ground + ON_BRANCH.1).map(|y| p.with_y(y)).find(|&p| {
                let branch = p - IVec3::Y;
                let sturdy = self.is(branch, |b| b.is_leaves() && !b.is_shed()) && in_tree(branch);
                free(p) && sturdy && SIDES.iter().any(|&side| in_tree(p + side))
            }),
            Site::Treetop => {
                let top = self.treetop(Vec2::new(x as f32 + 0.5, z as f32 + 0.5).into())?.floor().as_ivec3();
                (free(top) && self.is(top - IVec3::Y, |b| b.is_solid() && !b.is_shed())).then_some(top)
            }
        }
    }

    /// Put a nest somewhere, or take it away, loaded or not.
    fn show_nest(&mut self, p: IVec3, eggs: Option<u8>) {
        let block = eggs.map_or_else(|| self.left_without(p), Block::of_nest);
        self.set_snow(p, block);
        self.log_change(p, false);
    }
}

impl Sim {
    /// A place for a nest.
    fn find_place(&mut self, nest: &Nest, others: &[IVec3]) -> Option<IVec3> {
        let site = nest.kind.nests()?;
        let (x, z) = (nest.pos.x.floor() as i32, nest.pos.y.floor() as i32);
        self.world.chunk(ChunkPos::of_block(x, z))?;
        let players = self.positions();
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
            if self.world.at(p).is_none_or(Block::is_nest) {
                self.world.show_nest(p, None);
            }
        }
        let mut nests = std::mem::take(&mut self.animals.ecology.nests);
        let places: Vec<_> = nests.iter().filter_map(|n| n.place).collect();
        nests.retain_mut(|nest| self.tick_nest(nest, &places));
        let chicks = self.animals.all.iter().filter(|a| a.is_chick() && !a.is_dead());
        let chicks: Vec<_> = chicks.map(|a| a.life.mother).collect();
        for bird in self.animals.all.iter_mut().filter(|a| a.kind.nests().is_some()) {
            let (id, chick) = (bird.life.id, bird.is_chick());
            let has_chicks = id > 0 && chicks.contains(&id);
            let mother = if chick { bird.life.mother } else { id };
            let nest = nests.iter().find(|n| n.mother == mother);
            let busy = |n: &&Nest| !n.built || !n.eggs.is_empty() || (has_chicks && bird.kind.chicks_stay());
            bird.nest = nest.filter(|n| chick || busy(n)).and_then(|n| n.place);
            bird.leads_chicks = has_chicks && !bird.kind.chicks_stay();
        }
        self.animals.ecology.nests = nests;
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
        let is_free = block.is_nest() || !block.is_solid() && !block.is_water() && block.torch().is_none();
        if !under.is_solid() || !is_free || (nest.shown && !block.is_nest()) {
            if block.is_nest() {
                self.world.show_nest(p, None);
            }
            // What was only going to be there is built elsewhere.
            nest.place = None;
            return !nest.built;
        }
        // If its mother is seen, she does it.
        let mother = self.animals.all.iter().find(|a| a.life.id == nest.mother && !a.is_dead());
        let done = mother.is_none_or(|m| m.life.tame || m.pos.distance(middle(p)) < IN);
        nest.built |= done;
        if !nest.built {
            return true;
        }
        let (eggs, seen) = (nest.looks(), block.eggs());
        if !nest.shown || seen.is_none_or(|seen| eggs < seen || (eggs > seen && done)) {
            self.world.show_nest(p, Some(eggs));
            nest.shown = true;
        }
        true
    }

    /// Take the eggs out of a nest, which stays. Returns how many, and how many feathers were around them: geese pluck
    /// some to keep each warm.
    pub(crate) fn take_eggs(&mut self, p: IVec3) -> (u32, u32) {
        let Some(eggs) = self.world.at(p).and_then(Block::eggs) else { return (0, 0) };
        let mut feathers = 0;
        if let Some(nest) = self.animals.ecology.nests.iter_mut().find(|n| n.place.is_some_and(|place| same(place, p)))
        {
            feathers = if nest.kind == Kind::Goose { eggs.into() } else { 0 };
            nest.eggs.clear();
        }
        self.world.show_nest(p, Some(0));
        (eggs.into(), feathers)
    }

    /// See to a bird's nest. Returns whether it's busy with that.
    pub(crate) fn tick_nesting(&mut self, bird: &mut Animal, tired: bool) -> bool {
        let Some(p) = bird.nest.filter(|_| !bird.is_chick()) else { return false };
        let at = middle(p);
        let distance = bird.pos.distance(at);
        if distance < IN {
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

    /// A chick sits in its nest, or is on the ground.
    pub(crate) fn tick_chick(&mut self, chick: &mut Animal, threats: &[Creature]) {
        let nest = chick.nest.filter(|p| self.world.is(*p, Block::is_nest) && middle(*p).distance(chick.pos) < IN);
        if chick.kind.chicks_stay() && nest.is_some() {
            chick.nestle();
            chick.asleep = chick.kind.sleeps(self.hour(), chick.habit);
            return;
        }
        chick.flight = None;
        self.tick_prey(chick, threats);
    }

    /// Where a chick is in its nest, if that's loaded.
    pub(crate) fn in_nest(&self, chick: &Roamer) -> Option<Point> {
        if !chick.nestles() {
            return None;
        }
        let nest = self.animals.ecology.nests.iter().find(|n| n.mother == chick.life.mother)?;
        let p = nest.place.filter(|p| self.world.is(*p, Block::is_nest))?;
        let there = self.animals.all.iter().filter(|a| a.is_chick() && a.pos.distance(middle(p)) < IN).count();
        let aside = Vec2::from_angle(there as f32 * 2.1) * 0.13;
        Some(middle(p) + Vec3::new(aside.x, 0.0, aside.y))
    }
}
