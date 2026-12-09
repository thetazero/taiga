//! The land of a world. The seed only makes it the first time: every chunk that was generated is kept as it was then,
//! whatever later versions of the game would generate there. `World` has what happened to it since.
//!
//! This also knows what the land is like now where it isn't loaded, for what looks at it from afar: the map, the far
//! view, and animals.

use crate::Block;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::terrain::{Generated, Terrain};
use glam::{IVec3, Vec2, Vec3Swizzles};
use std::collections::BTreeSet;
use std::sync::{Arc, RwLock};

/// What a file of land starts with, before the seed.
const VERSION: &[u8] = b"taiga land 1\n";
/// How far leaves are from the trunk, at most, and how far over the end of it.
const REACH: i32 = 3;
const OVER: i32 = 2;

pub struct Land {
    pub seed: u32,
    /// Blocks that are no longer in the game, in land that was parsed. They're dirt now.
    pub unknown: BTreeSet<String>,
    /// What it's like where it hasn't been made yet.
    pub(crate) terrain: Box<dyn Terrain>,
    kept: RwLock<Kept>,
}

#[derive(Default)]
struct Kept {
    /// As they were generated, packed.
    chunks: HashMap<ChunkPos, Arc<[u8]>>,
    /// In the order they were generated, which is also that of the file.
    order: Vec<ChunkPos>,
    /// How many of those are in the file, and how long that is.
    written: (usize, u64),
    /// The ways into caves.
    dens: Vec<Vec<IVec3>>,
    surveys: HashMap<ChunkPos, Arc<Survey>>,
    /// Whether rivers are where this version would make them, by column.
    rivers: HashMap<(i32, i32), bool>,
    /// Chunks that no longer look like they did from afar, oldest first.
    edits: Vec<ChunkPos>,
}

/// A column of land, as seen from above, without trees, snow and ice.
#[derive(Clone, Copy, PartialEq)]
struct Column {
    /// The y of the highest block, and what that is.
    y: u8,
    top: Block,
    /// The lowest that has been.
    lowest: u8,
    /// As `Chunk::level`.
    level: u8,
}

/// What a chunk is like now.
#[derive(Clone, PartialEq)]
pub(crate) struct Survey {
    columns: Vec<Column>,
    /// The trees that grew there, and whether they still stand.
    trees: Vec<(Tree, bool)>,
    /// Those that have grown since.
    grown: Vec<Tree>,
    /// Where springs were.
    pub springs: Vec<(IVec3, Block)>,
}

/// Whether a block shows from afar as land, or as something built.
fn shows(block: Block, is_placed: impl Fn() -> bool) -> bool {
    let passing = block.is_snow() || block.is_ice() || block.is_dug_out();
    let beavers = matches!(block, Block::Lodge | Block::Branches | Block::Stump);
    block.is_solid() && !passing && !beavers && (!(block.is_leaves() || block.is_log()) || is_placed())
}

impl Survey {
    fn columns(chunk: &Chunk, is_placed: impl Fn(i32, i32, i32) -> bool) -> Vec<Column> {
        let all = (0..SIZE * SIZE).map(|i| (i / SIZE, i % SIZE));
        all.map(|(x, z)| {
            let column = chunk.column(x, z);
            let y = (0..HEIGHT).rev().find(|&y| shows(column[y as usize], || is_placed(x, y, z))).unwrap_or(0);
            // A bed that ran dry isn't wet, whatever it was.
            let dry = !column[y as usize + 1..].iter().any(|b| b.is_wet());
            let level = if dry { chunk.level(x, z).min(y) } else { chunk.level(x, z) };
            Column { y: y as u8, top: column[y as usize], lowest: y as u8, level: level as u8 }
        })
        .collect()
    }

