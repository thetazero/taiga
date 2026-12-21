//! What animals eat: plants, moss and lichen, and the bark and twigs of trees.

use crate::by_chunk::ByChunk;
use crate::chunk::{Chunk, ChunkPos, SIZE, all_columns, in_chunk};
use crate::chunk_manager::{ChunkEvent, ChunkListener, gone};
use crate::ecology::TREE_REGROWS;
use crate::feeding::TREE;
use crate::generate::{Species, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::place_hash01;
use crate::paths::center;
use crate::places::{PlaceSet, Places, same};
use crate::torus::near;
use crate::{Block, DAY, Point, World, grass};
use glam::IVec3;

impl Block {
    /// Ground that animals eat.
    fn is_grazed(self) -> bool {
        matches!(self, Block::Moss | Block::Lichen | Block::SandyLichen | Block::BogMoss)
    }

    /// What grows on the ground that animals eat, besides tall grass.
    fn is_browsed(self) -> bool {
        self.is_ripe_bush()
            || matches!(self, Block::Mushroom | Block::CaveFungus | Block::Shrub | Block::Sedge | Block::Reeds)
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
}

/// How many kinds there are.
pub(crate) const PLANTS: usize = 6;

impl Plant {
    pub const ALL: [Plant; PLANTS] =
        [Plant::Grass, Plant::Berries, Plant::Moss, Plant::Shrubs, Plant::Mushrooms, Plant::Fungi];

    /// Which of them a block is that animals eat.
    pub(crate) fn of(block: Block) -> Self {
        match block {
            _ if block.is_ripe_bush() => Plant::Berries,
            _ if block.is_grazed() => Plant::Moss,
            Block::Shrub | Block::Sedge => Plant::Shrubs,
            Block::Mushroom => Plant::Mushrooms,
            Block::CaveFungus => Plant::Fungi,
            _ => Plant::Grass,
        }
    }

    /// Whether it grows back while it's cold outside, too: it's never that cold in a cave.
    pub(crate) fn grows_in_winter(self) -> bool {
        self == Plant::Fungi
    }
}

/// Whether animals eat the bark of a tree.
pub(crate) fn has_bark(tree: &Tree) -> bool {
    !matches!(tree.species, Species::Spruce | Species::Dead)
}

/// How far off animals find something to eat, in blocks, and up or down.
const FINDS: f32 = 8.0;
const FINDS_UP: f32 = 2.5;
/// The same for berries and those that like them best.
const FINDS_BERRIES: f32 = 22.0;
const FINDS_BERRIES_UP: f32 = 5.0;
/// How many warm days it takes for a plant to grow back, whether it was picked, eaten or frozen, near or far away.
/// That's soon enough for what winter took to be back in spring.
pub(crate) const GROWS_BACK: f32 = 3.0;
/// How many chunks are brought up to date at a time.
const CHUNKS_AT_A_TIME: usize = 2;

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

/// How much some plants would feed if none were eaten, and how much of that was eaten or picked here, and not far away.
#[derive(Clone, Copy, Default)]
pub(crate) struct Standing {
    pub feeds: f32,
    pub eaten: f32,
}

impl Standing {
    /// How much of the others has to be missing for this share of all to be.
    pub(crate) fn still_missing(&self, share: f32) -> f32 {
        let eaten = if self.feeds > 0.0 { self.eaten / self.feeds } else { 0.0 };
        if share > eaten { (share - eaten) / (1.0 - eaten) } else { 0.0 }
    }
}

/// What's been eaten. Where the player isn't near, only how much is known; which plants those are follows from
/// their ranks once they're loaded.
#[derive(Default)]
pub(crate) struct Forage {
    /// How much of each of `Plant::ALL`, and of the trees, has been eaten, 0 to 1, by chunk.
    pub shares: HashMap<ChunkPos, ([f32; PLANTS], f32)>,
    /// What grows in the chunks that are loaded.
    plants: HashMap<ChunkPos, Vec<Growth>>,
    trees: HashMap<ChunkPos, Vec<Growth>>,
    /// What grows back where plants were eaten or picked. Kept like `World::buried`.
    pub taken: ByChunk<Places<IVec3, Block>>,
    /// Bushes that were planted: those grow like crops, and aren't of what grows here.
    planted: PlaceSet<IVec3>,
    /// Trees without bark.
    pub(crate) stripped: HashMap<ChunkPos, PlaceSet<IVec3>>,
    /// What was seen being eaten: whether it's a tree, and `World::plant_age_at` there then.
    pub bitten: Places<IVec3, (bool, f64)>,
    /// Chunks that are yet to be brought up to date.
    turn: Vec<ChunkPos>,
}

impl Forage {
    fn share(&self, p: IVec3) -> ([f32; PLANTS], f32) {
        self.shares.get(&ChunkPos::of_block(p.x, p.z)).copied().unwrap_or_default()
    }

    /// Whether something should be eaten.
    fn is_eaten(&self, growth: &Growth, is_tree: bool) -> bool {
        let (plants, trees) = self.share(growth.p);
        let share = if is_tree { trees } else { plants[Plant::of(growth.block) as usize] };
        growth.rank < share || self.bitten.contains_key(&growth.p)
    }

    pub fn is_taken(&self, p: IVec3) -> bool {
        self.taken.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|t| t.contains_key(&p))
    }

    /// What there is on loaded land of each of `Plant::ALL`, and then of the trees.
    pub(crate) fn standing(&self) -> [Standing; PLANTS + 1] {
        let mut all = [Standing::default(); PLANTS + 1];
        let plants = self.plants.values().flatten().map(|g| (Plant::of(g.block) as usize, g, g.block.worth()));
        for (what, growth, feeds) in plants.chain(self.trees.values().flatten().map(|g| (PLANTS, g, TREE))) {
            let of = &mut all[what];
            of.feeds += feeds;
            of.eaten += if self.bitten.contains_key(&growth.p) { feeds } else { 0.0 };
        }
        all
    }

    /// How much of a kind of plant is missing on loaded land, 0 to 1.
    #[cfg(test)]
    pub(crate) fn gone(&self, plant: Plant) -> f32 {
        let all: Vec<_> = self.plants.values().flatten().filter(|g| Plant::of(g.block) == plant).collect();
        all.iter().filter(|g| self.is_taken(g.p)).count() as f32 / all.len().max(1) as f32
    }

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
        let gone: HashSet<_> = gone(events).map(|(pos, _)| pos).collect();
        if gone.is_empty() {
            return;
        }
        self.bitten.retain(|p, _| !gone.contains(&ChunkPos::of_block(p.x, p.z)));
        let kept: [&mut dyn ChunkListener; 4] =
            [&mut self.plants, &mut self.trees, &mut self.stripped, &mut self.taken];
        kept.into_iter().for_each(|kept| kept.hear(events));
    }
}

