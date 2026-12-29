//! What the land of a world is like, seen from afar: for the map, the far view, and animals where nothing is loaded.
//!
//! Where there's a chunk, that's by a short summary of it as it is now, which is kept with it. The chunks themselves are
//! `ChunkManager`'s, and it says which summaries are kept here. The others are read from the world's file. Where there's no
//! chunk yet, a server guesses from the seed. A client isn't told the seed, and doesn't guess: it knows the summaries that it
//! was sent, and nothing of the rest.

use crate::atlas::{CELL, Cell, IN_CHUNK};
use crate::background;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, in_chunk, nth_column};
use crate::chunk_manager::{Filed, Stored};
use crate::currents::{self, Borders, Within};
use crate::generate::{Species, TREE_CELL, Tree};
use crate::giants;
use crate::hash::{HashMap, HashSet};
use crate::lairs::{self, Lair};
use crate::overview::Progress;
use crate::ranks::Sorts;
use crate::rivers::{Deep, STANDS};
use crate::save::{self, out_of, within};
use crate::terrain::{Generated, Terrain, Unknown};
use crate::torus::{laps, wrap_cell, wrap_chunk};
use crate::wire::{self, In, Out};
use crate::{Block, Flat};
use glam::{IVec2, IVec3, Vec2, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::sync::{Arc, OnceLock, RwLock, TryLockError, TryLockResult};

pub struct Land {
    /// Unless a client was told of it.
    seed: Option<u32>,
    /// What it's like where there's no chunk yet.
    pub(crate) terrain: Box<dyn Terrain>,
    /// As `lairs`, once they're picked or loaded.
    lairs: OnceLock<RwLock<Arc<Vec<Lair>>>>,
    kept: RwLock<Kept>,
    /// For the rest.
    pub(crate) filed: Filed,
}

/// How many of the last chunks that were let go of are known, for whoever is yet to hear of that, besides all that were let go
/// of at once the last time. That's more than what one player can see.
const GONE: usize = 1 << 17;

/// All of it by where it is in the middle of the world: see `torus`.
#[derive(Default)]
struct Kept {
    /// Of every chunk in memory, and of those that someone sees from afar.
    surveys: HashMap<ChunkPos, Latest>,
    /// The highest `Latest::number` there is.
    last: u64,
    /// Where each of those is.
    by_number: BTreeMap<u64, ChunkPos>,
    /// The same for chunks that aren't known here any more. They may be back since.
    gone: BTreeMap<u64, ChunkPos>,
    /// The highest number of those that were too many to know. Whoever heard of less can't go by `gone`.
    forgotten: u64,
    /// The ways into caves with their mouth in them, if there are any.
    dens: HashMap<ChunkPos, Vec<Vec<IVec3>>>,
}

/// What a chunk is like now, and when it became that.
#[derive(Clone)]
struct Latest {
    survey: Arc<Survey>,
    /// Each time that one is new or has changed, it gets the next number. So what's new to someone is all with a higher
    /// number than they know.
    number: u64,
    /// Whether it was just generated, so that whoever had guessed what's there needn't look again.
    as_guessed: bool,
}

impl Kept {
    /// A chunk is like this now.
    fn put(&mut self, pos: ChunkPos, survey: Arc<Survey>, as_guessed: bool) {
        let before = self.surveys.get(&pos);
        if before.is_some_and(|before| before.survey == survey) {
            return;
        }
        let as_guessed = as_guessed && before.is_none();
        if let Some(before) = before {
            self.by_number.remove(&before.number);
        }
        self.last += 1;
        self.by_number.insert(self.last, pos);
        self.surveys.insert(pos, Latest { survey, number: self.last, as_guessed });
    }

    /// Those that are new or have changed since a number, the oldest first.
    fn since(&self, number: u64) -> impl Iterator<Item = (&ChunkPos, &Latest)> {
        self.by_number.range(number + 1..).map(|(_, pos)| (pos, &self.surveys[pos]))
    }

    /// These chunks aren't known here any more.
    fn let_go(&mut self, gone: impl IntoIterator<Item = ChunkPos>) {
        // Not those of now, however many: what's drawn has yet to hear of them.
        while self.gone.len() > GONE {
            self.forgotten = self.gone.pop_first().expect("there are some").0;
        }
        for pos in gone {
            self.dens.remove(&pos);
            let Some(latest) = self.surveys.remove(&pos) else { continue };
            self.by_number.remove(&latest.number);
            self.last += 1;
            self.gone.insert(self.last, pos);
        }
    }

    /// Those that were let go of since a number, and aren't back, each once.
    fn gone_since(&self, number: u64) -> HashSet<ChunkPos> {
        let gone = self.gone.range(number + 1..).map(|(_, pos)| *pos);
        gone.filter(|pos| !self.surveys.contains_key(pos)).collect()
    }

    /// Those that a client was told of that aren't in memory any more. It then doesn't know of them.
    fn gone_for(&self, told: &mut LandTold) -> Vec<ChunkPos> {
        if told.looked >= self.forgotten {
            return self.gone_since(told.looked).into_iter().filter(|pos| told.chunks.remove(pos).is_some()).collect();
        }
        let gone: Vec<_> = told.chunks.keys().copied().filter(|pos| !self.surveys.contains_key(pos)).collect();
        gone.iter().for_each(|pos| _ = told.chunks.remove(pos));
        gone
    }

    /// Those that are new or have changed, but only if they don't look as anyone would guess. `known` is then up to date.
    fn edits(&self, known: &mut u64) -> Vec<ChunkPos> {
        let edits = self.since(std::mem::replace(known, self.last)).filter(|(_, latest)| !latest.as_guessed);
        edits.map(|(pos, _)| *pos).collect()
    }
}

/// What `Land` keeps of a chunk.
pub(crate) struct Surveyed {
    pub survey: Arc<Survey>,
    dens: Vec<Vec<IVec3>>,
}

impl Surveyed {
    pub fn new(pos: ChunkPos, chunk: &Chunk, trees: Vec<Tree>, dens: Vec<Vec<IVec3>>) -> Self {
        Self { survey: Arc::new(Survey::new(wrap_chunk(pos), chunk, in_middle(trees))), dens }
    }

    /// As it's saved.
    pub fn saved(&self) -> save::Far {
        let mut far = save::Far { dens: self.dens.clone(), ..Default::default() };
        let mut numbers: HashMap<Block, u16> = HashMap::default();
        let mut number = |block: Block| {
            *numbers.entry(block).or_insert_with(|| {
                far.names.push(block.name().into());
                far.names.len() as u16 - 1
            })
        };
        let Survey { columns, trees, springs, rock } = &*self.survey;
        for column in columns.iter() {
            far.tops.push(number(column.top));
            far.ys.push(column.y);
            far.grounds.push(column.ground);
            far.levels.push(column.level);
        }
        let layers = |rock: &Rock, number: &mut dyn FnMut(Block) -> u16| {
            rock.0.iter().map(|&(low, block)| (low, number(block))).collect::<Vec<_>>()
        };
        far.rock = rock.iter().map(|rock| layers(rock, &mut number)).collect();
        far.springs = springs.iter().map(|&(p, block)| (within(p), number(block))).collect();
        let tree = |t: &Tree| save::FarTree {
            ground: within(IVec3::new(t.x, t.y, t.z)),
            species: t.species.name().into(),
            height: t.height,
        };
        far.trees = trees.iter().map(tree).collect();
        far
    }

    /// What was saved, unless it has something in it that's no longer in the game. Then it has to be made from the chunk.
    pub fn of_saved(pos: ChunkPos, far: save::Far) -> Option<Self> {
        let pos = wrap_chunk(pos);
        let blocks = far.names.iter().map(|name| Block::named(name)).collect::<Option<Vec<_>>>()?;
        let block = |number: u16| blocks.get(usize::from(number)).copied();
        let all = [&far.ys, &far.tops, &far.grounds, &far.levels];
        if all.iter().any(|all| all.len() != (SIZE * SIZE) as usize) {
            return None;
        }
        let column = |i: usize| {
            Some(Column { y: far.ys[i], top: block(far.tops[i])?, ground: far.grounds[i], level: far.levels[i] })
        };
        let tree = |t: &save::FarTree| {
            let IVec3 { x, y, z } = out_of(pos, t.ground);
            Some(Tree { x, y, z, height: t.height, species: Species::named(&t.species)? })
        };
        let rock = |layers: &Vec<(u16, u16)>| {
            layers.iter().map(|&(low, b)| Some((low, block(b)?))).collect::<Option<Vec<_>>>().map(Rock)
        };
        let survey = Survey {
            columns: Columns::new(&(0..far.ys.len()).map(column).collect::<Option<Vec<_>>>()?),
            trees: far.trees.iter().map(tree).collect::<Option<_>>()?,
            springs: far.springs.iter().map(|&(p, b)| Some((out_of(pos, p), block(b)?))).collect::<Option<_>>()?,
            rock: far.rock.iter().map(rock).collect::<Option<_>>()?,
        };
        Some(Self { survey: Arc::new(survey), dens: far.dens })
    }
}

/// A chunk that was just generated, with what's known of it. All that takes long is worked out along with it, as the world
/// waits for whoever puts it in its place.
pub(crate) struct Made {
    /// Before grass grew on it.
    pub chunk: Chunk,
    /// And with that.
    pub sown: Stored,
    /// `None` once `Land` has it.
    pub surveyed: Option<Surveyed>,
    /// The trees in it.
    pub trees: Vec<Tree>,
    /// Where its rivers come from and go to.
    pub borders: Borders,
    pub currents: Within,
}

impl Made {
    pub fn new(
        pos: ChunkPos,
        chunk: Chunk,
        sown: Stored,
        dens: Vec<Vec<IVec3>>,
        (borders, currents): (Borders, Within),
    ) -> Self {
        let trees = trees_of(wrap_chunk(pos), &chunk);
        let surveyed = Some(Surveyed::new(pos, &chunk, trees.clone(), dens));
        Self { chunk, sown, surveyed, trees, borders, currents }
    }
}

/// How much of its land a client was told of.
#[derive(Default)]
pub(crate) struct LandTold {
    /// The `Latest::number` that each chunk had when it was told of that.
    chunks: HashMap<ChunkPos, u64>,
    /// Up to which number it was looked what's new, and what of that is still to be told, the nearest first.
    looked: u64,
    left: BinaryHeap<ByDistance>,
    /// What those are the nearest to.
    center: Option<ChunkPos>,
}

/// How far the player has to go for what's nearest to be worked out again, in chunks.
const FAR_FROM_CENTER: i32 = 8;

/// A chunk's place, by how far it is from somewhere. The nearest is the greatest.
type ByDistance = (Reverse<i32>, i32, i32);

fn by_distance(pos: ChunkPos, from: ChunkPos) -> ByDistance {
    (Reverse(pos.distance_squared(from)), pos.x, pos.z)
}

/// What chunks look like from afar that a client doesn't know of yet, or that changed since.
#[derive(Default)]
pub(crate) struct LandNews {
    /// Those that the server doesn't have in memory any more. They come before the others.
    gone: Vec<ChunkPos>,
    new: Vec<(ChunkPos, Arc<Survey>)>,
}

/// What both a server and a client elsewhere know of the land: see `Message`.
#[derive(Default)]
pub(crate) struct LandKnown(HashMap<ChunkPos, Arc<Survey>>);

impl LandNews {
    pub fn write(&self, out: &mut Out, known: &mut LandKnown) {
        out.put(&self.gone);
        self.gone.iter().for_each(|pos| drop(known.0.remove(pos)));
        out.uint(self.new.len() as u64);
        for (pos, survey) in &self.new {
            out.int(pos.x.into());
            out.int(pos.z.into());
            let was = known.0.insert(*pos, survey.clone());
            let (was, now) = (was.map_or_else(Default::default, |was| was.to_bytes()), survey.to_bytes());
            (0..2).for_each(|i| out.patch(&was[i], &now[i]));
        }
    }

    pub fn read(from: &mut In, known: &mut LandKnown) -> Option<Self> {
        let gone: Vec<ChunkPos> = from.get()?;
        gone.iter().for_each(|pos| drop(known.0.remove(pos)));
        let mut new = Vec::new();
        for _ in 0..from.count()? {
            let pos = ChunkPos::new(from.int()? as i32, from.int()? as i32);
            let was = known.0.get(&pos).map_or_else(Default::default, |was| was.to_bytes());
            let survey = Arc::new(Survey::of_bytes(&from.patch(&was[0])?, &from.patch(&was[1])?)?);
            known.0.insert(pos, survey.clone());
            new.push((pos, survey));
        }
        Some(Self { gone, new })
    }
}

/// A column of land, as seen from above, without trees, snow and ice.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Column {
    /// The y of the highest block, and what that is.
    y: u16,
    top: Block,
    /// The y of the ground, under what's built on it: as `ground_of`.
    ground: u16,
    /// As `Chunk::level`.
    level: u16,
}

