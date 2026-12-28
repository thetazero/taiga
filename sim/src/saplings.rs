//! All trees, and saplings. Those that were generated, that sprouted near full-grown trees and that were planted are the same:
//! there's a `Growing` for each that stands. They get higher by a block at a time, and leaves they lost grow back.

use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::forage::stumps_in;
use crate::generate::{GIANT_REACH, Species, Tree};
use crate::giants::{self, GOOD_SOIL, LEAST_GIANT, ROOM};
use crate::land::Made;
use crate::noise::{place_hash, place_hash01};
use crate::places::{PlaceSet, Places, same};
use crate::plants::TREE;
use crate::soil::BARELY;
use crate::torus::wrap;
use crate::{Block, DAY, FLAT_SIDES, Point, Sim, World};
use glam::{IVec3, Vec3};

/// They're brought up to date each time this many seconds passed.
const STEP: f64 = DAY / 2.0;
/// How many places in a chunk a seed falls on in that time. Few of them sprout.
const SEEDS: i32 = 4;
/// How far from a full-grown tree its seeds fall, in blocks.
const SEED_REACH: i32 = 8;
/// Saplings don't sprout this close to other trees, and full-grown trees don't grow this close to each other.
const SPROUT_APART: i32 = 3;
const APART: i32 = 2;
/// How much open sky there has to be around a sapling for it to sprout.
const SPROUTS: f32 = 0.6;
/// It has to be this warm in a `STEP`, of as warm as trees need it, for seeds to sprout and leaves to grow back.
const SPRINGLIKE: f32 = 0.5;
/// Trees don't get bigger while someone is this close to where their leaves and limbs reach, in blocks, and leaves don't grow
/// back this close to them.
const IN_THE_WAY: f32 = 1.5;
const BY_LEAVES: f32 = 2.5;
/// How likely a leaf that's gone is to grow back in a `STEP`, once there's something for it to grow on. Few are still
/// gone by autumn, however long the branch was.
const MENDS: f32 = 0.4;

/// After how many days that are as warm as trees need it a stump is gone, on average: about half a summer.
const ROTS: f32 = 6.0;

/// For how much of the time it takes to be as high as a generated young tree one is still a sapling.
const IS_SAPLING: f64 = 0.5;
/// Up to how high ones that still grow are slim, in blocks. Full-grown shapes look odd on lower ones.
const SLIM: i32 = 7;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Stage {
    Sapling,
    Young,
    Full,
    /// Only pines and larches with lots of room and good soil get there: see `giants`.
    Giant,
}

/// A tree, or a sapling.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Growing {
    /// The ground it stands on.
    pub ground: IVec3,
    /// What it'll be when it's full-grown.
    pub species: Species,
    pub stage: Stage,
    /// For how long it has grown, in seconds, as if it always had all it needs.
    pub age: f64,
    /// How high it got so far, in blocks. 0 if it's a sapling.
    pub height: i32,
    /// How high it'll be where it has all it needs. 0 if that's just as usual.
    pub most: i32,
}

/// How likely a stump is to be gone after a `STEP` in which it was this warm, of as warm as trees need it.
fn rots(warmth: f32) -> f32 {
    1.0 - (-warmth * (STEP / DAY) as f32 / ROTS).exp()
}

/// How many `STEP`s there have been by then.
pub(crate) fn steps(time: f64) -> i64 {
    (time / STEP) as i64
}

impl Block {
    pub fn is_sapling(self) -> bool {
        use Block::*;
        matches!(self, SpruceSapling | BirchSapling | PineSapling | LarchSapling)
    }

    /// Whether it can only be planted where there's enough soil for its roots.
    pub(crate) fn has_to_root(self) -> bool {
        self.is_sapling() || self.is_bush()
    }

    /// Whether trees and bushes grow on it.
    fn is_soil(self) -> bool {
        use Block::*;
        self.earth().is_some() || matches!(self, BogMoss | Peat)
    }

    /// Whether there may be roots in it, under soil.
    fn has_roots(self) -> bool {
        self.is_soil() || self.is_rock() || matches!(self, Block::Gravel | Block::Mud | Block::Clay)
    }

    /// Whether a tree's block can take the place of another.
    fn grows_over(self, old: Block) -> bool {
        if self.is_leaves() { old.has_room() } else { old.can_be_crushed() || old.is_leaves() }
    }
}

impl Species {
    /// What they're called in saves. The others are what those look like while they're young, or once they're giants.
    const GROWN: [(Species, &'static str); 6] = [
        (Species::Spruce, "spruce"),
        (Species::Birch, "birch"),
        (Species::Pine, "pine"),
        (Species::Larch, "larch"),
        (Species::BogSpruce, "bog"),
        (Species::Dead, "dead"),
    ];
    const LOOKS: [(Species, &'static str); 6] = [
        (Species::YoungSpruce, "young spruce"),
        (Species::YoungBirch, "young birch"),
        (Species::YoungPine, "young pine"),
        (Species::YoungLarch, "young larch"),
        (Species::GiantPine, "giant pine"),
        (Species::GiantLarch, "giant larch"),
    ];

    /// Of any, also of those that will be another.
    pub(crate) fn name(self) -> &'static str {
        let all = Self::GROWN.iter().chain(&Self::LOOKS);
        all.clone().find(|s| s.0 == self).expect("all of them have a name").1
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::GROWN.iter().chain(&Self::LOOKS).find(|s| s.1 == name).map(|s| s.0)
    }

    pub(crate) fn grown_name(self) -> &'static str {
        Self::GROWN.iter().find(|g| g.0 == self).map_or("spruce", |g| g.1)
    }

    pub(crate) fn grown_named(name: &str) -> Option<Self> {
        Self::GROWN.iter().find(|g| g.1 == name).map(|g| g.0)
    }