/// What's left of something that was eaten.
fn leftover(block: Block) -> Block {
    match block {
        Block::Moss | Block::Lichen => Block::Needles,
        Block::SandyLichen => Block::Sand,
        Block::BogMoss => Block::Peat,
        _ if let Some((berry, true)) = block.bush() => berry.bush(false),
        _ => Block::Air,
    }
}

/// Whether it's tall grass, snow, or both in the same cell.
fn is_grass_or_snow(block: Block) -> bool {
    block.is_tall_grass() || block.lying_snow().is_some()
}

/// Whether something lies or grows on the ground without being what animals find there.
fn is_over_plants(block: Block) -> bool {
    let is_tree = block.is_leaves() || block.is_log();
    matches!(block, Block::Air | Block::ReedsTop) || is_tree || is_grass_or_snow(block)
}

/// The plants in a chunk that animals eat, with those that are to grow back.
fn plants_in(seed: u32, pos: ChunkPos, chunk: &Chunk, taken: &Places<IVec3, Block>) -> Vec<Growth> {
    let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
    let growth = |p, block| Growth { p, block, rank: rank(seed, p) };
    let mut plants = Vec::new();
    for (x, z) in all_columns() {
        // Under any tree.
        let column = chunk.under_sky(x, z);
        if let Some(y) = column.iter().rposition(|&b| !is_over_plants(b)) {
            let p = corner + IVec3::new(x, y as i32, z);
            let over = column.get(y + 1).copied().unwrap_or(Block::Air);
            let is_free = over == Block::Air || is_grass_or_snow(over);
            match column[y] {
                block if block.is_browsed() || block.is_grazed() => plants.push(growth(p, block)),
                block if block.is_grassy() && is_free && grass::grows(seed, p.x, p.z) => {
                    plants.push(growth(p + IVec3::Y, Block::TallGrass3));
                }
                _ => {}
            }
        }
        // What's under all that. Hardly any have some, and this is a lot quicker than to look for where.
        if column.iter().fold(false, |any, b| any | (*b == Block::CaveFungus)) {
            let fungi = column.iter().enumerate().filter(|(_, b)| **b == Block::CaveFungus);
            plants.extend(fungi.map(|(y, &block)| growth(corner + IVec3::new(x, y as i32, z), block)));
        }
    }
    plants.retain(|g| !taken.contains_key(&g.p));
    plants.extend(taken.iter().map(|(&p, &block)| growth(p, block)));
    // In whatever order those were.
    plants.sort_by_key(|g| (g.p.x, g.p.z, g.p.y));
    plants
}