/// All columns of a chunk, in the order of `nth_column`. There are as many of these as chunks that anyone can see, so each
/// number only takes as many bits as it needs: most are much alike within a chunk.
#[derive(Clone, PartialEq)]
struct Columns {
    /// Of the `y` of each column, how much higher that is than its `ground`, its `level`, and which of `tops` it has.
    numbers: [Numbers; 4],
    /// The blocks that are the top of any.
    tops: Box<[Block]>,
    /// All of those numbers.
    bits: Box<[u64]>,
}

/// One number for each column of a chunk.
#[derive(Clone, Copy, PartialEq)]
struct Numbers {
    /// They're counted from this.
    least: u16,
    /// How many bits each takes: a power of two, so that none is in two words, or 0 if they're all the same.
    wide: u8,
    /// The first of their words.
    from: u16,
}

impl Numbers {
    fn new(all: &[u16], bits: &mut Vec<u64>) -> Self {
        let (least, most) = (all.iter().min().copied().unwrap_or(0), all.iter().max().copied().unwrap_or(0));
        let wide = match (most - least).checked_ilog2() {
            Some(highest) => (highest + 1).next_power_of_two() as usize,
            None => 0,
        };
        let from = bits.len() as u16;
        if wide > 0 {
            let word = |some: &[u16]| some.iter().rev().fold(0, |word, &n| word << wide | u64::from(n - least));
            bits.extend(all.chunks(64 / wide).map(word));
        }
        Self { least, wide: wide as u8, from }
    }

    fn get(self, bits: &[u64], i: usize) -> u16 {
        if self.wide == 0 {
            return self.least;
        }
        let (wide, at) = (usize::from(self.wide), i * usize::from(self.wide));
        let word = bits[usize::from(self.from) + at / 64];
        self.least + (word >> (at % 64) & ((1 << wide) - 1)) as u16
    }
}

impl Columns {
    fn new(all: &[Column]) -> Self {
        let (mut tops, mut bits) = (Vec::new(), Vec::new());
        let nth_top = |c: &Column| {
            let known = tops.iter().position(|top| *top == c.top);
            known.unwrap_or_else(|| (tops.push(c.top), tops.len() - 1).1) as u16
        };
        let nth_tops: Vec<_> = all.iter().map(nth_top).collect();
        let [ys, built, levels] = [|c: &Column| c.y, |c: &Column| c.y.wrapping_sub(c.ground), |c: &Column| c.level]
            .map(|number| all.iter().map(number).collect::<Vec<_>>());
        let numbers = [ys, built, levels, nth_tops].map(|all| Numbers::new(&all, &mut bits));
        Self { numbers, tops: tops.into(), bits: bits.into() }
    }

    fn get(&self, i: usize) -> Column {
        let [y, built, level, top] = self.numbers.map(|numbers| numbers.get(&self.bits, i));
        Column { y, top: self.tops[usize::from(top)], ground: y.wrapping_sub(built), level }
    }

    fn iter(&self) -> impl Iterator<Item = Column> {
        (0..(SIZE * SIZE) as usize).map(|i| self.get(i))
    }
}

/// What a chunk is like now.
#[derive(Clone, PartialEq)]
pub(crate) struct Survey {
    columns: Columns,
    /// The trees that stand there.
    trees: Vec<Tree>,
    /// Where springs are.
    springs: Vec<(IVec3, Block)>,
    /// The rock that shows on cliffs, where there are any: of the middle of each `ROCK` by `ROCK` square, along z, then x.
    rock: Vec<Rock>,
}