    /// What a full-grown one's seeds become. The rest have none.
    pub fn sapling(self) -> Option<Block> {
        Some(match self {
            Species::Spruce | Species::BogSpruce => Block::SpruceSapling,
            Species::Birch => Block::BirchSapling,
            Species::Pine => Block::PineSapling,
            Species::Larch => Block::LarchSapling,
            _ => return None,
        })
    }

    /// What a sapling becomes on that ground.
    fn of_sapling(sapling: Block, ground: Block) -> Option<Self> {
        Some(match sapling {
            Block::SpruceSapling if matches!(ground, Block::BogMoss | Block::Peat) => Species::BogSpruce,
            Block::SpruceSapling => Species::Spruce,
            Block::BirchSapling => Species::Birch,
            Block::PineSapling => Species::Pine,
            Block::LarchSapling => Species::Larch,
            _ => return None,
        })
    }

    /// What one looks like while it's small.
    fn young(self) -> Self {
        match self {
            Species::Spruce => Species::YoungSpruce,
            Species::Birch => Species::YoungBirch,
            Species::Pine => Species::YoungPine,
            Species::Larch => Species::YoungLarch,
            species => species,
        }
    }

    /// How many times as long as most it takes to grow.
    fn slowness(self) -> f64 {
        match self {
            Species::Birch => 0.75,
            Species::Spruce | Species::BogSpruce => 1.2,
            _ => 1.0,
        }
    }
}

impl Growing {
    /// Where it comes out of the ground.
    fn foot(&self) -> IVec3 {
        self.ground + IVec3::Y
    }

    fn column(&self) -> (i32, i32) {
        (self.ground.x, self.ground.z)
    }

    /// A tree that was just generated.
    fn generated(seed: u32, tree: &Tree) -> Self {
        let (species, stage) = match tree.species {
            Species::YoungSpruce => (Species::Spruce, Stage::Young),
            Species::GiantPine => (Species::Pine, Stage::Giant),
            Species::GiantLarch => (Species::Larch, Stage::Giant),
            species => (species, Stage::Full),
        };
        // Those that are full-grown are as high as they get.
        let most = if stage == Stage::Full { tree.height } else { 0 };
        let ground = tree.foot() - IVec3::Y;
        let growing = Self { ground, species, stage, age: 0.0, height: tree.height, most };
        let age = if stage == Stage::Giant {
            // Some still get higher.
            let (starts, highest) = (growing.age_at(seed, stage), growing.highest(seed));
            let part = f64::from(tree.height - LEAST_GIANT) / f64::from((highest - LEAST_GIANT).max(1));
            starts + (giants::DONE * growing.age_at(seed, Stage::Full) - starts) * part.clamp(0.0, 1.0)
        } else {
            growing.age_at(seed, stage)
        };
        Self { age, ..growing }
    }

    fn sapling(ground: IVec3, species: Species) -> Self {
        Self { ground, species, stage: Stage::Sapling, age: 0.0, height: 0, most: 0 }
    }

    /// The tree that it is, unless it's a sapling.
    pub(crate) fn tree(&self) -> Option<Tree> {
        if self.stage == Stage::Sapling {
            return None;
        }
        let IVec3 { x, y, z } = self.ground;
        let looks_young = self.stage == Stage::Young && self.height <= SLIM;
        let species = if looks_young { self.species.young() } else { self.grown() };
        Some(Tree { x, y, z, height: self.height, species })
    }

    /// What it is once it's as high as it gets at this stage.
    fn grown(&self) -> Species {
        self.species.giant().filter(|_| self.stage == Stage::Giant).unwrap_or(self.species)
    }

    /// How high it is halfway to being full-grown, like young trees that were generated.
    fn young_height(&self, seed: u32) -> i32 {
        let size = (place_hash(seed ^ 0x9120, self.ground.x, self.ground.z) % 256) as i32;
        match self.species {
            Species::BogSpruce => 3,
            Species::Larch => 5 + size % 2,
            _ => 4 + size % 3,
        }
    }

    /// How high it should be by now, if it's to be this high in the end. 0 is a sapling.
    fn height_by_now(&self, seed: u32, highest: i32) -> i32 {
        if self.stage == Stage::Giant {
            let (starts, full) = (self.age_at(seed, Stage::Giant), self.age_at(seed, Stage::Full));
            let part = ((self.age - starts) / (giants::DONE * full - starts)).clamp(0.0, 1.0);
            return LEAST_GIANT + (f64::from(highest - LEAST_GIANT) * part) as i32;
        }
        let young = self.young_height(seed).min(highest);
        let years = self.age / self.age_at(seed, Stage::Young);
        if years < IS_SAPLING {
            0
        } else if years < 1.0 {
            1 + (f64::from(young - 1) * (years - IS_SAPLING) / (1.0 - IS_SAPLING)) as i32
        } else {
            young + (f64::from(highest - young) * (years - 1.0).min(1.0)) as i32
        }
    }

    /// What it grows into next, if it's `now` blocks high and to be this high in the end. It gets higher by one at most,
    /// even when it's behind, and never lower.
    fn next(&self, seed: u32, now: i32, highest: i32) -> Option<Growing> {
        let height = self.height_by_now(seed, highest).clamp(now, now + 1);
        let is_full = self.stage == Stage::Full || (self.age >= self.age_at(seed, Stage::Full) && height >= highest);
        let stage = match height {
            0 => Stage::Sapling,
            _ if self.stage == Stage::Giant => Stage::Giant,
            _ if is_full => Stage::Full,
            _ => Stage::Young,
        };
        (height > now || stage != self.stage).then_some(Growing { stage, height, ..*self })
    }

