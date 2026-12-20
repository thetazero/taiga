//! What animals eat: plants, moss and lichen, and the bark and twigs of trees.

use crate::by_chunk::ByChunk;
use crate::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use crate::chunk_manager::{ChunkEvent, ChunkListener, gone};
use crate::feeding::TREE;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::place_hash01;
use crate::paths::center;
use crate::places::{PlaceSet, Places, same};
use crate::plants::{self, Canopy, Growth as Grown, Needs};
use crate::torus::near;
use crate::{Block, Land, Point, World, grass};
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
}

/// The tree in a tree cell, if animals eat its bark.
pub(crate) fn tree(land: &Land, cell_x: i32, cell_z: i32) -> Option<Tree> {
    land.tree(cell_x, cell_z).filter(has_bark)
}

pub(crate) fn has_bark(tree: &Tree) -> bool {
    !matches!(tree.species, Species::Spruce | Species::Dead)
}

/// How far off animals find something to eat, in blocks, and up or down.
const FINDS: f32 = 8.0;
const FINDS_UP: f32 = 2.5;
/// The same for berries and those that like them best.
const FINDS_BERRIES: f32 = 22.0;
const FINDS_BERRIES_UP: f32 = 5.0;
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
    /// What it needs to grow.
    fn needs(&self, is_tree: bool) -> &'static Needs {
        match Plant::of(self.block) {
            _ if is_tree => &plants::BARK,
            Plant::Berries => &plants::BERRIES,
            Plant::Moss => &plants::MOSS,
            Plant::Shrubs => &plants::REEDS,
            Plant::Mushrooms => &plants::MUSHROOMS,
            Plant::Fungi => &plants::FUNGI,
            Plant::Grass if self.block == Block::Reeds => &plants::REEDS,
            Plant::Grass => &plants::GRASS,
        }
    }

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
    /// Plants that are missing because they were eaten. Kept like `World::buried`.
    pub taken: ByChunk<PlaceSet<IVec3>>,
    /// Trees without bark.
    pub(crate) stripped: HashMap<ChunkPos, PlaceSet<IVec3>>,
    /// What was seen being eaten or picked: whether it's a tree, and when.
    pub bitten: Places<IVec3, (bool, f64)>,
    /// Bushes that are up to `crops`: those that were planted, and those in rooms.
    pub sown: PlaceSet<IVec3>,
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
        self.taken.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|t| t.contains(&p))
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
        _ => block.cut().unwrap_or_default(),
    }
}