/// What grows back where something was eaten, by what there was before.
pub(crate) fn grew_at(chunk: &Chunk, p: IVec3) -> Option<Block> {
    let block = chunk.at(p);
    if block.is_browsed() || block.is_grazed() {
        Some(block)
    } else {
        chunk.at(p - IVec3::Y).is_grassy().then_some(Block::TallGrass3)
    }
}

/// The plants that there were, but that somebody picked.
pub(crate) fn picked(seed: u32, pos: ChunkPos, before: &Chunk, now: &Chunk) -> Vec<(IVec3, Block)> {
    let plants = plants_in(seed, pos, before, &Places::default()).into_iter().map(|g| (g.p, g.block));
    plants.filter(|&(p, block)| block.is_browsed() && now.at(p) == leftover(block)).collect()
}

impl World {
    /// Know what grows in a chunk that's about to be loaded, and eat what should be from it. Returns whether that
    /// changed it.
    pub(crate) fn forage_in(&mut self, pos: ChunkPos, chunk: &mut Chunk) -> bool {
        let seed = self.seed();
        let before = self.forage.taken.get(&pos).cloned().unwrap_or_default();
        let mut plants = plants_in(seed, pos, chunk, &before);
        plants.retain(|g| !self.forage.planted.contains(&g.p));
        let mut taken = before.clone();
        let mut changed = false;
        for growth in plants.iter().filter(|g| self.forage.is_eaten(g, false)) {
            let Growth { p, block, .. } = *growth;
            taken.insert(p, block);
            let (x, z) = in_chunk(p.x, p.z);
            if !block.is_tall_grass() && chunk.get(x, p.y, z) == block {
                chunk.set(x, p.y, z, leftover(block));
                chunk.drop_reeds_top(x, p.y, z);
                changed = true;
            }
        }
        let trees: Vec<_> = self.trees_in_chunk(pos).into_iter().filter(has_bark).collect();
        let trees: Vec<_> = trees.iter().map(|t| Growth::of_tree(seed, t)).collect();
        let stripped = trees.iter().filter(|t| self.forage.is_eaten(t, true)).map(|t| t.p).collect();
        if taken != before {
            self.forage.taken.insert(pos, taken);
        }
        self.forage.stripped.insert(pos, stripped);
        self.forage.plants.insert(pos, plants);
        self.forage.trees.insert(pos, trees);
        changed
    }

    /// A tree grew here, which animals may eat the bark of.
    pub(crate) fn forage_on(&mut self, tree: &Tree) {
        let p = tree.foot();
        let pos = ChunkPos::of_block(p.x, p.z);
        let is_eaten = has_bark(tree);
        let growth = Growth::of_tree(self.seed(), tree);
        let trees = self.forage.trees.entry(pos).or_default();
        trees.retain(|g| !same((g.p.x, g.p.z), (p.x, p.z)));
        if is_eaten {
            trees.push(growth);
        }
        self.set_stripped(p, is_eaten && self.forage.is_eaten(&growth, true));
    }

