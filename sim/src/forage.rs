//! What animals eat: plants, moss and lichen, and the bark and twigs of trees.

use crate::chunk::{Chunk, ChunkPos, SIZE};
use crate::ecology::{AREA, TREE_REGROWS};
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::place_hash01;
use crate::{Block, DAY, Land, World, grass};
use glam::{IVec3, Vec3};
use std::sync::Arc;

impl Block {
    /// Ground that animals eat.
    fn is_grazed(self) -> bool {
        matches!(self, Block::Moss | Block::Lichen | Block::BogMoss)
    }

    /// What grows on the ground that animals eat, besides tall grass.
    fn is_browsed(self) -> bool {
        matches!(self, Block::BerryBush | Block::Mushroom | Block::Shrub | Block::Sedge)
    }
}

/// The kinds of plants that animals eat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Plant {
    /// Grass, shrubs, sedge and mushrooms.
    Greens,
    Berries,
    /// And lichen.
    Moss,
}

impl Plant {
    pub const ALL: [Plant; 3] = [Plant::Greens, Plant::Berries, Plant::Moss];

    /// Which of them a block is that animals eat.
    fn of(block: Block) -> Self {
        match block {
            Block::BerryBush => Plant::Berries,
            _ if block.is_grazed() => Plant::Moss,
            _ => Plant::Greens,
        }
    }

    /// How much one feeds. A hare needs a bit less than 1 a day.
    pub(crate) fn feeds(self) -> f32 {
        if self == Plant::Berries { 0.48 } else { 0.08 }
    }

    /// About how many warm days it takes to grow back in an area where animals ate it.
    pub(crate) fn regrows(self) -> f32 {
        if self == Plant::Berries { 12.0 } else { 3.0 }
    }
}

/// What animals eat that grows in a column, trees aside.
pub(crate) fn grows(land: &Land, x: i32, z: i32) -> Option<Plant> {
    if land.is_wet(x, z) {
        return None;
    }
    let (y, ground) = land.top(x, z);
    let plant = land.terrain.plant(x, z, (ground, y), false).filter(|b| b.is_browsed());
    let grass = || (ground == Block::Grass && grass::grows(land.seed, x, z)).then_some(Plant::Greens);
    plant.or(ground.is_grazed().then_some(ground)).map(Plant::of).or_else(grass)
}

/// The tree in a tree cell, if animals eat its bark.
pub(crate) fn tree(land: &Land, cell_x: i32, cell_z: i32) -> Option<Tree> {
    land.tree(cell_x, cell_z).filter(has_bark)
}

fn has_bark(tree: &Tree) -> bool {
    !matches!(tree.species, Species::Spruce | Species::Dead)
}

/// How far off animals find something to eat, in blocks, and up or down.
const FINDS: f32 = 8.0;
const FINDS_UP: f32 = 2.5;
/// The same for berries and those that like them best.
const FINDS_BERRIES: f32 = 22.0;
const FINDS_BERRIES_UP: f32 = 5.0;
/// How many warm days it takes for a plant to grow back, whether it was picked, eaten or frozen. That's soon enough for
/// what winter took to be back in spring.
const GROWS_BACK: f32 = 3.0;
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

/// What's been eaten. Where the player isn't near, only how much is known; which plants those are follows from
/// their ranks once they're loaded.
#[derive(Default)]
pub(crate) struct Forage {
    /// How much of each of `Plant::ALL`, and of the trees, has been eaten, 0 to 1, by area.
    pub shares: HashMap<(i32, i32), ([f32; 3], f32)>,
    /// What grows in the chunks that are loaded.
    plants: HashMap<ChunkPos, Vec<Growth>>,
    trees: HashMap<ChunkPos, Vec<Growth>>,
    /// Plants that are missing because they were eaten. Kept like `World::buried`.
    pub taken: HashMap<ChunkPos, HashSet<IVec3>>,
    /// Trees without bark.
    stripped: HashMap<ChunkPos, HashSet<IVec3>>,
    /// What was seen being eaten: whether it's a tree, and `World::grass_age_at` there then.
    pub bitten: HashMap<IVec3, (bool, f64)>,
    /// What of that isn't loaded anymore, which is a tree if it isn't a plant. It's to be counted among the rest.
    pub left_behind: Vec<(IVec3, Option<Plant>)>,
    /// Chunks that are yet to be brought up to date.
    turn: Vec<ChunkPos>,
}

