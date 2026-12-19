//! Trees that grow: saplings that sprout near full-grown trees or are planted, young trees, which get higher by a block
//! at a time, and full ones. Only the trees themselves are saved. Their blocks are put on the land as it was generated,
//! and what was changed comes after. Leaves that standing trees lost grow back.

use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::climate::{AUTUMN, SPRING, YEAR};
use crate::generate::{Species, TREE_CELL, TREE_REACH, Tree};
use crate::noise::{place_hash, place_hash01};
use crate::places::{PlaceSet, Places, same};
use crate::soil::BARELY;
use crate::torus::wrap;
use crate::{Block, DAY, FLAT_SIDES, Land, Point, Sim, World};
use glam::{IVec3, Vec3};
use std::ops::RangeInclusive;

/// Trees grow this many seconds of a year: in spring and summer.
const SEASON: f64 = AUTUMN + YEAR - SPRING;
/// They're brought up to date each time they could have grown for this long, in seconds.
const STEP: f64 = DAY / 2.0;
/// How many places in a chunk a seed falls on in that time. Few of them sprout.
const SEEDS: i32 = 4;
/// How far from a full-grown tree its seeds fall, in blocks.
const SEED_REACH: i32 = 8;
/// Saplings don't sprout this close to other trees, and full-grown trees don't grow this close to each other.
const SPROUT_APART: i32 = 3;
const APART: i32 = 2;
/// How far around a tree others shade it, in blocks, squared.
const SHADED_FROM: i32 = 9;
/// How much light there has to be for a sapling to sprout; below and above which trees grow the least and the most;
/// and how much the least is.
const SPROUTS: f32 = 0.6;
const DARK: f32 = 0.45;
const BRIGHT: f32 = 0.75;
const SLOWEST: f32 = 0.04;
/// Trees don't get bigger while someone is this close, in blocks, and leaves don't grow back this close to them.
const IN_THE_WAY: f32 = 4.5;
const BY_LEAVES: f32 = 2.5;
/// How likely a leaf that's gone is to grow back in a `STEP`, once there's something for it to grow on. Few are still
/// gone by autumn, however long the branch was.
const MENDS: f32 = 0.4;

/// For how much of the time it takes to be as high as a generated young tree one is still a sapling.
const IS_SAPLING: f64 = 0.5;
/// Up to how high ones that still grow are slim, in blocks. Full-grown shapes look odd on lower ones.
const SLIM: i32 = 7;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Stage {
    Sapling,
    Young,
    Full,
}

/// A tree that wasn't generated.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Growing {
    /// The ground it stands on.
    pub ground: IVec3,
    /// What it'll be when it's full-grown.
    pub species: Species,
    pub stage: Stage,
    /// For how long it has grown, in seconds, as if it always had enough light.
    pub age: f64,
    /// How high it got so far, in blocks. 0 if it's a sapling, as it was generated, or from before this was kept.
    pub height: i32,
}

/// For how long trees have been growing by then, in seconds.
fn growing_time(time: f64) -> f64 {
    let in_year = time.rem_euclid(YEAR);
    (time / YEAR).floor() * SEASON + in_year.min(AUTUMN) + (in_year - SPRING).max(0.0)
}

