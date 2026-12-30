//! The map: what all land that anyone ever explored looks like, as it was last seen. A server has all of it in memory, much
//! coarser than the land itself, and tells clients of the parts that their players look at: see `Question::Map`.
//!
//! It isn't saved, as it's all in what each chunk looks like from afar, which is. So it's put together again from that when a
//! world is loaded, in the background, a bit in each tick.

use crate::Block;
use crate::background;
use crate::chunk::{ChunkPos, SIZE};
use crate::generate::Species;
use crate::hash::HashMap;
use crate::shelf::Shelf;
use crate::torus::wrap_chunk;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread::JoinHandle;
use taiga_matter::grid::grid;
use taiga_say::say;

/// How many blocks wide the finest cells of the map are.
pub const CELL: i32 = 4;
/// How many times cells can be put together in fours, each time twice as wide. The widest are 64 blocks.
pub const LEVELS: u8 = 5;
/// How many cells wide a sheet is.
pub const SHEET: i32 = 64;
/// The most sheets that a client is told of at once.
pub const MOST_SHEETS: usize = 16;

const _: () = assert!(crate::torus::AROUND % (CELL << (LEVELS - 1)) == 0, "cells go around the world evenly");

/// How many cells wide a chunk is, and how many it has.
const ACROSS: i32 = SIZE / CELL;
pub(crate) const IN_CHUNK: usize = (ACROSS * ACROSS) as usize;
const IN_SHEET: usize = (SHEET * SHEET) as usize;

/// What a square of land looks like from above.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cell {
    /// The y of the ground, or of what's built on it.
    pub y: u16,
    /// The y of the highest block of water, or no more than `y` if it's dry.
    pub level: u16,
    /// The block that's there. It's air where nobody ever was.
    pub top: Block,
    /// The kind of trees, if it's wooded.
    pub tree: Option<Species>,
}

impl Cell {
    pub fn is_known(&self) -> bool {
        self.top != Block::Air
    }

    pub fn is_wet(&self) -> bool {
        self.y < self.level
    }

    /// What some land is like as a whole, by what's in its parts. It's wet if at least so many of those are.
    pub fn of(parts: &[Cell], wet: usize) -> Self {
        let known = || parts.iter().filter(|part| part.is_known());
        let is_wet = known().filter(|part| part.is_wet()).count() >= wet.max(1);
        let like = || known().filter(|part| part.is_wet() == is_wet);
        let count = like().count();
        if count == 0 {
            return Self::default();
        }
        let average = |of: fn(&Cell) -> u16| (like().map(|part| usize::from(of(part))).sum::<usize>() / count) as u16;
        let trees = || like().filter_map(|part| part.tree);
        Self {
            y: average(|part| part.y),
            level: average(|part| part.level),
            top: most_common(like().map(|part| part.top)).unwrap_or_default(),
            tree: most_common(trees()).filter(|_| 2 * trees().count() >= count),
        }
    }
}

/// The first of those that there are the most of.
fn most_common<T: PartialEq + Copy>(all: impl Iterator<Item = T> + Clone) -> Option<T> {
    let mut most = None;
    for one in all.clone() {
        let count = all.clone().filter(|other| *other == one).count();
        if most.is_none_or(|(_, before)| count > before) {
            most = Some((one, count));
        }
    }
    most.map(|(one, _)| one)
}

/// Which sheet it is: how wide its cells are, as `CELL << level`, and where it is, in sheets.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct SheetPlace {
    pub level: u8,
    pub x: i32,
    pub z: i32,
}

impl SheetPlace {
    /// The one with a cell, by where that is in the middle of the world, in cells.
    pub fn of(level: u8, x: i32, z: i32) -> Self {
        Self { level, x: x.div_euclid(SHEET), z: z.div_euclid(SHEET) }
    }
}

/// A square part of the map.
#[derive(Clone, PartialEq, Debug)]
pub struct Sheet(Box<[Cell]>);