/// How wide the squares are that the rock is known for. Layers hardly rise or fall within one.
const ROCK: i32 = 4;
/// Where no ground in a chunk is this much higher than any other, it has no cliffs.
const CLIFF: i32 = 4;

/// The layers of rock in a column, from the top down: the lowest y of each, and what it is.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Rock(Vec<(u16, Block)>);

impl Rock {
    /// From one y down to another. What's not rock is like what's over it.
    fn of(column: &[Block], from: i32, to: i32) -> Self {
        let mut layers: Vec<(u16, Block)> = Vec::new();
        for y in (to..=from).rev() {
            let block = column.get(y as usize).copied().unwrap_or(Block::Air);
            match layers.last_mut() {
                Some((low, last)) if *last == block || !block.is_stone() => *low = y as u16,
                None if !block.is_stone() => {}
                _ => layers.push((y as u16, block)),
            }
        }
        Self(layers)
    }

    /// The lowest y of each layer, from the top down, and what it is. For tests.
    pub fn from_layers(layers: &[(u16, Block)]) -> Self {
        Self(layers.to_vec())
    }

    /// What's at a y, or closest to it, if anything is known.
    pub fn at(&self, y: i32) -> Option<Block> {
        let layer = self.0.iter().find(|(low, _)| i32::from(*low) <= y).or(self.0.last());
        layer.map(|(_, block)| *block)
    }
}

/// What's known of a column from afar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Afar {
    /// The y and the block of the top of the land, or of what's built on it.
    pub y: i32,
    pub top: Block,
    /// As `Land::level`.
    pub level: i32,
}

/// Whether a block shows from afar as land, or as something that stands on it.
fn shows(chunk: &Chunk, x: i32, y: i32, z: i32, is_tree: bool) -> bool {
    let block = chunk.get(x, y, z);
    let passing = |b: Block| b.is_snow() || b.is_ice() || b.is_dug_out() || b.is_leaves();
    let beavers = |b: Block| matches!(b, Block::Lodge | Block::Branches | Block::Stump);
    let stays = |b: Block| b.is_solid() && !passing(b) && !beavers(b) && !b.is_roots();
    if !block.is_log() {
        return stays(block);
    }
    // They're too small, and giant trees have some for limbs.
    if block.is_thin_log() {
        return false;
    }
    // Trunks stand alone, and so do logs that lie in the forest. Trees are known separately.
    let lies = block.axis() != IVec3::Y && y > 0 && chunk.get(x, y - 1, z).is_ground();
    !lies
        && !is_tree
        && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| {
            let (x, z) = (x + dx, z + dz);
            let inside = (0..SIZE).contains(&x) && (0..SIZE).contains(&z);
            inside && stays(chunk.get(x, y, z)) && !chunk.get(x, y, z).is_ground()
        })
}

/// The y of the highest ground in a column, but for earth or stone right on top of something built, like a roof on walls.
/// 0 if there's none. A ledge or the roof of a cave is ground, however thin, unlike for `World::is_ground`: that's for
/// where to stand, and looks at what's beside it too, which can be in chunks that there aren't yet.
fn ground_of(column: &[Block]) -> i32 {
    let is_built = |b: &Block| b.is_solid() && !b.is_ground() && !b.is_wild();
    let on_built = |y: usize| column[y.saturating_sub(2)..y].iter().any(is_built);
    (0..column.len()).rev().find(|&y| column[y].is_ground() && !on_built(y)).map_or(0, |y| y as i32)
}

impl Survey {
    /// The columns, first a byte of each and then the next, as those are much alike. And the rest.
    fn to_bytes(&self) -> [Vec<u8>; 2] {
        let column = |c: Column| {
            // Nearly always, that's nothing.
            let built = c.y.wrapping_sub(c.ground);
            let [[a, b], [c, d], [e, f], [g, h]] = [c.y, built, c.level, c.top as u16].map(u16::to_le_bytes);
            [a, b, c, d, e, f, g, h]
        };
        let columns: Vec<_> = self.columns.iter().map(column).collect();
        let rest = wire::to_bytes(&(&self.trees, &self.springs, &self.rock));
        [(0..8).flat_map(|i| columns.iter().map(move |c| c[i])).collect(), rest]
    }

    fn of_bytes(columns: &[u8], rest: &[u8]) -> Option<Self> {
        const ALL: usize = (SIZE * SIZE) as usize;
        if columns.len() != 8 * ALL {
            return None;
        }
        let column = |i: usize| {
            let [a, b, c, d, e, f, g, h] = std::array::from_fn(|byte| columns[byte * ALL + i]);
            let [y, built, level, top] = [[a, b], [c, d], [e, f], [g, h]].map(u16::from_le_bytes);
            Some(Column { y, top: *Block::ALL.get(usize::from(top))?, ground: y.wrapping_sub(built), level })
        };
        let columns = (0..ALL).map(column).collect::<Option<Vec<_>>>()?;
        let (trees, springs, rock) = In(rest).get()?;
        Some(Self { columns: Columns::new(&columns), trees, springs, rock })
    }

    fn columns(chunk: &Chunk, is_tree: impl Fn(i32, i32) -> bool) -> Vec<Column> {
        let all = (0..SIZE * SIZE).map(|i| (i / SIZE, i % SIZE));
        all.map(|(x, z)| {
            let column = chunk.column(x, z);
            let under_sky = chunk.under_sky(x, z);
            let shown = |y: &i32| under_sky[*y as usize] != Block::Air && shows(chunk, x, *y, z, is_tree(x, z));
            let y = (0..under_sky.len() as i32).rev().find(shown).unwrap_or(0);
            // A bed that ran dry isn't wet, whatever it was.
            let dry = !under_sky.iter().skip(y as usize + 1).any(|b| b.is_wet());
            let level = if dry { chunk.level(x, z).min(y) } else { chunk.water_top(x, z) };
            let ground = ground_of(&column[..=y as usize]);
            Column { y: y as u16, top: column[y as usize], ground: ground as u16, level: level as u16 }
        })
        .collect()
    }

    /// Of a chunk with these trees, all of which are in the middle of the world.
    fn new(pos: ChunkPos, chunk: &Chunk, mut trees: Vec<Tree>) -> Self {
        trees.retain(|t| {
            t.stems().all(|(x, z, logs)| {
                let (x, z) = in_chunk(x, z);
                let column = chunk.column(x, z);
                (1..=logs).all(|up| column.get((t.y + up) as usize).is_some_and(|b| b.is_log()))
            })
        });
        let is_tree = |x: i32, z: i32| {
            trees.iter().any(|t| t.stems().any(|(stem_x, stem_z, _)| in_chunk(stem_x, stem_z) == (x, z)))
        };
        let columns = Self::columns(chunk, is_tree);
        // They stay where they came out, whatever's put on them.
        let springs = chunk.filled().filter(|(_, block)| block.is_spring());
        let springs = springs.map(|(i, block)| (Chunk::cell(pos, i), block)).collect();
        let rock = Self::rock(chunk, &columns);
        trees.shrink_to_fit();
        Self { columns: Columns::new(&columns), trees, springs, rock }
    }

    /// As far down as cliffs may go. One can go on past the edge of the chunk, about as far as within it.
    fn rock(chunk: &Chunk, columns: &[Column]) -> Vec<Rock> {
        let ground = || columns.iter().map(|c| i32::from(c.ground));
        let (low, high) = (ground().min().unwrap_or(0), ground().max().unwrap_or(0));
        if high - low < CLIFF {
            return Vec::new();
        }
        let bottom = (low - (high - low)).max(0);
        let squares = (0..SIZE / ROCK).flat_map(|x| (0..SIZE / ROCK).map(move |z| (x, z)));
        let middles = squares.map(|(x, z)| (x * ROCK + ROCK / 2, z * ROCK + ROCK / 2));
        middles.map(|(x, z)| Rock::of(chunk.column(x, z), columns[nth_column(x, z)].ground.into(), bottom)).collect()
    }

    fn column(&self, x: i32, z: i32) -> Column {
        self.columns.get(nth_column(x, z))
    }