    /// The giant that it is from now on, if it's old enough. It's a bit higher at once.
    fn as_giant(&self, seed: u32) -> Option<Growing> {
        let is_old = self.stage == Stage::Full && self.age >= self.age_at(seed, Stage::Giant);
        is_old.then_some(Growing { stage: Stage::Giant, height: self.height + 1, most: 0, ..*self })
    }

    /// How high it would get if it had all it needs.
    fn highest(&self, seed: u32) -> i32 {
        if self.most > 0 {
            return self.most;
        }
        let IVec3 { x, y, z } = self.ground;
        self.grown().height(seed, (place_hash(seed ^ 0x9120, x, z) % 256) as i32, (x, y, z)).max(4)
    }

    /// All of its blocks.
    pub(crate) fn blocks(&self, seed: u32) -> Places<IVec3, Block> {
        match self.tree() {
            Some(tree) => blocks_of(seed, &tree),
            None => self.species.sapling().into_iter().map(|block| (self.foot(), block)).collect(),
        }
    }

    /// How old it is when it gets to a stage, in seconds. Each grows at its own pace.
    fn age_at(&self, seed: u32, stage: Stage) -> f64 {
        let pace = 0.9 + 0.2 * f64::from(place_hash01(seed ^ 0x9121, self.ground.x, self.ground.z));
        f64::from(stage as u8) / 2.0 * self.species.slowness() * f64::from(TREE.days) * DAY * pace
    }
}

/// All the blocks of a tree.
pub(crate) fn blocks_of(seed: u32, tree: &Tree) -> Places<IVec3, Block> {
    let mut blocks = Places::default();
    tree.put(seed, &mut |x, y, z, block| {
        let old = blocks.entry(IVec3::new(x, y, z)).or_insert(block);
        if old.is_leaves() {
            *old = block;
        }
    });
    blocks
}

pub(crate) fn around(pos: ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (-1..=1).flat_map(move |x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)))
}

fn square(reach: i32) -> impl Iterator<Item = (i32, i32)> {
    (-reach..=reach).flat_map(move |x| (-reach..=reach).map(move |z| (x, z)))
}

impl World {
    pub(crate) fn growing_in(&self, x: i32, z: i32) -> Option<&Growing> {
        self.growing.get(&ChunkPos::of_block(x, z))?.iter().find(|g| same(g.column(), (x, z)))
    }

    /// The tree whose trunk is in a column, as long as it's there.
    pub(crate) fn tree_in(&self, x: i32, z: i32) -> Option<Tree> {
        // A client only knows them from afar.
        if self.chunks.is_told() {
            return self.land.tree_in(x, z);
        }
        let is_here = |t: &Tree| t.stems().any(|(stem_x, stem_z, _)| same((stem_x, stem_z), (x, z)));
        self.growing.get(&ChunkPos::of_block(x, z))?.iter().filter_map(Growing::tree).find(is_here)
    }

    /// The trees around a column that still stand, but for the one in it.
    pub(crate) fn trees_around(&self, x: i32, z: i32, reach: i32) -> Vec<Tree> {
        let near = |t: &Tree| wrap(t.x - x).abs().max(wrap(t.z - z).abs()) <= reach && !same((t.x, t.z), (x, z));
        let (from, to) = (ChunkPos::of_block(x - reach, z - reach), ChunkPos::of_block(x + reach, z + reach));
        let chunks = (from.x..=to.x).flat_map(|x| (from.z..=to.z).map(move |z| ChunkPos::new(x, z)));
        let all = chunks.filter_map(|pos| self.growing.get(&pos)).flatten();
        let all = all.filter_map(Growing::tree).filter(|t| near(t) && self.stands(t));
        // As they are from here, and in the same order whichever was there first.
        let mut all: Vec<_> = all.map(|t| Tree { x: x + wrap(t.x - x), z: z + wrap(t.z - z), ..t }).collect();
        all.sort_unstable_by_key(|t| (t.x, t.z));
        all
    }

    /// The trees in a chunk, loaded or not.
    pub(crate) fn trees_in_chunk(&self, pos: ChunkPos) -> Vec<Tree> {
        self.growing.get(&pos).into_iter().flatten().filter_map(Growing::tree).collect()
    }

    /// Where a tree has leaves, but for those of the trees around it.
    pub(crate) fn leaves_of(&self, tree: &Tree) -> PlaceSet<IVec3> {
        let others = self.trees_blocks_around(tree.x, tree.z, tree.species.reach());
        let blocks = blocks_of(self.land.tree_seed(), tree).into_iter();
        blocks.filter(|(p, b)| b.is_leaves() && !others.contains(p)).map(|(p, _)| p).collect()
    }

    /// Know of the trees in a chunk that was just generated.
    pub(crate) fn add_trees(&mut self, pos: ChunkPos, made: &Made) {
        let stands = |t: &&Tree| t.trunk().all(|p| made.chunk.at(p).is_log());
        let seed = self.seed();
        let trees: Vec<_> = made.trees.iter().filter(stands).map(|t| Growing::generated(seed, t)).collect();
        if !trees.is_empty() {
            self.growing.insert(pos, trees);
        }
    }

    pub(crate) fn add_growing(&mut self, growing: Growing) {
        let (x, z) = growing.column();
        self.forget_tree(x, z);
        if growing.stage != Stage::Sapling {
            self.unsurveyed.insert(ChunkPos::of_block(x, z));
        }
        self.growing.or_default(ChunkPos::of_block(x, z)).push(growing);
    }

    /// It's gone.
    pub(crate) fn forget_tree(&mut self, x: i32, z: i32) {
        let Some(growing) = self.growing_in(x, z).copied() else { return };
        let pos = ChunkPos::of_block(x, z);
        if growing.stage != Stage::Sapling {
            self.unsurveyed.insert(pos);
        }
        if let Some(all) = self.growing.get_mut(&pos) {
            all.retain(|g| !same(g.column(), (x, z)));
            if all.is_empty() {
                self.growing.remove(&pos);
            }
        }
    }

