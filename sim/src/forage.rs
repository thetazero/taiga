//! What animals eat: plants, moss and lichen, cones, and the bark and twigs of trees. How that grows is up to `wild`.

use crate::animals::Kind;
use crate::bees::flowers_on;
use crate::by_chunk::ByChunk;
use crate::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use crate::chunk_manager::{ChunkEvent, ChunkListener, gone};
use crate::feeding::TREE;
use crate::generate::{
    Lie, MUSHROOM_SHARE, Species, TREE_CELL, Tree, WATER_LEVEL, berries, lie_for_plants, reed_share, sedge_share,
    shrub_share,
};
use crate::hash::HashMap;
use crate::noise::place_hash01;
use crate::paths::center;
use crate::places::{PlaceSet, same};
use crate::regions::kinds::{FOOD, Food};
use crate::regions::real::grows_as;
use crate::saplings::steps;
use crate::torus::near;
use crate::{Block, Bush, Point, World, grass};
use glam::IVec3;
use std::borrow::Cow;

impl Block {
    /// Ground that animals eat.
    fn is_grazed(self) -> bool {
        matches!(self, Block::Moss | Block::Lichen | Block::SandyLichen | Block::BogMoss)
    }

    /// What grows on the ground that animals eat, besides tall grass.
    fn is_browsed(self) -> bool {
        self.is_ripe_bush()
            || matches!(self, Block::Mushroom | Block::CaveFungus | Block::Shrub | Block::Sedge | Block::Reeds)
            || self.cones().is_some()
    }
}

/// The kinds of plants that animals eat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Plant {
    /// And reeds.
    Grass,
    Berries,
    /// And lichen.
    Moss,
    /// And sedge.
    Shrubs,
    Mushrooms,
    /// Those in caves.
    Fungi,
    /// On trees, and in the hoards of squirrels.
    Cones,
}

/// How many kinds there are.
pub(crate) const PLANTS: usize = 7;

impl Plant {
    pub const ALL: [Plant; PLANTS] =
        [Plant::Grass, Plant::Berries, Plant::Moss, Plant::Shrubs, Plant::Mushrooms, Plant::Fungi, Plant::Cones];

    /// Which of them a block is that animals eat.
    pub(crate) fn of(block: Block) -> Self {
        match block {
            _ if block.is_ripe_bush() => Plant::Berries,
            _ if block.is_grazed() => Plant::Moss,
            Block::Shrub | Block::Sedge => Plant::Shrubs,
            Block::Mushroom => Plant::Mushrooms,
            Block::CaveFungus => Plant::Fungi,
            _ if block.cone_count().is_some() => Plant::Cones,
            _ => Plant::Grass,
        }
    }
}

/// Whether animals eat the bark of a tree. That of giants is too thick.
pub(crate) fn has_bark(tree: &Tree) -> bool {
    !matches!(tree.species, Species::Spruce | Species::Dead) && !tree.species.is_giant()
}

/// Whether beavers fell a tree and eat it: any that's alive, but for giants.
fn is_for_beavers(tree: &Tree) -> bool {
    tree.species != Species::Dead && !tree.species.is_giant()
}

/// How much of the food in a chunk was eaten while it wasn't loaded, 0 to 1.
#[derive(Clone, Copy, Default)]
pub(crate) struct Eaten {
    /// Each of `Plant::ALL`.
    pub plants: [f32; PLANTS],
    /// The bark and twigs of trees.
    pub bark: f32,
    /// Whole trees, which beavers felled.
    pub trees: f32,
}

/// How far off animals find something to eat, in blocks, and up or down.
const FINDS: f32 = 8.0;
const FINDS_UP: f32 = 2.5;
/// The same for berries and those that like them best, and for honey.
pub(crate) const FINDS_BERRIES: f32 = 22.0;
pub(crate) const FINDS_BERRIES_UP: f32 = 5.0;
/// A plant or a tree that animals eat.
#[derive(Clone, Copy)]
struct Growth {
    /// Where it is: for a tree, the lowest block of the trunk.
    p: IVec3,
    /// What it's like if it isn't eaten. Any tall grass stands for all.
    block: Block,
    /// The lower, the sooner it's eaten where nobody sees which one is. 0 to 1.
    rank: f32,
}

impl Growth {
    fn of_tree(seed: u32, tree: &Tree) -> Self {
        let p = tree.foot();
        Self { p, block: tree.species.log(), rank: rank(seed, p) }
    }
}

/// Which plants of a world are eaten first.
fn rank(seed: u32, p: IVec3) -> f32 {
    place_hash01(seed ^ 0xEA7, p.x, p.z)
}

/// What there is to eat. The blocks tell what was eaten: once a plant is gone, it's gone. Where the player isn't near, only how
/// much was eaten is known; which plants those are follows from their ranks when they're loaded.
#[derive(Default)]
pub(crate) struct Forage {
    pub shares: HashMap<ChunkPos, Eaten>,
    /// What grew in the chunks that are loaded when they were last looked at.
    plants: HashMap<ChunkPos, Vec<Growth>>,
    trees: HashMap<ChunkPos, Vec<Growth>>,
    /// Trees without bark. Kept like `World::buried`.
    pub stripped: ByChunk<PlaceSet<IVec3>>,
    /// Bushes under roofs.
    pub roofed: HashMap<ChunkPos, Vec<IVec3>>,
}

impl Forage {
    /// Whether it's known what grows in a chunk.
    #[cfg(test)]
    pub fn grows_in(&self, pos: ChunkPos) -> bool {
        self.plants.contains_key(&pos) || self.trees.contains_key(&pos)
    }

    fn is_stripped(&self, p: IVec3) -> bool {
        self.stripped.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|t| t.contains(&p))
    }
}

impl ChunkListener for Forage {
    fn hear(&mut self, events: &[ChunkEvent]) {
        if gone(events).next().is_none() {
            return;
        }
        let kept: [&mut dyn ChunkListener; 4] =
            [&mut self.plants, &mut self.trees, &mut self.stripped, &mut self.roofed];
        kept.into_iter().for_each(|kept| kept.hear(events));
    }
}

impl Block {
    /// The ground that's left of moss or lichen when that's eaten.
    pub(crate) fn when_grazed(self) -> Option<Block> {
        match self {
            Block::Moss | Block::Lichen => Some(Block::Needles),
            Block::SandyLichen => Some(Block::Sand),
            Block::BogMoss => Some(Block::Peat),
            _ => None,
        }
    }
}

/// Whether it's tall grass, snow, or both in the same cell.
fn is_grass_or_snow(block: Block) -> bool {
    block.is_tall_grass() || block.lying_snow().is_some()
}

/// Whether what grew somewhere is still there, given what's there now.
fn is_there(growth: &Growth, now: Block) -> bool {
    match growth.block {
        block if block.is_tall_grass() => now.is_tall_grass() || now.snowy_grass().is_some(),
        // Hoards grow and shrink.
        block if block.cone_count().is_some() => now.cone_count().is_some(),
        block => now == block,
    }
}

