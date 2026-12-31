//! Where in the whole world animals can go: what's land to those that walk, and water to those that swim.
//!
//! It's known by chunk. At first that's a guess from the seed: big lakes and the ocean for each square of 4 by 4 chunks, and
//! then rivers and the lakes and ponds that they go through. Only the widest rivers stop those who walk. Chunks that
//! were generated are looked at instead, and again whenever something in them changed that matters for this, so what players
//! build and dig counts: see `regions::changes`.
//!
//! What's thinner than a chunk still keeps waters apart, like a dam. So a chunk that was looked at can have several waters,
//! and it's known where each gets to its edges: only where two meet there can fish go from one to the other. They get
//! through shallow water, and up and down low falls, or rivers would be cut at each step down.
//!
//! It's saved along with the regions: see `regions::squares`.

use crate::block::Table;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, all_columns};
use crate::chunk_manager::{AllChunks, ChunkManager, Packed, Stored};
use crate::dark;
use crate::fish::DEPTH;
use crate::hash::HashMap;
use crate::overview::{Progress, share};
use crate::ranks::Sorts;
use crate::regions::caves::Holes;
use crate::rivers::Deep;
pub(crate) use crate::rivers::SIDES;
use crate::save::{SavedEdge, SavedWaters};
use crate::torus::AROUND;
use crate::{Block, Land, torus};
use glam::IVec2;
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock};
use taiga_matter::swimming::{holds, is_wet};

/// How many chunks there are around the world.
pub const CHUNKS: i32 = AROUND / SIZE;
/// How wide the squares are that it's guessed for, in chunks.
const SQUARE: i32 = 4;
/// How much of that is done once big lakes and the ocean are known, and once their shores are, about.
const DEEP: f32 = 0.5;
const SHORES: f32 = 0.8;
const _: () = assert!(CHUNKS / 2 % SQUARE == 0);

/// How many blocks high a fall is at most that fish get over. Nearly all of those that rivers are generated with are lower.
const FALL: i32 = 4;

/// Something that's so or not for each chunk of the world.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Bits(Vec<u64>);

impl Bits {
    pub fn all(is: bool) -> Self {
        Self(vec![if is { u64::MAX } else { 0 }; ((CHUNKS * CHUNKS) as usize).div_ceil(64)])
    }

    pub fn get(&self, i: usize) -> bool {
        self.0[i / 64] >> (i % 64) & 1 == 1
    }

    pub fn set(&mut self, i: usize, is: bool) {
        self.0[i / 64] = self.0[i / 64] & !(1 << (i % 64)) | u64::from(is) << (i % 64);
    }
}

fn index(pos: ChunkPos) -> usize {
    (pos.z.rem_euclid(CHUNKS) * CHUNKS + pos.x.rem_euclid(CHUNKS)) as usize
}

/// The chunk on one of `SIDES`.
fn next(pos: ChunkPos, side: usize) -> ChunkPos {
    let (dx, dz) = SIDES[side];
    ChunkPos { x: pos.x + dx, z: pos.z + dz }
}

/// The water in a column: the y of its lowest and highest blocks, and whether nothing's over it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Wet {
    bottom: u16,
    top: u16,
    open: bool,
}

impl Wet {
    fn is_deep(self) -> bool {
        i32::from(self.top - self.bottom) + 1 >= DEPTH
    }

    /// Whether fish get from here to the water in the next column. Where there's room over both, that can be a fall.
    fn meets(self, other: Self) -> bool {
        let falls = self.open && other.open && i32::from(self.top.abs_diff(other.top)) <= FALL;
        falls || self.bottom <= other.top && other.bottom <= self.top
    }
}

/// What a column is like to those that swim, or walk around water.
#[derive(Clone, Copy, Default)]
struct Column {
    /// How many blocks of water there are over all that something can stand on, like the ground or a bridge.
    over_ground: usize,
    /// The highest water. Ice and snow on it don't cover it, nor do leaves.
    wet: Option<Wet>,
}

impl Column {
    /// There are so many of a block from this y on, over all that's in it so far.
    fn add(&mut self, block: Block, y: usize, count: usize) {
        static MATTERS: LazyLock<Table<(bool, bool)>> = LazyLock::new(|| Block::table(|b| (is_wet(b), holds(b))));
        let (is_wet, holds) = MATTERS[block as usize];
        if is_wet {
            let goes_on = self.wet.filter(|wet| usize::from(wet.top) + 1 == y);
            let bottom = goes_on.map_or(y as u16, |wet| wet.bottom);
            self.wet = Some(Wet { bottom, top: (y + count - 1) as u16, open: true });
            self.over_ground += count;
        } else if holds {
            self.over_ground = 0;
            self.wet.iter_mut().for_each(|wet| wet.open = false);
        }
    }

    /// Whether the water is too deep to walk through.
    fn is_deep(&self) -> bool {
        self.over_ground >= DEPTH as usize
    }

    /// All of a chunk.
    fn all(chunk: &Chunk) -> Vec<Self> {
        let of = |(x, z)| {
            let (mut column, mut y) = (Self::default(), 0);
            for run in chunk.under_sky(x, z).chunk_by(|a, b| a == b) {
                column.add(run[0], y, run.len());
                y += run.len();
            }
            column
        };
        all_columns().map(of).collect()
    }