    /// What it looks like on the map, in rows from the north.
    pub fn cells(&self) -> [Cell; IN_CHUNK] {
        let across = SIZE / CELL;
        std::array::from_fn(|i| {
            let (from_x, from_z) = (i as i32 % across * CELL, i as i32 / across * CELL);
            let columns: [Cell; (CELL * CELL) as usize] = std::array::from_fn(|i| {
                let Column { y, top, level, .. } = self.column(from_x + i as i32 / CELL, from_z + i as i32 % CELL);
                Cell { y, level, top, tree: None }
            });
            let is_here = |t: &&Tree| {
                let (x, z) = in_chunk(t.x, t.z);
                (x / CELL * CELL, z / CELL * CELL) == (from_x, from_z)
            };
            let tree = self.trees.iter().filter(is_here).find(|t| t.shows_afar()).map(|t| t.species);
            Cell { tree, ..Cell::of(&columns, STREAM) }
        })
    }
}

/// How many of the columns in a cell of the map have to be wet for it to be. Streams are narrower than cells.
const STREAM: usize = 5;

/// The trees in a chunk that was just generated.
fn trees_of(pos: ChunkPos, chunk: &Chunk) -> Vec<Tree> {
    let mut trees = Vec::new();
    for (i, column) in (0..).zip(Survey::columns(chunk, |_, _| true)) {
        let (x, z) = (i / SIZE, i % SIZE);
        let above = &chunk.column(x, z)[column.y as usize + 1..];
        let Some(species) = above.first().and_then(|&log| species(log, column.top)) else { continue };
        let height = above.iter().take_while(|&&b| b == species.log()).count() as i32 + species.tip();
        trees.push(Tree { x: pos.x * SIZE + x, y: column.y.into(), z: pos.z * SIZE + z, height, species });
    }
    giants::find(&mut trees);
    trees
}

/// The species of a tree whose trunk starts with this block, on this ground.
fn species(log: Block, ground: Block) -> Option<Species> {
    Some(match log {
        Block::SpruceLog => Species::Spruce,
        Block::ThinBirchLog => Species::Birch,
        Block::PineLog => Species::Pine,
        Block::LarchLog => Species::Larch,
        Block::ThinSpruceLog if ground == Block::BogMoss => Species::BogSpruce,
        Block::ThinSpruceLog => Species::YoungSpruce,
        Block::DeadLog => Species::Dead,
        _ => return None,
    })
}

/// Reads what `pack` wrote.
pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(bytes)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }

    fn names(&mut self) -> Option<Vec<&'a str>> {
        let count = self.u8()?;
        let name = |_| {
            let len = self.u8()?;
            std::str::from_utf8(self.bytes(len.into())?).ok()
        };
        (0..count).map(name).collect()
    }

    /// Go past runs of so many in all, of numbers below this. Returns whether they're there.
    fn skip_runs(&mut self, count: usize, below: usize) -> bool {
        let mut left = count;
        while left > 0 {
            let (Some(number), Some(more)) = (self.u8(), self.u8()) else { return false };
            let run = usize::from(more) + 1;
            if usize::from(number) >= below || run > left {
                return false;
            }
            left -= run;
        }
        true
    }

    /// What's no longer in the game is air.
    fn blocks(&mut self) -> Option<Vec<Block>> {
        Some(self.names()?.into_iter().map(|name| Block::named(name).unwrap_or_default()).collect())
    }
}

/// So many of the same thing, by its number.
fn pack_run(number: u8, count: usize, out: &mut Vec<u8>) {
    for left in (1..=count).rev().step_by(256) {
        out.extend([number, (left.min(256) - 1) as u8]);
    }
}

fn pack_bytes(all: &[u8], out: &mut Vec<u8>) {
    all.chunk_by(|a, b| a == b).for_each(|run| pack_run(run[0], run.len(), out));
}

/// A chunk in a lot less memory. First the names of the blocks that are in it, then the levels of water, and runs of the same block. Last, if any of the levels doesn't fit a byte,
/// how often that overflows.
pub(crate) fn pack(chunk: &Chunk) -> Vec<u8> {
    let mut out = Vec::new();
    let mut numbers: HashMap<Block, u8> = HashMap::default();
    let mut names = Vec::new();
    let mut runs = Vec::new();
    for (block, count) in chunk.runs() {
        let number = *numbers.entry(block).or_insert_with(|| {
            names.push(block.name());
            names.len() as u8 - 1
        });
        pack_run(number, count, &mut runs);
    }
    out.push(names.len() as u8);
    for name in names {
        out.push(name.len() as u8);
        out.extend(name.as_bytes());
    }
    let [low, high] = [0, 1].map(|i| chunk.levels().iter().map(|l| l.to_le_bytes()[i]).collect::<Vec<_>>());
    pack_bytes(&low, &mut out);
    out.extend(runs);
    if high.iter().any(|&l| l > 0) {
        pack_bytes(&high, &mut out);
    }
    out
}

/// The blocks that are in a chunk that was packed.
pub(crate) fn blocks_in(packed: &[u8]) -> Option<Vec<Block>> {
    Reader(packed).blocks()
}

/// What those are called.
pub(crate) fn names_in(packed: &[u8]) -> Option<Vec<&str>> {
    Reader(packed).names()
}

/// Whether that's all of a chunk, without unpacking it.
pub(crate) fn is_whole(packed: &[u8]) -> bool {
    let mut read = Reader(packed);
    let Some(names) = read.names() else { return false };
    let columns = (SIZE * SIZE) as usize;
    read.skip_runs(columns, 256)
        && read.skip_runs(columns * HEIGHT as usize, names.len())
        && (read.0.is_empty() || read.skip_runs(columns, 256))
}

pub(crate) fn unpack(packed: &[u8]) -> Option<Chunk> {
    fn runs<T: Copy>(read: &mut Reader, len: usize, of: impl Fn(u8) -> Option<T>) -> Option<Vec<T>> {
        let mut all = Vec::with_capacity(len);
        // The last of them may be left out.
        while all.len() < len && !read.0.is_empty() {
            let (what, count) = (of(read.u8()?)?, usize::from(read.u8()?) + 1);
            all.extend(std::iter::repeat_n(what, count));
        }
        (all.len() <= len).then_some(all)
    }
    let mut read = Reader(packed);
    let names = read.blocks()?;
    let columns = (SIZE * SIZE) as usize;
    let low = runs(&mut read, columns, Some)?;
    let blocks = runs(&mut read, columns * HEIGHT as usize, |i| names.get(usize::from(i)).copied())?;
    let mut high = runs(&mut read, columns, Some)?;
    if high.is_empty() {
        high = vec![0; columns];
    }
    let whole = low.len() == columns && high.len() == columns && blocks.len() == columns * HEIGHT as usize;
    let levels = low.into_iter().zip(high).map(|(low, high)| u16::from_le_bytes([low, high])).collect();
    whole.then(|| Chunk::new(&blocks, levels))
}

/// What a lock guards, if it's free.
fn unless_busy<T>(lock: TryLockResult<T>) -> Option<T> {
    match lock {
        Ok(guard) => Some(guard),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Poisoned(_)) => panic!("a thread that used the land crashed"),
    }
}

/// The same trees, in the middle of the world. Not all have to be as far around it as their chunk is said to be.
fn in_middle(trees: Vec<Tree>) -> Vec<Tree> {
    trees.into_iter().map(|t| t.moved(-laps(t.x, t.z))).collect()
}

/// How far to move a column by whole laps around the world, to get it the closest to a point.
fn laps_to(p: IVec2, to: Vec2) -> IVec2 {
    let off = to.floor().as_ivec2() - p;
    laps(off.x, off.y)
}

impl LandNews {
    pub(crate) fn add(&mut self, later: Self) {
        if !later.gone.is_empty() {
            let gone: HashSet<_> = later.gone.iter().copied().collect();
            self.new.retain(|(pos, _)| !gone.contains(pos));
            self.gone.extend(later.gone);
        }
        self.new.extend(later.new);
    }
}

impl Land {
    pub fn new(seed: u32) -> Self {
        Self::on(seed, Box::new(Generated(seed)))
    }

    /// What a client knows before it's told anything.
    pub(crate) fn told() -> Self {
        Self::with(None, Box::new(Unknown))
    }