/// How many kcal of a plant go when something eats it: all of it, but only one cone out of several.
pub(crate) fn eaten_at_once(block: Block) -> f32 {
    if block.cone_count().is_some() { Plant::Cones.feeds() } else { block.worth() }
}

/// So many living trees: that's food for beavers, and those with bark that animals eat are for others.
fn add_trees(all: &mut [f32; FOOD], trees: f32, with_bark: f32) {
    all[Food::Trees as usize] += trees * TREE;
    all[Food::Twigs as usize] += with_bark * TREE;
}

/// The stumps of trees that beavers felled.
pub(crate) fn stumps_in(pos: ChunkPos, chunk: &Chunk) -> impl Iterator<Item = IVec3> {
    chunk.filled().filter(|(_, b)| *b == Block::Stump).map(move |(i, _)| Chunk::cell(pos, i))
}

/// How many of the trees that stand have to be felled for this share of all to be stumps. `luck` is for less than one.
fn to_fell(trees: usize, stumps: usize, share: f32, luck: f32) -> usize {
    let gone = ((trees + stumps) as f32 * share + luck) as usize;
    gone.saturating_sub(stumps).min(trees)
}

/// Whether something lies or grows on the ground without being what animals find there.
fn is_over_plants(block: Block) -> bool {
    let is_tree = block.is_leaves() || block.is_log();
    matches!(block, Block::Air | Block::ReedsTop) || is_tree || is_grass_or_snow(block)
}

/// How many kcal of each food the ground of a column bears, given its blocks from the bottom up, without the
/// trees. That goes by the ground as it is now, and by the rules by which things come up on it: see `World::come_up`.
fn borne(seed: u32, (x, z): (i32, i32), column: &[Block], level: i32, all: &mut [f32; FOOD]) {
    let Some(y) = column.iter().rposition(|&b| !is_over_plants(b)) else { return };
    // Only what stands on the ground.
    let is_plant = |b: Block| b.is_browsed() || b.is_bush() || b.is_plant();
    let y = if y > 0 && is_plant(column[y]) { y - 1 } else { y };
    let (on, over) = (column[y], column.get(y + 1).copied().unwrap_or(Block::Air));
    if let Some((berry, bush)) = over.bush() {
        // Young ones don't bear any yet, nor do those in deep shade.
        if matches!(bush, Bush::Bare | Bush::Ripe) {
            add_plants(all, [(Plant::Berries, berry.bush(Bush::Ripe).worth())], 1.0);
        }
        return;
    }
    let shaded = column[y + 1..].iter().any(|b| b.is_leaves());
    add_plants(all, borne_on(seed, (x, z), (on, y as i32), level, if shaded { 1.0 } else { 0.0 }), 1.0);
}

/// Some of what's in a column, in kcal.
fn add_plants(all: &mut [f32; FOOD], plants: impl IntoIterator<Item = (Plant, f32)>, share: f32) {
    plants.into_iter().for_each(|(plant, worth)| all[grows_as(Some(plant)) as usize] += worth * share);
}

/// What grows on the ground of a column without a bush, on average, in kcal. That's given by its top and the y of
/// that, the level of the water, and how much of it is under leaves.
fn borne_on(seed: u32, (x, z): (i32, i32), (on, y): (Block, i32), level: i32, shaded: f32) -> [(Plant, f32); 4] {
    let over_water = y - level;
    let grass = tall_grass_on(seed, (x, z), on, shaded);
    let reeds = reed_share(seed, x, z, (on, y), over_water);
    let shrubs = shrub_share(seed, x, z, on, false) + sedge_share(seed, x, z, on, (0..=2).contains(&over_water));
    let mushrooms = if on.is_forest_floor() { MUSHROOM_SHARE } else { 0.0 };
    let moss = if on.is_grazed() { (1.0 - shrubs).max(0.0) } else { 0.0 };
    [
        (Plant::Grass, (grass + reeds).min(1.0)),
        (Plant::Shrubs, shrubs.min(1.0)),
        (Plant::Mushrooms, mushrooms),
        (Plant::Moss, moss),
    ]
    .map(|(plant, share)| (plant, share * plant.feeds()))
}

/// How likely tall grass grows on the ground of a column, as in `borne_on`.
fn tall_grass_on(seed: u32, (x, z): (i32, i32), on: Block, shaded: f32) -> f32 {
    let light = 1.0 - shaded * (1.0 - grass::UNDER_LEAVES);
    if on.is_grassy() { grass::density(seed, x, z) * light } else { 0.0 }
}

/// How much tall grass is in a column of new land, and how much of all that counts as grass, as in `borne_on_new_land`.
pub(crate) fn grass_on_new_land(seed: u32, x: i32, z: i32) -> Option<(f32, f32)> {
    let all = borne_on_new_land(seed, x, z)?[Food::Grass as usize];
    let Lie { ground: (on, _), trees, .. } = lie_for_plants(seed, x, z);
    let tall = tall_grass_on(seed, (x, z), on, trees) * (1.0 - berries(seed, x, z, on));
    Some((tall * Plant::Grass.feeds(), all))
}

/// What world generation puts in a column of new land, on average.
pub(crate) struct NewLand {
    /// How many kcal of each food. What's in caves isn't in it, nor honey, which goes by all the land around.
    pub borne: [f32; FOOD],
    /// How many flowers there are, and trees per tree cell, which bees' nests go by: see `bees::honey_on_new_land`.
    pub flowers: f32,
    pub trees: f32,
}

/// The kcal of each food of `new_land`.
pub(crate) fn borne_on_new_land(seed: u32, x: i32, z: i32) -> Option<[f32; FOOD]> {
    new_land(seed, x, z).map(|land| land.borne)
}

/// What's in a column of new land. It's `None` in water. Nothing is generated for that, and rivers and ponds are left out.
pub(crate) fn new_land(seed: u32, x: i32, z: i32) -> Option<NewLand> {
    let Lie { ground: (on, y), trees, living, barked, cones } = lie_for_plants(seed, x, z);
    if y < WATER_LEVEL {
        return None;
    }
    let mut all = [0.0; FOOD];
    let bushes = berries(seed, x, z, on);
    add_plants(&mut all, [(Plant::Berries, Plant::Berries.feeds())], bushes);
    add_plants(&mut all, borne_on(seed, (x, z), (on, y), WATER_LEVEL, trees), 1.0 - bushes);
    let [living, barked, cones] = [living, barked, cones].map(|trees| trees / (TREE_CELL * TREE_CELL) as f32);
    add_plants(&mut all, [(Plant::Cones, Plant::Cones.feeds())], cones);
    add_trees(&mut all, living, barked);
    Some(NewLand { borne: all, flowers: flowers_on(seed, (x, z), on), trees })
}