    /// The same for one that's packed.
    fn all_packed(chunk: &Packed) -> Vec<Self> {
        let mut all = vec![Self::default(); (SIZE * SIZE) as usize];
        let mut from = 0;
        for (block, count) in chunk.runs() {
            let to = from + count;
            // It may go on in the next columns.
            while from < to {
                let (column, y) = (from / HEIGHT as usize, from % HEIGHT as usize);
                let here = (to - from).min(HEIGHT as usize - y);
                all[column].add(block, y, here);
                from += here;
            }
        }
        all
    }
}

/// How many waters are told apart in a chunk, at most.
pub(crate) const MOST: usize = 8;

/// The waters in a chunk that was looked at, which fish can't get between without leaving it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Waters {
    count: u8,
    /// Which one is in each column at each of `SIDES`, and what it's like there.
    edges: [Vec<Option<(u8, Wet)>>; 4],
    /// Which one is in each column.
    columns: Vec<Option<u8>>,
}

impl Waters {
    /// The largest is first. Those that fish can neither live in nor get through don't count, nor do those in caves.
    fn of(columns: &[Column]) -> Option<Self> {
        let at = |x: i32, z: i32| (x * SIZE + z) as usize;
        let wet: Vec<_> = columns.iter().map(|column| column.wet).collect();
        let mut seen = vec![false; wet.len()];
        let mut found: Vec<Vec<(i32, i32)>> = Vec::new();
        for start in all_columns() {
            if wet[at(start.0, start.1)].is_none() || std::mem::replace(&mut seen[at(start.0, start.1)], true) {
                continue;
            }
            let (mut water, mut next) = (vec![start], 0);
            while let Some(&(x, z)) = water.get(next) {
                next += 1;
                for (x2, z2) in SIDES.map(|(dx, dz)| (x + dx, z + dz)) {
                    if (0..SIZE).contains(&x2)
                        && (0..SIZE).contains(&z2)
                        && !seen[at(x2, z2)]
                        && wet[at(x, z)].zip(wet[at(x2, z2)]).is_some_and(|(a, b)| a.meets(b))
                    {
                        seen[at(x2, z2)] = true;
                        water.push((x2, z2));
                    }
                }
            }
            let any = |is: fn(Wet) -> bool| water.iter().any(|&(x, z)| wet[at(x, z)].is_some_and(is));
            let gets_to = (0..4).filter(|&side| water.iter().any(|&(x, z)| edge(side, x, z).is_some())).count();
            if any(|w| w.open) && (any(Wet::is_deep) || gets_to > 1) {
                found.push(water);
            }
        }
        found.sort_by_rank(|water| std::cmp::Reverse(water.len()));
        found.truncate(MOST);
        let mut edges = std::array::from_fn(|_| vec![None; SIZE as usize]);
        for (i, water) in found.iter().enumerate() {
            for &(x, z) in water {
                for side in 0..4 {
                    if let Some(along) = edge(side, x, z) {
                        edges[side][along] = wet[at(x, z)].map(|w| (i as u8, w));
                    }
                }
            }
        }
        let mut columns = vec![None; wet.len()];
        for (i, water) in found.iter().enumerate() {
            water.iter().for_each(|&(x, z)| columns[at(x, z)] = Some(i as u8));
        }
        (!found.is_empty()).then_some(Self { count: found.len() as u8, edges, columns })
    }

    /// Whether one of them gets to a side.
    fn gets_to(&self, water: u8, side: usize) -> bool {
        self.edges[side].iter().flatten().any(|e| e.0 == water)
    }

    pub fn saved(&self, place: u16) -> SavedWaters {
        let edges = (0..).zip(&self.edges).flat_map(|(side, edge)| {
            let known = (0..).zip(edge).filter_map(|(along, at)| Some((along, (*at)?)));
            known.map(move |(along, (water, Wet { bottom, top, open }))| SavedEdge {
                side,
                along,
                water,
                bottom,
                top,
                open,
            })
        });
        // No column has as many waters over each other as that.
        let columns = self.columns.iter().map(|water| water.unwrap_or(u8::MAX)).collect();
        SavedWaters { place, count: self.count, edges: edges.collect(), columns }
    }

    /// `None` if that makes no sense.
    pub fn of_saved(saved: &SavedWaters) -> Option<Self> {
        let mut edges = std::array::from_fn(|_| vec![None; SIZE as usize]);
        for &SavedEdge { side, along, water, bottom, top, open } in &saved.edges {
            let edge: &mut Vec<_> = edges.get_mut(usize::from(side))?;
            *edge.get_mut(usize::from(along))? = (water < saved.count).then_some((water, Wet { bottom, top, open }));
        }
        let columns: Vec<_> = saved.columns.iter().map(|&water| (water < saved.count).then_some(water)).collect();
        let is_right = (1..=MOST).contains(&saved.count.into()) && columns.len() == (SIZE * SIZE) as usize;
        is_right.then_some(Self { count: saved.count, edges, columns })
    }

    /// Which water was in some of the same columns as one is now, as bits.
    fn were(&self, before: &Self, water: u8) -> u8 {
        let both = self.columns.iter().zip(&before.columns);
        both.filter(|(now, _)| **now == Some(water)).fold(0, |all, (_, was)| all | was.map_or(0, |was| 1 << was))
    }