    /// Of a chunk as it was generated.
    fn new(pos: ChunkPos, chunk: &Chunk) -> Self {
        let columns = Self::columns(chunk, |_, _, _| false);
        let (mut trees, mut springs) = (Vec::new(), Vec::new());
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        for (i, column) in (0..).zip(&columns) {
            let (x, z) = (i / SIZE, i % SIZE);
            let p = corner + IVec3::new(x, column.y.into(), z);
            if column.top.is_spring() {
                springs.push((p, column.top));
            }
            let above = &chunk.column(x, z)[column.y as usize + 1..];
            let Some((species, tip)) = above.first().and_then(|&log| species(log, column.top)) else { continue };
            let height = above.iter().take_while(|&&b| b == species.log()).count() as i32 + tip;
            trees.push((Tree { x: p.x, y: p.y, z: p.z, height, species }, true));
        }
        Self { columns, trees, grown: Vec::new(), springs }
    }

    /// Of the same chunk after it changed.
    fn changed(&self, chunk: &Chunk, grown: Vec<Tree>, is_placed: impl Fn(i32, i32, i32) -> bool) -> Self {
        let mut columns = Self::columns(chunk, is_placed);
        for (now, was) in columns.iter_mut().zip(&self.columns) {
            now.lowest = now.lowest.min(was.lowest);
        }
        let stands = |t: &Tree| {
            let column = chunk.column(t.x.rem_euclid(SIZE), t.z.rem_euclid(SIZE));
            (t.y + 1..=t.y + t.height).any(|y| column.get(y as usize) == Some(&t.species.log()))
        };
        let trees = self.trees.iter().map(|(t, _)| (*t, stands(t))).collect();
        Self { columns, trees, grown, springs: self.springs.clone() }
    }

    fn column(&self, x: i32, z: i32) -> Column {
        self.columns[(x.rem_euclid(SIZE) * SIZE + z.rem_euclid(SIZE)) as usize]
    }
}

/// The species of a tree whose trunk starts with this block, on this ground, and how much of its height is only leaves.
fn species(log: Block, ground: Block) -> Option<(Species, i32)> {
    Some(match log {
        Block::SpruceLog => (Species::Spruce, 2),
        Block::ThinBirchLog => (Species::Birch, 1),
        Block::PineLog => (Species::Pine, 0),
        Block::LarchLog => (Species::Larch, 1),
        Block::ThinSpruceLog if ground == Block::BogMoss => (Species::BogSpruce, 1),
        Block::ThinSpruceLog => (Species::YoungSpruce, 1),
        Block::DeadLog => (Species::Dead, 0),
        _ => return None,
    })
}

/// Reads what `pack` and `Land::to_write` wrote.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(bytes)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.bytes(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(self.u32()? as i32)
    }

    fn dens(&mut self) -> Option<Vec<Vec<IVec3>>> {
        (0..self.u8()?)
            .map(|_| (0..self.u16()?).map(|_| Some(IVec3::new(self.i32()?, self.i32()?, self.i32()?))).collect())
            .collect()
    }
}

/// The ways into caves with their mouth in it, the names of the blocks that are in it, the levels of water, and then
/// runs of the same block.
fn pack(chunk: &Chunk, dens: &[Vec<IVec3>]) -> Vec<u8> {
    let mut out = vec![dens.len() as u8];
    for way in dens {
        out.extend((way.len() as u16).to_le_bytes());
        out.extend(way.iter().flat_map(|p| p.to_array()).flat_map(i32::to_le_bytes));
    }
    let mut numbers: HashMap<Block, u8> = HashMap::default();
    let mut names = Vec::new();
    let mut runs = Vec::new();
    for run in chunk.blocks().chunk_by(|a, b| a == b) {
        let number = *numbers.entry(run[0]).or_insert_with(|| {
            names.push(run[0].name());
            names.len() as u8 - 1
        });
        let mut left = run.len();
        while left > 0 {
            let part = left.min(256);
            runs.extend([number, (part - 1) as u8]);
            left -= part;
        }
    }
    out.push(names.len() as u8);
    for name in names {
        out.push(name.len() as u8);
        out.extend(name.as_bytes());
    }
    for run in chunk.levels().chunk_by(|a, b| a == b) {
        out.extend([run[0], (run.len() - 1) as u8]);
    }
    out.extend(runs);
    out
}