/// The plants in a chunk that animals eat.
fn plants_in(seed: u32, pos: ChunkPos, chunk: &Chunk) -> Vec<Growth> {
    let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
    let growth = |p, block| Growth { p, block, rank: rank(seed, p) };
    let mut plants = Vec::new();
    for (x, z) in all_columns() {
        // Under any tree.
        let column = chunk.under_sky(x, z);
        if let Some(y) = column.iter().rposition(|&b| !is_over_plants(b)) {
            let p = corner + IVec3::new(x, y as i32, z);
            let over = column.get(y + 1).copied().unwrap_or(Block::Air);
            match column[y] {
                block if block.is_browsed() || block.is_grazed() => plants.push(growth(p, block)),
                _ if over.is_tall_grass() || over.snowy_grass().is_some() => {
                    plants.push(growth(p + IVec3::Y, Block::TallGrass3));
                }
                _ => {}
            }
        }
        let tree = column.iter().enumerate().rev().take_while(|(_, b)| is_over_plants(**b));
        let cones = tree.filter(|(_, b)| b.has_cones());
        plants.extend(cones.map(|(y, &block)| growth(corner + IVec3::new(x, y as i32, z), block)));
        // What's under all that. Hardly any have some, and this is a lot quicker than to look for where.
        if column.iter().fold(false, |any, b| any | (*b == Block::CaveFungus)) {
            let fungi = column.iter().enumerate().filter(|(_, b)| **b == Block::CaveFungus);
            plants.extend(fungi.map(|(y, &block)| growth(corner + IVec3::new(x, y as i32, z), block)));
        }
    }
    plants
}

impl World {
    /// How many kcal of each food really stand in a chunk that's like this, loaded or not.
    pub(crate) fn standing_in(&self, pos: ChunkPos, chunk: &Chunk) -> [f32; FOOD] {
        let mut all = [0.0; FOOD];
        let found = self.forage.plants.get(&pos).map_or_else(|| plants_in(self.seed(), pos, chunk).into(), Cow::from);
        for growth in found.iter().filter(|g| is_there(g, chunk.at(g.p))) {
            let is_cones = growth.block.cone_count().is_some();
            let block = if is_cones { chunk.at(growth.p) } else { growth.block };
            all[grows_as(Some(Plant::of(block))) as usize] += block.worth();
        }
        let trees = self.trees_in_chunk(pos);
        let with_bark = trees.iter().filter(|t| has_bark(t) && !self.forage.is_stripped(t.foot())).count();
        add_trees(&mut all, trees.iter().filter(|t| is_for_beavers(t)).count() as f32, with_bark as f32);
        all
    }

    /// How much of each there could be, going by its ground and trees as they are now.
    pub(crate) fn borne_in(&self, pos: ChunkPos, chunk: &Chunk) -> [f32; FOOD] {
        let mut all = [0.0; FOOD];
        for ((x, z), at) in all_columns().zip(pos.columns()) {
            let column = chunk.under_sky(x, z);
            borne(self.seed(), at, column, chunk.level(x, z), &mut all);
        }
        let fungi = self.holes(pos).iter().map(|hole| hole.fungi).sum::<u32>();
        all[Food::Fungi as usize] += fungi as f32 * Plant::Fungi.feeds();
        // What squirrels brought here is there already.
        let hoarded = chunk.filled().filter_map(|(_, b)| b.cones()).map(f32::from).sum::<f32>();
        all[Food::Cones as usize] += (self.cone_spots(pos, chunk).len() as f32 + hoarded) * Plant::Cones.feeds();
        let trees = self.trees_in_chunk(pos);
        let count = |is: fn(&Tree) -> bool| trees.iter().filter(|t| is(t)).count() as f32;
        // Where beavers felled one, another can grow.
        let stumps = stumps_in(pos, chunk).count() as f32;
        add_trees(&mut all, count(is_for_beavers) + stumps, count(has_bark));
        all
    }

    /// Something ate so many kcal of a food in a chunk, without going to any of it. Which plants that takes
    /// goes by their ranks, and for less than one, by `luck`.
    pub(crate) fn graze(&mut self, pos: ChunkPos, food: Food, mut kcal: f32, mut luck: impl FnMut() -> f32) {
        if food == Food::Trees {
            return self.fell_some(pos, kcal, luck);
        }
        let Some(chunk) = self.chunk(pos) else { return };
        let its = |g: &&Growth| grows_as(Some(Plant::of(g.block))) == food && is_there(g, chunk.at(g.p));
        let plants = self.forage.plants.get(&pos).into_iter().flatten().filter(its);
        let mut all: Vec<_> = plants.map(|g| (g.rank, g.p, eaten_at_once(g.block), false)).collect();
        if food == Food::Twigs {
            let trees = self.forage.trees.get(&pos).into_iter().flatten();
            let barked = trees.filter(|g| chunk.at(g.p) == g.block && !self.forage.is_stripped(g.p));
            all.extend(barked.map(|g| (g.rank, g.p, TREE, true)));
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, p, worth, is_tree) in all {
            if kcal <= 0.0 {
                break;
            }
            if luck() < kcal / worth {
                self.lose_growth(p, is_tree);
            }
            kcal -= worth;
        }
    }

    /// The trees in a chunk that beavers eat, by which are felled first. That changes over time, or it would always be those
    /// in the same places.
    fn trees_to_fell(&self, pos: ChunkPos) -> Vec<Tree> {
        let mut trees = self.trees_in_chunk(pos);
        trees.retain(|t| is_for_beavers(t) && self.stands(t));
        // Not in the order in which they lose their bark, or all that did would be felled.
        let seed = self.step_seed(steps(self.time)) ^ 0xFE11;
        trees.sort_by(|a, b| rank(seed, a.foot()).total_cmp(&rank(seed, b.foot())));
        trees
    }

    /// Beavers ate so many kcal of the trees in a chunk without going to any: see `graze`.
    fn fell_some(&mut self, pos: ChunkPos, mut kcal: f32, mut luck: impl FnMut() -> f32) {
        for tree in self.trees_to_fell(pos) {
            if kcal <= 0.0 {
                break;
            }
            if luck() < kcal / TREE {
                self.fell(&tree);
            }
            kcal -= TREE;
        }
    }

    /// The trees that beavers ate far away are felled in a chunk that was just loaded. Those that are stumps already count.
    pub(crate) fn fell_shares(&mut self, pos: ChunkPos) {
        let share = self.forage.shares.get(&pos).map_or(0.0, |eaten| eaten.trees);
        let Some(chunk) = self.chunk(pos).filter(|_| share > 0.0) else { return };
        let stumps = stumps_in(pos, chunk).count();
        let trees = self.trees_to_fell(pos);
        // The same each time, or coming back often would fell more.
        let luck = place_hash01(self.seed() ^ 0xFE12, pos.x, pos.z);
        let count = to_fell(trees.len(), stumps, share, luck);
        trees.iter().take(count).for_each(|tree| self.fell(tree));
    }

    /// Know what grows in a chunk now.
    pub(crate) fn find_plants(&mut self, pos: ChunkPos) {
        let Some(chunk) = self.chunk(pos) else { return };
        let plants = plants_in(self.seed(), pos, chunk);
        let roofed = self.bushes_in(pos).into_iter().filter(|&p| self.is_under_any_roof(p)).collect();
        self.forage.roofed.insert(pos, roofed);
        self.forage.plants.insert(pos, plants);
    }

