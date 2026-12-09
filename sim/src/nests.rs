//! Nests that birds build in spring, and the eggs they lay in them. How many eggs are in one is up to its block.

use crate::animals::{Animal, Kind};
use crate::climate::{Season, YEAR, season};
use crate::{Block, DAY, Sim, TICK, World};
use glam::{IVec3, Vec2, Vec3};

/// The most eggs in a nest.
pub const CLUTCH: u8 = 4;
/// Seconds between the eggs that a bird lays, and from the last until they hatch.
const LAYS: f64 = DAY / 12.0;
const HATCHES: f64 = DAY;
/// After this long, a nest has fallen apart, even if nobody was there in winter.
const LASTS: f64 = YEAR / 2.0;
/// Seconds between looking for a place for a nest, and between sitting in it.
const SEARCHES: (f32, f32) = (10.0, 40.0);
const RETURNS: (f32, f32) = (40.0, 100.0);
/// Seconds that a bird sits in it, and after which it's built, or has an egg in it.
const SITS: (f32, f32) = (20.0, 45.0);
const WORKS: f32 = 6.0;
/// How far a bird looks for a place, and for a nest without a bird, in blocks.
const LOOKS: f32 = 16.0;
const ADOPTS: f32 = 28.0;
/// How many places it considers.
const PLACES: u32 = 40;
/// How far apart nests are, and how far from the player one is begun, in blocks.
const APART: f32 = 10.0;
const SHUNS_PLAYER: f32 = 8.0;
/// How far over the ground nests in trees are, in blocks: the least and the most.
const IN_TREE: (i32, i32) = (2, 7);
/// Ticks between seeing to all of them.
const TICKS: u32 = 30;

const SIDES: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Nest {
    /// Of the bird.
    pub kind: Kind,
    pub built: f64,
    /// How many eggs were ever laid in it, and when the last one was.
    pub laid: u8,
    pub last_laid: f64,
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
    /// Whether its nest is on the ground, rather than in a tree.
    fn nests_on_ground(self) -> bool {
        self == Kind::Grouse
    }
}

impl World {
    /// A free place for a nest in a column.
    fn nest_site(&self, kind: Kind, x: i32, z: i32) -> Option<IVec3> {
        let ground = self.ground(x, z)?;
        let is = |p: IVec3, what: fn(Block) -> bool| self.at(p).is_some_and(what);
        if kind.nests_on_ground() {
            // Hidden beside something.
            let p = IVec3::new(x, ground + 1, z);
            let hides = |b: Block| b.is_log() || matches!(b, Block::Shrub | Block::BerryBush | Block::BareBush);
            let free = is(p, |b| b == Block::Air) && is(p - IVec3::Y, Block::is_soft_ground);
            return (free && SIDES.iter().any(|&side| is(p + side, hides))).then_some(p);
        }
        // On a branch, against the rest of the tree.
        let in_tree = |p: IVec3| is(p, |b| b.is_leaves() || b.is_log()) && !self.is_placed(p);
        (ground + IN_TREE.0..=ground + IN_TREE.1).map(|y| IVec3::new(x, y, z)).find(|&p| {
            let branch = p - IVec3::Y;
            is(p, |b| b == Block::Air)
                && is(branch, |b| b.is_leaves() && !b.is_shed())
                && in_tree(branch)
                && SIDES.iter().any(|&side| in_tree(p + side))
        })
    }

    /// Where a bird sits in a nest.
    fn in_nest(p: IVec3) -> Vec3 {
        p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)
    }
}