    /// Have the saplings in a chunk grow. Some may have been moved along with a house.
    pub(crate) fn root_saplings(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let cells = chunk.filled().filter(|(_, b)| b.is_sapling());
        let planted: Vec<_> = cells.map(|(i, b)| (Chunk::cell(pos, i), b)).collect();
        for (p, block) in planted {
            if self.growing_in(p.x, p.z).is_none() {
                let ground = p - IVec3::Y;
                let on = chunk.at(ground.with_y(ground.y.max(0)));
                let species = Species::of_sapling(block, on).expect("it's a sapling");
                self.add_growing(Growing::sapling(ground, species));
            }
        }
    }

    /// Let a chunk's trees catch up with how long they could have been growing, and its stumps rot.
    pub(crate) fn tend(&mut self, pos: ChunkPos) {
        let now = steps(self.time);
        // Where nothing ever was, it starts now.
        let from = *self.tended.or_insert(pos, now);
        if from < now {
            self.know_soils(&[pos]);
        }
        let mut springlike = Vec::new();
        let needs = TREE.at(self.ground_height(pos).as_ivec3());
        let mut stumps: Vec<_> =
            self.chunk(pos).filter(|_| from < now).into_iter().flat_map(|c| stumps_in(pos, c)).collect();
        for step in from + 1..=now {
            let soils = self.soils.get(&pos);
            let warmth = soils.map_or(0.0, |soils| soils.warmth((step - 1) as f64 * STEP, STEP, &needs));
            if warmth <= 0.0 {
                continue;
            }
            let seed = self.step_seed(step) ^ 0x5707;
            for p in stumps.extract_if(.., |p| place_hash01(seed, p.x, p.z) < rots(warmth)) {
                self.set(p, self.left_without(p));
            }
            if warmth >= SPRINGLIKE {
                springlike.push(step);
                self.sprout(pos, step);
            }
            for growing in self.growing.get(&pos).cloned().unwrap_or_default() {
                self.grow_tree(growing, warmth);
            }
        }
        self.mend(pos, &springlike);
        self.tended.insert(pos, now);
    }

    /// Have the leaves in a chunk that standing trees lost grow back, from the trunk out.
    fn mend(&mut self, pos: ChunkPos, steps: &[i64]) {
        if steps.is_empty() {
            return;
        }
        // There may still be snow in their place from before, when this catches up.
        let is_gone = |p: IVec3| self.at(p).is_some_and(|b| b == Block::Air || b.is_thin_snow() || b == Block::Snow);
        let mut gone = self.leaves_in(pos, is_gone);
        gone.sort_unstable_by_key(|(p, _)| (p.y, p.x, p.z));
        gone.dedup_by_key(|(p, _)| *p);
        for &step in steps {
            if gone.is_empty() {
                break;
            }
            let seed = self.step_seed(step);
            let mends = |(p, _): &mut (IVec3, Block)| {
                place_hash01(seed ^ 0x9122 ^ (p.y as u32) << 16, p.x, p.z) < MENDS && self.can_hold_leaves(*p)
            };
            // All at once, so it doesn't matter which is first.
            let back: Vec<_> = gone.extract_if(.., mends).collect();
            for (p, block) in back {
                self.grow_block(p, block);
            }
        }
    }

    /// Where the trees that stand have leaves in a chunk, of the cells that are looked for. Some may be there twice.
    fn leaves_in(&self, pos: ChunkPos, wanted: impl Fn(IVec3) -> bool) -> Vec<(IVec3, Block)> {
        let corner = IVec3::new(pos.x, 0, pos.z) * SIZE;
        let is_near = |t: &Tree| {
            let near = |v: i32| (-t.species.reach()..SIZE + t.species.reach()).contains(&v);
            near(wrap(t.x - corner.x)) && near(wrap(t.z - corner.z))
        };
        let trees = around(pos).flat_map(|pos| self.trees_in_chunk(pos));
        let mut leaves = Vec::new();
        for tree in trees.filter(|t| is_near(t) && self.stands(t)) {
            // Where one has both, there's a log, so nothing's missing.
            tree.put(self.land.tree_seed(), &mut |x, y, z, block| {
                let p = IVec3::new(x, y, z);
                if block.is_leaves() && ChunkPos::of_block(x, z) == pos && wanted(p) {
                    leaves.push((p, block));
                }
            });
        }
        leaves
    }

    /// Whether leaves could grow from what's beside a cell, with nobody in the way.
    fn can_hold_leaves(&self, p: IVec3) -> bool {
        let holds = |d: IVec3| self.at(p + d).is_some_and(|b| b.is_log() || b.is_leaves());
        let sides = FLAT_SIDES;
        // By an edge too, as in `structure`.
        let beside = || sides.into_iter().any(|side| (-1..=1).any(|y| holds(side + IVec3::Y * y)));
        let middle = p.as_vec3() + 0.5;
        (holds(IVec3::Y) || holds(IVec3::NEG_Y) || beside())
            && !self.bodies.iter().any(|body| body.distance(middle) < BY_LEAVES)
    }

    /// Let one of the chunks that are due catch up: the one that waits the longest.
    pub(crate) fn tend_some(&mut self) {
        let now = steps(self.time);
        let due = |(pos, at): &(&ChunkPos, &i64)| **at < now && self.is_snowed(**pos) && self.is_surrounded(**pos);
        let next = self.tended.iter().filter(due).min_by_key(|(pos, at)| (**at, pos.x, pos.z)).map(|(&pos, _)| pos);
        if let Some(pos) = next {
            self.tend(pos);
        }
    }