    /// Know the trees in a chunk that's about to be loaded.
    pub(crate) fn find_trees(&mut self, pos: ChunkPos) {
        let trees = self.trees_in_chunk(pos).into_iter().filter(has_bark);
        let trees = trees.map(|t| Growth::of_tree(self.seed(), &t)).collect();
        self.forage.trees.insert(pos, trees);
    }

    /// What animals ate far away is missing in a chunk that was just loaded. The same plants go each time, so those that are
    /// missing already count.
    pub(crate) fn eat_shares(&mut self, pos: ChunkPos) {
        let Some(&Eaten { plants, bark, .. }) = self.forage.shares.get(&pos) else { return };
        // Moss is only found once what stood on it is gone.
        for _ in 0..2 {
            for growth in self.forage.plants.get(&pos).cloned().unwrap_or_default() {
                if growth.rank < plants[Plant::of(growth.block) as usize] && !self.is_under_glass(growth.p) {
                    self.remove_plant(&growth);
                }
            }
            self.find_plants(pos);
        }
        for growth in self.forage.trees.get(&pos).cloned().unwrap_or_default() {
            if growth.rank < bark {
                self.set_stripped(growth.p, true);
            }
        }
    }

    /// A tree grew here, which animals may eat the bark of.
    pub(crate) fn forage_on(&mut self, tree: &Tree) {
        let p = tree.foot();
        let growth = Growth::of_tree(self.seed(), tree);
        let trees = self.forage.trees.entry(ChunkPos::of_block(p.x, p.z)).or_default();
        trees.retain(|g| !same((g.p.x, g.p.z), (p.x, p.z)));
        if has_bark(tree) {
            trees.push(growth);
        } else {
            self.set_stripped(p, false);
        }
    }

    pub(crate) fn set_stripped(&mut self, p: IVec3, stripped: bool) {
        if self.forage.is_stripped(p) == stripped {
            return;
        }
        let trees = self.forage.stripped.or_default(ChunkPos::of_block(p.x, p.z));
        if stripped {
            trees.insert(p)
        } else {
            trees.remove(&p)
        };
        self.log_change(p, false);
    }

    /// Blocks in a chunk whose bark was eaten.
    pub fn stripped_in(&self, pos: ChunkPos) -> PlaceSet<IVec3> {
        self.forage.stripped.get(&pos).into_iter().flatten().flat_map(|&p| [p, p + IVec3::Y]).collect()
    }

    /// Remove a plant that was eaten, if it's still there. The bush is left of one with berries.
    fn remove_plant(&mut self, &Growth { p, block, .. }: &Growth) {
        let Some(here) = self.at(p) else { return };
        if block.cone_count().is_some() {
            return self.take_cones(p, u8::MAX);
        }
        let is_grass = block.is_tall_grass();
        match here.bush() {
            _ if is_grass && here.snowy_grass().is_some() => {
                self.set_snow(p, Block::of_snow(here.snowy_grass().unwrap_or(0)));
            }
            _ if is_grass && here.is_tall_grass() => self.set_snow(p, Block::Air),
            _ if here != block => return,
            Some((berry, _)) => self.put(p, berry.bush(Bush::Bare)),
            None if let Some(left) = here.when_grazed() => {
                // What grows on it stays, and so does that.
                if self.at(p + IVec3::Y).is_some_and(Block::is_plant) {
                    return;
                }
                self.put(p, left);
            }
            None => self.set_snow(p, self.left_without(p)),
        }
        self.log_change(p, false);
    }

    /// All of some that grow, within so far, and so far up or down.
    fn growth_near(
        &self,
        all: &HashMap<ChunkPos, Vec<Growth>>,
        at: Point,
        (far, up): (f32, f32),
        is_there: impl Fn(&Growth) -> bool,
    ) -> Vec<IVec3> {
        let range = |v: f32| ((v - far).floor() as i32).div_euclid(SIZE)..=((v + far) as i32).div_euclid(SIZE);
        let chunks = range(at.x.raw()).flat_map(|x| range(at.z.raw()).map(move |z| ChunkPos::new(x, z)));
        let distance = |g: &Growth| (center(g.p) - at).with_y(0.0).length();
        let here = at.floor().as_ivec3();
        let all = chunks.filter_map(|pos| all.get(&pos)).flatten();
        all.filter(|g| distance(g) < far && (g.p.y as f32 - at.y).abs() < up && is_there(g))
            .map(|g| near(g.p, here))
            .collect()
    }

    /// The berries around here, which some animals go far for.
    pub(crate) fn berries_near(&self, at: Point, deepest: f32) -> Vec<IVec3> {
        let berries = |g: &Growth| Plant::of(g.block) == Plant::Berries && self.is_edible(g, deepest);
        self.growth_near(&self.forage.plants, at, (FINDS_BERRIES, FINDS_BERRIES_UP), berries)
    }

    /// The cones around here that aren't high up, on trees or in hoards.
    pub(crate) fn cones_near(&self, at: Point, deepest: f32) -> Vec<IVec3> {
        let cones = |g: &Growth| Plant::of(g.block) == Plant::Cones && self.is_edible(g, deepest);
        self.growth_near(&self.forage.plants, at, (FINDS, FINDS_BERRIES_UP), cones)
    }

    /// Know of cones that weren't here before.
    pub(crate) fn note_cones(&mut self, p: IVec3, block: Block) {
        let rank = rank(self.seed(), p);
        if let Some(plants) = self.forage.plants.get_mut(&ChunkPos::of_block(p.x, p.z)) {
            plants.retain(|g| !same(g.p, p));
            plants.push(Growth { p, block, rank });
        }
    }

    /// The cones that hang on a tree. Some may be on the branches of one beside it.
    pub(crate) fn cones_on(&self, tree: &Tree) -> Vec<IVec3> {
        let at = center(tree.foot());
        let its = |g: &Growth| {
            let up = g.p.y - tree.y;
            (1..=tree.height + 2).contains(&up) && g.block.has_cones() && self.is_edible(g, f32::INFINITY)
        };
        self.growth_near(&self.forage.plants, at, (tree.species.reach() as f32 + 0.1, f32::INFINITY), its)
    }

    /// The plants around here that an animal eats, and that aren't under more than so many layers of snow.
    pub(crate) fn plants_near(&self, at: Point, deepest: f32, eats: impl Fn(Plant) -> bool) -> Vec<IVec3> {
        let edible = |g: &Growth| eats(Plant::of(g.block)) && self.is_edible(g, deepest);
        self.growth_near(&self.forage.plants, at, (FINDS, FINDS_UP), edible)
    }

    /// The trees around here with bark, or just those that beavers like.
    pub(crate) fn bark_near(&self, at: Point, best: bool) -> Vec<IVec3> {
        let liked = |g: &Growth| !best || matches!(g.block, Block::ThinBirchLog | Block::LarchLog);
        self.growth_near(&self.forage.trees, at, (FINDS, FINDS_UP), |g| liked(g) && self.is_bark(g))
    }