    /// Let what animals ate far away go missing, and what had the time grow back, a few chunks at a time.
    pub(crate) fn tick_forage(&mut self) {
        for _ in 0..CHUNKS_AT_A_TIME {
            let Some(pos) = self.forage.turn.pop() else {
                self.forage.turn = self.forage.plants.keys().copied().collect();
                return;
            };
            // Both are put back below.
            let Some(plants) = self.forage.plants.remove(&pos) else { continue };
            let trees = self.forage.trees.remove(&pos).unwrap_or_default();
            for (growth, is_tree) in plants.iter().map(|g| (g, false)).chain(trees.iter().map(|g| (g, true))) {
                let grows_back = if is_tree { TREE_REGROWS } else { GROWS_BACK };
                let age = |then: f64| (self.plant_age_at(growth.p, growth.block) - then) / DAY;
                if self.forage.bitten.get(&growth.p).is_some_and(|b| age(b.1) > f64::from(grows_back)) {
                    self.forage.bitten.remove(&growth.p);
                }
                let eaten = self.forage.is_eaten(growth, is_tree);
                let was = if is_tree { self.forage.is_stripped(growth.p) } else { self.forage.is_taken(growth.p) };
                match (is_tree, eaten) {
                    _ if eaten == was => {}
                    (true, _) => self.set_stripped(growth.p, eaten),
                    (false, true) => self.take(growth),
                    (false, false) => self.give_back(growth),
                }
            }
            self.forage.plants.insert(pos, plants);
            self.forage.trees.insert(pos, trees);
        }
    }

    fn set_stripped(&mut self, p: IVec3, stripped: bool) {
        let trees = self.forage.stripped.entry(ChunkPos::of_block(p.x, p.z)).or_default();
        if if stripped { trees.insert(p) } else { trees.remove(&p) } {
            self.log_change(p, false);
        }
    }

    /// Blocks in a chunk whose bark was eaten.
    pub fn stripped_in(&self, pos: ChunkPos) -> PlaceSet<IVec3> {
        self.forage.stripped.get(&pos).into_iter().flatten().flat_map(|&p| [p, p + IVec3::Y]).collect()
    }

    /// Remove a plant that was eaten, if it's there.
    fn take(&mut self, &Growth { p, block, .. }: &Growth) {
        let Some(here) = self.at(p) else { return };
        match block {
            _ if block.is_tall_grass() => {
                if !self.at(p - IVec3::Y).is_some_and(Block::is_grassy) {
                    return;
                }
                if let Some(layers) = here.snowy_grass() {
                    self.set_snow(p, Block::of_snow(layers));
                } else if here.is_tall_grass() {
                    self.set_snow(p, Block::Air);
                }
            }
            _ if here != block => return,
            _ if block.is_grazed() => {
                // What grows on it stays.
                if self.at(p + IVec3::Y).is_some_and(Block::is_plant) {
                    return;
                }
                self.put(p, leftover(block));
            }
            _ if block.is_ripe_bush() => self.put(p, leftover(block)),
            _ => self.set_snow(p, self.left_without(p)),
        }
        self.forage.taken.or_default(ChunkPos::of_block(p.x, p.z)).insert(p, block);
        self.log_change(p, false);
    }