    /// All that get to a side, as bits.
    fn all_at(&self, side: usize) -> u8 {
        (0..self.count).filter(|&w| self.gets_to(w, side)).fold(0, |all, w| all | 1 << w)
    }
}

/// How far along one of `SIDES` a column of a chunk is, if it's at it.
fn edge(side: usize, x: i32, z: i32) -> Option<usize> {
    let (is_at, along) = [(x == SIZE - 1, z), (z == SIZE - 1, x), (x == 0, z), (z == 0, x)][side];
    is_at.then_some(along as usize)
}

/// What a chunk is like that was looked at.
pub(crate) struct Look {
    walk: bool,
    waters: Option<Waters>,
}

impl Look {
    pub fn at(chunk: &Chunk) -> Self {
        Self::of(&Column::all(chunk))
    }

    /// The same without unpacking it, which would take longer than all the rest.
    pub fn at_stored(chunk: &Stored) -> Self {
        match chunk {
            Stored::Whole(chunk) => Self::at(chunk),
            Stored::Packed(chunk) => Self::of(&Column::all_packed(chunk)),
        }
    }

    fn of(columns: &[Column]) -> Self {
        Self { walk: !columns.iter().all(Column::is_deep), waters: Waters::of(columns) }
    }
}

/// Whether animals can walk through each chunk, and swim.
#[derive(Clone, Serialize, Deserialize)]
pub struct Ways {
    walk: Bits,
    swim: Bits,
    /// Where it's only a guess: whether the water goes on into the next chunk along x, and along z.
    goes_on: [Bits; 2],
    /// The waters of chunks that were looked at and have any, by `index`.
    waters: HashMap<u32, Waters>,
    /// To which of `SIDES` the water of chunks that were looked at, but aren't among those, doesn't get. A river that's only
    /// guessed gets anywhere.
    #[serde(skip, default = "nowhere")]
    stops: [Bits; 4],
}

fn nowhere() -> [Bits; 4] {
    std::array::from_fn(|_| Bits::all(false))
}

/// What a chunk was like before it changed.
pub(crate) struct Was {
    pub walk: bool,
    pub waters: u8,
    known: Option<Waters>,
}

/// Where one can go from a chunk: whether it can be walked through, and to which waters each of its own gets on each side.
#[derive(PartialEq)]
pub(crate) struct Links(bool, Vec<[u8; 4]>);

impl Ways {
    pub(crate) fn all_land() -> Self {
        Self {
            walk: Bits::all(true),
            swim: Bits::all(false),
            goes_on: [Bits::all(false), Bits::all(false)],
            waters: HashMap::default(),
            stops: nowhere(),
        }
    }

    /// As far as it can be told without generating anything. `progress` is as for `rivers::all_deep`.
    pub fn guess(land: &Land, (progress, to): (&Progress, f32)) -> Option<Self> {
        let mut ways = Self::all_land();
        let squares = CHUNKS / SQUARE;
        let look = |p: IVec2| land.seems_deep(p.x, p.y);
        let deep = progress.overview(to * DEEP, (squares as usize, squares as usize), look)?;
        let is_deep = |x: i32, z: i32| deep[(z.rem_euclid(squares) * squares + x.rem_euclid(squares)) as usize];
        let corner = |i: i32| i * SQUARE - CHUNKS / 2;
        let chunks = |x: i32, z: i32| {
            (0..SQUARE).flat_map(move |dx| (0..SQUARE).map(move |dz| ChunkPos::new(corner(x) + dx, corner(z) + dz)))
        };
        let is_shore = |x: i32, z: i32| (-1..=1).any(|dx| (-1..=1).any(|dz| is_deep(x + dx, z + dz) != is_deep(x, z)));
        let all = || (0..squares).flat_map(|z| (0..squares).map(move |x| (x, z)));
        all()
            .filter(|&(x, z)| is_deep(x, z))
            .for_each(|(x, z)| chunks(x, z).for_each(|pos| ways.set(pos, false, true)));
        // Along shores, each chunk is looked at.
        let shores: Vec<_> = all().filter(|&(x, z)| is_shore(x, z)).flat_map(|(x, z)| chunks(x, z)).collect();
        let wet = progress.share(to * SHORES, shores.len(), |i| {
            // The middles of its quarters.
            let [near, far] = [SIZE / 4, SIZE * 3 / 4];
            let spots = [(near, near), (near, far), (far, near), (far, far)];
            spots.iter().filter(|(x, z)| look(IVec2::new(shores[i].x * SIZE + x, shores[i].z * SIZE + z))).count()
        });
        for (pos, wet) in shores.iter().zip(wet?) {
            ways.set(*pos, wet < 4, wet > 0);
        }
        land.also_deep((progress, to))?.iter().for_each(|deep| ways.add(deep));
        Some(ways)
    }

    /// Rivers and ponds.
    pub(crate) fn add(&mut self, deep: &Deep) {
        deep.some.iter().for_each(|pos| self.swim.set(index(*pos), true));
        deep.all.iter().for_each(|pos| self.walk.set(index(*pos), false));
        deep.goes_on.iter().for_each(|&(pos, side)| self.join(pos, side));
    }