    /// What's random in a step of growing.
    pub(crate) fn step_seed(&self, step: i64) -> u32 {
        self.seed() ^ (step as u32).wrapping_mul(0x9E37_79B1)
    }

    /// Where the blocks of all trees are that may touch those of one in this column, which reach so far.
    pub(crate) fn trees_blocks_around(&self, x: i32, z: i32, reach: i32) -> PlaceSet<IVec3> {
        let touches = |t: &&Tree| (t.x - x).abs().max((t.z - z).abs()) <= reach + t.species.reach() + 1;
        let trees = self.trees_around(x, z, reach + GIANT_REACH + 1);
        trees.iter().filter(touches).flat_map(|t| blocks_of(self.land.tree_seed(), t).into_keys()).collect()
    }

    /// Seeds fall from full-grown trees.
    fn sprout(&mut self, pos: ChunkPos, step: i64) {
        let seed = self.step_seed(step);
        for i in 0..SEEDS {
            let random = |salt: u32| place_hash(seed ^ salt, pos.x * SIZE + i, pos.z * SIZE) as i32 & 0xFFFF;
            let (x, z) = (pos.x * SIZE + random(0x5EED) % SIZE, pos.z * SIZE + random(0x5EEE) % SIZE);
            let Some(chunk) = self.chunk(pos) else { return };
            let column = chunk.column(x, z);
            let is_over = |b: &Block| b.has_room() || b.is_leaves();
            let Some(y) = column.iter().rposition(|b| !is_over(b)) else { continue };
            let foot = IVec3::new(x, y as i32 + 1, z);
            if !self.can_root(foot) || !self.at(foot).is_some_and(Block::has_room) {
                continue;
            }
            if self.open_sky(foot + IVec3::Y * 2).is_none_or(|sky| sky < SPROUTS) {
                continue;
            }
            let crowded = square(SPROUT_APART).any(|(dx, dz)| {
                (-1..=2).any(|dy| {
                    let p = foot + IVec3::new(dx, dy, dz);
                    self.at(p).is_some_and(|b| b.is_sapling() || (b.is_log() && self.tree_at(p).is_some()))
                })
            });
            if crowded {
                continue;
            }
            let mut saplings = Vec::new();
            for tree in self.trees_around(x, z, SEED_REACH) {
                // Young ones look like full ones before they are.
                let grown = self.growing_in(tree.x, tree.z).filter(|g| g.stage >= Stage::Full);
                saplings.extend(grown.and_then(|g| g.species.sapling()));
            }
            // Not where they wouldn't grow.
            let ground = foot - IVec3::Y;
            saplings.retain(|&s| {
                let species = self.at(ground).and_then(|on| Species::of_sapling(s, on));
                species.is_some_and(|species| self.fit(species, ground, self.seed()) >= BARELY)
            });
            if saplings.is_empty() {
                continue;
            }
            let sapling = saplings[random(0x5EEF) as usize % saplings.len()];
            self.grow_block(foot, sapling);
            self.plant(foot, sapling);
        }
    }

    /// Whether a tree or a bush could grow from here.
    pub(crate) fn can_root(&self, foot: IVec3) -> bool {
        let below = |by: i32| self.at(foot - IVec3::Y * by);
        below(1).is_some_and(Block::is_soil) && below(2).is_some_and(Block::has_roots)
    }

    /// A sapling was put here.
    pub(crate) fn plant(&mut self, foot: IVec3, sapling: Block) {
        let ground = foot - IVec3::Y;
        if let Some(species) = self.at(ground).and_then(|on| Species::of_sapling(sapling, on)) {
            self.add_growing(Growing::sapling(ground, species));
            self.tended.or_insert(ChunkPos::of_block(foot.x, foot.z), steps(self.time));
        }
    }

    /// How well a kind of tree does on some ground: see `soil`.
    fn fit(&self, species: Species, ground: IVec3, seed: u32) -> f32 {
        let would_be = Growing::sapling(ground, species);
        species.fit(self.soil_for(species, ground, would_be.highest(seed)))
    }

    /// Let a tree grow for a `STEP` in which it was this warm, of as warm as it needs.
    pub(crate) fn grow_tree(&mut self, mut growing: Growing, warmth: f32) {
        let seed = self.seed();
        let (x, z) = growing.column();
        let before = growing.tree();
        let is_there = match &before {
            Some(tree) => self.stands(tree),
            None => self.at(growing.foot()) == growing.species.sapling(),
        };
        if !is_there {
            return self.forget_tree(x, z);
        }
        let now = before.as_ref().map_or(0, |t| t.height);
        let extra = self.extra(&growing);
        // Most are.
        if growing.stage >= Stage::Full && now >= growing.highest(seed) && extra == 0 {
            return;
        }
        let fit = self.fit(growing.grown(), growing.ground, seed);
        let grown = |highest: i32| growing.grown().grown(highest, fit);
        // What's higher already than most would be here may be so because of the room it had.
        let usual = Growing { most: 0, ..growing }.highest(seed);
        let height = grown(growing.highest(seed)).max(if extra > 0 { grown(usual) + extra } else { 0 });
        // Also one that the soil keeps lower than others.
        if growing.stage == Stage::Full && now >= height {
            return self.grow_giant(growing, warmth);
        }
        // Full-grown ones still get higher once others are gone, or the soil is better.
        if growing.stage != Stage::Full {
            if fit < BARELY {
                return;
            }
            // The soil only decides how high it gets.
            growing.age += self.ages(&growing, warmth);
        }
        let next = growing.next(seed, now, height).filter(|next| self.has_room(&growing, next));
        if let Some(next) = next {
            self.become_tree(&growing, next);
        } else {
            self.note_age(&growing);
        }
    }