/// How many `STEP`s that is.
fn steps(time: f64) -> i64 {
    (growing_time(time) / STEP) as i64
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
    /// Those that grow from saplings, with what they're called in saves.
    const GROWN: [(Species, &'static str); 5] = [
        (Species::Spruce, "spruce"),
        (Species::Birch, "birch"),
        (Species::Pine, "pine"),
        (Species::Larch, "larch"),
        (Species::BogSpruce, "bog"),
    ];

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

    /// How many years it takes to be as high as generated young trees, and then again to be full-grown.
    fn years(self) -> f64 {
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

    /// The tree that it is, unless it's a sapling.
    fn tree(&self, land: &Land) -> Option<Tree> {
        let IVec3 { x, y, z } = self.ground;
        let young = self.young_height(land.seed);
        let height = match self.stage {
            Stage::Sapling => return None,
            _ if self.height > 0 => self.height,
            Stage::Young => self.generated(land).map_or(young, |t| t.height),
            Stage::Full => self.highest(land.seed),
        };
        let looks_young = self.stage == Stage::Young && height <= SLIM;
        let species = if looks_young { self.species.young() } else { self.species };
        Some(Tree { x, y, z, height, species })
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
            _ if is_full => Stage::Full,
            _ => Stage::Young,
        };
        (height > now || stage != self.stage).then_some(Growing { stage, height, ..*self })
    }

    /// How high it would get if it had all it needs.
    fn highest(&self, seed: u32) -> i32 {
        let IVec3 { x, y, z } = self.ground;
        self.species.height(seed, (place_hash(seed ^ 0x9120, x, z) % 256) as i32, (x, y, z)).max(4)
    }

    /// The tree that it is, if it's still as it was generated.
    fn generated(&self, land: &Land) -> Option<Tree> {
        let IVec3 { x, y, z } = self.ground;
        let is_young = (self.stage, self.species, self.height) == (Stage::Young, Species::Spruce, 0);
        is_young.then(|| generated_in(land, x, z))?.filter(|t| t.species == Species::YoungSpruce && t.y == y)
    }

    /// All of its blocks.
    fn blocks(&self, land: &Land) -> Places<IVec3, Block> {
        if let Some(tree) = self.generated(land) {
            return generated_blocks(land, &tree, |_| true);
        }
        match self.tree(land) {
            Some(tree) => blocks_of(land.seed, &tree),
            None => self.species.sapling().into_iter().map(|block| (self.foot(), block)).collect(),
        }
    }

    /// How old it is when it gets to a stage, in seconds. Each grows at its own pace.
    fn age_at(&self, seed: u32, stage: Stage) -> f64 {
        let pace = 0.9 + 0.2 * f64::from(place_hash01(seed ^ 0x9121, self.ground.x, self.ground.z));
        f64::from(stage as u8) * self.species.years() * SEASON * pace
    }
}

fn blocks_of(seed: u32, tree: &Tree) -> Places<IVec3, Block> {
    let mut blocks = Places::default();
    tree.put(seed, &mut |x, y, z, block| {
        let old = blocks.entry(IVec3::new(x, y, z)).or_insert(block);
        if old.is_leaves() {
            *old = block;
        }
    });
    blocks
}

/// The blocks of a tree that was generated, perhaps by an older version. Not those that are more likely another's that
/// stands.
fn generated_blocks(land: &Land, tree: &Tree, stands: impl Fn(&Tree) -> bool) -> Places<IVec3, Block> {
    let trunk = tree.column().map(|p| (p, tree.species.log()));
    let mut blocks: Places<_, _> = trunk.collect();
    if let Some(block) = tree.species.leaves() {
        blocks.extend(land.leaves(tree, stands).into_iter().map(|p| (p, block)));
    }
    blocks
}

/// The tree that was generated in a column.
fn generated_in(land: &Land, x: i32, z: i32) -> Option<Tree> {
    let tree = land.grown_tree(x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL))?;
    tree.is_at(x, z).then_some(tree)
}

/// The trees that were generated in tree cells up to so far from that of a column.
fn generated_near(land: &Land, x: i32, z: i32, cells: i32) -> impl Iterator<Item = Tree> {
    let (cx, cz) = (x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL));
    let around = (-cells..=cells).flat_map(move |dx| (-cells..=cells).map(move |dz| (cx + dx, cz + dz)));
    around.filter_map(move |(x, z)| land.grown_tree(x, z))
}

fn around(pos: ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (-1..=1).flat_map(move |x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)))
}

fn square(reach: i32) -> impl Iterator<Item = (i32, i32)> {
    (-reach..=reach).flat_map(move |x| (-reach..=reach).map(move |z| (x, z)))
}

impl World {
    fn growing_in(&self, x: i32, z: i32) -> Option<&Growing> {
        self.growing.get(&ChunkPos::of_block(x, z))?.iter().find(|g| same(g.column(), (x, z)))
    }

    /// The tree in a column, if it isn't as it was generated and more than a sapling.
    pub(crate) fn grown_tree_in(&self, x: i32, z: i32) -> Option<Tree> {
        self.growing_in(x, z)?.tree(&self.land)
    }