    /// A chunk is like this, and its water gets to all of that beside it.
    pub(crate) fn set(&mut self, pos: ChunkPos, walk: bool, swim: bool) {
        self.walk.set(index(pos), walk);
        self.swim.set(index(pos), swim);
        self.waters.remove(&(index(pos) as u32));
        if swim {
            (0..4).for_each(|side| self.join(pos, side));
        }
    }

    /// The water in a chunk goes on to one of `SIDES`, if there's any there.
    fn join(&mut self, pos: ChunkPos, side: usize) {
        let from = if side < 2 { pos } else { next(pos, side) };
        self.goes_on[side % 2].set(index(from), true);
    }

    /// A chunk that was looked at is like this. One column to stand on is enough to walk through it, so water stops nobody unless it's wider
    /// than a chunk.
    pub fn see(&mut self, pos: ChunkPos, chunk: &Chunk) {
        self.put(pos, Look::at(chunk));
    }

    /// What a chunk is like now, for when it changes.
    pub(crate) fn as_it_is(&self, pos: ChunkPos) -> Was {
        let known = self.waters.get(&(index(pos) as u32)).cloned();
        Was { walk: self.can_walk(pos), waters: self.waters(pos), known }
    }

    pub(crate) fn links(&self, pos: ChunkPos) -> Links {
        let water = |water| [0, 1, 2, 3].map(|side| self.swims_to(pos, water, side));
        Links(self.can_walk(pos), (0..self.waters(pos)).map(water).collect())
    }

    /// Which waters a chunk had where one of those is that it has now, as bits.
    pub(crate) fn were(&self, pos: ChunkPos, was: &Was, water: u8) -> u8 {
        let now = self.waters.get(&(index(pos) as u32));
        match now.zip(was.known.as_ref()) {
            Some((now, was)) => now.were(was, water),
            // It's only known that there was some, but not where.
            None => ((1u16 << was.waters) - 1) as u8,
        }
    }

    /// Whether what's known of the waters in a chunk isn't what it was, but for what was forgotten as it made no difference.
    pub(crate) fn knows_better(&self, pos: ChunkPos, was: &Was) -> bool {
        let now = self.waters.get(&(index(pos) as u32));
        now.zip(was.known.as_ref()).is_some_and(|(now, was)| now != was)
    }