impl Default for Sheet {
    fn default() -> Self {
        Self(vec![Cell::default(); IN_SHEET].into())
    }
}

impl Sheet {
    fn index(x: i32, z: i32) -> usize {
        (z.rem_euclid(SHEET) * SHEET + x.rem_euclid(SHEET)) as usize
    }

    /// The cell that's here, counted from anywhere, if it's in this sheet.
    pub fn at(&self, x: i32, z: i32) -> Cell {
        self.0[Self::index(x, z)]
    }

    /// First a byte of each cell and then the next, as those are much alike.
    fn to_bytes(&self) -> Vec<u8> {
        let mut before = Cell::default();
        let mut cells = Vec::with_capacity(IN_SHEET);
        for cell in &self.0 {
            let [[a, b], [c, d], [e, f]] =
                [cell.y.wrapping_sub(before.y), cell.level.wrapping_sub(before.level), cell.top as u16]
                    .map(u16::to_le_bytes);
            cells.push([a, b, c, d, e, f, cell.tree.map_or(0, |tree| tree as u8 + 1)]);
            before = *cell;
        }
        (0..7).flat_map(|byte| cells.iter().map(move |cell| cell[byte])).collect()
    }

    fn of_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 7 * IN_SHEET {
            return None;
        }
        let mut before = Cell::default();
        let cell = |i: usize| {
            let [a, b, c, d, e, f, tree] = std::array::from_fn(|byte| bytes[byte * IN_SHEET + i]);
            let [y, level, top] = [[a, b], [c, d], [e, f]].map(u16::from_le_bytes);
            let tree = tree.checked_sub(1).map(|tree| Species::ALL.get(usize::from(tree)).copied().ok_or(()));
            before = Cell {
                y: before.y.wrapping_add(y),
                level: before.level.wrapping_add(level),
                top: *Block::ALL.get(usize::from(top))?,
                tree: tree.transpose().ok()?,
            };
            Some(before)
        };
        Some(Self((0..IN_SHEET).map(cell).collect::<Option<_>>()?))
    }
}

impl Serialize for Sheet {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        self.to_bytes().serialize(to)
    }
}

impl<'a> Deserialize<'a> for Sheet {
    fn deserialize<D: Deserializer<'a>>(from: D) -> Result<Self, D::Error> {
        Self::of_bytes(&Vec::deserialize(from)?).ok_or_else(|| D::Error::custom("it isn't a sheet"))
    }
}

/// A sheet that a client asked for, as it is now, and the number to ask with the next time.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SheetNews {
    pub place: SheetPlace,
    pub number: u64,
    pub sheet: Arc<Sheet>,
}

/// A chunk's cells, in rows from the north.
type Cells = [Cell; IN_CHUNK];

/// All of the map.
#[derive(Default)]
pub struct Atlas {
    /// Each time that one changes, it gets the next number.
    sheets: HashMap<SheetPlace, (u64, Arc<Sheet>)>,
    last: u64,
    old: Option<Old>,
}