impl Forage {
    fn share(&self, p: IVec3) -> ([f32; 3], f32) {
        let area = (p.x.div_euclid(AREA as i32), p.z.div_euclid(AREA as i32));
        self.shares.get(&area).copied().unwrap_or_default()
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

    fn is_stripped(&self, p: IVec3) -> bool {
        self.stripped.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|t| t.contains(&p))
    }

    /// Forget what isn't loaded. `changed` is whether a chunk isn't as it was generated.
    pub fn unload(&mut self, loaded: impl Fn(&ChunkPos) -> bool, changed: impl Fn(&ChunkPos) -> bool) {
        self.trees.retain(|pos, _| loaded(pos));
        self.stripped.retain(|pos, _| loaded(pos));
        self.taken.retain(|pos, _| loaded(pos) || changed(pos));
        let (left_behind, plants) = (&mut self.left_behind, &self.plants);
        self.bitten.retain(|p, (is_tree, _)| {
            let pos = ChunkPos::of_block(p.x, p.z);
            let stays = loaded(&pos);
            if !stays {
                let growth = plants.get(&pos).and_then(|all| all.iter().find(|g| g.p == *p));
                let plant = growth.map_or(Plant::Greens, |g| Plant::of(g.block));
                left_behind.push((*p, (!*is_tree).then_some(plant)));
            }
            stays
        });
        self.plants.retain(|pos, _| loaded(pos));
    }
}

/// What's left of something that was eaten.
fn leftover(block: Block) -> Block {
    match block {
        Block::Moss | Block::Lichen => Block::Needles,
        Block::BogMoss => Block::Peat,
        Block::BerryBush => Block::BareBush,
        _ => Block::Air,
    }
}