    /// The chunks where these aren't the same.
    pub(crate) fn differ<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = usize> + 'a {
        let planes = |ways: &'a Self| {
            [&ways.walk, &ways.swim].into_iter().chain(&ways.goes_on).chain(&ways.stops).map(|bits| &bits.0)
        };
        let words = (0..self.walk.0.len()).flat_map(move |word| {
            let bits = planes(self).zip(planes(other)).fold(0, |all, (a, b)| all | (a[word] ^ b[word]));
            (0..64).filter(move |bit| bits >> bit & 1 == 1).map(move |bit| word * 64 + bit)
        });
        let known = self.waters.keys().chain(other.waters.keys());
        words.chain(known.filter(|i| self.waters.get(*i) != other.waters.get(*i)).map(|i| *i as usize))
    }

    /// All that's known of a chunk but its waters, as bits, to save it.
    pub(crate) fn bits(&self, i: usize) -> u8 {
        let all = [&self.walk, &self.swim].into_iter().chain(&self.goes_on).chain(&self.stops);
        (0..).zip(all).fold(0, |bits, (n, plane)| bits | u8::from(plane.get(i)) << n)
    }

    pub(crate) fn set_bits(&mut self, i: usize, bits: u8) {
        let all = [&mut self.walk, &mut self.swim].into_iter().chain(&mut self.goes_on).chain(&mut self.stops);
        (0..).zip(all).for_each(|(n, plane)| plane.set(i, bits >> n & 1 == 1));
    }

    /// The waters of a chunk, if they're known.
    pub(crate) fn known_waters(&self, i: usize) -> Option<&Waters> {
        self.waters.get(&(i as u32))
    }

    pub(crate) fn set_waters(&mut self, i: usize, waters: Waters) {
        self.waters.insert(i as u32, waters);
    }

    pub(crate) fn put(&mut self, pos: ChunkPos, Look { walk, waters }: Look) {
        let i = index(pos);
        self.walk.set(i, walk);
        self.swim.set(i, waters.is_some());
        self.stops.iter_mut().for_each(|stops| stops.set(i, false));
        match waters {
            Some(waters) => self.waters.insert(i as u32, waters),
            None => self.waters.remove(&(i as u32)),
        };
    }

    /// Forget what the edges of chunks are like where that makes no difference to where fish get: nearly everywhere. There
    /// can be a lot of chunks, and what's left of each is a few bits. Only those that are `done`, as what's beside them won't
    /// change any more.
    pub(crate) fn thin(&mut self, done: impl Fn(ChunkPos) -> bool) {
        let all: Vec<_> = self.waters.keys().map(|&i| ChunkPos::new(i as i32 % CHUNKS, i as i32 / CHUNKS)).collect();
        all.into_iter().filter(|pos| done(*pos)).for_each(|pos| _ = self.forget_edges(pos));
    }

    /// The same for one chunk. If what's beside it changes later, its water is taken to meet all that gets to its sides,
    /// where its own does. Returns the chunks of which something else is known now, as that's in part kept with those beside it.
    pub(crate) fn forget_edges(&mut self, pos: ChunkPos) -> Vec<usize> {
        let i = index(pos);
        let Some(waters) = self.waters.get(&(i as u32)).filter(|waters| waters.count == 1) else { return Vec::new() };
        let gets_to = [0, 1, 2, 3].map(|side| waters.gets_to(0, side));
        let to = [0, 1, 2, 3].map(|side| self.swims_to(pos, 0, side));
        // If the one beside it is still known, the water there goes by that alone.
        let is_same = |side: usize| {
            let there = self.waters.get(&(index(next(pos, side)) as u32));
            there.is_none_or(|there| to[side] == if gets_to[side] { there.all_at((side + 2) % 4) } else { 0 })
        };
        if !(0..4).all(is_same) {
            return Vec::new();
        }
        let from = [0, 1, 2, 3].map(|side| index(if side < 2 { pos } else { next(pos, side) }));
        let before = from.map(|from| self.bits(from));
        self.waters.remove(&(i as u32));
        for side in 0..4 {
            self.goes_on[side % 2].set(from[side], to[side] > 0);
            self.stops[side].set(i, !gets_to[side]);
        }
        let changed = from.into_iter().zip(before).filter(|(from, before)| self.bits(*from) != *before);
        changed.map(|(from, _)| from).collect()
    }

    /// How many waters there are in a chunk that fish can't get between without leaving it.
    pub(crate) fn waters(&self, pos: ChunkPos) -> u8 {
        self.waters.get(&(index(pos) as u32)).map_or(u8::from(self.can_swim(pos)), |w| w.count)
    }

    /// Which of them is in a column of the chunk. If there's only one, it's that anywhere.
    pub(crate) fn water_at(&self, pos: ChunkPos, (x, z): (i32, i32)) -> Option<u8> {
        match self.waters.get(&(index(pos) as u32)) {
            Some(waters) if waters.count > 1 => waters.columns[(x * SIZE + z) as usize],
            _ => self.can_swim(pos).then_some(0),
        }
    }

    /// Which waters of the chunk on one of `SIDES` fish get to from one of a chunk's, as bits.
    pub(crate) fn swims_to(&self, pos: ChunkPos, water: u8, side: usize) -> u8 {
        let (there, across) = (next(pos, side), (side + 2) % 4);
        if !self.can_swim(there) {
            return 0;
        }
        let known = |pos: ChunkPos| self.waters.get(&(index(pos) as u32));
        match (known(pos), known(there)) {
            (Some(a), Some(b)) => {
                let meet = a.edges[side].iter().zip(&b.edges[across]).filter_map(|(a, b)| a.zip(b.as_ref().copied()));
                meet.filter(|(a, b)| a.0 == water && a.1.meets(b.1)).fold(0, |all, (_, b)| all | 1 << b.0)
            }
            // What gets to the edge of one goes on in the other.
            (Some(a), None) => u8::from(a.gets_to(water, side) && !self.stops[across].get(index(there))),
            (None, Some(_)) if self.stops[side].get(index(pos)) => 0,
            (None, Some(b)) => b.all_at(across),
            (None, None) => {
                let from = if side < 2 { pos } else { there };
                u8::from(self.goes_on[side % 2].get(index(from)))
            }
        }
    }

    pub fn can_walk(&self, pos: ChunkPos) -> bool {
        self.walk.get(index(pos))
    }

    pub fn can_swim(&self, pos: ChunkPos) -> bool {
        self.swim.get(index(pos))
    }

    /// Which land each chunk is part of, in rows from the north, starting at the origin: nobody can walk from one to another.
    /// 0 is water, and 1 the largest.
    pub fn lands(&self) -> Vec<u32> {
        let mut lands = vec![0; (CHUNKS * CHUNKS) as usize];
        let mut sizes = Vec::new();
        for start in 0..lands.len() {
            if lands[start] != 0 || !self.walk.get(start) {
                continue;
            }
            let id = sizes.len() as u32 + 1;
            lands[start] = id;
            let (mut found, mut size) = (vec![start], 0);
            while let Some(i) = found.pop() {
                size += 1;
                let (x, z) = (i as i32 % CHUNKS, i as i32 / CHUNKS);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let next = index(ChunkPos { x: x + dx, z: z + dz });
                    if lands[next] == 0 && self.walk.get(next) {
                        lands[next] = id;
                        found.push(next);
                    }
                }
            }
            sizes.push(size);
        }
        let mut order: Vec<_> = (0..sizes.len()).collect();
        order.sort_by_rank(|&i| std::cmp::Reverse(sizes[i]));
        let mut rank = vec![0; sizes.len() + 1];
        order.iter().enumerate().for_each(|(rank_of, &i)| rank[i + 1] = rank_of as u32 + 1);
        lands.iter_mut().for_each(|id| *id = rank[*id as usize]);
        lands
    }
}

fn next_to(pos: ChunkPos, x: i32, z: i32) -> ChunkPos {
    torus::wrap_chunk(ChunkPos::new(pos.x + x, pos.z + z))
}

/// All chunks there are in a world.
pub(crate) struct Seen(AllChunks);

impl Seen {
    pub fn of(chunks: &ChunkManager) -> Self {
        Self(chunks.all())
    }