impl Atlas {
    /// A chunk looks like this now.
    pub fn put(&mut self, pos: ChunkPos, cells: &Cells) {
        let pos = wrap_chunk(pos);
        let corner = (pos.x * ACROSS, pos.z * ACROSS);
        let finest = (0..).zip(cells).map(|(i, cell)| (corner.0 + i % ACROSS, corner.1 + i / ACROSS, *cell));
        let mut has_changed = self.set(0, finest);
        for level in 1..LEVELS {
            if !has_changed {
                return;
            }
            let along = |from: i32| from >> level..=(from + ACROSS - 1) >> level;
            let coarser = grid(along(corner.1), along(corner.0)).map(|(z, x)| (x, z));
            // All four are in the same sheet.
            let coarser: Vec<_> = coarser
                .map(|(x, z)| {
                    let finer = &self.sheets[&SheetPlace::of(level - 1, 2 * x, 2 * z)].1;
                    let parts = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| finer.at(2 * x + dx, 2 * z + dz));
                    // So that rivers go on.
                    (x, z, Cell::of(&parts, parts.iter().filter(|part| part.is_known()).count().div_ceil(2)))
                })
                .collect();
            has_changed = self.set(level, coarser.into_iter());
        }
    }

    /// Cells that are all in the same sheet are like this now. Returns whether any weren't.
    fn set(&mut self, level: u8, cells: impl Iterator<Item = (i32, i32, Cell)> + Clone) -> bool {
        let Some((x, z, _)) = cells.clone().next() else { return false };
        let (number, sheet) = self.sheets.entry(SheetPlace::of(level, x, z)).or_default();
        if cells.clone().all(|(x, z, cell)| sheet.at(x, z) == cell) {
            return false;
        }
        self.last += 1;
        *number = self.last;
        // A client may still have it as it was.
        let sheet = Arc::make_mut(sheet);
        cells.for_each(|(x, z, cell)| sheet.0[Sheet::index(x, z)] = cell);
        true
    }

    /// Whether a chunk is on the map.
    pub fn has(&self, pos: ChunkPos) -> bool {
        let pos = wrap_chunk(pos);
        let (x, z) = (pos.x * ACROSS, pos.z * ACROSS);
        self.sheets.get(&SheetPlace::of(0, x, z)).is_some_and(|(_, sheet)| sheet.at(x, z).is_known())
    }

    /// Those of the sheets that are new to who knows them by these numbers.
    pub fn news(&self, known: &[(SheetPlace, u64)]) -> Vec<SheetNews> {
        let news = |(place, known): &(SheetPlace, u64)| {
            let (number, sheet) = self.sheets.get(place).filter(|(number, _)| number != known)?;
            Some(SheetNews { place: *place, number: *number, sheet: sheet.clone() })
        };
        known.iter().take(MOST_SHEETS).filter_map(news).collect()
    }

    /// Add all land that's in a world's file, from now on.
    pub fn read(&mut self, shelf: Arc<Shelf>) {
        self.old = Some(Old::new(shelf));
    }

    /// Add some more of that, if it's there already. Returns whether that's all.
    pub fn go_on(&mut self) -> bool {
        let Some(old) = &self.old else { return true };
        match old.read.as_ref().expect("it's only gone once this is dropped").try_recv() {
            Ok(some) => {
                // It may have changed since it was saved.
                let new = some.into_iter().filter(|(pos, _)| !self.has(*pos)).collect::<Vec<_>>();
                new.iter().for_each(|(pos, cells)| self.put(*pos, cells));
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.old = None,
        }
        self.old.is_none()
    }
}

/// How many chunks are added in a tick, and for how many ticks they're read ahead.
const READS: usize = 128;
const AHEAD: usize = 4;

/// The land that's read from a world's file.
struct Old {
    /// Until it's dropped.
    read: Option<Receiver<Vec<(ChunkPos, Cells)>>>,
    thread: Option<JoinHandle<()>>,
}

impl Old {
    fn new(shelf: Arc<Shelf>) -> Self {
        let (to, read) = sync_channel(AHEAD);
        let thread = background::spawn("atlas", move || {
            if let Err(error) = read_all(&shelf, &to) {
                say!("The map lacks some land: {error}");
            }
        });
        Self { read: Some(read), thread: Some(thread) }
    }
}

impl Drop for Old {
    /// Lets it finish what it's at. It has the world's file, which nobody could open again until then.
    fn drop(&mut self) {
        self.read = None;
        // If it crashed, that was told already.
        self.thread.take().into_iter().for_each(|thread| drop(thread.join()));
    }
}