impl World {
    /// Eat what should be from a chunk. What grows there goes by how it was generated.
    pub(crate) fn forage_in(&mut self, pos: ChunkPos, generated: &Chunk, chunk: &mut Chunk) {
        let seed = self.seed();
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let mut plants = Vec::new();
        let over = |column: &[Block], y: usize| column.get(y + 1).copied().unwrap_or(Block::Air);
        for (x, z) in all_columns() {
            // Under any tree.
            let column = generated.under_sky(x, z);
            let top = column
                .iter()
                .rposition(|b| !matches!(b, Block::Air | Block::ReedsTop) && !b.is_leaves() && !b.is_log());
            let Some(y) = top else { continue };
            let (block, mut p) = (column[y], corner + IVec3::new(x, y as i32, z));
            let block = match block {
                _ if block.is_browsed() || block.is_grazed() => block,
                block if block.is_grassy() && over(column, y) == Block::Air && grass::grows(seed, p.x, p.z) => {
                    p.y += 1;
                    Block::TallGrass3
                }
                _ => continue,
            };
            plants.push(Growth { p, block, rank: rank(seed, p) });
        }
        // What's under all that.
        for (x, z) in all_columns() {
            let column = generated.under_sky(x, z);
            // Hardly any have some, and this is a lot quicker than to look for where.
            if !column.iter().fold(false, |any, b| any | (*b == Block::CaveFungus)) {
                continue;
            }
            for (y, &block) in column.iter().enumerate().filter(|(_, b)| **b == Block::CaveFungus) {
                let p = corner + IVec3::new(x, y as i32, z);
                plants.push(Growth { p, block, rank: rank(seed, p) });
            }
        }
        // To be looked up while the rest is changed.
        let before = self.forage.taken.remove(&pos).unwrap_or_default();
        let mut taken = PlaceSet::default();
        for growth in &plants {
            let Growth { p, block, .. } = *growth;
            // As in worlds from when what was picked didn't grow back.
            let here = chunk.get(p.x - corner.x, p.y, p.z - corner.z);
            let picked = block.is_browsed() && here == leftover(block);
            if self.forage.sown.contains(&p) {
                continue;
            }
            if self.forage.is_eaten(growth, false) || before.contains(&p) || picked {
                taken.insert(p);
                if !block.is_tall_grass() && here == block {
                    chunk.set(p.x - corner.x, p.y, p.z - corner.z, leftover(block));
                    chunk.drop_reeds_top(p.x - corner.x, p.y, p.z - corner.z);
                }
            }
        }
        let cells = |o: i32| o.div_euclid(TREE_CELL)..(o + SIZE).div_euclid(TREE_CELL);
        let trees = cells(corner.x).flat_map(|x| cells(corner.z).map(move |z| (x, z)));
        let trees: Vec<_> =
            trees.filter_map(|(x, z)| tree(&self.land, x, z)).map(|t| Growth::of_tree(seed, &t)).collect();
        let stripped = trees.iter().filter(|t| self.forage.is_eaten(t, true)).map(|t| t.p).collect();
        self.forage.taken.insert(pos, taken);
        self.forage.stripped.insert(pos, stripped);
        self.forage.plants.insert(pos, plants);
        self.forage.trees.insert(pos, trees);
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
            self.know_soils(&[pos]);
            let mut canopy = None;
            for (growth, is_tree) in plants.iter().map(|g| (g, false)).chain(trees.iter().map(|g| (g, true))) {
                if self.forage.sown.contains(&growth.p) {
                    continue;
                }
                let grown = self.is_grown_back(growth, is_tree, &mut canopy);
                if grown {
                    self.forage.bitten.remove(&growth.p);
                }
                let eaten = !grown || self.forage.is_eaten(growth, is_tree);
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

    /// Whether something is full-grown: it was never eaten, or had the time since, and no frost took it. `canopy` is that
    /// over the chunk, once it's known.
    fn is_grown_back(&self, growth: &Growth, is_tree: bool, canopy: &mut Option<Canopy>) -> bool {
        let needs = &growth.needs(is_tree).at(growth.p);
        let bitten = self.forage.bitten.get(&growth.p).map(|b| b.1);
        if bitten.is_none() && needs.frost == plants::Frost::Rests {
            return true;
        }
        let pos = ChunkPos::of_block(growth.p.x, growth.p.z);
        let Some(soils) = self.soils.get(&pos) else { return bitten.is_none() };
        let sky = match needs.light {
            plants::Light::Dark => None,
            // How bark grows is up to the whole tree.
            _ if is_tree => Some(1.0),
            _ if self.is_in_the_dark(growth.p) => None,
            _ => Some(canopy.get_or_insert_with(|| Canopy::over_chunk(self, pos)).open(growth.p)),
        };
        let (from, before) = bitten.map_or((soils.began, 1.0), |at| (at, 0.0));
        soils.grow(Grown { grown: before, chill: 0.0 }, from, needs, sky, 1.0).grown >= 1.0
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
                    self.set_snow(p, Block::of_snow(layers, false));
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
            _ if block.is_ripe_bush() || block.cut().is_some() => self.put(p, leftover(block)),
            _ => self.set_snow(p, self.left_without(p)),
        }
        self.forage.taken.or_default(ChunkPos::of_block(p.x, p.z)).insert(p);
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
        } else if (here == leftover(block) || here == Block::Air)
            && self.at(p - IVec3::Y).is_some_and(|b| b.is_ground() && !b.is_tilled())
        {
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

    /// Take the bark off a birch, as if an animal had eaten it. `p` is where it's seen to be missing. Returns whether
    /// there was any.
    pub(crate) fn peel(&mut self, p: IVec3) -> bool {
        let Some(bottom) = self.bark_at(p) else { return false };
        self.eat(bottom, true);
        true
    }

    /// A plant is about to be picked. It grows back like one that was eaten.
    pub(crate) fn pick(&mut self, p: IVec3) {
        let pos = ChunkPos::of_block(p.x, p.z);
        let is_here = |g: &Growth| same(g.p, p) && g.block.is_browsed() && self.at(p) == Some(g.block);
        if self.forage.plants.get(&pos).is_some_and(|all| all.iter().any(is_here)) {
            self.forage.bitten.insert(p, (false, self.time));
            self.forage.taken.or_default(pos).insert(p);
        }
    }

    /// Stubble was dug up, so nothing grows back from it.
    pub(crate) fn uproot(&mut self, p: IVec3) {
        self.forage.bitten.remove(&p);
        if let Some(taken) = self.forage.taken.get_mut(&ChunkPos::of_block(p.x, p.z)) {
            taken.remove(&p);
        }
    }

    /// Eat what was found near an animal.
    pub(crate) fn eat(&mut self, p: IVec3, is_tree: bool) {
        self.forage.bitten.insert(p, (is_tree, self.time));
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

    /// Enough warm days for anything, also in the shade of some trees.
    const GROW_BACK: f32 = 40.0;

    fn settled() -> Sim {
        let mut sim = made::sim(1, 4);
        sim.animals.spawning = false;
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        sim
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
        assert!(sim.world.changes().next().is_none(), "there's nothing to save");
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
                    Cause::Frozen => sim.world.let_freeze(),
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
                assert_eq!(loaded.forage.bitten, sim.world.forage.bitten);
                sim.world.let_grow(GROW_BACK);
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
        assert_eq!(here(&sim), [Block::ReedStubble, Block::Air]);
        sim.world.let_grow(GROW_BACK);
        (0..1000).for_each(|_| sim.world.tick_forage());
        assert_eq!(here(&sim), [Block::Reeds, Block::ReedsTop]);
    }

    #[test]
    fn plants_grow_the_same_whether_someone_stays_or_leaves() {
        let mut sim = settled();
        let bush = |sim: &Sim| {
            let mut bushes = sim.world.forage.plants.values().flatten().filter(|g| g.block.is_ripe_bush());
            bushes.find(|g| sim.world.at(g.p) == Some(g.block)).unwrap().p
        };
        let p = bush(&sim);
        let pos = ChunkPos::of_block(p.x, p.z);
        sim.world.eat(p, false);
        let grown = |sim: &Sim| {
            let (soils, bitten) = (&sim.world.soils[&pos], sim.world.forage.bitten[&p].1);
            soils.grow(Grown::default(), bitten, &plants::BERRIES.at(p), Some(1.0), 1.0).grown
        };
        // Who stays sees each minute of a day, and who leaves only comes back after it.
        let save = sim.save();
        for _ in 0..16 {
            sim.time += 60.0;
            sim.tick(&crate::Input::default());
            sim.world.know_soils(&[pos]);
        }
        let mut left = crate::made::load(&save, 4).unwrap();
        left.time = sim.time;
        let mut left = crate::made::load(&left.save(), 4).unwrap();
        while !left.world.is_settled() {
            left.tick(&crate::Input::default());
        }
        left.world.know_soils(&[pos]);
        let (stayed, left) = (grown(&sim), grown(&left));
        assert!(stayed > 0.1 && (stayed - left).abs() < 0.05, "{stayed} {left}");
    }

    #[test]
    fn wild_stubble_grows_back_unless_it_is_dug_up() {
        let mut sim = settled();
        let mut shrubs = sim.world.forage.plants.values().flatten().filter(|g| g.block == Block::Shrub);
        let p = shrubs.find(|g| sim.world.at(g.p) == Some(g.block) && !sim.world.is_in_the_dark(g.p)).unwrap().p;
        for (dug, left) in [(false, Block::Shrub), (true, Block::Air)] {
            sim.gather(p, Block::Shrub);
            assert_eq!(sim.world.at(p), Some(Block::ShrubStubble));
            if dug {
                sim.gather(p, Block::ShrubStubble);
            }
            sim.world.let_grow(GROW_BACK);
            (0..1000).for_each(|_| sim.world.tick_forage());
            assert_eq!(sim.world.at(p), Some(left));
        }
    }

    #[test]
    fn nothing_grows_back_through_a_floor() {
        let mut sim = settled();
        let mut growths = sim.world.forage.plants.values().flatten();
        let g = *growths.find(|g| g.block == Block::Mushroom && sim.world.at(g.p) == Some(g.block)).unwrap();
        sim.gather(g.p, g.block);
        sim.world.set(g.p - IVec3::Y, Block::Planks);
        sim.world.let_grow(9.0);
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
}