    /// The same for what's dark in them. Only for those that are all around known, as light comes in from beside.
    pub fn change_holes(&self, seed: u32, holes: &mut Holes) {
        let known = self.0.places();
        let around = |pos: ChunkPos| (-1..=1).flat_map(move |x| (-1..=1).map(move |z| next_to(pos, x, z)));
        // Those near each other go together, as each needs those beside it. Only a few are ever in memory.
        let mut squares: HashMap<(i32, i32), Vec<ChunkPos>> = HashMap::default();
        for pos in known.iter().filter(|pos| around(**pos).all(|pos| known.contains(&pos))) {
            squares.entry((pos.x.div_euclid(SQUARE), pos.z.div_euclid(SQUARE))).or_default().push(*pos);
        }
        let squares: Vec<_> = squares.into_values().collect();
        let look = |i: usize| {
            let mut chunks: HashMap<ChunkPos, Option<Arc<Chunk>>> = HashMap::default();
            let mut found = Vec::new();
            for &pos in &squares[i] {
                // Most have nothing under a roof, so what's around them isn't needed.
                let here = chunks.entry(pos).or_insert_with(|| self.0.blocks(pos));
                if here.as_ref().is_some_and(|chunk| dark::has_roofed(chunk)) {
                    around(pos).for_each(|pos| _ = chunks.entry(pos).or_insert_with(|| self.0.blocks(pos)));
                }
                let get = |x: i32, z: i32| chunks.get(&next_to(pos, x, z))?.as_deref();
                found.push((pos, dark::holes_in(seed, pos, get)));
            }
            found
        };
        let found = share(squares.len(), &AtomicBool::new(false), look).expect("nobody cancels it");
        found.into_iter().flatten().for_each(|(pos, found)| holes.set(pos, &found));
    }