fn unpack(packed: &[u8]) -> Option<Chunk> {
    fn runs<T: Copy>(read: &mut Reader, len: usize, of: impl Fn(u8) -> Option<T>) -> Option<Box<[T]>> {
        let mut all = Vec::with_capacity(len);
        while all.len() < len {
            let (what, count) = (of(read.u8()?)?, usize::from(read.u8()?) + 1);
            all.extend(std::iter::repeat_n(what, count));
        }
        (all.len() == len).then(|| all.into())
    }
    let mut read = Reader(packed);
    read.dens()?;
    let names = (0..read.u8()?).map(|_| {
        let len = read.u8()?;
        let name = std::str::from_utf8(read.bytes(len.into())?).ok()?;
        Some(Block::named(name).unwrap_or(Block::Dirt))
    });
    let names = names.collect::<Option<Vec<_>>>()?;
    let levels = runs(&mut read, (SIZE * SIZE) as usize, Some)?;
    let blocks = runs(&mut read, (SIZE * SIZE * HEIGHT) as usize, |i| names.get(usize::from(i)).copied())?;
    Some(Chunk::new(blocks, levels))
}

impl Land {
    pub fn new(seed: u32) -> Self {
        Self::on(seed, Box::new(Generated(seed)))
    }

    pub(crate) fn on(seed: u32, terrain: Box<dyn Terrain>) -> Self {
        Self { seed, unknown: BTreeSet::new(), terrain, kept: RwLock::default() }
    }