    /// How many kcal a kind gets at in a chunk, with or without the bark of trees. What's under snow counts less the deeper that
    /// is, as it takes longer to get at.
    pub(crate) fn within_reach(&self, kind: Kind, pos: ChunkPos, bark: bool) -> f32 {
        let species = kind.species();
        let eats = |g: &&Growth| {
            let food = crate::species::Food::of(Plant::of(g.block));
            kind.eats(food) && food != crate::species::Food::Cones && self.is_edible(g, species.digs)
        };
        let plants = self.forage.plants.get(&pos).into_iter().flatten().filter(eats);
        let plants = plants.map(|g| g.block.worth() * species.finds_under(self.snow_hiding(g.p).into()));
        let trees = self.forage.trees.get(&pos).into_iter().flatten().filter(|g| bark && self.is_bark(g));
        plants.sum::<f32>() + trees.count() as f32 * TREE
    }

    /// Whether a plant that an animal found is still there, and not under more than so many layers of snow.
    pub(crate) fn has_plant(&self, p: IVec3, deepest: f32) -> bool {
        let plants = self.forage.plants.get(&ChunkPos::of_block(p.x, p.z));
        plants.into_iter().flatten().find(|g| same(g.p, p)).is_some_and(|g| self.is_edible(g, deepest))
    }

    /// Whether a tree that an animal found is still there, with its bark.
    pub(crate) fn has_bark_left(&self, p: IVec3) -> bool {
        let trees = self.forage.trees.get(&ChunkPos::of_block(p.x, p.z));
        trees.into_iter().flatten().find(|g| same(g.p, p)).is_some_and(|g| self.is_bark(g))
    }

    fn is_bark(&self, g: &Growth) -> bool {
        !self.forage.is_stripped(g.p) && self.at(g.p) == Some(g.block)
    }

    /// Which plant grows here that an animal found.
    pub(crate) fn plant_at(&self, p: IVec3) -> Plant {
        Plant::of(self.at(p).unwrap_or_default())
    }

    /// How many layers of snow are over a plant that an animal found.
    pub(crate) fn snow_hiding(&self, p: IVec3) -> u8 {
        match self.at(p).unwrap_or_default() {
            here if here.is_grazed() => {
                let snow = (1..).map_while(|up| self.at(p + IVec3::Y * up).and_then(Block::snow));
                snow.fold(0, |deep: u8, (layers, _)| deep.saturating_add(layers))
            }
            here => here.snowy_grass().unwrap_or_else(|| self.buried(p)),
        }
    }

    fn is_edible(&self, &Growth { p, block, .. }: &Growth, deepest: f32) -> bool {
        let Some(here) = self.at(p) else { return false };
        if f32::from(self.snow_hiding(p)) > deepest {
            return false;
        }
        match block {
            // Sprouts are too small.
            _ if block.is_tall_grass() => {
                here.snowy_grass().is_some() || here.is_tall_grass() && here != Block::TallGrass1
            }
            _ if block.is_grazed() => {
                let above = self.at(p + IVec3::Y);
                here == block && above.is_some_and(|b| b == Block::Air || b.snow().is_some())
            }
            _ if block.cone_count().is_some() => here.cone_count().is_some(),
            _ => here == block,
        }
    }

    /// The bottom of the birch whose bark can be peeled off here, if there's any.
    pub(crate) fn bark_at(&self, p: IVec3) -> Option<IVec3> {
        let tree = self.tree_at(p).filter(|t| matches!(t.species, Species::Birch | Species::YoungBirch))?;
        let bottom = tree.foot();
        (p.y <= bottom.y + 1 && self.buried(p) < 8 && !self.forage.is_stripped(bottom)).then_some(bottom)
    }

    /// Take the bark off a birch, as if an animal had eaten it. `p` is where it's seen to be missing. Returns whether
    /// there was any.
    pub(crate) fn peel(&mut self, p: IVec3) -> bool {
        let Some(bottom) = self.bark_at(p) else { return false };
        self.lose_growth(bottom, true);
        true
    }