    /// The tree in a column, as long as it's there.
    pub(crate) fn tree_in(&self, x: i32, z: i32) -> Option<Tree> {
        match self.growing_in(x, z) {
            Some(growing) => growing.tree(&self.land),
            None => generated_in(&self.land, x, z),
        }
    }

    /// The trees around a column that still stand, but for the one in it.
    pub(crate) fn trees_around(&self, x: i32, z: i32, reach: i32) -> Vec<Tree> {
        let near = |t: &Tree| wrap(t.x - x).abs().max(wrap(t.z - z).abs()) <= reach && !same((t.x, t.z), (x, z));
        let grown = around(ChunkPos::of_block(x, z)).filter_map(|pos| self.growing.get(&pos)).flatten();
        let generated = generated_near(&self.land, x, z, reach / TREE_CELL + 1);
        let generated = generated.filter(|t| self.growing_in(t.x, t.z).is_none());
        let all = grown.filter_map(|g| g.tree(&self.land)).chain(generated).filter(|t| near(t) && self.stands(t));
        // As they are from here.
        all.map(|t| Tree { x: x + wrap(t.x - x), z: z + wrap(t.z - z), ..t }).collect()
    }

    /// Whether a block is part of a tree that grew since the land was generated, for moving houses.
    pub(crate) fn has_grown(&self, p: IVec3, block: Block) -> bool {
        (block.is_log() || block.is_leaves())
            && self.grown_blocks.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|b| b.get(&p) == Some(&block))
    }

    /// The trees in a chunk that grew.
    pub(crate) fn grown_trees(&self, pos: ChunkPos) -> Vec<Tree> {
        self.growing.get(&pos).into_iter().flatten().filter_map(|g| g.tree(&self.land)).collect()
    }

    /// Where a tree has leaves, but for those of the trees around it.
    pub(crate) fn leaves_of(&self, tree: &Tree) -> PlaceSet<IVec3> {
        let blocks = match self.growing_in(tree.x, tree.z) {
            Some(growing) => growing.blocks(&self.land),
            None => generated_blocks(&self.land, tree, |other| self.stands(other)),
        };
        let others = self.trees_blocks_around(tree.x, tree.z);
        blocks.into_iter().filter(|(p, b)| b.is_leaves() && !others.contains(p)).map(|(p, _)| p).collect()
    }

    /// What's different where beavers felled a tree that grew, loaded or not.
    pub(crate) fn without_grown(&self, tree: &Tree) -> Vec<(IVec3, Block)> {
        let seed = self.seed();
        let others = generated_near(&self.land, tree.x, tree.z, 2);
        let others = others.filter(|t| !same((t.x, t.z), (tree.x, tree.z)) && !self.beavers_felled(t));
        let others: PlaceSet<_> = others.flat_map(|t| blocks_of(seed, &t).into_keys()).collect();
        blocks_of(seed, tree).into_keys().filter(|p| !others.contains(p)).map(|p| (p, Block::Air)).collect()
    }

    fn note_grown(&mut self, growing: &Growing) {
        for (p, block) in growing.blocks(&self.land) {
            self.grown_blocks.entry(ChunkPos::of_block(p.x, p.z)).or_default().insert(p, block);
        }
    }

    pub(crate) fn add_growing(&mut self, growing: Growing) {
        let (x, z) = growing.column();
        self.forget_tree(x, z);
        self.note_grown(&growing);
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
                // Nor does it have to be tended anymore, unless it's loaded or saved.
                self.chunks.note(pos);
            }
        }
        for p in growing.blocks(&self.land).into_keys() {
            if let Some(blocks) = self.grown_blocks.get_mut(&ChunkPos::of_block(p.x, p.z)) {
                blocks.remove(&p);
            }
        }
    }

    /// Have the saplings in a saved chunk grow. Some may have been moved along with a house.
    pub(crate) fn root_saplings(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let cells = chunk.filled().filter(|(_, b)| b.is_sapling());
        let planted: Vec<_> = cells.map(|(i, b)| (Chunk::cell(pos, i), b)).collect();
        for (p, block) in planted {
            if self.growing_in(p.x, p.z).is_none() {
                let ground = p - IVec3::Y;
                let on = chunk.at(ground.with_y(ground.y.max(0)));
                let species = Species::of_sapling(block, on).expect("it's a sapling");
                self.add_growing(Growing { ground, species, stage: Stage::Sapling, age: 0.0, height: 0 });
            }
        }
        for tree in self.grown_trees(pos) {
            self.forage_on(&tree);
        }
    }

    /// Put trees that grew in a chunk that was just generated.
    pub(crate) fn grown_in(&mut self, pos: ChunkPos, chunk: &mut Chunk) {
        let inside = |p: &IVec3| ChunkPos::of_block(p.x, p.z) == pos && (0..HEIGHT).contains(&p.y);
        let within = |v: i32| v.rem_euclid(SIZE);
        let near: Vec<_> = around(pos).filter_map(|pos| self.growing.get(&pos)).flatten().copied().collect();
        // Those that were generated in their place.
        for growing in &near {
            let (x, z) = growing.column();
            let Some(old) = generated_in(&self.land, x, z) else { continue };
            let blocks = generated_blocks(&self.land, &old, |t| !self.beavers_felled(t));
            for (p, block) in blocks.into_iter().filter(|(p, _)| inside(p)) {
                if chunk.get(within(p.x), p.y, within(p.z)) == block {
                    chunk.set(within(p.x), p.y, within(p.z), Block::Air);
                }
            }
        }
        for growing in &near {
            for (p, block) in growing.blocks(&self.land).into_iter().filter(|(p, _)| inside(p)) {
                let old = chunk.get(within(p.x), p.y, within(p.z));
                // As `generate` does, but these were there first, if anything is.
                if block.grows_over(old) {
                    chunk.set(within(p.x), p.y, within(p.z), block);
                }
            }
        }
        for tree in self.grown_trees(pos) {
            self.forage_on(&tree);
        }
    }

    /// Let a chunk's trees catch up with how long they could have been growing.
    pub(crate) fn tend(&mut self, pos: ChunkPos) {
        let now = steps(self.time);
        // Where nothing ever was, it starts now.
        let from = *self.tended.or_insert(pos, now);
        for step in from + 1..=now {
            self.sprout(pos, step);
            self.notice_young(pos);
            for growing in self.growing.get(&pos).cloned().unwrap_or_default() {
                self.grow_tree(growing);
            }
        }
        self.mend(pos, from + 1..=now);
        self.tended.insert(pos, now);
    }

    /// Have the leaves in a chunk that standing trees lost grow back, from the trunk out.
    fn mend(&mut self, pos: ChunkPos, steps: RangeInclusive<i64>) {
        // Elsewhere, trees are whole.
        if steps.is_empty() || !self.chunks.is_changed(&pos) {
            return;
        }
        // There may still be snow in their place from before, when this catches up.
        let is_gone = |p: IVec3| self.at(p).is_some_and(|b| b == Block::Air || b.is_thin_snow() || b == Block::Snow);
        let mut gone: Vec<_> = self.leaves_in(pos).into_iter().filter(|(p, _)| is_gone(*p)).collect();
        gone.sort_unstable_by_key(|(p, _)| (p.y, p.x, p.z));
        gone.dedup_by_key(|(p, _)| *p);
        for step in steps {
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

    /// Where the trees that stand have leaves in a chunk.
    fn leaves_in(&self, pos: ChunkPos) -> Vec<(IVec3, Block)> {
        let corner = IVec3::new(pos.x, 0, pos.z) * SIZE;
        let is_near = |x: i32, z: i32| {
            let near = |v: i32| (-TREE_REACH..SIZE + TREE_REACH).contains(&v);
            near(wrap(x - corner.x)) && near(wrap(z - corner.z))
        };
        let grown = around(pos).filter_map(|pos| self.growing.get(&pos)).flatten();
        let grown = grown.filter(|g| g.tree(&self.land).is_some_and(|t| is_near(t.x, t.z) && self.stands(&t)));
        let generated = around(pos).flat_map(|pos| self.land.generated_trees(pos));
        let generated =
            generated.filter(|t| is_near(t.x, t.z) && self.growing_in(t.x, t.z).is_none() && self.stands(t));
        let generated = generated.map(|t| generated_blocks(&self.land, &t, |other| self.stands(other)));
        let blocks = grown.map(|g| g.blocks(&self.land)).chain(generated).flatten();
        blocks.filter(|(p, b)| b.is_leaves() && ChunkPos::of_block(p.x, p.z) == pos).collect()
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

    /// How much light gets to what's that high in a column, 0 to 1: how much of what's around has nothing over it.
    fn daylight(&self, p: IVec3) -> f32 {
        let is_open = |x: i32, z: i32, roof: bool| {
            let Some(chunk) = self.chunk(ChunkPos::of_block(x, z)) else { return true };
            let column = chunk.under_sky(x, z);
            !column
                .iter()
                .skip(p.y.max(0) as usize)
                .any(|b| *b != Block::Air && (b.shades() || b.is_leaves()) && !(roof && (b.is_leaves() || b.is_snow())))
        };
        // Not in a house.
        if !is_open(p.x, p.z, true) {
            return 0.0;
        }
        let columns = || square(3).filter(|(x, z)| x * x + z * z <= SHADED_FROM);
        let open = columns().filter(|(x, z)| is_open(p.x + x, p.z + z, false)).count();
        open as f32 / columns().count() as f32
    }

    /// What's random in a step of growing.
    fn step_seed(&self, step: i64) -> u32 {
        self.seed() ^ (step as u32).wrapping_mul(0x9E37_79B1)
    }

    /// Where the blocks of all trees are that may reach one in this column.
    fn trees_blocks_around(&self, x: i32, z: i32) -> PlaceSet<IVec3> {
        let trees = self.trees_around(x, z, 2 * TREE_CELL);
        trees.iter().flat_map(|t| blocks_of(self.seed(), t).into_keys()).collect()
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
            if self.daylight(foot + IVec3::Y * 2) < SPROUTS {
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
                let grown = self.growing_in(tree.x, tree.z).is_none_or(|g| g.stage == Stage::Full);
                saplings.extend(tree.species.sapling().filter(|_| grown));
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
            self.add_growing(Growing { ground, species, stage: Stage::Sapling, age: 0.0, height: 0 });
            self.tended.or_insert(ChunkPos::of_block(foot.x, foot.z), steps(self.time));
        }
    }

    /// Young trees that were generated grow too, once they have the light.
    fn notice_young(&mut self, pos: ChunkPos) {
        for tree in self.land.generated_trees(pos).into_iter().filter(|t| t.species == Species::YoungSpruce) {
            let ground = IVec3::new(tree.x, tree.y, tree.z);
            let lit = || self.daylight(ground + IVec3::Y * (tree.height + 3)) > DARK;
            if self.growing_in(tree.x, tree.z).is_none() && self.stands(&tree) && lit() {
                let mut growing =
                    Growing { ground, species: Species::Spruce, stage: Stage::Young, age: 0.0, height: 0 };
                growing.age = growing.age_at(self.seed(), Stage::Young);
                self.add_growing(growing);
            }
        }
    }

    /// How well a kind of tree does on some ground: see `soil`.
    fn fit(&self, species: Species, ground: IVec3, seed: u32) -> f32 {
        let would_be = Growing { ground, species, stage: Stage::Full, age: 0.0, height: 0 };
        species.fit(self.soil_for(species, ground, would_be.highest(seed)))
    }

    /// Let a tree grow for a `STEP`.
    fn grow_tree(&mut self, mut growing: Growing) {
        let seed = self.seed();
        let (x, z) = growing.column();
        let before = growing.tree(&self.land);
        let is_there = match &before {
            Some(tree) => self.stands(tree),
            None => self.at(growing.foot()) == growing.species.sapling(),
        };
        if !is_there {
            return self.forget_tree(x, z);
        }
        let fit = self.fit(growing.species, growing.ground, seed);
        let height = growing.species.grown(growing.highest(seed), fit);
        let now = before.as_ref().map_or(0, |t| t.height);
        // Full-grown ones still get higher once others are gone, or the soil is better.
        if growing.stage != Stage::Full {
            if fit < BARELY {
                return;
            }
            let light = self.daylight(growing.foot() + IVec3::Y * (now + 2));
            let lit = ((light - DARK) / (BRIGHT - DARK)).clamp(0.0, 1.0);
            growing.age += STEP * f64::from(SLOWEST + (1.0 - SLOWEST) * lit);
        }
        let next = growing.next(seed, now, height).filter(|next| self.has_room(&growing, next));
        if let Some(next) = next {
            self.become_tree(&growing, next);
        } else if let Some(all) = self.growing.get_mut(&ChunkPos::of_block(x, z)) {
            all.iter_mut().filter(|g| same(g.column(), (x, z))).for_each(|g| g.age = growing.age);
        }
    }

    fn has_room(&self, from: &Growing, to: &Growing) -> bool {
        let Some(tree) = to.tree(&self.land) else { return false };
        let middle = to.foot().as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        let in_the_way = |p: &Point| {
            let d = *p - middle.into();
            d.with_y(0.0).length() < IN_THE_WAY && (-3.0..tree.height as f32 + 3.0).contains(&d.y)
        };
        if self.bodies.iter().any(in_the_way) {
            return false;
        }
        let own = from.blocks(&self.land);
        let free = |(p, block): (&IVec3, &Block)| {
            let Some(old) = self.at(*p) else { return false };
            p.y < HEIGHT && (!block.is_log() || block.grows_over(old) || own.contains_key(p))
        };
        let full = |t: &Tree| t.species.sapling().is_some() && t.height > 3;
        let crowded = || full(&tree) && self.trees_around(tree.x, tree.z, APART).iter().any(full);
        to.blocks(&self.land).iter().all(free) && !crowded()
    }

    fn become_tree(&mut self, from: &Growing, to: Growing) {
        let (x, z) = to.column();
        let (old, new) = (from.blocks(&self.land), to.blocks(&self.land));
        // Not the leaves of those around it.
        let others = self.trees_blocks_around(x, z);
        let is_own = |world: &World, p: &IVec3, block: &Block| world.at(*p) == Some(*block) && !others.contains(p);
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
            if own.contains(&p) || block.grows_over(here) || block.is_log() {
                self.grow_block(p, block);
            }
        }
        if let Some(tree) = to.tree(&self.land) {
            self.forage_on(&tree);
        }
    }

    /// Change a block because a tree grew. Chunks aren't saved because of it.
    fn grow_block(&mut self, p: IVec3, block: Block) {
        let Some(old) = self.at(p) else { return };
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
        let walkers = self.walkers.iter().map(|w| w.pos);
        let boats = self.boats.iter().flat_map(|b| b.bodies()).map(|(_, body)| body.pos);
        let sleds = self.sleds.iter().map(|s| s.pos);
        self.world.bodies.extend(players.chain(animals).chain(walkers).chain(sleds).chain(boats));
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
        for tree in trees.iter().filter(|t| (t.x - x).pow(2) + (t.z - z).pow(2) <= reach * reach) {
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
        let usual = if stage == Stage::Full { from.highest(seed) } else { from.young_height(seed) };
        let height = if height > 0 { height } else { usual };
        let to = Growing { stage, age: from.age_at(seed, stage), height, ..from };
        let has_room = world.has_room(&from, &to);
        if has_room {
            world.become_tree(&from, to);
        }
        has_room
    }

    /// The stage of the tree that grew in a column, if one did.
    pub fn stage_at(&self, x: i32, z: i32) -> Option<Stage> {
        self.world.growing_in(x, z).map(|g| g.stage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u32 = 5;

    fn growing(species: Species, x: i32) -> Growing {
        Growing { ground: IVec3::new(x, 60, 0), species, stage: Stage::Sapling, age: 0.0, height: 0 }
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
        for (species, _) in Species::GROWN {
            for x in 0..20 {
                let tree = growing(species, x);
                let highest = tree.highest(SEED);
                let heights = grow(tree, highest);
                assert!(heights.windows(2).all(|h| (h[0]..=h[0] + 1).contains(&h[1])), "{species:?} {heights:?}");
                assert_eq!(heights.last(), Some(&highest));
                let at = |stage| (tree.age_at(SEED, stage) / STEP).ceil() as usize;
                assert!(heights[at(Stage::Young)] >= tree.young_height(SEED) - 1, "{species:?} {heights:?}");
                assert!(heights.len() <= at(Stage::Full) + 3, "{species:?} {heights:?}");
            }
        }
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
}