/// Until nobody's there for it.
fn read_all(shelf: &Shelf, to: &SyncSender<Vec<(ChunkPos, Cells)>>) -> Result<(), String> {
    for some in shelf.places()?.chunks(READS) {
        let mut cells = Vec::with_capacity(some.len());
        for &pos in some {
            cells.extend(shelf.far(pos)?.map(|surveyed| (pos, surveyed.survey.cells())));
        }
        if to.send(cells).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torus::AROUND;

    fn land(y: u16) -> Cell {
        Cell { y, level: 0, top: Block::Moss, tree: None }
    }

    fn water(y: u16) -> Cell {
        Cell { level: 60, top: Block::Dirt, ..land(y) }
    }

    fn cell(atlas: &Atlas, level: u8, x: i32, z: i32) -> Cell {
        atlas.sheets.get(&SheetPlace::of(level, x, z)).map_or_else(Cell::default, |(_, sheet)| sheet.at(x, z))
    }

    #[test]
    fn land_is_like_most_of_its_parts() {
        let blank = Cell::default();
        assert_eq!(Cell::of(&[blank; 4], 0), blank);
        assert_eq!(Cell::of(&[blank, land(70), land(74), blank], 1), land(72));
        // A river goes on, and is as deep as it is in its parts.
        assert_eq!(Cell::of(&[land(70), water(50), land(70), water(54)], 2), water(52));
        assert_eq!(Cell::of(&[land(70), water(50), land(70), land(70)], 2), land(70));
        let wooded = Cell { tree: Some(Species::Pine), ..land(70) };
        assert_eq!(Cell::of(&[wooded, wooded, land(70), land(70)], 2), wooded);
        assert_eq!(Cell::of(&[wooded, land(70), land(70), land(70)], 2), land(70));
    }

    #[test]
    fn land_is_on_the_map_at_every_level_and_the_rest_is_blank() {
        let mut atlas = Atlas::default();
        let around = AROUND / SIZE;
        // At the corner of the world, and the same place by other coordinates.
        for (pos, y) in
            [(ChunkPos::new(-around / 2, around / 2 - 1), 70), (ChunkPos::new(around / 2, -around / 2 - 1), 80)]
        {
            atlas.put(pos, &[land(y); IN_CHUNK]);
            for level in 0..LEVELS {
                let half = AROUND / 2 / (CELL << level);
                assert_eq!(cell(&atlas, level, -half, half - 1), land(y), "{level}");
                assert_eq!(cell(&atlas, level, 0, 0), Cell::default());
            }
        }
        assert_eq!(atlas.sheets.len(), usize::from(LEVELS));
    }

    #[test]
    fn only_what_changed_is_told_again() {
        let mut atlas = Atlas::default();
        let (here, elsewhere) = (SheetPlace::of(0, 0, 0), SheetPlace::of(0, 400, 0));
        let pos = ChunkPos::new(0, 0);
        atlas.put(pos, &[land(70); IN_CHUNK]);
        let first = atlas.news(&[(here, 0), (elsewhere, 0)]);
        assert_eq!(first.iter().map(|news| news.place).collect::<Vec<_>>(), [here]);
        atlas.put(pos, &[land(70); IN_CHUNK]);
        assert!(atlas.news(&[(here, first[0].number)]).is_empty());
        atlas.put(pos, &[land(71); IN_CHUNK]);
        assert_eq!(atlas.news(&[(here, first[0].number)])[0].sheet.at(3, 3), land(71));
        assert_eq!(atlas.news(&[(here, 0); 100]).len(), MOST_SHEETS);
    }

    #[test]
    fn sheets_are_told_as_they_are() {
        let mut sheet = Sheet::default();
        for (i, tree) in (0..).zip(Species::ALL) {
            sheet.0[7 * i] =
                Cell { y: 300 - i as u16, level: 310, top: Block::ALL[Block::ALL.len() - 1 - i], tree: Some(tree) };
        }
        let bytes = crate::wire::to_bytes(&sheet);
        assert_eq!(crate::wire::In(&bytes).get(), Some(sheet));
        assert_eq!(Sheet::of_bytes(&[255; 7 * IN_SHEET]), None);
        assert_eq!(Sheet::of_bytes(&[]), None);
    }
}