    pub(crate) fn on(seed: u32, terrain: Box<dyn Terrain>) -> Self {
        Self::with(Some(seed), terrain)
    }

    fn with(seed: Option<u32>, terrain: Box<dyn Terrain>) -> Self {
        Self { seed, terrain, lairs: OnceLock::new(), kept: RwLock::default(), filed: Filed::default() }
    }

    /// Nobody sees these chunks any more. The world's file has them as they are.
    pub(crate) fn let_go(&self, gone: &[ChunkPos]) {
        if gone.is_empty() {
            return;
        }
        let mut kept = self.kept.write().unwrap();
        self.filed.forget(gone);
        kept.let_go(gone.iter().copied().map(wrap_chunk));
    }

    /// The same for what's random. A client has the parts of a world that need this too, but doesn't run them.
    pub(crate) fn seed_if_known(&self) -> u32 {
        self.seed.unwrap_or(0)
    }

    /// Only for a server: what depends on it has to be told to clients.
    pub fn seed(&self) -> u32 {
        self.seed.expect("clients aren't told the seed")
    }

    /// Whether there's a chunk in memory, or one that someone sees from afar.
    pub fn has(&self, pos: ChunkPos) -> bool {
        self.kept.read().unwrap().surveys.contains_key(&wrap_chunk(pos))
    }

    /// There's a chunk now, or someone sees it. `as_guessed` is as in `Latest`. Only for `ChunkManager`.
    pub(crate) fn add(&self, pos: ChunkPos, Surveyed { survey, dens }: Surveyed, as_guessed: bool) {
        let pos = wrap_chunk(pos);
        let kept = &mut *self.kept.write().unwrap();
        kept.put(pos, survey, as_guessed);
        if !dens.is_empty() {
            kept.dens.insert(pos, dens);
        }
    }

    /// What's kept here of a chunk, if anything is.
    pub(crate) fn surveyed(&self, pos: ChunkPos) -> Option<Surveyed> {
        let survey = self.kept.read().unwrap().surveys.get(&wrap_chunk(pos))?.survey.clone();
        Some(Surveyed { survey, dens: self.dens_in(pos) })
    }

    /// The ways into caves with their mouth in a chunk.
    pub(crate) fn dens_in(&self, pos: ChunkPos) -> Vec<Vec<IVec3>> {
        self.kept.read().unwrap().dens.get(&wrap_chunk(pos)).cloned().unwrap_or_default()
    }

    /// What a chunk is like now, if there is one. What's in it is in the middle of the world.
    fn survey(&self, pos: ChunkPos) -> Option<Arc<Survey>> {
        let pos = wrap_chunk(pos);
        let kept = self.kept.read().unwrap().surveys.get(&pos).map(|latest| latest.survey.clone());
        kept.or_else(|| self.filed.survey(pos))
    }

    /// A chunk has changed, and is like this now, with these trees. Returns what that looks like, if it's known here.
    pub(crate) fn resurvey(&self, pos: ChunkPos, chunk: &Chunk, trees: Vec<Tree>) -> Option<Arc<Survey>> {
        self.has(pos).then(|| {
            let now = Arc::new(Survey::new(wrap_chunk(pos), chunk, in_middle(trees)));
            self.kept.write().unwrap().put(wrap_chunk(pos), now.clone(), false);
            now
        })
    }

    /// What a client doesn't know yet, if this is how much it was told before: these chunks, as it's told of all of them
    /// now, and no more than `most` others that are new or have changed, the nearest to where its player is first.
    pub(crate) fn news(
        &self,
        told: &mut LandTold,
        now: impl Iterator<Item = ChunkPos>,
        center: ChunkPos,
        most: usize,
    ) -> LandNews {
        let kept = self.kept.read().unwrap();
        let gone = kept.gone_for(told);
        if told.center.is_none_or(|was| !was.is_within(center, FAR_FROM_CENTER)) {
            let left = std::mem::take(&mut told.left).into_iter();
            told.left = left.map(|(_, x, z)| by_distance(ChunkPos::new(x, z), center)).collect();
            told.center = Some(center);
        }
        let from = told.center.unwrap_or(center);
        // There may be a lot left that's far, so that isn't sorted again for each that's new.
        told.left.extend(kept.since(told.looked).map(|(pos, _)| by_distance(*pos, from)));
        told.looked = kept.last;
        let mut news = Vec::new();
        let mut tell = |pos: ChunkPos, latest: &Latest| {
            let is_new = told.chunks.insert(pos, latest.number) != Some(latest.number);
            if is_new {
                news.push((pos, latest.survey.clone()));
            }
            is_new
        };
        for pos in now.map(wrap_chunk) {
            if let Some(latest) = kept.surveys.get(&pos) {
                tell(pos, latest);
            }
        }
        let mut count = 0;
        while count < most
            && let Some((_, x, z)) = told.left.pop()
        {
            let pos = ChunkPos::new(x, z);
            // As it is by now, if it's still there.
            count += usize::from(kept.surveys.get(&pos).is_some_and(|latest| tell(pos, latest)));
        }
        LandNews { gone, new: news }
    }

    /// What a server told, unless another thread is using the land. Then it stays in `news`, to be tried again: a frame
    /// can't wait for threads that only run when there's time left.
    pub(crate) fn learn(&self, news: &mut LandNews) {
        if news.gone.is_empty() && news.new.is_empty() {
            return;
        }
        let Some(mut kept) = unless_busy(self.kept.try_write()) else { return };
        kept.let_go(news.gone.drain(..));
        for (pos, survey) in news.new.drain(..) {
            kept.put(pos, survey, false);
        }
    }

    /// Chunks that look different from afar since this was last asked with the same `known`, which is 0 at first. Each is in
    /// it once, in no order.
    pub fn edits(&self, known: &mut u64) -> Vec<ChunkPos> {
        self.kept.read().unwrap().edits(known)
    }

    /// The same, for what's drawn: also those that aren't known any more. There are none if another thread is changing the
    /// land, so that a frame doesn't wait for it.
    pub fn edits_unless_busy(&self, known: &mut u64) -> Vec<ChunkPos> {
        let Some(kept) = unless_busy(self.kept.try_read()) else { return Vec::new() };
        let gone = kept.gone_since(*known);
        kept.edits(known).into_iter().chain(gone).collect()
    }

    fn column(&self, x: i32, z: i32) -> Option<Column> {
        Some(self.survey(ChunkPos::of_block(x, z))?.column(x, z))
    }

    /// What the shapes of trees go by.
    pub(crate) fn tree_seed(&self) -> u32 {
        self.terrain.tree_seed(self.seed())
    }

    /// What's in a column, seen from afar, if there's a chunk.
    pub fn seen(&self, x: i32, z: i32) -> Option<Afar> {
        self.column(x, z).map(|c| Afar { y: c.y.into(), top: c.top, level: c.level.into() })
    }

    /// The y and the block of the top of the land in a column, or of what's built on it.
    pub fn top(&self, x: i32, z: i32) -> (i32, Block) {
        self.column(x, z).map_or_else(|| self.terrain.top(x, z), |c| (c.y.into(), c.top))
    }

    /// Work out ahead, in the background, what all of the land goes by. New land needs that at once, but in a saved world,
    /// nothing may for long, and then a tick would have to wait for it.
    pub(crate) fn plan_ahead(self: &Arc<Self>) {
        let land = self.clone();
        background::lead("plan", move || _ = land.natural_top(0, 0));
    }

    /// What the top of the land was made of before anyone was there. That tells how damp it is.
    pub(crate) fn natural_top(&self, x: i32, z: i32) -> Block {
        self.terrain.top(x, z).1
    }