    /// Let a plant that's gone grow again, unless something is in the way for now.
    fn give_back(&mut self, &Growth { p, block, .. }: &Growth) {
        let pos = ChunkPos::of_block(p.x, p.z);
        let Some(here) = self.at(p) else { return };
        if block.is_tall_grass() {
            self.cut_grass(p);
            if let Some(last) = self.grown.get_mut(&pos) {
                *last = f64::NEG_INFINITY;
            }
        } else if block.is_grazed() {
            if here == leftover(block) {
                self.put(p, block);
            }
        } else if self.snow_at(p).is_some() {
            return;
        } else if here == leftover(block) && self.at(p - IVec3::Y).is_some_and(|b| b.is_ground() && !b.is_tilled()) {
            self.set_snow(p, block);
        } else if here != block {
            return;
        }
        if let Some(taken) = self.forage.taken.get_mut(&pos) {
            taken.remove(&p);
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

    /// The plants around here that an animal eats, and that aren't under more than so many layers of snow.
    pub(crate) fn plants_near(&self, at: Point, deepest: f32, eats: impl Fn(Plant) -> bool) -> Vec<IVec3> {
        let edible = |g: &Growth| eats(Plant::of(g.block)) && self.is_edible(g, deepest);
        self.growth_near(&self.forage.plants, at, (FINDS, FINDS_UP), edible)
    }

    /// The trees around here with bark, or just those that beavers like.
    pub(crate) fn bark_near(&self, at: Point, best: bool) -> Vec<IVec3> {
        let liked = |g: &Growth| !best || matches!(g.block, Block::ThinBirchLog | Block::LarchLog);
        let is_bark = |g: &Growth| liked(g) && !self.forage.is_stripped(g.p) && self.at(g.p) == Some(g.block);
        self.growth_near(&self.forage.trees, at, (FINDS, FINDS_UP), is_bark)
    }

    /// Which plant grows here that an animal found.
    pub(crate) fn plant_at(&self, p: IVec3) -> Plant {
        Plant::of(self.at(p).unwrap_or_default())
    }

    /// How many layers of snow are over a plant that an animal found.
    pub(crate) fn snow_hiding(&self, p: IVec3) -> u8 {
        match self.at(p).unwrap_or_default() {
            here if here.is_grazed() => self.at(p + IVec3::Y).and_then(Block::snow).map_or(0, |s| s.0),
            here => here.snowy_grass().unwrap_or_else(|| self.buried(p)),
        }
    }

    fn is_edible(&self, &Growth { p, block, .. }: &Growth, deepest: f32) -> bool {
        let Some(here) = self.at(p) else { return false };
        if self.forage.is_taken(p) || f32::from(self.snow_hiding(p)) > deepest {
            return false;
        }
        match block {
            // Sprouts are too small.
            _ if block.is_tall_grass() => {
                here.snowy_grass().is_some() || here.is_tall_grass() && here != Block::TallGrass1
            }
            _ if block.is_grazed() => {
                let above = self.at(p + IVec3::Y);
                here == block && above.is_some_and(|b| b == Block::Air || b.is_thin_snow())
            }
            _ => here == block,
        }
    }

    /// The bottom of the birch whose bark can be peeled off here, if there's any.
    pub(crate) fn bark_at(&self, p: IVec3) -> Option<IVec3> {
        let tree = self.tree_at(p).filter(|t| matches!(t.species, Species::Birch | Species::YoungBirch))?;
        let bottom = tree.foot();
        (p.y <= bottom.y + 1 && self.buried(p) < 8 && !self.forage.is_stripped(bottom)).then_some(bottom)
    }

    /// A bush was planted here. Whatever grew here before doesn't come back.
    pub(crate) fn note_planted(&mut self, p: IVec3) {
        let pos = ChunkPos::of_block(p.x, p.z);
        self.forage.planted.insert(p);
        self.forage.bitten.remove(&p);
        if let Some(plants) = self.forage.plants.get_mut(&pos) {
            plants.retain(|g| !same(g.p, p));
        }
        if self.forage.is_taken(p) {
            self.forage.taken.or_default(pos).remove(&p);
        }
    }

    /// It's gone.
    pub(crate) fn forget_planted(&mut self, p: IVec3) {
        self.forage.planted.remove(&p);
    }

    /// Take the bark off a birch, as if an animal had eaten it. `p` is where it's seen to be missing. Returns whether
    /// there was any.
    pub(crate) fn peel(&mut self, p: IVec3) -> bool {
        let Some(bottom) = self.bark_at(p) else { return false };
        self.eat(bottom, true);
        true
    }

    /// For how long something has been growing, in seconds.
    fn plant_age_at(&self, p: IVec3, block: Block) -> f64 {
        if Plant::of(block).grows_in_winter() { self.time } else { self.grass_age_at(p) }
    }

    /// A plant is about to be picked. It grows back like one that was eaten.
    pub(crate) fn pick(&mut self, p: IVec3) {
        let pos = ChunkPos::of_block(p.x, p.z);
        let is_here = |g: &Growth| same(g.p, p) && g.block.is_browsed() && self.at(p) == Some(g.block);
        if self.forage.plants.get(&pos).is_some_and(|all| all.iter().any(is_here)) {
            let block = self.at(p).unwrap_or_default();
            self.forage.bitten.insert(p, (false, self.plant_age_at(p, block)));
            self.forage.taken.or_default(pos).insert(p, block);
        }
    }

    /// Winter takes berries and mushrooms in a chunk. They grow back like those that were eaten.
    pub(crate) fn freeze_plants(&mut self, pos: ChunkPos) {
        let plants = self.forage.plants.get(&pos).into_iter().flatten();
        let plants = plants.filter(|g| g.block.is_ripe_bush() || g.block == Block::Mushroom);
        // Also what's gone already, so that it doesn't grow back in winter.
        let frozen = plants.filter(|g| self.at(g.p) == Some(g.block) || self.forage.is_taken(g.p));
        for p in frozen.map(|g| g.p).collect::<Vec<_>>() {
            self.eat(p, false);
        }
    }

    /// Eat what was found near an animal.
    pub(crate) fn eat(&mut self, p: IVec3, is_tree: bool) {
        let block = self.at(p).unwrap_or_default();
        self.forage.bitten.insert(p, (is_tree, self.plant_age_at(p, block)));
        if is_tree {
            return self.set_stripped(p, true);
        }
        let plants = self.forage.plants.get(&ChunkPos::of_block(p.x, p.z));
        if let Some(growth) = plants.and_then(|all| all.iter().find(|g| same(g.p, p))).copied() {
            self.take(&growth);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::{Animal, Input, Sim, made};
    use glam::Vec3;

    fn settled() -> Sim {
        let mut sim = made::sim(1, 4);
        sim.animals.spawning = false;
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        sim
    }

    #[test]
    fn grass_under_snow_is_found_however_deep_it_is() {
        let mut sim = made::sim(1, 1);
        let grass = |sim: &Sim| {
            let chunk = sim.world.known_chunk(ChunkPos::new(0, 0)).unwrap();
            let plants = plants_in(1, ChunkPos::new(0, 0), &chunk, &Places::default());
            plants.into_iter().filter(|g| g.block.is_tall_grass()).map(|g| g.p).collect::<Vec<_>>()
        };
        let before = grass(&sim);
        assert!(!before.is_empty());
        for snow in [Block::Snow2, Block::SnowyGrass1, Block::SnowyGrass7, Block::Snow] {
            before.iter().for_each(|&p| sim.world.put(p, snow));
            assert_eq!(grass(&sim), before, "{snow:?}");
        }
    }

    #[test]
    fn what_was_eaten_here_isnt_missing_twice() {
        let missing = |eaten: f32, share: f32| Standing { feeds: 10.0, eaten }.still_missing(share);
        assert_eq!([missing(0.0, 0.5), missing(5.0, 0.5), missing(8.0, 0.5)], [0.5, 0.0, 0.0]);
        assert!((missing(5.0, 0.75) - 0.5).abs() < 1e-6, "half of the other half");
        assert_eq!(Standing::default().still_missing(0.5), 0.5);
    }

    /// How many plants there really are, of those that should be.
    fn standing(world: &World) -> usize {
        let is_there = |g: &&Growth| world.at(g.p) == Some(g.block) && !g.block.is_tall_grass();
        world.forage.plants.values().flatten().filter(is_there).count()
    }

    fn eat_everywhere(world: &mut World, plants: f32, trees: f32) {
        let chunks = (-36..36).flat_map(|x| (-36..36).map(move |z| ChunkPos::new(x, z)));
        world.forage.shares = chunks.map(|pos| (pos, ([plants; PLANTS], trees))).collect();
    }

    #[test]
    fn what_was_eaten_far_away_is_missing_until_it_grows_back() {
        let mut sim = settled();
        let all = standing(&sim.world);
        eat_everywhere(&mut sim.world, 0.5, 0.5);
        (0..1000).for_each(|_| sim.world.tick_forage());
        let left = standing(&sim.world) as f32 / all as f32;
        assert!((0.4..0.6).contains(&left), "{left}");
        let trees = |world: &World, of: &dyn Fn(&Growth) -> bool| {
            world.forage.trees.values().flatten().filter(|g| of(g)).count()
        };
        let stripped = trees(&sim.world, &|g| sim.world.forage.is_stripped(g.p));
        let count = trees(&sim.world, &|_| true);
        assert!(stripped > count / 4 && stripped < count * 3 / 4, "{stripped} of {count}");

        // The same as when it's loaded.
        let mut other = made::world(1, 4);
        eat_everywhere(&mut other, 0.5, 0.5);
        let p = sim.player.pos.floor().as_ivec3();
        other.prepare(p.x, p.z);
        for growth in other.forage.plants.values().flatten().filter(|g| !g.block.is_tall_grass()) {
            let here = |world: &World| world.at(growth.p) == Some(growth.block);
            assert_eq!(here(&other), here(&sim.world), "{:?} {:?}", growth.p, growth.block);
        }

        sim.world.forage.shares.clear();
        (0..1000).for_each(|_| sim.world.tick_forage());
        assert_eq!(standing(&sim.world), all);
        assert!(sim.world.forage.stripped.values().all(PlaceSet::is_empty));
        for pos in sim.world.chunks.loaded() {
            assert_eq!(sim.world.forage.taken.get(pos).map_or(0, Places::len), 0, "there's nothing to save");
        }
    }

    #[test]
    fn what_is_picked_eaten_or_frozen_grows_back_alike() {
        #[derive(PartialEq)]
        enum Cause {
            Picked,
            Eaten,
            Frozen,
        }
        let tick = |sim: &mut Sim| (0..1000).for_each(|_| sim.world.tick_forage());
        for cause in [Cause::Picked, Cause::Eaten, Cause::Frozen] {
            let mut sim = settled();
            let all = standing(&sim.world);
            let growths = sim.world.forage.plants.values().flatten();
            let growths = growths.filter(|g| g.block.is_ripe_bush() || g.block == Block::Mushroom);
            let growths: Vec<_> = growths.filter(|g| sim.world.at(g.p) == Some(g.block)).copied().collect();
            assert!([true, false].iter().all(|b| growths.iter().any(|g| g.block.is_ripe_bush() == *b)));
            let there = |world: &World| growths.iter().filter(|g| world.at(g.p) == Some(g.block)).count();
            // Each year.
            for _ in 0..2 {
                match cause {
                    Cause::Frozen => {
                        sim.world.withered.clear();
                        (0..1000).for_each(|_| sim.world.wither());
                    }
                    _ => {
                        for g in &growths {
                            if cause == Cause::Eaten {
                                sim.world.eat(g.p, false);
                            } else {
                                sim.gather(g.p, g.block);
                            }
                        }
                    }
                }
                tick(&mut sim);
                assert_eq!(there(&sim.world), 0);
                // It's the same after loading.
                let loaded = made::load(&sim.save(), 4).unwrap().world;
                assert_eq!((&loaded.forage.bitten, loaded.warm_age), (&sim.world.forage.bitten, sim.world.warm_age));
                sim.world.grass_age += f64::from(GROWS_BACK) * DAY + 1.0;
                tick(&mut sim);
                assert_eq!((there(&sim.world), standing(&sim.world)), (growths.len(), all));
            }
        }
    }

    #[test]
    fn reeds_grow_back_as_high_as_they_were() {
        let mut sim = settled();
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        sim.world.set(p - IVec3::Y, Block::Mud);
        sim.world.set(p, Block::Reeds);
        let growth = Growth { p, block: Block::Reeds, rank: 1.0 };
        sim.world.forage.plants.get_mut(&ChunkPos::of_block(p.x, p.z)).unwrap().push(growth);
        let here = |sim: &Sim| [p, p + IVec3::Y].map(|p| sim.world.at(p).unwrap());
        sim.gather(p + IVec3::Y, Block::ReedsTop);
        (0..1000).for_each(|_| sim.world.tick_forage());
        assert_eq!(here(&sim), [Block::Air; 2]);
        sim.world.grass_age += f64::from(GROWS_BACK) * DAY + 1.0;
        (0..1000).for_each(|_| sim.world.tick_forage());
        assert_eq!(here(&sim), [Block::Reeds, Block::ReedsTop]);
    }

    #[test]
    fn plants_grow_back_by_the_temperature_where_they_are() {
        let mut world = made::world(1, 1);
        let (home, hill) = (IVec3::new(0, 60, 0), IVec3::new(0, 220, 0));
        let quarter = crate::torus::AROUND / 4;
        let (north, south) = (home - IVec3::Z * quarter, home + IVec3::Z * quarter);
        for hour in 0..24 * 24 {
            let weather = crate::Weather::new(1, f64::from(hour) / 24.0 * DAY);
            (0..10).for_each(|_| world.age_grass(&weather));
        }
        let ages = [north, hill, home, south].map(|p| world.grass_age_at(p));
        assert!(ages.is_sorted_by(|a, b| a < b), "{ages:?}");
        assert_eq!(world.grass_age_at(home), world.grass_age_at(home + IVec3::Z * crate::torus::AROUND));
    }

    #[test]
    fn nothing_grows_back_through_a_floor() {
        let mut sim = settled();
        let mut growths = sim.world.forage.plants.values().flatten();
        let g = *growths.find(|g| g.block == Block::Mushroom && sim.world.at(g.p) == Some(g.block)).unwrap();
        sim.gather(g.p, g.block);
        sim.world.set(g.p - IVec3::Y, Block::Planks);
        sim.world.grass_age += 9.0 * DAY;
        (0..1000).for_each(|_| sim.world.tick_forage());
        assert_eq!(sim.world.at(g.p), Some(Block::Air));
        // Once it's gone, it grows.
        sim.world.set(g.p - IVec3::Y, Block::Dirt);
        (0..1000).for_each(|_| sim.world.tick_forage());
        assert_eq!(sim.world.at(g.p), Some(g.block));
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
        assert_eq!(meal(&sim, 0.9), Some((far, false)), "what's under less snow comes first");
        sim.world.bury(far, 7);
        assert_eq!(meal(&sim, 0.3), Some((near, false)));
        sim.world.set(tree, Block::ThinBirchLog);
        assert_eq!(meal(&sim, 0.3), Some((tree, true)));
        assert_eq!(meal(&sim, 0.9), Some((near, false)), "only hungry ones eat bark");
        sim.world.bury(near, 7);
        assert_eq!(meal(&sim, 0.9), None);
    }

    #[test]
    fn animals_eat_plants_and_then_bark() {
        for plants_left in [true, false] {
            let mut sim = settled();
            if !plants_left {
                eat_everywhere(&mut sim.world, 1.0, 0.0);
                (0..1000).for_each(|_| sim.world.tick_forage());
            }
            // By a birch, where there's nothing in its way.
            let distance = |g: &Growth| (g.p.as_vec3() - sim.player.pos).with_y(0.0).length();
            let birches = sim.world.forage.trees.values().flatten().filter(|g| g.block == Block::ThinBirchLog);
            let birches = birches.filter(|g| distance(g) > 16.0);
            let tree = birches.min_by(|a, b| distance(a).total_cmp(&distance(b))).expect("there are some").p;
            let mut deer = Animal::at(Kind::Deer, tree.as_vec3() + Vec3::new(1.5, 1.0, 0.5));
            deer.food = 0.2;
            sim.animals.all.push(deer);
            for _ in 0..60 * 60 {
                (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
                sim.tick(&Input::default());
            }
            assert!(sim.animals.all[0].food > 0.2);
            let (trees, plants): (Vec<_>, Vec<_>) = sim.world.forage.bitten.iter().partition(|b| b.1.0);
            assert_eq!((plants.len() > 3, trees.is_empty()), (plants_left, plants_left));
            assert!(plants.iter().all(|(p, _)| sim.world.forage.is_taken(**p)));
            assert!(trees.iter().all(|(p, _)| sim.world.forage.is_stripped(**p)));
            let loaded = made::load(&sim.save(), 4).unwrap();
            assert_eq!(loaded.world.forage.bitten, sim.world.forage.bitten);
        }
    }

    #[test]
    fn what_was_eaten_grows_back_as_it_was() {
        let (bush, grass) = (IVec3::new(1, 61, 1), IVec3::new(2, 61, 2));
        let mut chunk = Chunk::default();
        chunk.set(1, 60, 1, Block::Stone);
        chunk.set(1, 61, 1, Block::RipeBlueberryBush);
        chunk.set(2, 60, 2, Block::Grass);
        assert_eq!(grew_at(&chunk, bush), Some(Block::RipeBlueberryBush));
        assert_eq!(grew_at(&chunk, grass), Some(Block::TallGrass3));
        assert_eq!(grew_at(&chunk, bush + IVec3::Y * 5), None);

        let pos = ChunkPos::new(0, 0);
        let mut now = chunk.copy();
        assert_eq!(picked(1, pos, &chunk, &now), []);
        now.set(1, 61, 1, leftover(Block::RipeBlueberryBush));
        assert_eq!(picked(1, pos, &chunk, &now), [(bush, Block::RipeBlueberryBush)]);
    }
}