    /// For how long one grew in a `STEP` in which it was this warm, in seconds, as if it had all it needs.
    fn ages(&self, growing: &Growing, warmth: f32) -> f64 {
        let sky = self.open_sky(growing.foot() + IVec3::Y * (growing.height + 2));
        STEP * f64::from(TREE.least(warmth, sky, 1.0))
    }

    fn note_age(&mut self, growing: &Growing) {
        if let Some(all) = self.growing.get_mut(&ChunkPos::of_block(growing.ground.x, growing.ground.z)) {
            all.iter_mut().filter(|g| same(g.column(), growing.column())).for_each(|g| g.age = growing.age);
        }
    }

    /// Let one that's as high as it gets grow toward being a giant for a `STEP`, if it can be one here.
    fn grow_giant(&mut self, mut growing: Growing, warmth: f32) {
        if growing.stage == Stage::Giant || !self.can_be_giant(&growing) {
            return;
        }
        let seed = self.seed();
        growing.age += self.ages(&growing, warmth);
        match growing.as_giant(seed).filter(|giant| self.has_room(&growing, giant)) {
            Some(giant) => self.become_tree(&growing, giant),
            None => self.note_age(&growing),
        }
    }

    /// How far it is from a tree to the nearest other one, up to `ROOM`, or 0 if not all of those are known.
    fn room(&self, tree: &Tree) -> i32 {
        let corners = [(-ROOM, -ROOM), (-ROOM, ROOM), (ROOM, -ROOM), (ROOM, ROOM)];
        if corners.iter().any(|(x, z)| self.at(IVec3::new(tree.x + x, tree.y, tree.z + z)).is_none()) {
            return 0;
        }
        giants::room(tree, self.trees_around(tree.x, tree.z, ROOM))
    }

    /// How much higher than usual one gets where it is, before it's a giant.
    fn extra(&self, growing: &Growing) -> i32 {
        let Some(giant) = growing.species.giant().filter(|_| growing.stage != Stage::Giant) else { return 0 };
        let Some(tree) = growing.tree() else { return 0 };
        let room = self.room(&tree);
        // Its soil is only looked at if that can make a difference.
        if giants::extra(room, 1.0) == 0 {
            return 0;
        }
        giants::extra(room, self.fit(giant, growing.ground, self.seed()))
    }

    /// Whether a tree has the room and the soil to be a giant, and level ground for a thick trunk.
    fn can_be_giant(&self, growing: &Growing) -> bool {
        let (Some(giant), Some(tree)) = (growing.species.giant(), growing.tree()) else { return false };
        let ground = growing.ground;
        let is_level = |(x, z): (i32, i32)| {
            let p = IVec3::new(x, ground.y, z);
            self.at(p).is_some_and(Block::is_soil) && self.at(p + IVec3::Y).is_some_and(|b| !b.is_ground())
        };
        giants::beside(ground.x, ground.z).into_iter().all(is_level)
            && self.room(&tree) >= ROOM
            && giants::gets_big(Growing { stage: Stage::Giant, most: 0, ..*growing }.highest(self.seed()))
            && self.fit(giant, ground, self.seed()) >= GOOD_SOIL
    }

    fn has_room(&self, from: &Growing, to: &Growing) -> bool {
        let Some(tree) = to.tree() else { return false };
        let middle = to.foot().as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        let close = tree.species.reach() as f32 + IN_THE_WAY;
        let in_the_way = |p: &Point| {
            let d = *p - middle.into();
            d.with_y(0.0).length() < close && (-3.0..tree.height as f32 + 3.0).contains(&d.y)
        };
        if self.bodies.iter().any(in_the_way) {
            return false;
        }
        let own = from.blocks(self.land.tree_seed());
        let free = |(p, block): (&IVec3, &Block)| {
            let Some(old) = self.at(*p) else { return false };
            // What someone built where it had leaves isn't its own.
            let is_own = || own.get(p) == Some(&old.without_cones().in_leaf());
            p.y < HEIGHT && (!block.is_log() || block.grows_over(old) || is_own())
        };
        let full = |t: &Tree| (t.species.sapling().is_some() || t.species.is_giant()) && t.height > 3;
        let crowded = || full(&tree) && self.trees_around(tree.x, tree.z, APART).iter().any(full);
        to.blocks(self.land.tree_seed()).iter().all(free) && !crowded()
    }

    fn become_tree(&mut self, from: &Growing, to: Growing) {
        let (x, z) = to.column();
        let (old, new) = (from.blocks(self.land.tree_seed()), to.blocks(self.land.tree_seed()));
        // Not the leaves of those around it.
        let others = self.trees_blocks_around(x, z, to.species.reach());
        let is_own = |world: &World, p: &IVec3, block: &Block| {
            world.at(*p).map(|b| b.without_cones().in_leaf()) == Some(*block) && !others.contains(p)
        };
        let own: Vec<_> = old.iter().filter(|(p, b)| is_own(self, p, b)).map(|(p, _)| *p).collect();
        self.add_growing(to);
        for &p in own.iter().filter(|p| !new.contains_key(p)) {
            self.grow_block(p, self.left_without(p));
            let above = p + IVec3::Y;
            if self.at(above).is_some_and(Block::is_snow) {
                self.grow_block(above, Block::Air);
            }
        }
        for (&p, &block) in &new {
            let Some(here) = self.at(p) else { continue };
            // The leaves that stay keep their cones.
            let stays = here.has_cones() && here.without_cones().in_leaf() == block;
            let floats = block.is_roots() && !self.at(p - IVec3::Y).is_some_and(Block::is_ground);
            if !stays && !floats && (own.contains(&p) || block.grows_over(here) || block.is_log()) {
                self.grow_block(p, block);
            }
        }
        if let Some(tree) = to.tree() {
            self.forage_on(&tree);
        }
    }