    /// Have the ways be as they are with those. Between them and others, it's still a guess. It starts threads of its own.
    pub fn change(&self, ways: &mut Ways) {
        self.0.in_memory().for_each(|(pos, chunk)| ways.see(pos, &chunk));
        // They come in order by x, so only the last few aren't done yet, and those that are beside the first.
        let mut first = None;
        self.0.look_at_rest(
            |pos, chunk| (pos, Look::at(&chunk)),
            |some| {
                let Some(&(last, _)) = some.last() else { return };
                let first = *first.get_or_insert(some[0].0.x);
                some.into_iter().for_each(|(pos, look)| ways.put(pos, look));
                // How far they've got since the first, around the world.
                let far = |x: i32| (x - first).rem_euclid(CHUNKS);
                ways.thin(|pos| (1..far(last.x) - 1).contains(&far(pos.x)));
            },
        );
        ways.thin(|_| true);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::hash::HashSet;
    use crate::{fish, rivers};
    use Block::{Air, Ice, Mud, Planks, Snow, SpruceLeaves, Stone, Water};
    use taiga_matter::swimming::matters;

    /// One with these blocks at its bottom.
    fn column(blocks: &[Block]) -> Column {
        let mut column = Column::default();
        blocks.iter().enumerate().for_each(|(y, &block)| column.add(block, y, 1));
        column
    }

    fn waters_of(chunk: &Chunk) -> Option<Waters> {
        Look::at(chunk).waters
    }

    #[test]
    fn a_packed_chunk_looks_the_same() {
        for (chunk, walk, count) in [(lake(0), false, 1), (river(Some(7)), true, 2), (Chunk::default(), true, 0)] {
            let look = Look::at_stored(&Stored::packed(&chunk));
            assert_eq!((look.walk, look.waters.as_ref().map_or(0, |w| w.count)), (walk, count));
            assert!(look.waters == waters_of(&chunk));
        }
    }

    #[test]
    fn deep_water_is_what_nobody_can_stand_in() {
        let is_deep = |blocks: &[Block]| column(blocks).is_deep();
        assert!(is_deep(&[Stone, Mud, Water, Water]));
        assert!(is_deep(&[Mud, Water, Water, Ice, Snow]), "lakes that froze over aren't land");
        assert!(is_deep(&[Mud, Water, Water, Air, Air, SpruceLeaves]));
        assert!(!is_deep(&[Stone, Mud, Water]));
        assert!(!is_deep(&[Stone, Mud]));
        assert!(!is_deep(&[Mud, Water, Water, Air, Planks]), "it's a bridge");
        assert!(!is_deep(&[Mud, Water, Water, Water, Stone, Mud]), "the water is in a cave");
    }

    /// Only water this deep, but for a row of planks over it along x, this many blocks long.
    pub(crate) fn lake(bridge: i32) -> Chunk {
        let mut chunk = Chunk::default();
        for (x, z) in all_columns() {
            chunk.set(x, 0, z, Mud);
            (1..5).for_each(|y| chunk.set(x, y, z, Water));
        }
        (0..bridge).for_each(|x| chunk.set(x, 6, 3, Planks));
        chunk
    }

    #[test]
    fn water_splits_land_until_there_is_a_bridge() {
        let mut ways = Ways::all_land();
        let count = |ways: &Ways| ways.lands().into_iter().max().unwrap();
        // All the way around the world.
        (0..CHUNKS).for_each(|z| ways.see(ChunkPos::new(10, z), &lake(0)));
        assert_eq!(count(&ways), 1, "there's still the other way around");
        (0..CHUNKS).for_each(|z| ways.see(ChunkPos::new(-10, z), &lake(0)));
        let lands = ways.lands();
        let land = |x: i32| lands[index(ChunkPos::new(x, 5))];
        assert_eq!((land(0), land(500), land(-500), land(10)), (2, 1, 1, 0));
        assert!(ways.can_swim(ChunkPos::new(10, 5)) && !ways.can_walk(ChunkPos::new(10, 5)));
        ways.see(ChunkPos::new(10, 5), &lake(SIZE));
        assert_eq!(count(&ways), 1);
        assert!(ways.can_swim(ChunkPos::new(10, 5)), "fish go under it");
    }

    /// The rivers and ponds of world 1.
    fn planned() -> Vec<Deep> {
        rivers::all_deep(1, (&Progress::default(), 1.0)).expect("nobody cancels it")
    }

    #[test]
    fn rivers_and_ponds_are_deep_where_they_are_said_to_be() {
        let near = |pos: &ChunkPos| pos.is_within(ChunkPos::new(0, 0), 20);
        let mut some: Vec<_> = planned().into_iter().flat_map(|deep| deep.some).filter(near).collect();
        some.sort_by_rank(|pos| (pos.x, pos.z));
        some.dedup();
        assert!(some.len() > 20);
        let land = Land::new(1);
        let has_deep = |pos: &&ChunkPos| pos.columns().any(|(x, z)| fish::is_deep(&land, x, z));
        let some: Vec<_> = some.iter().step_by(some.len() / 10).collect();
        let right = some.iter().copied().filter(has_deep).count();
        assert!(right * 10 >= some.len() * 8, "{right} of {}", some.len());
    }

    #[test]
    fn fish_get_from_big_lakes_to_the_upper_ends_of_rivers() {
        let mut ways = Ways::all_land();
        planned().iter().for_each(|deep| ways.add(deep));
        let places = rivers::all_places(1, 0, 0);
        let mouths: Vec<_> = places.mouths.iter().map(|&((x, z), _)| ChunkPos::of_block(x, z)).collect();
        let near = |s: &&rivers::Spring| s.x.abs().max(s.z.abs()) < 500;
        let springs: Vec<_> = places.springs.iter().filter(near).collect();
        assert!(springs.len() > 2, "{}", springs.len());
        for spring in springs {
            let seen = reached(&ways, ChunkPos::of_block(spring.x, spring.z));
            let is_there = |mouth: &ChunkPos| mouth.around(1).any(|pos| seen.contains(&pos));
            assert!(mouths.iter().any(is_there), "{} {}, in {} chunks", spring.x, spring.z, seen.len());
        }
    }

    /// The chunks that fish get to from the largest water in one.
    fn reached(ways: &Ways, from: ChunkPos) -> HashSet<ChunkPos> {
        let (mut seen, mut next) = (HashSet::from_iter([(from, 0)]), vec![(from, 0)]);
        while let Some((pos, water)) = next.pop() {
            for (side, (dx, dz)) in SIDES.into_iter().enumerate() {
                let there = ways.swims_to(pos, water, side);
                let to = (0..8).filter(|w| there >> w & 1 == 1).map(|w| (ChunkPos { x: pos.x + dx, z: pos.z + dz }, w));
                next.extend(to.filter(|to| seen.insert(*to)));
            }
        }
        seen.into_iter().map(|s| s.0).collect()
    }

    /// A river along x that's two blocks wide and shallow in places, with a dam of one row of planks across it at an x, if any.
    pub(crate) fn river(dam: Option<i32>) -> Chunk {
        let mut chunk = Chunk::default();
        for (x, z) in all_columns() {
            (0..5).for_each(|y| chunk.set(x, y, z, Mud));
            if (7..9).contains(&z) {
                let block = if dam == Some(x) { Planks } else { Water };
                (if x == 3 { 4 } else { 3 }..5).for_each(|y| chunk.set(x, y, z, block));
            }
        }
        chunk
    }

    /// How many chunks fish get to along x from the one at 0, along such a row of them.
    fn gets_far(ways: &Ways) -> i32 {
        let (mut water, mut far) = (1u8, 0);
        while water != 0 && far < 100 {
            let pos = ChunkPos::new(far, 0);
            water =
                (0..ways.waters(pos)).filter(|w| water >> w & 1 == 1).fold(0, |all, w| all | ways.swims_to(pos, w, 0));
            far += i32::from(water != 0);
        }
        far
    }

    #[test]
    fn fish_get_as_far_once_the_edges_are_forgotten() {
        let mut ways = Ways::all_land();
        let all: Vec<_> = (-1..9).flat_map(|x| (-1..4).map(move |z| ChunkPos::new(x, z))).collect();
        // Lakes, rivers that end at them or not, and dams, some at the edges.
        for pos in all.iter().filter(|pos| (0..8).contains(&pos.x) && (0..3).contains(&pos.z)) {
            match (pos.x * 5 + pos.z * 3).rem_euclid(7) {
                0 | 1 => ways.see(*pos, &lake(0)),
                2 => ways.see(*pos, &river(Some(7))),
                3 => ways.see(*pos, &river(Some(0))),
                4 => ways.see(*pos, &Chunk::default()),
                _ => ways.see(*pos, &river(None)),
            }
        }
        let gets = |ways: &Ways| -> Vec<_> {
            let of = |&pos: &ChunkPos| (0..ways.waters(pos)).flat_map(move |w| (0..4).map(move |side| (pos, w, side)));
            all.iter().flat_map(of).map(|(pos, w, side)| ways.swims_to(pos, w, side)).collect()
        };
        let (before, known) = (gets(&ways), ways.waters.len());
        ways.thin(|pos| pos.x < 4);
        assert_eq!(gets(&ways), before);
        ways.thin(|_| true);
        assert_eq!(gets(&ways), before);
        assert!(ways.waters.len() < known / 2 && before.iter().any(|to| *to > 0), "{} of {known}", ways.waters.len());
    }

    #[test]
    fn water_that_stops_short_of_an_edge_still_does_once_the_edges_are_forgotten() {
        let mut ways = Ways::all_land();
        // It ends within the first chunk, so it doesn't get to the next.
        let mut ends = river(None);
        (3..5).for_each(|y| (7..9).for_each(|z| (10..SIZE).for_each(|x| ends.set(x, y, z, Mud))));
        (7..9).for_each(|z| ends.set(9, 2, z, Water));
        ways.see(ChunkPos::new(1, 0), &river(None));
        ways.see(ChunkPos::new(2, 0), &ends);
        ways.thin(|_| true);
        assert!(ways.waters.is_empty() && ways.can_swim(ChunkPos::new(2, 0)));
        // Someone floods what's beside it.
        ways.see(ChunkPos::new(3, 0), &lake(0));
        let to = |x: i32, side: usize| ways.swims_to(ChunkPos::new(x, 0), 0, side);
        assert_eq!([to(1, 0), to(2, 2), to(2, 0), to(3, 2)], [1, 1, 0, 0]);
    }

    #[test]
    fn waters_are_the_same_once_saved() {
        for chunk in [lake(0), river(None), river(Some(7))] {
            let waters = waters_of(&chunk).unwrap();
            assert!(Waters::of_saved(&waters.saved(3)).as_ref() == Some(&waters));
        }
        assert!(Waters::of_saved(&SavedWaters::default()).is_none());
    }

    #[test]
    fn only_what_holds_and_what_is_water_matters() {
        assert!(matters(Water, Planks) && matters(Air, Planks) && matters(Mud, Water) && matters(Water, Air));
        assert!(!matters(Water, Ice) && !matters(Air, Snow) && !matters(Mud, Stone) && !matters(SpruceLeaves, Air));
    }

    #[test]
    fn a_thin_river_joins_waters_and_a_dam_cuts_it() {
        let mut ways = Ways::all_land();
        (0..5).for_each(|x| ways.see(ChunkPos::new(x, 0), &river(None)));
        assert_eq!(gets_far(&ways), 4);
        assert!((0..5).all(|x| ways.can_walk(ChunkPos::new(x, 0))), "those on land wade through it");
        // In the middle, and at either edge of the chunk.
        for (dam, far) in [(7, 2), (0, 1), (SIZE - 1, 2)] {
            ways.see(ChunkPos::new(2, 0), &river(Some(dam)));
            assert_eq!(gets_far(&ways), far, "{dam}");
        }
        ways.see(ChunkPos::new(2, 0), &river(None));
        assert_eq!(gets_far(&ways), 4);
    }

    #[test]
    fn a_dam_cuts_a_river_that_was_only_guessed_around_it() {
        let mut ways = Ways::all_land();
        (0..5).for_each(|x| ways.set(ChunkPos::new(x, 0), true, true));
        ways.see(ChunkPos::new(2, 0), &river(None));
        assert_eq!(gets_far(&ways), 4);
        ways.see(ChunkPos::new(2, 0), &river(Some(7)));
        assert_eq!(gets_far(&ways), 2);
    }

    #[test]
    fn waters_meet_where_fish_get_through() {
        let of = |blocks: &[Block]| column(blocks).wet.unwrap();
        let lake = of(&[Mud, Water, Water, Water, Air]);
        assert!(lake.meets(of(&[Mud, Water, Water, Water, Air, Planks])), "under a bridge");
        assert!(lake.meets(of(&[Mud, Mud, Mud, Water, Ice, Snow])));
        assert!(!of(&[Mud, Mud, Mud, Mud, Water]).meets(of(&[Water, Stone, Mud])), "a cave under it");
        let fall = |high: i32| of(&[vec![Mud; high as usize], vec![Water; 4]].concat());
        assert!(lake.meets(fall(FALL)) && fall(FALL).meets(lake));
        assert!(!lake.meets(fall(FALL + 1)));
        assert_eq!(column(&[Stone, Mud]).wet, None);
    }

    #[test]
    fn waters_in_one_chunk_are_told_apart() {
        let count = |chunk: &Chunk| waters_of(chunk).map_or(0, |w| w.count);
        assert_eq!([count(&river(None)), count(&river(Some(7)))], [1, 2]);
        assert_eq!(count(&lake(SIZE)), 1, "fish go under a bridge");
        let mut puddle = river(None);
        for (x, z) in all_columns().filter(|(x, _)| *x != 3) {
            (3..5).for_each(|y| puddle.set(x, y, z, Mud));
        }
        assert_eq!(count(&puddle), 0);
    }
}