    /// A plant that was found is gone, or the bark of a tree.
    pub(crate) fn lose_growth(&mut self, p: IVec3, is_tree: bool) {
        if is_tree {
            return self.set_stripped(p, true);
        }
        let plants = self.forage.plants.get(&ChunkPos::of_block(p.x, p.z));
        if let Some(growth) = plants.and_then(|all| all.iter().find(|g| same(g.p, p))).copied() {
            if growth.block.cone_count().is_some() { self.take_cones(p, 1) } else { self.remove_plant(&growth) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Meal;
    use crate::climate::YEAR;
    use crate::eating::Mouthful;
    use crate::{Animal, Berry, DAY, Input, Sim, made};
    use glam::Vec3;

    fn settled() -> Sim {
        let mut sim = made::sim(1, 4);
        sim.animals.spawning = false;
        made::settle(&mut sim);
        sim
    }

    #[test]
    fn about_as_many_trees_stand_on_new_land_as_it_seems() {
        let (mut seems, mut stand) = ([0.0; 3], [0.0; 3]);
        for i in 0..1500 {
            let (cell_x, cell_z) = (i % 40 * 11, i / 40 * 13);
            let lie = lie_for_plants(1, cell_x * TREE_CELL + 1, cell_z * TREE_CELL + 1);
            seems.iter_mut().zip([lie.trees, lie.living, lie.barked]).for_each(|(all, share)| *all += share);
            let Some(tree) = crate::generate::tree(1, cell_x, cell_z) else { continue };
            let is = [true, is_for_beavers(&tree), has_bark(&tree)];
            stand.iter_mut().zip(is).for_each(|(all, is)| *all += f32::from(is));
        }
        assert!(stand[0] > 100.0, "{stand:?}");
        for (i, off) in [0.2, 0.2, 0.3].into_iter().enumerate() {
            assert!(f32::abs(seems[i] / stand[i] - 1.0) < off, "{seems:?} {stand:?}");
        }
    }

    #[test]
    fn grass_is_found_with_or_without_snow_on_it() {
        let mut sim = settled();
        let pos = ChunkPos::containing(sim.player.pos);
        let grass = |sim: &Sim| {
            let plants = plants_in(1, pos, sim.world.chunk(pos).unwrap());
            plants.into_iter().filter(|g| g.block.is_tall_grass()).map(|g| g.p).collect::<Vec<_>>()
        };
        let before = grass(&sim);
        assert!(!before.is_empty());
        for snow in [Block::SnowyGrass1, Block::SnowyGrass7] {
            before.iter().for_each(|&p| sim.world.put(p, snow));
            assert_eq!(grass(&sim), before, "{snow:?}");
        }
        before.iter().for_each(|&p| sim.world.put(p, Block::Snow2));
        assert!(grass(&sim).is_empty());
    }

    #[test]
    fn only_grown_bushes_in_the_light_bear_berries() {
        for bush in Bush::ALL {
            let block = Berry::Raspberry.bush(bush);
            let mut all = [0.0; FOOD];
            borne(1, (0, 0), &[Block::Stone, Block::Moss, block, Block::Air], 0, &mut all);
            let some = if matches!(bush, Bush::Bare | Bush::Ripe) { Plant::Berries.feeds() } else { 0.0 };
            assert_eq!(all[Food::Berries as usize], some, "{bush:?}");
        }
    }

    /// What was eaten where nobody is. Each time that's loaded, the same plants are missing, and not more of those that are left.
    #[test]
    fn what_was_eaten_far_away_is_missing_once_it_is_loaded() {
        let mut sim = settled();
        // Not where it's yet to be brought up to date.
        let chunks: Vec<_> = sim.world.grown.keys().copied().collect();
        let left = |world: &World| chunks.iter().map(|pos| world.forage.plants[pos].len()).sum::<usize>();
        let all = left(&sim.world);
        assert!(all > 1000, "{all}");
        sim.world.forage.shares =
            chunks.iter().map(|&pos| (pos, Eaten { plants: [0.5; PLANTS], bark: 0.5, trees: 0.0 })).collect();
        chunks.iter().for_each(|&pos| sim.world.eat_shares(pos));
        let once = left(&sim.world);
        assert!((0.4..0.6).contains(&(once as f32 / all as f32)), "{once} of {all}");
        chunks.iter().for_each(|&pos| sim.world.eat_shares(pos));
        assert_eq!(left(&sim.world), once);
        let trees = chunks.iter().map(|pos| sim.world.forage.trees[pos].len()).sum::<usize>();
        let stripped = sim.world.forage.stripped.iter().map(|(_, all)| all.len()).sum::<usize>();
        assert!(stripped > trees / 4 && stripped < trees * 3 / 4, "{stripped} of {trees}");
        // And that's saved.
        let loaded = made::load(&sim.save(), 4).unwrap().world;
        assert_eq!(loaded.forage.stripped.iter().map(|(_, all)| all.len()).sum::<usize>(), stripped);
    }

    #[test]
    fn a_bear_eats_cones_off_low_branches_and_out_of_hoards() {
        let eaten = [(0, Block::Cones3, Some(Block::Cones2)), (3, Block::PineCones, Some(Block::PineLeaves))];
        for (up, block, left) in eaten.into_iter().chain([(6, Block::PineCones, None)]) {
            let mut sim = made::sim(1, 1);
            (sim.animals.spawning, sim.time) = (false, 1.5 * DAY);
            let top = sim.world.prepare(0, 0).floor().as_ivec3();
            let p = top + IVec3::new(3, up, 0);
            sim.world.set(p, block);
            sim.world.forage.plants.values_mut().for_each(Vec::clear);
            sim.world.note_cones(p, block);
            let mut bear = Animal::at(Kind::Bear, center(top));
            (bear.food, bear.on_ground) = (0.5, true);
            let goes = sim.find_meal(&mut bear);
            assert_eq!(goes, left.map(|_| (p, Meal::Cones)), "{up} up");
            let Some(left) = left else { continue };
            sim.animals.all = vec![bear];
            let eats = (0..1200).any(|_| {
                sim.player.pos = Point::from(center(top) + Vec3::X * 60.0);
                sim.tick(&Input::default());
                sim.world.at(p) == Some(left)
            });
            assert!(eats, "{up} up: {:?}, it's at {}", sim.world.at(p), sim.animals.all[0].pos);
        }
        assert!(!Kind::Deer.eats(crate::species::Food::Cones));
    }

    #[test]
    fn a_bear_does_not_look_for_a_way_to_cones_that_are_too_high_each_time_it_ate() {
        let mut sim = made::sim(1, 1);
        (sim.animals.spawning, sim.time) = (false, 1.5 * DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        let p = top + IVec3::new(3, 4, 0);
        sim.world.set(p, Block::PineCones);
        sim.world.forage.plants.values_mut().for_each(Vec::clear);
        sim.world.note_cones(p, Block::PineCones);
        assert_eq!(sim.world.cones_near(center(top), 0.0).len(), 1);
        let mut bear = Animal::at(Kind::Bear, center(top));
        (bear.food, bear.on_ground) = (0.5, true);
        let mut looks = |bear: &mut Animal| {
            sim.animals.looks.set(0);
            assert_eq!(sim.find_meal(bear), None);
            // It had another meal since.
            bear.looked[crate::paths::Aim::Meal as usize] = 0;
            sim.ticks += 5 * crate::TICK_RATE as u32;
            sim.animals.looks.get()
        };
        assert!(looks(&mut bear) > 0);
        assert_eq!(looks(&mut bear), 0);
    }

    /// Those that beavers ate where nobody is.
    #[test]
    fn trees_eaten_far_away_are_felled_once_and_can_grow_back() {
        let mut sim = settled();
        let chunks: Vec<_> = sim.world.grown.keys().copied().collect();
        let foods = |world: &World| {
            let sum = |of: &dyn Fn(ChunkPos, &Chunk) -> [f32; FOOD]| {
                chunks.iter().map(|&pos| of(pos, &world.chunks[&pos])[Food::Trees as usize] / TREE).sum::<f32>()
            };
            (sum(&|pos, chunk| world.standing_in(pos, chunk)), sum(&|pos, chunk| world.borne_in(pos, chunk)))
        };
        let (all, bears) = foods(&sim.world);
        assert!(all > 20.0 && all == bears, "{all} {bears}");
        sim.world.forage.shares = chunks.iter().map(|&pos| (pos, Eaten { trees: 0.5, ..Eaten::default() })).collect();
        let mut visit = |later: f64| {
            sim.time += later;
            sim.world.time = sim.time;
            chunks.iter().for_each(|&pos| sim.world.tend(pos));
            let before = foods(&sim.world).0;
            chunks.iter().for_each(|&pos| sim.world.fell_shares(pos));
            let (left, bears) = foods(&sim.world);
            (before - left, left, bears)
        };
        let (_, left, bears) = visit(0.0);
        assert!((0.4..0.6).contains(&(left / all)), "{left} of {all}");
        assert_eq!(bears, all, "others can grow there");
        assert_eq!(visit(0.0), (0.0, left, bears), "they're only felled once");
        // Neither do stumps pile up, nor does it end.
        for _ in 0..6 {
            let (felled, left, bears) = visit(YEAR);
            assert!(felled > all / 4.0 && bears - left < 2.0 * all, "{felled} {left} {bears} of {all}");
        }
    }

    #[test]
    fn stumps_count_as_eaten_and_others_are_felled_only_for_the_rest() {
        assert_eq!([0.0, 0.5, 0.96].map(|luck| to_fell(10, 0, 0.45, luck)), [4, 5, 5]);
        assert_eq!([0, 4, 5, 10].map(|stumps| to_fell(10 - stumps, stumps, 0.5, 0.0)), [5, 1, 0, 0]);
        assert_eq!(to_fell(3, 0, 1.0, 0.99), 3);
    }

    #[test]
    fn other_trees_are_felled_later() {
        let mut world = settled().world;
        let pos = *world.grown.keys().max_by_key(|pos| world.trees_to_fell(**pos).len()).unwrap();
        let first = world.trees_to_fell(pos);
        assert!(first.len() > 3 && first == world.trees_to_fell(pos));
        world.time += YEAR;
        assert_ne!(first, world.trees_to_fell(pos));
    }

    #[test]
    fn who_finds_nothing_doesnt_look_again_for_a_while() {
        let mut sim = made::sim(1, 1);
        let top = sim.world.prepare(0, 0);
        (sim.world.forage.plants, sim.world.forage.trees) = Default::default();
        let mut deer = Animal::at(Kind::Deer, top);
        deer.food = 0.1;
        assert_eq!(sim.find_meal(&mut deer), None);
        let mut looks_after = |seconds: u32| {
            sim.ticks = seconds * crate::TICK_RATE as u32;
            deer.looks_again(crate::paths::Aim::Meal, sim.ticks)
        };
        assert_eq!([1, 29, 61].map(&mut looks_after), [false, false, true]);
    }

    #[test]
    fn who_cant_get_to_any_food_gives_up_though_each_look_takes_all_that_one_tick_has() {
        let mut sim = made::sim(1, 2);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        // Up in the air.
        let p = top + IVec3::new(2, 2, 0);
        sim.world.set(p, Block::Shrub);
        sim.world.forage.plants.clear();
        let growth = Growth { p, block: Block::Shrub, rank: 0.5 };
        sim.world.forage.plants.entry(ChunkPos::of_block(p.x, p.z)).or_default().push(growth);
        let mut deer = Animal::at(Kind::Deer, center(top));
        deer.food = 0.9;
        // Any look is the last in its tick.
        sim.animals.looks.set(crate::paths::MOST - 1);
        assert_eq!(sim.find_meal(&mut deer), None);
        assert!(sim.has_to_wait(&deer) && !deer.finds_nothing, "it has looked as far as it may in one tick");
        for tick in 1..5 {
            sim.ticks = tick;
            sim.animals.looks.set(crate::paths::MOST - 1);
            assert_eq!(sim.find_meal(&mut deer), None);
        }
        assert!(deer.finds_nothing);
    }

    #[test]
    fn only_what_isnt_too_deep_in_snow_is_within_reach() {
        let mut sim = made::sim(1, 1);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        let (pos, tree) = (ChunkPos::of_block(top.x, top.z), top + IVec3::new(3, 0, 3));
        let growth = |p, block| Growth { p, block, rank: 0.5 };
        sim.world.forage.plants = [(pos, vec![growth(top, Block::Shrub)])].into_iter().collect();
        sim.world.forage.trees = [(pos, vec![growth(tree, Block::ThinBirchLog)])].into_iter().collect();
        sim.world.set(top, Block::Shrub);
        sim.world.set(tree, Block::ThinBirchLog);
        let mut finds = |snow: u8| {
            sim.world.bury(top, snow);
            [false, true].map(|bark| sim.world.within_reach(Kind::Deer, pos, bark))
        };
        let shrub = Plant::Shrubs.feeds();
        assert_eq!(finds(0), [shrub, shrub + TREE]);
        let deep = finds(6)[0];
        assert!(deep > 0.0 && deep < 0.1 * shrub, "it takes long to get at that: {deep}");
        assert_eq!(finds(7), [0.0, TREE], "bark is over the snow");
    }

    #[test]
    fn nobody_stops_on_its_way_for_what_is_deep_in_snow() {
        let mut sim = made::sim(1, 1);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        let growth = Growth { p: top, block: Block::Shrub, rank: 0.5 };
        sim.world.forage.plants = [(ChunkPos::of_block(top.x, top.z), vec![growth])].into_iter().collect();
        sim.world.set(top, Block::Shrub);
        let mut stops = |snow: u8| {
            sim.world.bury(top, snow);
            sim.animals.looks.set(0);
            // Not so hungry that it eats bark.
            let mut deer = Animal::at(Kind::Deer, center(top));
            deer.food = 0.7;
            (sim.stops_to_eat(&mut deer), deer.looked[crate::paths::Aim::Meal as usize] > sim.ticks)
        };
        assert_eq!([0, 3, 6].map(&mut stops), [(true, false), (true, false), (false, true)]);
    }

    #[test]
    fn food_is_only_there_for_whoever_gets_to_it_first() {
        let mut sim = made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        sim.world.set(p, Block::ThinBirchLog);
        let growth = Growth { p, block: Block::ThinBirchLog, rank: 0.5 };
        sim.world.forage.trees.entry(ChunkPos::of_block(p.x, p.z)).or_default().push(growth);
        assert!(sim.world.has_bark_left(p));
        assert_eq!(sim.world.eat_bark(p, false), sim.world.eat_bark(p, true));
        assert_eq!(sim.world.eat_bark(p, true), Mouthful::NOTHING);
        assert!(!sim.world.has_bark_left(p));
        let p = p + IVec3::X;
        sim.world.set(p, Block::Shrub);
        let growth = Growth { p, block: Block::Shrub, rank: 0.5 };
        sim.world.forage.plants.clear();
        sim.world.forage.plants.entry(ChunkPos::of_block(p.x, p.z)).or_default().push(growth);
        assert!(sim.world.has_plant(p, f32::INFINITY));
        assert_eq!(sim.world.eat_plant(p, false), sim.world.eat_plant(p, true));
        assert_eq!(sim.world.eat_plant(p, true), Mouthful::NOTHING);
        assert!(!sim.world.has_plant(p, f32::INFINITY));
    }

    #[test]
    fn only_those_who_dig_deep_get_to_lichen_under_a_block_of_snow() {
        let mut sim = made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        sim.world.set(p, Block::Lichen);
        let growth = Growth { p, block: Block::Lichen, rank: 0.5 };
        sim.world.forage.plants.clear();
        sim.world.forage.plants.entry(ChunkPos::of_block(p.x, p.z)).or_default().push(growth);
        let [deer, sheep] = [Kind::Deer, Kind::Sheep].map(|kind| kind.species().digs);
        for (snow, deep, found) in [
            ([Block::Snow3, Block::Air], 3, [true, true]),
            ([Block::Snow, Block::Snow2], 10, [false, true]),
            ([Block::Snow, Block::Snow], 16, [false, false]),
            ([Block::Stone, Block::Air], 0, [false, false]),
        ] {
            (1..).zip(snow).for_each(|(up, block)| sim.world.set(p + IVec3::Y * up, block));
            assert_eq!(sim.world.snow_hiding(p), deep);
            assert_eq!([deer, sheep].map(|digs| sim.world.has_plant(p, digs)), found, "{snow:?}");
        }
    }

    #[test]
    fn who_has_to_wait_for_their_turn_finds_food_right_after() {
        let mut sim = made::sim(1, 1);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        let shrub = top + IVec3::X * 2;
        let growth = Growth { p: shrub, block: Block::Shrub, rank: 0.5 };
        sim.world.forage.plants = [(ChunkPos::of_block(top.x, top.z), vec![growth])].into_iter().collect();
        sim.world.set(shrub, Block::Shrub);
        let mut deer = Animal::at(Kind::Deer, center(top));
        deer.food = 0.9;
        let mut finds = |deer: &mut Animal, looks: usize, ticks: u32| {
            (sim.ticks, _) = (ticks, sim.animals.looks.set(looks));
            sim.find_meal(deer)
        };
        let meal = Some((shrub, Meal::Plant));
        assert_eq!(finds(&mut deer, usize::MAX, 0), None);
        assert_eq!(finds(&mut deer, 0, 1), meal);
    }

    #[test]
    fn animals_go_on_to_the_meal_they_chose_unless_its_gone_or_they_are_stuck() {
        let mut sim = made::sim(1, 1);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        let (chosen, nearer) = (top + IVec3::X * 6, top - IVec3::X);
        let growth = |p| Growth { p, block: Block::Shrub, rank: 0.5 };
        let grow = |sim: &mut Sim, all: &[IVec3]| {
            sim.world.forage.plants.clear();
            for &p in all {
                sim.world.forage.plants.entry(ChunkPos::of_block(p.x, p.z)).or_default().push(growth(p));
                sim.world.set(p, Block::Shrub);
            }
        };
        let goes_to = |sim: &mut Sim, deer: &mut Animal, tick: u32, p: IVec3| {
            (sim.ticks, _) = (tick, sim.animals.looks.set(0));
            sim.find_meal(deer).is_some_and(|m| same(m.0, p))
        };
        let mut deer = Animal::at(Kind::Deer, center(top));
        deer.food = 0.9;
        grow(&mut sim, &[chosen]);
        assert!(goes_to(&mut sim, &mut deer, 0, chosen));
        grow(&mut sim, &[chosen, nearer]);
        deer.pos += Vec3::X;
        assert!(goes_to(&mut sim, &mut deer, 1000, chosen), "it's on its way there");
        assert!(goes_to(&mut sim, &mut deer, 2000, nearer), "it got no farther");
        deer.pos = center(nearer);
        assert!(goes_to(&mut sim, &mut deer, 3000, nearer), "it stands there and eats");
        sim.world.set(nearer, Block::Air);
        assert!(goes_to(&mut sim, &mut deer, 4000, chosen), "someone else ate it");
    }

    #[test]
    fn deer_dig_deep_for_plants_unless_there_is_bark() {
        let mut sim = made::sim(1, 1);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        let (near, far, tree) = (top + IVec3::X * 2, top + IVec3::X * 4, top + IVec3::Z * 4);
        let pos = ChunkPos::of_block(top.x, top.z);
        let growth = |p, block| Growth { p, block, rank: 0.5 };
        sim.world.forage.plants =
            [(pos, vec![growth(near, Block::Shrub), growth(far, Block::Shrub)])].into_iter().collect();
        sim.world.forage.trees = [(pos, vec![growth(tree, Block::ThinBirchLog)])].into_iter().collect();
        sim.world.set(near, Block::Shrub);
        sim.world.set(far, Block::Shrub);
        let meal = |sim: &Sim, food| {
            sim.animals.looks.set(0);
            let mut deer = Animal::at(Kind::Deer, center(top));
            deer.food = food;
            sim.find_meal(&mut deer)
        };
        sim.world.bury(near, 6);
        sim.world.bury(far, 3);
        assert_eq!(meal(&sim, 0.9), Some((far, Meal::Plant)), "what's under less snow comes first");
        sim.world.bury(far, 7);
        assert_eq!(meal(&sim, 0.3), Some((near, Meal::Plant)));
        sim.world.set(tree, Block::ThinBirchLog);
        assert_eq!(meal(&sim, 0.3), Some((tree, Meal::Tree)));
        assert_eq!(meal(&sim, 0.9), Some((near, Meal::Plant)), "only hungry ones eat bark");
        sim.world.bury(near, 7);
        assert_eq!(meal(&sim, 0.9), None);
    }

    #[test]
    fn animals_eat_plants_and_then_bark() {
        for plants_left in [true, false] {
            let mut sim = settled();
            if !plants_left {
                let all: Vec<_> = sim.world.forage.plants.values().flatten().map(|g| g.p).collect();
                // What had something on it, too.
                (0..2).for_each(|_| all.iter().for_each(|&p| sim.world.lose_growth(p, false)));
            }
            // By a birch, where there's nothing in its way.
            let distance = |g: &Growth| (g.p.as_vec3() - sim.player.pos).with_y(0.0).length();
            let birches = sim.world.forage.trees.values().flatten().filter(|g| g.block == Block::ThinBirchLog);
            let birches = birches.filter(|g| distance(g) > 16.0);
            let tree = birches.min_by(|a, b| distance(a).total_cmp(&distance(b))).expect("there are some").p;
            let mut deer = Animal::at(Kind::Deer, tree.as_vec3() + Vec3::new(1.5, 1.0, 0.5));
            deer.food = 0.2;
            sim.animals.all.push(deer);
            let stripped = |sim: &Sim| sim.world.forage.stripped.iter().map(|(_, all)| all.len()).sum::<usize>();
            for _ in 0..60 * 60 {
                (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
                sim.tick(&Input::default());
            }
            assert!(sim.animals.all[0].food > 0.2);
            assert_eq!(stripped(&sim) == 0, plants_left);
        }
    }

    /// How much deer could eat on wild land by latitude in autumn and winter, in kcal a chunk: all that stands there but bark,
    /// what of that they get at, and bark:
    /// `ROWS=0,5,10 PLACES=4 cargo test --release report_reachable -- --ignored --nocapture`. `ROWS` are of squares.
    #[test]
    #[ignore = "it's a report"]
    fn report_reachable() {
        let env = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
        println!("reach row warmer day stands within_reach bark");
        for row in env("ROWS", "0,5,10").split(',').map(|row| row.parse::<i32>().unwrap()) {
            let z = ((row * crate::regions::SIDE + crate::regions::SIDE / 2) * SIZE) as f32;
            let (mut sums, mut chunks) = (vec![[0.0; 3]; 20], 0);
            for place in 0..env("PLACES", "4").parse().unwrap() {
                let mut sim = Sim::new(1 + place, 4);
                sim.time = 5.0 * crate::DAY;
                (sim.player.pos.x, sim.player.pos.z) = ((place as f32 * 3000.0 + 100.0).into(), z.into());
                let middle = ChunkPos::containing(sim.player.pos);
                for _ in 0..2 {
                    sim.world.stream(&[middle]);
                    while !sim.world.is_settled() {
                        sim.world.stream(&[middle]);
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                let world = &mut sim.world;
                let land: Vec<_> = middle.within(3).into_iter().filter(|&pos| world.is_snowed(pos)).collect();
                chunks += land.len();
                for sums in &mut sums {
                    for &pos in &land {
                        let stands = world.standing_in(pos, &world.chunks[&pos]);
                        let [reach, all] = [false, true].map(|bark| world.within_reach(Kind::Deer, pos, bark));
                        let more = [stands[Food::Grass as usize], reach, all - reach];
                        sums.iter_mut().zip(more).for_each(|(sum, more)| *sum += more);
                    }
                    land.iter().for_each(|&pos| world.fall_behind(pos));
                    world.time += crate::DAY;
                    world.catch_up(&land);
                }
            }
            for (i, sums) in sums.iter().enumerate() {
                let [stands, reach, bark] = sums.map(|sum| sum / chunks as f32);
                let warmer = crate::climate::latitude_warmth(z);
                println!("reach {row} {warmer:.0} {} {stands:.0} {reach:.0} {bark:.0}", 5 + i);
            }
        }
    }
}