impl Sim {
    /// The nest that a bird takes over, or else a place for a new one.
    fn find_nest(&mut self, bird: &Animal) -> Option<IVec3> {
        let distance = |p: IVec3| World::in_nest(p).distance(bird.pos);
        let is_taken = |p: IVec3| self.animals.nesting.contains(&p);
        let old = self.nests.iter().filter(|(p, n)| n.kind == bird.kind && distance(**p) < ADOPTS && !is_taken(**p));
        if let Some((&p, _)) = old.min_by(|a, b| distance(*a.0).total_cmp(&distance(*b.0))) {
            return Some(p);
        }
        let player = self.player.pos;
        for _ in 0..PLACES {
            let random = &mut self.animals.random;
            let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU)) * random.between(2.0, LOOKS);
            let (x, z) = ((bird.pos.x + way.x).floor() as i32, (bird.pos.z + way.y).floor() as i32);
            let Some(p) = self.world.nest_site(bird.kind, x, z) else { continue };
            let at = World::in_nest(p);
            let mut others = self.nests.keys().chain(&self.animals.nesting);
            if at.distance(player) > SHUNS_PLAYER && others.all(|&o| World::in_nest(o).distance(at) > APART) {
                return Some(p);
            }
        }
        None
    }

    /// See to a bird's nest, if it's the time of year. Returns whether it's busy with that.
    pub(crate) fn tick_nesting(&mut self, bird: &mut Animal) -> bool {
        if self.season() != Season::Spring {
            bird.nest = None;
            return false;
        }
        // Destroyed, or there's something else where it was going to be.
        let is_fit = |b: Block| b.is_nest() || b == Block::Air;
        bird.nest = bird.nest.filter(|&p| self.world.at(p).is_some_and(is_fit));
        if let Some(p) = bird.nest
            && World::in_nest(p).distance(bird.pos) < 0.5
        {
            bird.until_flight -= TICK;
            if bird.until_flight > 0.0 {
                let before = bird.worked;
                bird.worked += TICK;
                if before < WORKS && bird.worked >= WORKS {
                    self.work_on_nest(bird.kind, p);
                }
                bird.asleep = false;
                bird.step(&self.world, Vec3::ZERO, false);
                return true;
            }
        }
        bird.until_nest -= TICK;
        if bird.until_nest > 0.0 {
            return false;
        }
        if bird.nest.is_none() {
            bird.nest = self.find_nest(bird);
            self.animals.nesting.extend(bird.nest);
        }
        let random = &mut self.animals.random;
        let Some(p) = bird.nest else {
            bird.until_nest = random.between(SEARCHES.0, SEARCHES.1);
            return false;
        };
        bird.until_nest = random.between(RETURNS.0, RETURNS.1);
        bird.worked = 0.0;
        let sits = random.between(SITS.0, SITS.1);
        self.fly_to(bird, World::in_nest(p), sits);
        true
    }

    /// Build it, or lay an egg.
    fn work_on_nest(&mut self, kind: Kind, p: IVec3) {
        let time = self.time;
        match self.world.at(p).and_then(Block::eggs) {
            // Nothing may have happened to what it's on.
            None if self.world.at(p - IVec3::Y).is_some_and(Block::is_solid) => {
                self.world.set(p, Block::Nest);
                self.nests.insert(p, Nest { kind, built: time, laid: 0, last_laid: time });
            }
            None => {}
            Some(eggs) => {
                let Some(nest) = self.nests.get_mut(&p) else { return };
                if nest.laid < CLUTCH && eggs < CLUTCH && time - nest.last_laid >= LAYS {
                    (nest.laid, nest.last_laid) = (nest.laid + 1, time);
                    self.world.set(p, Block::of_nest(eggs + 1));
                }
            }
        }
    }

    /// Eggs hatch, and nests fall apart in winter, or fall from what's gone.
    pub(crate) fn tick_nests(&mut self) {
        if !self.ticks.is_multiple_of(TICKS) {
            return;
        }
        let (world, time) = (&mut self.world, self.time);
        let winter = season(time) == Season::Winter;
        self.nests.retain(|&p, nest| {
            let (Some(block), Some(under)) = (world.at(p), world.at(p - IVec3::Y)) else { return true };
            let Some(eggs) = block.eggs() else { return false };
            if winter || time - nest.built > LASTS || !under.is_solid() {
                world.set(p, world.left_without(p));
                return false;
            }
            if eggs > 0 && time - nest.last_laid > HATCHES {
                world.set(p, Block::Nest);
            }
            true
        });
    }
}