    /// Change a block because a tree grew.
    pub(crate) fn grow_block(&mut self, p: IVec3, block: Block) {
        let Some(old) = self.at(p) else { return };
        let block = self.left_by(p, self.in_season(p, block));
        // Water goes through thin logs, but not through whole ones. Few others matter to it, and there are many.
        if old.holds_water() || old.is_water() {
            self.touch_water(p, Some(old), block);
        }
        match old.snow() {
            Some((layers, _)) if old.is_thin_snow() && block.stands_in_snow() => self.bury(p, layers),
            _ if !block.stands_in_snow() => self.bury(p, 0),
            _ => {}
        }
        self.put(p, block);
        self.log_change(p, old.lit_differently(block));
        self.unsettle(p);
        self.drop_grass_top(p);
        self.lower_sticks(p);
    }
}

impl Sim {
    pub(crate) fn tick_trees(&mut self) {
        let players =
            self.everyone().filter(|p| !p.is_dead).map(|p| p.player.stands_at()).collect::<Vec<_>>().into_iter();
        let animals = self.animals.all.iter().map(|a| a.pos);
        self.world.bodies.clear();
        let boats = self.boats.iter().flat_map(|b| b.bodies()).map(|(_, body)| body.pos);
        let sleds = self.sleds.iter().map(|s| s.pos);
        self.world.bodies.extend(players.chain(animals).chain(sleds).chain(boats));
        self.world.tend_some();
    }

    /// Take away all the trees within so many blocks, for screenshots and tests.
    pub fn clear_trees(&mut self, x: i32, z: i32, reach: i32) {
        self.world.prepare(x, z);
        let now = steps(self.time);
        for pos in ChunkPos::of_block(x, z).within(2) {
            self.world.tended.or_insert(pos, now);
        }
        let mut trees = self.world.trees_around(x, z, reach);
        trees.extend(self.world.tree_in(x, z).filter(|t| self.world.stands(t)));
        for tree in trees.iter().filter(|t| wrap(t.x - x).pow(2) + wrap(t.z - z).pow(2) <= reach * reach) {
            self.world.take_away(tree);
        }
    }

    /// Have a tree of that kind grow here at once, for screenshots and tests. Returns whether it has room.
    pub fn grow_at(&mut self, ground: IVec3, sapling: Block, stage: Stage) -> bool {
        self.grow_to(ground, sapling, stage, 0)
    }

    /// The same, up to a height, or as high as it is at that stage if that's 0.
    pub fn grow_to(&mut self, ground: IVec3, sapling: Block, stage: Stage, height: i32) -> bool {
        let world = &mut self.world;
        world.grow_block(ground + IVec3::Y, sapling);
        world.plant(ground + IVec3::Y, sapling);
        let Some(from) = world.growing_in(ground.x, ground.z).copied() else { return false };
        if stage == Stage::Sapling {
            return true;
        }
        let seed = world.seed();
        let to = Growing { stage, age: from.age_at(seed, stage), ..from };
        let usual = if stage >= Stage::Full { to.highest(seed) } else { from.young_height(seed) };
        let to = Growing { height: if height > 0 { height } else { usual }, ..to };
        let has_room = (stage != Stage::Giant || to.grown().is_giant()) && world.has_room(&from, &to);
        if has_room {
            world.become_tree(&from, to);
        }
        has_room
    }