    /// Land as an older version of the game generated it, from a file that `tools/old-land.sh` wrote.
    ///
    /// The first line is the seed. Then for each chunk, there's a line with its position and one for each of its
    /// columns, as runs of the same block from the bottom up: `45*stone,3*dirt,1*grass`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let seed = lines.next()?.strip_prefix("land ")?.parse().ok()?;
        let mut land = Self::new(seed);
        while let Some(line) = lines.next() {
            let (x, z) = line.strip_prefix("chunk ")?.split_once(' ')?;
            let mut chunk = Chunk::default();
            for i in 0..SIZE * SIZE {
                let mut y = 0;
                for run in lines.next()?.split(',') {
                    let (count, name) = run.split_once('*')?;
                    let block = Block::named(name).unwrap_or_else(|| {
                        land.unknown.insert(name.into());
                        Block::Dirt
                    });
                    for _ in 0..count.parse::<u16>().ok()? {
                        chunk.set(i / SIZE, y, i % SIZE, block);
                        y += 1;
                    }
                }
            }
            land.store(ChunkPos::new(x.parse().ok()?, z.parse().ok()?), &chunk, Vec::new());
        }
        Some(land)
    }

    /// Land from the file that `to_write` made.
    pub fn load(file: &[u8]) -> Result<Self, String> {
        let mut read = Reader(file.strip_prefix(VERSION).ok_or("it isn't land of this version")?);
        let land = Self::new(read.u32().ok_or("it has no seed")?);
        let mut kept = Kept::default();
        let mut end = file.len() - read.0.len();
        loop {
            // What's cut short at the end is from a save that wasn't finished.
            let mut header = || Some((read.i32()?, read.i32()?, read.u32()?));
            let Some((x, z, len)) = header() else { break };
            let Some(packed) = read.bytes(len as usize) else { break };
            end = file.len() - read.0.len();
            let pos = ChunkPos::new(x, z);
            kept.dens.extend(Reader(packed).dens().ok_or("it's damaged")?);
            if kept.chunks.insert(pos, packed.into()).is_none() {
                kept.order.push(pos);
            }
        }
        kept.written = (kept.order.len(), end as u64);
        Ok(Self { kept: RwLock::new(kept), ..land })
    }

    /// What's to be written to the file, if it's this long now: to the end of it, or if that's true, instead of it.
    /// Then call `wrote` with the last two.
    pub fn to_write(&self, len: Option<u64>) -> (Vec<u8>, bool, (usize, u64)) {
        let kept = self.kept.read().unwrap();
        let anew = len.is_none() || len != Some(kept.written.1);
        let (first, before) = if anew { (0, 0) } else { kept.written };
        let mut out = Vec::new();
        if anew {
            out.extend(VERSION);
            out.extend(self.seed.to_le_bytes());
        }
        for pos in &kept.order[first..] {
            let packed = &kept.chunks[pos];
            for n in [pos.x as u32, pos.z as u32, packed.len() as u32] {
                out.extend(n.to_le_bytes());
            }
            out.extend(&packed[..]);
        }
        let len = before + out.len() as u64;
        (out, anew, (kept.order.len(), len))
    }

    /// What `to_write` gave has been written.
    pub fn wrote(&self, written: (usize, u64)) {
        self.kept.write().unwrap().written = written;
    }

    fn store(&self, pos: ChunkPos, chunk: &Chunk, dens: Vec<Vec<IVec3>>) {
        let packed = pack(chunk, &dens);
        let survey = Arc::new(Survey::new(pos, chunk));
        let kept = &mut *self.kept.write().unwrap();
        if kept.chunks.contains_key(&pos) {
            return;
        }
        kept.chunks.insert(pos, packed.into());
        kept.order.push(pos);
        kept.dens.extend(dens);
        kept.surveys.insert(pos, survey);
    }

    fn kept_chunk(&self, pos: ChunkPos) -> Option<Chunk> {
        let packed = self.kept.read().unwrap().chunks.get(&pos).cloned()?;
        // If it can't be read, it's as good as gone.
        unpack(&packed)
    }

    /// Whether a chunk has been generated.
    pub fn has(&self, pos: ChunkPos) -> bool {
        self.kept.read().unwrap().chunks.contains_key(&pos)
    }

    /// A chunk as it was generated, or as it would be.
    pub fn chunk(&self, pos: ChunkPos) -> Chunk {
        self.kept_chunk(pos).unwrap_or_else(|| self.terrain.chunk(pos))
    }

    /// A chunk as it was generated. If it wasn't yet, it is now, and stays like that.
    pub(crate) fn make(&self, pos: ChunkPos) -> Chunk {
        let mut chunk = self.make_blocks(pos);
        chunk.find_lakes();
        chunk
    }

    fn make_blocks(&self, pos: ChunkPos) -> Chunk {
        if let Some(chunk) = self.kept_chunk(pos) {
            // It's quicker here than where it's needed.
            if !self.kept.read().unwrap().surveys.contains_key(&pos) {
                self.add_survey(pos, &chunk);
            }
            return chunk;
        }
        let chunk = self.terrain.chunk(pos);
        let caves = self.terrain.caves(pos.x * SIZE, pos.z * SIZE, SIZE);
        let here = caves.iter().filter(|c| ChunkPos::of_block(c.mouth.x, c.mouth.z) == pos);
        self.store(pos, &chunk, here.filter_map(|c| c.den()).collect());
        chunk
    }

    fn add_survey(&self, pos: ChunkPos, chunk: &Chunk) -> Arc<Survey> {
        let survey = Arc::new(Survey::new(pos, chunk));
        // Not instead of one of what it's like now.
        self.kept.write().unwrap().surveys.entry(pos).or_insert(survey).clone()
    }

    /// What a chunk is like now, if it's been generated.
    pub(crate) fn survey(&self, pos: ChunkPos) -> Option<Arc<Survey>> {
        {
            let kept = self.kept.read().unwrap();
            if let Some(survey) = kept.surveys.get(&pos) {
                return Some(survey.clone());
            }
            kept.chunks.get(&pos)?;
        }
        Some(self.add_survey(pos, &self.kept_chunk(pos)?))
    }

    /// A chunk has changed, and is like this now, with these trees that grew.
    pub(crate) fn resurvey(
        &self,
        pos: ChunkPos,
        chunk: &Chunk,
        grown: Vec<Tree>,
        is_placed: impl Fn(i32, i32, i32) -> bool,
    ) {
        let Some(before) = self.survey(pos) else { return };
        let now = before.changed(chunk, grown, is_placed);
        if now != *before {
            let kept = &mut *self.kept.write().unwrap();
            kept.surveys.insert(pos, Arc::new(now));
            kept.edits.push(pos);
        }
    }

    /// Chunks that look different from afar now, without the first so many, which were known already.
    pub fn edits(&self, known: usize) -> Vec<ChunkPos> {
        self.kept.read().unwrap().edits[known..].to_vec()
    }

    fn column(&self, x: i32, z: i32) -> Option<Column> {
        Some(self.survey(ChunkPos::of_block(x, z))?.column(x, z))
    }

    /// The y and the block of the top of the land in a column, or of what's built on it.
    pub fn top(&self, x: i32, z: i32) -> (i32, Block) {
        self.column(x, z).map_or_else(|| self.terrain.top(x, z), |c| (c.y.into(), c.top))
    }

    pub fn ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.y.into())
    }

    /// The same, but not of what's been built or raised.
    pub(crate) fn lowest_ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.lowest.into())
    }

    /// The y of the highest block of the water in a column, or close by. Where the ground is as high, it's dry.
    pub fn level(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.level(x, z), |c| c.level.into())
    }

    /// Whether there's water in a column.
    pub fn is_wet(&self, x: i32, z: i32) -> bool {
        self.column(x, z).map_or_else(|| self.terrain.is_wet(x, z), |c| c.y < c.level)
    }

    /// Whether a column, in the middle of a river as this version makes them, was generated with that river. Land that
    /// an older version made may not have it.
    pub(crate) fn has_river(&self, x: i32, z: i32) -> bool {
        if let Some(&has) = self.kept.read().unwrap().rivers.get(&(x, z)) {
            return has;
        }
        let Some(chunk) = self.kept_chunk(ChunkPos::of_block(x, z)) else { return true };
        let (in_x, in_z) = (x.rem_euclid(SIZE), z.rem_euclid(SIZE));
        let wet = chunk.column(in_x, in_z).iter().rposition(|b| b.is_wet());
        let level = self.terrain.level(x, z);
        let has = !self.terrain.is_wet(x, z) || wet.is_some_and(|y| (y as i32 - level).abs() <= 1);
        self.kept.write().unwrap().rivers.insert((x, z), has);
        has
    }

    fn tree_if(&self, cell_x: i32, cell_z: i32, stands: bool) -> Option<Tree> {
        let cell = |v: i32| v.div_euclid(TREE_CELL);
        match self.survey(ChunkPos::of_block(cell_x * TREE_CELL, cell_z * TREE_CELL)) {
            Some(survey) => {
                let grown = survey.grown.iter().filter(|_| stands).copied();
                let mut trees = grown.chain(survey.trees.iter().filter(|t| t.1 || !stands).map(|t| t.0));
                trees.find(|t| (cell(t.x), cell(t.z)) == (cell_x, cell_z))
            }
            None => self.terrain.tree(cell_x, cell_z),
        }
    }

    /// The tree that stands in a tree cell, if there is one.
    pub fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        self.tree_if(cell_x, cell_z, true)
    }

    /// The one that was generated there, also if it was felled.
    pub(crate) fn grown_tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        self.tree_if(cell_x, cell_z, false)
    }

    /// All the trees that were generated in a chunk, if it's been made.
    pub(crate) fn generated_trees(&self, pos: ChunkPos) -> Vec<Tree> {
        self.survey(pos).map_or_else(Vec::new, |s| s.trees.iter().map(|t| t.0).collect())
    }

    /// Where a tree had leaves when it was generated, but for those that are more likely another tree's that stands.
    pub(crate) fn leaves(&self, tree: &Tree, stands: impl Fn(&Tree) -> bool) -> HashSet<IVec3> {
        let cell = (tree.x.div_euclid(TREE_CELL), tree.z.div_euclid(TREE_CELL));
        let around = (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))).filter(|&d| d != (0, 0));
        let others = around.filter_map(|(dx, dz)| self.grown_tree(cell.0 + dx, cell.1 + dz));
        let others: Vec<_> = others.filter(stands).collect();
        let Some(block) = tree.species.leaves() else { return HashSet::default() };
        let mut leaves = HashSet::default();
        if !self.has(ChunkPos::of_block(tree.x, tree.z)) {
            tree.put(self.seed, &mut |x, y, z, b| {
                if b.is_leaves() {
                    leaves.insert(IVec3::new(x, y, z));
                }
            });
            for other in others {
                other.put(self.seed, &mut |x, y, z, _| {
                    leaves.remove(&IVec3::new(x, y, z));
                });
            }
            return leaves;
        }
        // An older version may have made it, so it's only known from its blocks.
        let mut chunks: HashMap<ChunkPos, Option<Chunk>> = HashMap::default();
        let away = |t: &Tree, x: i32, z: i32| (t.x - x).pow(2) + (t.z - z).pow(2);
        let range = |v: i32| v - REACH..=v + REACH;
        for (x, z) in range(tree.x).flat_map(|x| range(tree.z).map(move |z| (x, z))) {
            let pos = ChunkPos::of_block(x, z);
            let Some(chunk) = chunks.entry(pos).or_insert_with(|| self.kept_chunk(pos)) else { continue };
            let nearer = |t: &&Tree| t.species.leaves() == Some(block) && away(t, x, z) < away(tree, x, z);
            let nearer: Vec<_> = others.iter().filter(nearer).collect();
            for y in tree.y + 1..=(tree.y + tree.height + OVER).min(HEIGHT - 1) {
                let is_others = |t: &&Tree| (t.y + 1..=t.y + t.height + OVER).contains(&y);
                if chunk.get(x.rem_euclid(SIZE), y, z.rem_euclid(SIZE)) == block && !nearer.iter().any(is_others) {
                    leaves.insert(IVec3::new(x, y, z));
                }
            }
        }
        leaves
    }

    /// The ways into the caves where a bear could sleep, if that's within so far of a point, the nearest first.
    pub(crate) fn dens_near(&self, at: Vec2, distance: f32) -> Vec<Vec<IVec3>> {
        let corner = (at - distance).floor().as_ivec2();
        let caves = self.terrain.caves(corner.x, corner.y, (distance * 2.0).ceil() as i32);
        let far = |way: &Vec<IVec3>| way.last().map_or(f32::MAX, |p| p.as_vec3().xz().distance(at));
        let mut dens: Vec<_> = caves.iter().filter_map(|c| c.den()).filter(|way| far(way) < distance).collect();
        let kept = self.kept.read().unwrap();
        dens.retain(|way| !kept.chunks.contains_key(&ChunkPos::of_block(way[0].x, way[0].z)));
        dens.extend(kept.dens.iter().filter(|way| far(way) < distance).cloned());
        dens.sort_by(|a, b| far(a).total_cmp(&far(b)));
        dens
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Random;
    use crate::fish;
    use crate::paths::chew_time;
    use crate::{Sim, made};

    fn start() -> (Sim, IVec3) {
        let sim = made::sim(1, 2);
        let feet = sim.player.pos.floor().as_ivec3();
        let ground = sim.world.ground(feet.x, feet.z).unwrap();
        (sim, feet.with_y(ground))
    }

    fn square(middle: IVec3, by: i32) -> impl Iterator<Item = IVec3> {
        (-by..=by).flat_map(move |x| (-by..=by).map(move |z| middle + IVec3::new(x, 0, z)))
    }

    #[test]
    fn what_was_generated_is_known_from_its_blocks() {
        for seed in 1..4 {
            let land = Land::new(seed);
            let generated = Land::new(seed);
            for pos in ChunkPos::new(seed as i32 * 40, 0).within(6) {
                land.make(pos);
                let cells = SIZE / TREE_CELL;
                for (x, z) in (0..cells).flat_map(|x| (0..cells).map(move |z| (x, z))) {
                    let cell = (pos.x * cells + x, pos.z * cells + z);
                    assert_eq!(land.tree(cell.0, cell.1), generated.tree(cell.0, cell.1));
                }
                for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (pos.x * SIZE + x, pos.z * SIZE + z))) {
                    assert_eq!(land.is_wet(x, z), generated.is_wet(x, z));
                    if land.is_wet(x, z) {
                        assert_eq!(land.level(x, z), generated.level(x, z));
                    }
                }
            }
        }
    }

    #[test]
    fn land_stays_as_it_was_generated() {
        // As a version that made other land would have.
        let column = "30*stone,30*clay\n";
        let odd = format!("land 1\nchunk 0 0\n{}", column.repeat((SIZE * SIZE) as usize));
        let land = Land::parse(&odd).unwrap();
        land.make(ChunkPos::new(1, 0));
        let (file, anew, written) = land.to_write(None);
        assert!(anew);
        land.wrote(written);
        // Only what's new is added.
        assert!(land.to_write(Some(file.len() as u64)).0.is_empty());
        land.make(ChunkPos::new(5, -3));
        let (more, anew, _) = land.to_write(Some(file.len() as u64));
        assert!(!anew && !more.is_empty());
        let all = [file.clone(), more].concat();

        let loaded = Land::load(&all).unwrap();
        for pos in [ChunkPos::new(0, 0), ChunkPos::new(1, 0), ChunkPos::new(5, -3)] {
            assert!(loaded.has(pos) && loaded.chunk(pos).blocks() == land.chunk(pos).blocks());
            assert_eq!(loaded.chunk(pos).levels(), land.chunk(pos).levels());
        }
        // One that was cut short loses only what was being added.
        let short = Land::load(&all[..all.len() - 9]).unwrap();
        assert!(short.has(ChunkPos::new(1, 0)) && !short.has(ChunkPos::new(5, -3)));
        assert!(short.to_write(Some(all.len() as u64 - 9)).1);

        // The world is on it, and so is what looks at it from afar.
        let mut sim = Sim::load_on(&made::sim(1, 2).save(), 2, Some(Arc::new(loaded))).unwrap();
        assert_eq!(sim.world.land.top(8, 8), (59, Block::Clay));
        sim.world.prepare(8, 8);
        assert_eq!(sim.world.block(8, 59, 8), Some(Block::Clay));
    }

    #[test]
    fn felled_trees_are_gone_from_afar() {
        let (mut sim, ground) = start();
        let cells = |pos: ChunkPos| {
            let all = (0..4).flat_map(|x| (0..4).map(move |z| (x, z)));
            all.map(move |(x, z)| (pos.x * 4 + x, pos.z * 4 + z))
        };
        let mut trees = ChunkPos::of_block(ground.x, ground.z)
            .within(2)
            .into_iter()
            .flat_map(cells)
            .filter_map(|(x, z)| sim.world.land.tree(x, z));
        let tree = trees.find(|t| t.species == Species::Spruce).expect("there's one");
        let cell = (tree.x.div_euclid(TREE_CELL), tree.z.div_euclid(TREE_CELL));
        let land = sim.world.land.clone();
        sim.fell(&tree);
        sim.world.survey(usize::MAX);
        assert_eq!(land.tree(cell.0, cell.1), None);
        assert!(land.edits(0).contains(&ChunkPos::of_block(tree.x, tree.z)));

        // Also once it's been loaded.
        let loaded = Sim::load_on(&sim.save(), 2, Some(Arc::new(Land::load(&land.to_write(None).0).unwrap())));
        assert_eq!(loaded.unwrap().world.land.tree(cell.0, cell.1), None);
    }

    #[test]
    fn fish_live_where_there_is_water_now() {
        let (mut sim, ground) = start();
        assert!(!fish::is_deep(&sim.world.land, ground.x, ground.z));
        for p in square(ground, 3) {
            (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Water));
        }
        sim.world.survey(usize::MAX);
        let at = Vec2::new(ground.x as f32 + 0.5, ground.z as f32 + 0.5);
        assert!(fish::is_deep(&sim.world.land, ground.x, ground.z));
        assert_eq!(sim.world.level(ground.x, ground.z), ground.y);
        assert!(sim.world.place_to_swim(at, &mut Random(1)).is_some());
        for p in square(ground, 3) {
            (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Dirt));
        }
        sim.world.survey(usize::MAX);
        assert!(!sim.world.land.is_wet(ground.x, ground.z));
        assert!(sim.world.place_to_swim(at, &mut Random(1)).is_none());
    }

    #[test]
    fn animals_go_by_the_ground_there_is_now() {
        let (mut sim, ground) = start();
        // A pit.
        for p in square(ground, 4) {
            (-12..=8).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        }
        let y = |sim: &Sim| sim.world.place_to_stand(ground.as_vec3() + 0.5).map(|p| p.y as i32);
        assert_eq!(y(&sim), Some(ground.y - 12));
        // A hill.
        for p in square(ground, 4) {
            (-12..=20).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Dirt));
        }
        assert_eq!(y(&sim), Some(ground.y + 21));
        // But a roof isn't one.
        for p in square(ground, 4) {
            (1..=20).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
            sim.world.set(p + IVec3::Y * 4, Block::Dirt);
        }
        assert_eq!(y(&sim), Some(ground.y + 1));
    }

    #[test]
    fn wolves_do_not_dig_under_walls_on_raised_ground() {
        let (mut sim, ground) = start();
        for p in square(ground, 5) {
            (1..=8).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
            (-3..=0).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Dirt));
        }
        for p in square(ground, 3) {
            sim.world.set(p + IVec3::Y, Block::Dirt);
        }
        for x in -2..=2 {
            sim.world.set(ground + IVec3::new(x, 2, 0), Block::Planks);
        }
        assert!(chew_time(&sim.world, ground).is_none());
        assert!(chew_time(&sim.world, ground + IVec3::Y).is_none());
        // They do get through a wall of dirt.
        for x in -2..=2 {
            (2..=3).for_each(|y| sim.world.set(ground + IVec3::new(x, y, 0), Block::Dirt));
            sim.world.set(ground + IVec3::new(x, 4, 0), Block::Planks);
        }
        assert!(chew_time(&sim.world, ground + IVec3::Y * 2).is_some());
    }

    #[test]
    fn rivers_end_at_land_without_them_and_go_on_past_it() {
        let land = made::land(1);
        // As a version that had a ridge across the valley would have.
        let old = -64..-48;
        let mut ridge = Chunk::default();
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            (0..made::GROUND + 30).for_each(|y| ridge.set(x, y, z, Block::Stone));
        }
        (4..20).for_each(|x| land.store(ChunkPos::new(x, old.start / SIZE), &ridge, Vec::new()));
        let mut sim = Sim::on_land(land.clone(), 9);
        sim.time = 1.5 * crate::DAY;
        sim.animals.spawning = false;
        sim.animals.all.clear();
        sim.player.pos = sim.world.prepare(made::RIVER + 20, -30);
        while !sim.world.is_settled() {
            sim.tick(&crate::Input::default());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for _ in 0..120 * 60 {
            (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
            sim.tick(&crate::Input::default());
        }
        let wet: Vec<_> = sim.world.surfaces().map(|s| (s.x, s.y, s.z)).collect();
        let floods = wet.iter().filter(|(_, y, z)| *z >= old.end && *y > made::river_level(*z) + 1).count();
        assert!(floods < 20, "{floods} of {}", wet.len());
        let z = old.start - 30;
        let runs = wet.iter().filter(|w| w.2 == z).filter_map(|&(x, y, z)| sim.world.flowing(IVec3::new(x, y, z)));
        let runs: f32 = runs.map(|f| f.amount).sum();
        assert!(runs > 5.0, "{runs}");
    }
}