    pub fn ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.y.into())
    }

    /// About the same, without rivers or boulders where there's no chunk, as working those out takes long and much memory.
    pub(crate) fn rough_ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.rough_ground(x, z), |c| c.y.into())
    }

    /// The same as `ground`, but not of what's built on it.
    pub(crate) fn bare_ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.ground.into())
    }

    /// The y of the ground in a column, without what's built on it, and the rock under it, where there are cliffs.
    pub fn rock(&self, x: i32, z: i32) -> Option<(i32, Rock)> {
        let survey = self.survey(ChunkPos::of_block(x, z))?;
        let (cx, cz) = in_chunk(x, z);
        let rock = survey.rock.get((cx / ROCK * (SIZE / ROCK) + cz / ROCK) as usize)?;
        Some((survey.column(x, z).ground.into(), rock.clone()))
    }

    /// The y of the highest block of the water in a column, or close by. Where the ground is as high, it's dry.
    pub fn level(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.level(x, z), |c| c.level.into())
    }

    /// Whether there's water in a column.
    pub fn is_wet(&self, x: i32, z: i32) -> bool {
        self.column(x, z).map_or_else(|| self.terrain.is_wet(x, z), |c| c.y < c.level)
    }

    /// Whether there's deep water in a column as it's generated, as far as can be told quickly.
    pub(crate) fn seems_deep(&self, x: i32, z: i32) -> bool {
        self.terrain.seems_deep(x, z)
    }

    /// Where that leaves out deep water, in the whole world. `progress` is as for `rivers::all_deep`.
    pub(crate) fn also_deep(&self, progress: (&Progress, f32)) -> Option<Vec<Deep>> {
        self.terrain.also_deep(progress)
    }

    /// The trees that stand in a tree cell. There's one at most, unless more grew.
    pub(crate) fn trees_in_cell(&self, cell_x: i32, cell_z: i32) -> Vec<Tree> {
        let laps = laps(cell_x * TREE_CELL, cell_z * TREE_CELL);
        let (cell_x, cell_z) = (wrap_cell(cell_x, TREE_CELL), wrap_cell(cell_z, TREE_CELL));
        let is_in = |t: &&Tree| (t.x.div_euclid(TREE_CELL), t.z.div_euclid(TREE_CELL)) == (cell_x, cell_z);
        match self.survey(ChunkPos::of_block(cell_x * TREE_CELL, cell_z * TREE_CELL)) {
            Some(survey) => survey.trees.iter().filter(is_in).map(|t| t.moved(laps)).collect(),
            None => self.terrain.tree(cell_x, cell_z).map(|t| t.moved(laps)).into_iter().collect(),
        }
    }

    /// The tree that stands in a tree cell, if there is one.
    pub fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        self.trees_in_cell(cell_x, cell_z).into_iter().next()
    }

    /// The tree that stands in a column.
    pub(crate) fn tree_in(&self, x: i32, z: i32) -> Option<Tree> {
        let trees = self.trees_in_cell(x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL));
        trees.into_iter().find(|t| t.is_at(x, z))
    }

    /// Where springs are in a chunk, if there is one.
    pub(crate) fn springs(&self, pos: ChunkPos) -> Vec<(IVec3, Block)> {
        let laps = laps(pos.x * SIZE, pos.z * SIZE);
        let moved = |&(p, block): &(IVec3, Block)| (p + IVec3::new(laps.x, 0, laps.y), block);
        self.survey(pos).map_or_else(Vec::new, |s| s.springs.iter().map(moved).collect())
    }

    /// What rivers bring over the borders of a chunk that's just generated, and how they go in it.
    pub(crate) fn planned_rivers(&self, pos: ChunkPos, chunk: &Chunk) -> (Borders, Within) {
        let pos = wrap_chunk(pos);
        let runs = self.terrain.runs_near(pos.x * SIZE + SIZE / 2, pos.z * SIZE + SIZE / 2, SIZE);
        let water = |x: i32, z: i32| {
            let y = chunk.level(x, z);
            let deep = chunk.column(x, z).iter().take(y as usize + 1).rev().take_while(|b| b.is_wet()).count();
            (deep > 0).then(|| (y, (deep - 1) as f32 + STANDS))
        };
        (currents::planned(pos, &runs, water), currents::planned_within(pos, &runs))
    }

    /// All places where dragons can nest, whether or not one does. They're picked the first time, unless the world was saved
    /// with them, and change as the real ground is known: see `correct_lairs`.
    pub(crate) fn lairs(&self) -> Arc<Vec<Lair>> {
        self.lairs.get_or_init(|| RwLock::new(Arc::new(self.terrain.pick_lairs()))).read().unwrap().clone()
    }

    /// The same, unless they're yet to be picked.
    pub(crate) fn known_lairs(&self) -> Option<Arc<Vec<Lair>>> {
        self.lairs.get().map(|lairs| lairs.read().unwrap().clone())
    }

    /// Those that the world was saved with. It keeps the ones it has, if it does already.
    pub(crate) fn have_lairs(&self, saved: Vec<Lair>) {
        self.lairs.get_or_init(|| RwLock::new(Arc::new(saved)));
    }

    /// Correct them by the ground of a chunk, once they're picked. Returns whether that left fewer.
    pub(crate) fn correct_lairs(&self, pos: ChunkPos) -> bool {
        let (Some(lairs), Some(survey)) = (self.lairs.get(), self.survey(pos)) else { return false };
        let known = lairs.read().unwrap().clone();
        // No dragon can lie where something is built.
        let ground = |x: i32, z: i32| {
            let column = survey.column(x, z);
            if column.y == column.ground { column.y.into() } else { 0 }
        };
        let Some(now) = lairs::corrected(&known, pos, &ground) else { return false };
        let fewer = now.len() < known.len();
        *lairs.write().unwrap() = Arc::new(now);
        fewer
    }

    /// The closest of those to a point, if there's one within so many blocks.
    pub(crate) fn lair_near(&self, at: Flat, far: f32) -> Option<Lair> {
        let lairs = self.lairs();
        let away = |l: &Lair| l.middle().xz().distance(at);
        lairs.iter().copied().filter(|l| away(l) < far).min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// The ways into the caves where a bear could sleep, if that's within so far of a point, the nearest first.
    pub(crate) fn dens_near(&self, at: impl Into<Vec2>, distance: f32) -> Vec<Vec<IVec3>> {
        let at = at.into();
        let corner = (at - distance).floor().as_ivec2();
        let caves = self.terrain.caves(corner.x, corner.y, (distance * 2.0).ceil() as i32);
        let far = |way: &Vec<IVec3>| way.last().map_or(f32::MAX, |p| p.as_vec3().xz().distance(at));
        let mut dens: Vec<_> = caves.iter().filter_map(|c| c.den()).filter(|way| far(way) < distance).collect();
        let kept = self.kept.read().unwrap();
        dens.retain(|way| !kept.surveys.contains_key(&wrap_chunk(ChunkPos::of_block(way[0].x, way[0].z))));
        let nearest = |way: &Vec<IVec3>| {
            let first = way.first()?;
            let by = laps_to(IVec2::new(first.x, first.z), at);
            Some(way.iter().map(|p| p + IVec3::new(by.x, 0, by.y)).collect::<Vec<_>>())
        };
        dens.extend(kept.dens.values().flatten().filter_map(nearest).filter(|way| far(way) < distance));
        dens.sort_by_rank(far);
        dens
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Random;
    use crate::chunk::all_columns;
    use crate::chunk_manager::generated_for_a_test;
    use crate::fish;
    use crate::torus::AROUND;
    use crate::{Point, Sim, World, made};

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
            let mut world = World::new(seed, 1);
            let land = world.land.clone();
            let generated = Land::new(seed);
            for pos in ChunkPos::new(seed as i32 * 40, 0).within(6) {
                world.make_chunk(pos);
                let cells = SIZE / TREE_CELL;
                for (x, z) in (0..cells).flat_map(|x| (0..cells).map(move |z| (x, z))) {
                    let cell = (pos.x * cells + x, pos.z * cells + z);
                    assert_eq!(land.tree(cell.0, cell.1), generated.tree(cell.0, cell.1));
                }
                for (x, z) in pos.columns() {
                    assert_eq!(land.is_wet(x, z), generated.is_wet(x, z));
                    if land.is_wet(x, z) {
                        assert_eq!(land.level(x, z), generated.level(x, z));
                    }
                }
            }
        }
    }

    #[test]
    fn clients_learn_of_land_once_it_is_not_in_use() {
        let (mut world, client) = (World::new(1, 1), Land::told());
        let pos = ChunkPos::new(3, 4);
        world.make_chunk(pos);
        let server = &world.land;
        let mut news = server.news(&mut LandTold::default(), std::iter::empty(), pos, usize::MAX);
        let used = client.kept.read().unwrap();
        client.learn(&mut news);
        assert!(!used.surveys.contains_key(&pos) && news.new.len() == 1);
        // What comes meanwhile isn't lost either.
        news.add(LandNews::default());
        drop(used);
        client.learn(&mut news);
        assert!(client.has(pos) && news.new.is_empty());
    }

    #[test]
    fn each_chunk_is_told_of_once_as_it_is_now() {
        let land = Land::new(1);
        let mut chunk = generated_for_a_test(1, ChunkPos::new(0, 0));
        let [a, b, c] = [1, 2, 3].map(|x| ChunkPos::new(x, 0));
        let mut dig = |pos: ChunkPos| {
            let y = chunk.top(0, 0);
            chunk.set(0, y, 0, Block::Air);
            land.resurvey(pos, &chunk, Vec::new());
        };
        for pos in [a, b, c] {
            let chunk = generated_for_a_test(1, pos);
            let sown = Stored::packed(&chunk);
            let made = Made::new(pos, chunk, sown, Vec::new(), Default::default());
            land.add(pos, made.surveyed.unwrap(), true);
        }
        let mut seen = 0;
        assert!(land.edits(&mut seen).is_empty(), "they're as guessed");
        (0..20).for_each(|_| dig(b));
        assert_eq!((land.edits(&mut seen), land.edits(&mut seen)), (vec![b], vec![]));

        let mut told = LandTold::default();
        let mut tell = |now: &[ChunkPos], most: usize| {
            let news = land.news(&mut told, now.iter().copied(), ChunkPos::new(0, 0), most).new;
            news.into_iter().map(|(pos, survey)| (pos, survey == land.survey(pos).unwrap())).collect::<Vec<_>>()
        };
        // One that's needed at once isn't told of again later. The others are, the nearest first.
        assert_eq!(tell(&[c], 1), [(c, true), (a, true)]);
        // It changes before it's told of, and is told of once.
        dig(b);
        assert_eq!(tell(&[], 9), [(b, true)]);
        assert!(tell(&[], 9).is_empty());
        dig(a);
        assert_eq!(tell(&[c], 9), [(a, true)]);
    }

    #[test]
    fn whoever_was_told_of_a_chunk_is_told_once_that_it_is_gone() {
        let land = Land::new(1);
        let chunk = generated_for_a_test(1, ChunkPos::new(0, 0));
        let [a, b, c] = [1, 2, 3].map(|x| ChunkPos::new(x, 0));
        let add = |pos: ChunkPos| land.add(pos, Surveyed::new(pos, &chunk, Vec::new(), Vec::new()), false);
        [a, b, c].into_iter().for_each(add);
        let (client, mut told, mut drawn) = (Land::told(), LandTold::default(), 0);
        let mut tell = |most: usize| {
            let mut news = land.news(&mut told, std::iter::empty(), ChunkPos::new(0, 0), most);
            let gone = news.gone.clone();
            client.learn(&mut news);
            (gone, [a, b, c].map(|pos| client.has(pos)))
        };
        assert_eq!(tell(2), (vec![], [true, true, false]));
        client.edits_unless_busy(&mut drawn);
        // They never heard of the last.
        land.let_go(&[b, c]);
        assert_eq!(tell(9), (vec![b], [true, false, false]));
        assert_eq!((client.edits(&mut { drawn }), client.edits_unless_busy(&mut drawn)), (vec![], vec![b]));
        assert_eq!(tell(9), (vec![], [true, false, false]));
        // It's back before anyone heard that it was gone.
        add(b);
        land.let_go(&[b]);
        add(b);
        assert_eq!(tell(9), (vec![], [true, true, false]));
        assert_eq!(client.edits_unless_busy(&mut drawn), [b]);
    }

    #[test]
    fn however_many_chunks_go_at_once_all_are_told_of() {
        let (land, client) = (Land::new(1), Land::told());
        let of = ChunkPos::new(0, 0);
        let survey = Surveyed::new(of, &generated_for_a_test(1, of), Vec::new(), Vec::new()).survey;
        let all: Vec<_> = (0..GONE as i32 + 100).map(|i| ChunkPos::new(i % 400, i / 400)).collect();
        let far = ChunkPos::new(0, 900);
        let add = |all: &[ChunkPos]| {
            let mut kept = land.kept.write().unwrap();
            all.iter().for_each(|pos| kept.put(*pos, survey.clone(), false));
        };
        add(&all);
        add(&[far]);
        let (mut told, mut drawn) = (LandTold::default(), 0);
        let mut tell = || {
            let mut news = land.news(&mut told, std::iter::empty(), far, usize::MAX);
            client.learn(&mut news);
            client.edits_unless_busy(&mut drawn).len()
        };
        assert_eq!(tell(), all.len() + 1);
        // They don't hear of it in between, and some are too long ago then.
        land.let_go(&all);
        land.let_go(&[far]);
        assert!(land.kept.read().unwrap().forgotten > 0);
        assert_eq!(tell(), all.len() + 1);
        assert!(client.kept.read().unwrap().surveys.is_empty() && tell() == 0);
    }

    #[test]
    fn whoever_moved_is_told_of_what_is_near_them_now() {
        let land = Land::new(1);
        let chunk = generated_for_a_test(1, ChunkPos::new(0, 0));
        (0..30).for_each(|x| {
            let pos = ChunkPos::new(x, 0);
            land.add(pos, Surveyed::new(pos, &chunk, Vec::new(), Vec::new()), false);
        });
        let mut told = LandTold::default();
        let mut next = |x: i32| land.news(&mut told, std::iter::empty(), ChunkPos::new(x, 0), 1).new[0].0.x;
        assert_eq!([next(0), next(0), next(29), next(29)], [0, 1, 29, 28]);
        // What changes near them comes before all that's left.
        let mut changed = chunk.copy();
        changed.set(0, 400, 0, Block::Stone);
        land.resurvey(ChunkPos::new(29, 0), &changed, Vec::new());
        assert_eq!([next(29), next(29)], [29, 27]);
    }

    #[test]
    fn clients_know_nothing_of_land_that_they_were_not_told_of() {
        let client = Land::told();
        assert!(client.seen(3, 4).is_none() && client.rock(3, 4).is_none() && client.tree(3, 4).is_none());
    }

    #[test]
    fn rock_shows_where_there_are_cliffs() {
        use Block::{Dirt, Granite, Slate, Stone};
        let rock = Rock::of(&[Stone, Stone, Granite, Slate, Block::Air, Slate, Dirt], 6, 1);
        assert_eq!(rock, Rock(vec![(3, Slate), (2, Granite), (1, Stone)]));
        // What's under the lowest is taken for the same.
        assert_eq!([6, 4, 3, 2, 0].map(|y| rock.at(y)), [Slate, Slate, Slate, Granite, Stone].map(Some));
        assert_eq!(Rock::default().at(3), None);

        let mut chunk = Chunk::default();
        all_columns().for_each(|(x, z)| (0..20).for_each(|y| chunk.set(x, y, z, Stone)));
        let survey = |chunk: &Chunk| Survey::new(ChunkPos::new(0, 0), chunk, Vec::new());
        assert!(survey(&chunk).rock.is_empty(), "it's flat");
        (20..30).for_each(|y| chunk.set(6, y, 2, Slate));
        let rock = survey(&chunk).rock;
        assert_eq!((rock.len(), rock[4].at(29), rock[4].at(19)), (16, Some(Slate), Some(Stone)));
    }

    #[test]
    fn chunks_are_the_same_after_packing_with_high_water_too() {
        let mut chunk = generated_for_a_test(1, ChunkPos::new(0, 0));
        chunk.set(3, 400, 5, Block::Water);
        let loaded = unpack(&pack(&chunk)).unwrap();
        assert!(loaded.runs() == chunk.runs() && loaded.levels() == chunk.levels());
        assert_eq!(loaded.level(3, 5), 400);
        let packed = pack(&chunk);
        assert!(unpack(&packed[..packed.len() - 1]).is_none());
    }

    #[test]
    fn a_chunk_is_only_whole_with_all_of_its_blocks() {
        let packed = pack(&generated_for_a_test(1, ChunkPos::new(0, 0)));
        assert!(is_whole(&packed) && unpack(&packed).is_some());
        assert!(!is_whole(&packed[..packed.len() - 2]) && !is_whole(&packed[1..]) && !is_whole(&[]));
        assert!(!is_whole(&[&packed[..], &[0, 0]].concat()));
    }

    #[test]
    fn what_a_chunk_looks_like_from_afar_is_read_as_it_was_written() {
        let chunk = generated_for_a_test(1, ChunkPos::new(2, 3));
        let trees = trees_of(ChunkPos::new(2, 3), &chunk);
        let mut survey = Survey::new(ChunkPos::new(2, 3), &chunk, trees);
        let mut all: Vec<_> = survey.columns.iter().collect();
        all[5].ground = 7;
        survey.columns = Columns::new(&all);
        assert!(!survey.trees.is_empty());
        let [columns, rest] = survey.to_bytes();
        assert!(Survey::of_bytes(&columns, &rest) == Some(survey));
        assert!(Survey::of_bytes(&columns[1..], &rest).is_none());
    }

    #[test]
    fn columns_are_kept_as_they_are_in_as_few_bits_as_they_need() {
        let columns = |of: &dyn Fn(u16) -> Column| (0..256).map(of).collect::<Vec<_>>();
        let flat = columns(&|_| Column { y: 70, top: Block::Dirt, ground: 70, level: 64 });
        let hill = columns(&|i| Column { y: 70 + i % 9, top: Block::Dirt, ground: 70 + i % 9, level: 64 });
        // Something high is built, and the ground isn't always the lower of the two.
        let odd = columns(&|i| Column { y: i * 2, top: Block::ALL[usize::from(i) % 5], ground: 200, level: 511 - i });
        for (all, words) in [(flat, 0), (hill, 256 * 4 / 64), (odd, 256 * (16 + 16 + 8 + 4) / 64)] {
            let kept = Columns::new(&all);
            assert_eq!((kept.iter().collect::<Vec<_>>(), kept.bits.len()), (all, words));
        }
    }

    #[test]
    fn what_a_chunk_looks_like_from_afar_is_saved_as_it_is() {
        let pos = ChunkPos::new(-2, 3);
        let mut chunk = generated_for_a_test(1, pos);
        chunk.set(4, 9, 5, *Block::ALL.iter().find(|b| b.is_spring()).unwrap());
        // Cliffs, so that rock shows.
        (0..HEIGHT / 2).for_each(|y| chunk.set(1, y, 1, Block::Granite));
        let mut survey = Survey::new(pos, &chunk, trees_of(pos, &chunk));
        let tree = survey.trees[0];
        let all = [Species::YoungSpruce, Species::YoungBirch, Species::YoungPine, Species::YoungLarch, Species::Dead];
        survey.trees.extend(all.map(|species| Tree { species, ..tree }));
        assert!(!survey.springs.is_empty() && !survey.rock.is_empty());
        let dens = vec![vec![IVec3::new(-30, 40, 50)]];
        let surveyed = Surveyed { survey: Arc::new(survey), dens };
        let saved: save::Far = save::from_bytes(&save::to_bytes(&surveyed.saved()).unwrap()).unwrap();
        let back = Surveyed::of_saved(pos, saved.clone()).unwrap();
        assert!(back.survey == surveyed.survey && back.dens == surveyed.dens);

        // It has to be made again if there's something in it that nobody knows.
        let of_saved = |change: &dyn Fn(&mut save::Far)| {
            let mut far = saved.clone();
            change(&mut far);
            Surveyed::of_saved(pos, far).is_some()
        };
        assert!(!of_saved(&|far| far.names[0] = "cheese".into()));
        assert!(!of_saved(&|far| _ = far.levels.pop()));
    }

    #[test]
    fn the_ground_is_what_is_under_buildings() {
        use Block::{Air, Dirt, LooseDirt, Planks, Stone};
        let ground = |on_it: &[Block]| ground_of(&[&[Stone, Stone, Dirt], on_it].concat());
        assert_eq!(ground(&[]), 2);
        assert_eq!(ground(&[Planks, Air, Planks]), 2);
        assert_eq!(ground(&[Planks, Planks, Dirt]), 2, "a roof of earth on a wall");
        assert_eq!(ground(&[Air, Air, Dirt]), 5, "a ledge, or a cave under it");
        assert_eq!(ground(&[LooseDirt, Dirt]), 4, "over a burrow");
        assert_eq!(ground(&[Dirt]), 3, "it's been raised");
        assert_eq!((ground_of(&[Stone]), ground_of(&[Air])), (0, 0));
    }

    #[test]
    fn nothing_seems_built_on_generated_land() {
        // The first has a thin ledge.
        let surveys = [(39, 0), (0, 0), (51, 93)].map(|(x, z)| {
            let pos = ChunkPos::new(x, z);
            let chunk = generated_for_a_test(1, pos);
            Survey::new(pos, &chunk, trees_of(pos, &chunk))
        });
        let built =
            surveys.into_iter().flat_map(|s| s.columns.iter().collect::<Vec<_>>()).filter(|c| c.ground != c.y).count();
        assert_eq!(built, 0);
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
        sim.world.take_away(&tree);
        sim.world.survey(usize::MAX);
        assert_eq!(land.tree(cell.0, cell.1), None);
        assert!(land.edits(&mut 0).contains(&ChunkPos::of_block(tree.x, tree.z)));

        // Also once it's been loaded.
        let loaded = made::load(&sim.save(), 2);
        assert_eq!(loaded.unwrap().world.land.tree(cell.0, cell.1), None);
    }

    #[test]
    fn trees_that_grew_are_seen_from_afar_whichever_way_around_they_are_said_to_be() {
        let (sim, ground) = start();
        let (land, pos) = (&sim.world.land, ChunkPos::of_block(ground.x, ground.z));
        let cell = IVec2::new(ground.x, ground.z).div_euclid(IVec2::splat(TREE_CELL));
        let tree = Tree { species: Species::Birch, height: 5, x: ground.x, y: ground.y, z: ground.z };
        let around = ChunkPos::new(pos.x + AROUND / SIZE, pos.z - AROUND / SIZE);
        let mut chunk = sim.world.known_chunk(pos).unwrap().copy();
        tree.trunk().for_each(|p| chunk.set(p.x & 15, p.y, p.z & 15, Block::ThinBirchLog));
        // So that it has changed each time.
        for (y, said) in [(200, pos), (210, around)] {
            chunk.set(3, y, 5, Block::Stone);
            land.resurvey(said, &chunk, vec![tree]);
            assert!(land.tree(cell.x, cell.y).is_some_and(|t| t.is_at(tree.x, tree.z)), "{said:?}");
        }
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
        assert!(sim.world.place_to_swim(at.into(), &mut Random(1)).is_some());
        for p in square(ground, 3) {
            (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Dirt));
        }
        sim.world.survey(usize::MAX);
        assert!(!sim.world.land.is_wet(ground.x, ground.z));
        assert!(sim.world.place_to_swim(at.into(), &mut Random(1)).is_none());
    }

    #[test]
    fn animals_go_by_the_ground_there_is_now() {
        let (mut sim, ground) = start();
        // A pit.
        for p in square(ground, 4) {
            (-12..=8).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        }
        let y = |sim: &Sim| sim.world.place_to_stand(Point::from(ground.as_vec3() + 0.5)).map(|p| p.y as i32);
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
    fn a_giant_without_part_of_its_trunk_is_not_seen_from_afar() {
        let mut chunk = Chunk::default();
        let tree = Tree { x: 4, y: 60, z: 4, height: 24, species: Species::GiantPine };
        tree.put(1, &mut |x, y, z, block| {
            if (0..SIZE).contains(&x) && (0..SIZE).contains(&z) {
                chunk.set(x, y, z, block);
            }
        });
        let pos = ChunkPos::new(0, 0);
        let seen = |chunk: &Chunk| Surveyed::new(pos, chunk, vec![tree], Vec::new()).survey.trees.len();
        assert_eq!(seen(&chunk), 1);
        let (x, z, _) = tree.stems().last().unwrap();
        chunk.set(x, 62, z, Block::Air);
        assert_eq!(seen(&chunk), 0);
    }
}