impl World {
    /// Eat what should be from a chunk that was just generated.
    pub(crate) fn forage_in(&mut self, pos: ChunkPos, chunk: &mut Chunk) {
        let seed = self.seed();
        let rank = |p: IVec3| place_hash01(seed ^ 0xEA7, p.x, p.z);
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let mut plants = Vec::new();
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            // Under any tree.
            let column = chunk.column(x, z);
            let top = column.iter().rposition(|b| *b != Block::Air && !b.is_leaves() && !b.is_log());
            let Some(y) = top else { continue };
            let (block, mut p) = (column[y], corner + IVec3::new(x, y as i32, z));
            let block = match block {
                _ if block.is_browsed() || block.is_grazed() => block,
                Block::Grass if column[y + 1] == Block::Air && grass::grows(seed, p.x, p.z) => {
                    p.y += 1;
                    Block::TallGrass3
                }
                _ => continue,
            };
            plants.push(Growth { p, block, rank: rank(p) });
        }
        let taken = self.forage.taken.entry(pos).or_default();
        // To be looked up while the rest is changed.
        let before = std::mem::take(taken);
        let mut taken = HashSet::default();
        let changes = self.changes.get(&pos);
        for growth in &plants {
            let Growth { p, block, .. } = *growth;
            // As in worlds from when what was picked didn't grow back.
            let picked = block.is_browsed() && changes.and_then(|c| c.get(&p)) == Some(&leftover(block));
            if self.forage.is_eaten(growth, false) || before.contains(&p) || picked {
                taken.insert(p);
                if !block.is_tall_grass() {
                    chunk.set(p.x - corner.x, p.y, p.z - corner.z, leftover(block));
                }
            }
        }
        let cells = |o: i32| o.div_euclid(TREE_CELL)..(o + SIZE).div_euclid(TREE_CELL);
        let trees = cells(corner.x).flat_map(|x| cells(corner.z).map(move |z| (x, z)));
        let trees: Vec<_> = trees
            .filter_map(|(x, z)| tree(&self.land, x, z))
            .map(|t| {
                let p = IVec3::new(t.x, t.y + 1, t.z);
                Growth { p, block: t.species.log(), rank: rank(p) }
            })
            .collect();
        let stripped = trees.iter().filter(|t| self.forage.is_eaten(t, true)).map(|t| t.p).collect();
        self.forage.taken.insert(pos, taken);
        self.forage.stripped.insert(pos, stripped);
        self.forage.plants.insert(pos, plants);
        self.forage.trees.insert(pos, trees);
    }

    /// A tree grew here, which animals may eat the bark of.
    pub(crate) fn forage_on(&mut self, tree: &Tree) {
        let p = IVec3::new(tree.x, tree.y + 1, tree.z);
        let pos = ChunkPos::of_block(p.x, p.z);
        let is_eaten = has_bark(tree);
        let growth = Growth { p, block: tree.species.log(), rank: place_hash01(self.seed() ^ 0xEA7, p.x, p.z) };
        let trees = self.forage.trees.entry(pos).or_default();
        trees.retain(|g| (g.p.x, g.p.z) != (p.x, p.z));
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
                let age = |then: f64| (self.grass_age_at(growth.p) - then) / DAY;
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
    pub fn stripped_in(&self, pos: ChunkPos) -> HashSet<IVec3> {
        self.forage.stripped.get(&pos).into_iter().flatten().flat_map(|&p| [p, p + IVec3::Y]).collect()
    }

    fn is_changed(&self, p: IVec3) -> bool {
        self.changes.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|c| c.contains_key(&p))
    }

    /// Change a block without that counting as something the player did.
    fn replace(&mut self, p: IVec3, block: Block) {
        if let Some(chunk) = self.chunks.get_mut(&ChunkPos::of_block(p.x, p.z)) {
            Arc::make_mut(chunk).set(p.x.rem_euclid(SIZE), p.y, p.z.rem_euclid(SIZE), block);
        }
        // Or else what was saved would be back after loading.
        if let Some(saved) = self.changes.get_mut(&ChunkPos::of_block(p.x, p.z)).and_then(|c| c.get_mut(&p)) {
            *saved = block;
        }
    }

    /// Remove a plant that was eaten, if it's there.
    fn take(&mut self, &Growth { p, block, .. }: &Growth) {
        let Some(here) = self.at(p) else { return };
        match block {
            _ if block.is_tall_grass() => {
                if self.at(p - IVec3::Y) != Some(Block::Grass) {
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
                if self.is_changed(p) || self.at(p + IVec3::Y).is_some_and(Block::is_plant) {
                    return;
                }
                self.replace(p, leftover(block));
            }
            Block::BerryBush => self.replace(p, leftover(block)),
            _ => self.set_snow(p, self.left_without(p)),
        }
        self.forage.taken.entry(ChunkPos::of_block(p.x, p.z)).or_default().insert(p);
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
            if here == leftover(block) && !self.is_changed(p) {
                self.replace(p, block);
            }
        } else if self.snow_at(p).is_some() {
            return;
        } else if here == leftover(block) && self.at(p - IVec3::Y).is_some_and(|b| b.is_ground() && b != Block::Soil) {
            self.set_snow(p, block);
        }
        if let Some(taken) = self.forage.taken.get_mut(&pos) {
            taken.remove(&p);
        }
        self.log_change(p, false);
    }

    /// What's nearest of some that grow, within so far, and so far up or down.
    fn nearest_growth(
        &self,
        all: &HashMap<ChunkPos, Vec<Growth>>,
        at: Vec3,
        (far, up): (f32, f32),
        is_there: impl Fn(&Growth) -> bool,
    ) -> Option<IVec3> {
        let range = |v: f32| ((v - far).floor() as i32).div_euclid(SIZE)..=((v + far) as i32).div_euclid(SIZE);
        let chunks = range(at.x).flat_map(|x| range(at.z).map(move |z| ChunkPos::new(x, z)));
        let distance = |g: &Growth| (g.p.as_vec3() + Vec3::new(0.5, 0.0, 0.5) - at).with_y(0.0).length();
        // Not all in a row.
        let rough = |g: &Growth| distance(g) + 2.0 * g.rank;
        let all = chunks.filter_map(|pos| all.get(&pos)).flatten();
        let near = all.filter(|g| distance(g) < far && (g.p.y as f32 - at.y).abs() < up && is_there(g));
        near.min_by(|a, b| rough(a).total_cmp(&rough(b))).map(|g| g.p)
    }

    /// The nearest berries, which some animals go far for.
    pub(crate) fn berries_near(&self, at: Vec3, deepest: u8) -> Option<IVec3> {
        let berries = |g: &Growth| Plant::of(g.block) == Plant::Berries && self.is_edible(g, deepest);
        self.nearest_growth(&self.forage.plants, at, (FINDS_BERRIES, FINDS_BERRIES_UP), berries)
    }

    /// The nearest thing for an animal to eat, and whether it's a tree, or a plant that it eats and that isn't under more
    /// than so many layers of snow.
    pub(crate) fn forage_near(
        &self,
        at: Vec3,
        deepest: u8,
        eats: impl Fn(Plant) -> bool,
        bark: bool,
    ) -> Option<(IVec3, bool)> {
        let reach = (FINDS, FINDS_UP);
        let edible = |g: &Growth| eats(Plant::of(g.block)) && self.is_edible(g, deepest);
        let plant = self.nearest_growth(&self.forage.plants, at, reach, edible);
        let is_bark = |g: &Growth| !self.forage.is_stripped(g.p) && self.at(g.p) == Some(g.block);
        let tree = || self.nearest_growth(&self.forage.trees, at, reach, is_bark).filter(|_| bark);
        plant.map(|p| (p, false)).or_else(|| Some((tree()?, true)))
    }

    /// Which plant grows here that an animal found.
    pub(crate) fn plant_at(&self, p: IVec3) -> Plant {
        Plant::of(self.at(p).unwrap_or_default())
    }

    /// The nearest tree with bark that beavers like.
    pub(crate) fn bark_near(&self, at: Vec3) -> Option<IVec3> {
        let range = |v: f32| ((v - FINDS) as i32).div_euclid(SIZE)..=((v + FINDS) as i32).div_euclid(SIZE);
        let chunks = range(at.x).flat_map(|x| range(at.z).map(move |z| ChunkPos::new(x, z)));
        let distance = |g: &Growth| (g.p.as_vec3() + Vec3::new(0.5, 0.0, 0.5) - at).with_y(0.0).length();
        let trees = chunks.filter_map(|pos| self.forage.trees.get(&pos)).flatten();
        let liked = trees.filter(|g| matches!(g.block, Block::ThinBirchLog | Block::LarchLog));
        let near = liked.filter(|g| distance(g) < FINDS && (g.p.y as f32 - at.y).abs() < FINDS_UP);
        let bark = near.filter(|g| !self.forage.is_stripped(g.p) && self.at(g.p) == Some(g.block));
        bark.min_by(|a, b| distance(a).total_cmp(&distance(b))).map(|g| g.p)
    }

    fn is_edible(&self, &Growth { p, block, .. }: &Growth, deepest: u8) -> bool {
        let Some(here) = self.at(p) else { return false };
        match block {
            _ if self.forage.is_taken(p) => false,
            _ if block.is_tall_grass() => match here.snowy_grass() {
                Some(layers) => layers <= deepest,
                // Sprouts are too small.
                None => here.is_tall_grass() && here != Block::TallGrass1,
            },
            _ if block.is_grazed() => {
                let above = self.at(p + IVec3::Y);
                here == block
                    && above.is_some_and(|b| b == Block::Air || b.is_thin_snow())
                    && above.and_then(Block::snow).is_none_or(|s| s.0 <= deepest)
            }
            _ => here == block && self.buried(p) <= deepest,
        }
    }

    /// Take the bark off a birch, as if an animal had eaten it. `p` is where it's seen to be missing. Returns whether
    /// there was any.
    pub(crate) fn peel(&mut self, p: IVec3) -> bool {
        let Some(tree) = self.tree_at(p).filter(|t| matches!(t.species, Species::Birch | Species::YoungBirch)) else {
            return false;
        };
        let bottom = IVec3::new(tree.x, tree.y + 1, tree.z);
        if p.y > bottom.y + 1 || self.buried(p) == 8 || self.forage.is_stripped(bottom) {
            return false;
        }
        self.eat(bottom, true);
        true
    }

    /// A plant is about to be picked. It grows back like one that was eaten.
    pub(crate) fn pick(&mut self, p: IVec3) {
        let pos = ChunkPos::of_block(p.x, p.z);
        let is_here = |g: &Growth| g.p == p && g.block.is_browsed() && self.at(p) == Some(g.block);
        if self.forage.plants.get(&pos).is_some_and(|all| all.iter().any(is_here)) {
            self.forage.bitten.insert(p, (false, self.grass_age_at(p)));
            self.forage.taken.entry(pos).or_default().insert(p);
        }
    }

    /// Winter takes berries and mushrooms in a chunk. They grow back like those that were eaten.
    pub(crate) fn freeze_plants(&mut self, pos: ChunkPos) {
        let plants = self.forage.plants.get(&pos).into_iter().flatten();
        let plants = plants.filter(|g| matches!(g.block, Block::BerryBush | Block::Mushroom));
        // Also what's gone already, so that it doesn't grow back in winter.
        let frozen = plants.filter(|g| self.at(g.p) == Some(g.block) || self.forage.is_taken(g.p));
        for p in frozen.map(|g| g.p).collect::<Vec<_>>() {
            self.eat(p, false);
        }
    }

    /// Eat what `forage_near` found.
    pub(crate) fn eat(&mut self, p: IVec3, is_tree: bool) {
        self.forage.bitten.insert(p, (is_tree, self.grass_age_at(p)));
        if is_tree {
            return self.set_stripped(p, true);
        }
        let plants = self.forage.plants.get(&ChunkPos::of_block(p.x, p.z));
        if let Some(growth) = plants.and_then(|all| all.iter().find(|g| g.p == p)).copied() {
            self.take(&growth);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::{Animal, Input, Sim, made};

    fn settled() -> Sim {
        let mut sim = made::sim(1, 4);
        sim.animals.spawning = false;
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        sim
    }

    /// How many plants there really are, of those that should be.
    fn standing(world: &World) -> usize {
        let is_there = |g: &&Growth| world.at(g.p) == Some(g.block) && !g.block.is_tall_grass();
        world.forage.plants.values().flatten().filter(is_there).count()
    }

    fn eat_everywhere(world: &mut World, plants: f32, trees: f32) {
        let areas = (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z)));
        world.forage.shares = areas.map(|area| (area, ([plants; 3], trees))).collect();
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
        assert!(sim.world.forage.stripped.values().all(HashSet::is_empty));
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
            let growths = growths.filter(|g| matches!(g.block, Block::BerryBush | Block::Mushroom));
            let growths: Vec<_> = growths.filter(|g| sim.world.at(g.p) == Some(g.block)).copied().collect();
            assert!([Block::BerryBush, Block::Mushroom].iter().all(|b| growths.iter().any(|g| g.block == *b)));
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
                assert_eq!(made::load(&sim.save(), 4).unwrap().world.forage.bitten, sim.world.forage.bitten);
                sim.world.grass_age += f64::from(GROWS_BACK) * DAY + 1.0;
                tick(&mut sim);
                assert_eq!((there(&sim.world), standing(&sim.world)), (growths.len(), all));
            }
        }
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