    /// The stage of the tree in a column, if there's one.
    pub fn stage_at(&self, x: i32, z: i32) -> Option<Stage> {
        self.world.growing_in(x, z).map(|g| g.stage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::YEAR;

    const SEED: u32 = 5;

    fn growing(species: Species, x: i32) -> Growing {
        Growing::sapling(IVec3::new(x, 60, 0), species)
    }

    /// In the light, until it's full-grown: how high it is after each step.
    fn grow(mut tree: Growing, highest: i32) -> Vec<i32> {
        let mut heights = vec![tree.height];
        while tree.stage != Stage::Full {
            tree.age += STEP;
            tree = tree.next(SEED, tree.height, highest).unwrap_or(tree);
            heights.push(tree.height);
            assert!(heights.len() < 1000);
        }
        heights
    }

    #[test]
    fn only_trunks_break_what_is_worth_having() {
        for (old, log, leaves) in [
            (Block::Shrub, true, true),
            (Block::LooseDirt, true, true),
            (Block::CopperNugget, true, false),
            (Block::WildFlax, true, false),
            (Block::Planks, false, false),
        ] {
            let over = [Block::SpruceLog, Block::SpruceLeaves].map(|b| b.grows_over(old));
            assert_eq!(over, [log, leaves], "{old:?}");
        }
    }

    #[test]
    fn trees_get_higher_by_a_block_at_a_time_and_in_time() {
        for (species, _) in Species::GROWN.into_iter().filter(|(species, _)| species.sapling().is_some()) {
            for x in 0..20 {
                let tree = growing(species, x);
                let highest = tree.highest(SEED);
                let heights = grow(tree, highest);
                assert!(heights.windows(2).all(|h| (h[0]..=h[0] + 1).contains(&h[1])), "{species:?} {heights:?}");
                assert_eq!(heights.last(), Some(&highest));
                let at = |stage| (tree.age_at(SEED, stage) / STEP).ceil() as usize;
                assert_eq!(heights[at(Stage::Young) * 2 / 5], 0, "{species:?} is still a sapling");
                assert!(heights[at(Stage::Young)] >= tree.young_height(SEED) - 1, "{species:?} {heights:?}");
                assert!(heights.len() <= at(Stage::Full) + 3, "{species:?} {heights:?}");
            }
        }
    }

    #[test]
    fn stumps_rot_within_a_summer_or_so_and_not_in_the_cold() {
        let left = |days: f64| (1.0 - rots(1.0)).powf((days * DAY / STEP) as f32);
        assert!((left(f64::from(ROTS)) - 1.0 / (1f32).exp()).abs() < 0.01 && left(13.0) < 0.15);
        assert!(rots(0.0) == 0.0 && rots(0.5) < rots(1.0));
    }

    #[test]
    fn trees_that_are_behind_do_not_jump_and_none_shrink() {
        let old = Growing { stage: Stage::Young, age: 100.0 * YEAR, ..growing(Species::Larch, 0) };
        assert_eq!(old.next(SEED, 5, 14).map(|t| (t.stage, t.height)), Some((Stage::Young, 6)));
        assert_eq!(old.next(SEED, 13, 14).map(|t| (t.stage, t.height)), Some((Stage::Full, 14)));
        // The soil is worse now.
        let full = Growing { stage: Stage::Full, height: 14, ..old };
        assert_eq!(full.next(SEED, 14, 9), None);
        // One that was generated higher than it would be at its age.
        let young = Growing { stage: Stage::Young, ..growing(Species::Spruce, 0) };
        assert_eq!(young.next(SEED, 6, 14), None);
    }

    #[test]
    fn generated_trees_are_like_those_that_grew() {
        let tree = |species, height| Tree { x: 3, y: 60, z: 4, height, species };
        let old = Growing::generated(SEED, &tree(Species::Pine, 17));
        assert_eq!((old.stage, old.tree(), old.highest(SEED)), (Stage::Full, Some(tree(Species::Pine, 17)), 17));
        assert_eq!(old.next(SEED, 17, 17), None, "it's as high as it gets");
        let young = Growing::generated(SEED, &tree(Species::YoungSpruce, 4));
        assert_eq!((young.species, young.stage), (Species::Spruce, Stage::Young));
        assert_eq!(young.tree(), Some(tree(Species::YoungSpruce, 4)));
        assert!(grow(young, 12).ends_with(&[12]), "it still grows");
    }

    /// How high one gets in some years on so much earth over stone, in the open or under a canopy.
    fn height_on(world: &mut World, sapling: Block, earth: Block, depth: i32, canopy: Block) -> i32 {
        let ground = IVec3::new(8, 200, 8);
        for (x, z) in ChunkPos::new(0, 0).columns() {
            for y in -8..40 {
                let block = match y {
                    9 => canopy,
                    1.. => Block::Air,
                    _ if y > -depth => earth,
                    _ => Block::Stone,
                };
                world.set(IVec3::new(x, ground.y + y, z), block);
            }
        }
        world.grow_block(ground + IVec3::Y, sapling);
        world.plant(ground + IVec3::Y, sapling);
        for _ in 0..200 {
            let growing = *world.growing_in(ground.x, ground.z).expect("it stands");
            world.grow_tree(growing, 1.0);
        }
        world.growing_in(ground.x, ground.z).expect("it stands").height
    }

    #[test]
    fn trees_grow_as_high_as_the_soil_lets_them_and_not_in_the_shade() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let mut height = |sapling, earth, depth| height_on(&mut world, sapling, earth, depth, Block::Air);
        let mut spruce = |earth, depth| height(Block::SpruceSapling, earth, depth);
        let (rich, sandy, thin) = (spruce(Block::DarkEarth, 6), spruce(Block::Sand, 6), spruce(Block::Dirt, 2));
        assert!(rich > 2 * sandy && rich > thin && sandy > 0, "{rich} {sandy} {thin}");
        let pine = [Block::Sand, Block::Peat].map(|earth| height(Block::PineSapling, earth, 6));
        assert!(pine[0] > sandy && pine[1] == 0, "{pine:?} {sandy}");
        let birch =
            [Block::Air, Block::SpruceLeaves].map(|c| height_on(&mut world, Block::BirchSapling, Block::Dirt, 6, c));
        assert!(birch[0] > 0 && birch[1] == 0, "{birch:?}");
    }

    #[test]
    fn a_tree_that_gets_higher_keeps_its_cones() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        height_on(&mut world, Block::SpruceSapling, Block::DarkEarth, 6, Block::Air);
        let full = *world.growing_in(8, 8).unwrap();
        // As if it was a block lower until now.
        let lower = Growing { height: full.height - 1, ..full };
        world.become_tree(&full, lower);
        let (old, new) = (lower.blocks(world.land.tree_seed()), full.blocks(world.land.tree_seed()));
        let stays = |p: &IVec3| old[p] == Block::SpruceLeaves && new.get(p) == old.get(p);
        let stay: Vec<_> = old.keys().copied().filter(stays).collect();
        stay.iter().for_each(|p| world.put(*p, Block::SpruceCones));
        world.become_tree(&lower, full);
        assert!(!stay.is_empty() && stay.iter().all(|p| world.at(*p) == Some(Block::SpruceCones)));
    }

    #[test]
    fn a_tree_that_is_taken_away_has_no_leaves_to_grow_back() {
        let mut sim = crate::made::sim(1, 2);
        let pos = ChunkPos::of_block(sim.player.pos.floor().as_ivec3().x, sim.player.pos.floor().as_ivec3().z);
        let is_leafy = |t: &Tree| t.species.leaves().is_some() && t.height > 5;
        let trees: Vec<_> = pos.within(1).into_iter().flat_map(|pos| sim.world.trees_in_chunk(pos)).collect();
        let tree = trees.into_iter().find(is_leafy).expect("there are trees");
        let leaves = sim.world.leaves_of(&tree);
        assert!(!leaves.is_empty() && leaves.iter().all(|p| sim.world.at(*p).is_some_and(Block::is_leaves)));
        sim.world.take_away(&tree);
        assert_eq!(sim.world.tree_in(tree.x, tree.z), None);
        assert!(sim.world.leaves_in(ChunkPos::of_block(tree.x, tree.z), |p| leaves.contains(&p)).is_empty());
    }
}
