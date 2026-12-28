//! Where it's dark: places under a roof that light doesn't get to, whoever made them. Daylight and fires reach a few blocks into
//! them, as it's drawn. What's dark and joined is a cave: see `regions::caves`. Here, it's told for each chunk which dark holes
//! it has, and where those go on in the chunks beside it.
//!
//! Fungi grow on dark floors, on some spots that are always the same, so that there can only be so many.

use crate::block::Table;
use crate::caves::{Dark, GUESSED};
use crate::chunk::{Chunk, ChunkPos, SIZE, all_columns, in_chunk, nth_column};
use crate::hash::HashMap;
use crate::noise::place_hash01;
use crate::paths;
use crate::places::PlaceSet;
use crate::ranks::Sorts;
use crate::torus::off;
use crate::ways::SIDES;
use crate::{Block, World};
use glam::{IVec2, IVec3};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};

/// How far light gets through the air, in blocks.
pub(crate) const LIT: i32 = 12;
/// On how much of all dark floor there can be a fungus.
pub(crate) const FUNGI: f32 = 0.03;
/// How many chunks are asked in a tick whether they changed, at most. Only one is looked at.
const ASKED: usize = 16;
/// Of how many others are told in a tick, at most.
const TOLD: usize = 4;

/// Whether a fungus can grow in a cell, if that's on a dark floor.
pub(crate) fn bears_fungus(seed: u32, p: IVec3) -> bool {
    place_hash01(seed ^ 0xF07 ^ (p.y as u32) << 12, p.x, p.z) < FUNGI
}

/// What's dark in a column, from its lowest to its highest cell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Span {
    /// In its chunk.
    pub x: i32,
    pub z: i32,
    pub low: i32,
    pub high: i32,
    /// Whether there's something to stand on under it.
    pub floor: bool,
    /// Whether one gets from it out into the light, and out of doors.
    pub mouth: bool,
}

impl Span {
    /// What's dark in a column of the world as it's generated.
    #[cfg(test)]
    pub fn of((x, z): (i32, i32), [low, high]: [i32; 2], mouth: bool) -> Self {
        Self { x: x.rem_euclid(SIZE), z: z.rem_euclid(SIZE), low, high, floor: true, mouth }
    }
}

/// The part of a dark hole that's in one chunk.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Hole {
    /// How many blocks of floor it has.
    pub floor: u32,
    /// The cells on that, in the chunk.
    pub floors: Vec<[i16; 3]>,
    /// On how many of those a fungus can grow.
    pub fungi: u32,
    /// Where one gets out of it into the light, and out of doors, if that's here.
    pub mouth: Option<[i16; 3]>,
    /// Where it goes on to each of `SIDES`: how far along that, and between which heights.
    edges: [Vec<[i16; 3]>; 4],
}

impl Hole {
    /// One that's only known to have about so much floor, and to go on to all sides at these heights.
    pub fn guessed(floor: u32, [low, high]: [i16; 2]) -> Self {
        let edges = std::array::from_fn(|_| vec![[SIZE as i16 / 2, low, high]]);
        Self { floor, floors: Vec::new(), fungi: (floor as f32 * FUNGI).round() as u32, mouth: None, edges }
    }

    /// So much of its chunk is part of it, too, as all that's dark of a guessed cave there is one hole.
    pub(crate) fn add(&mut self, seed: u32, corner: IVec2, dark: Dark) {
        for by in (0..GUESSED).flat_map(|x| (0..GUESSED).map(move |z| IVec2::new(x, z))) {
            let at = corner + by;
            let (x, z) = in_chunk(at.x, at.y);
            let [low, high] = [dark.low as i16, dark.high as i16];
            self.floor += 1;
            self.fungi += u32::from(bears_fungus(seed, IVec3::new(at.x, dark.low, at.y)));
            if dark.mouth {
                self.mouth = self.mouth.or(Some([x as i16, low, z as i16]));
            }
            for (edge, (dx, dz)) in self.edges.iter_mut().zip(SIDES) {
                if !(0..SIZE).contains(&(x + dx)) || !(0..SIZE).contains(&(z + dz)) {
                    edge.push([if dx == 0 { x } else { z } as i16, low, high]);
                }
            }
        }
    }

    /// It goes on to all sides at some other heights, too.
    pub fn go_on(&mut self, [low, high]: [i16; 2]) {
        self.edges.iter_mut().for_each(|edge| edge.push([SIZE as i16 / 2, low, high]));
    }

    /// Whether one gets from here into another, in the chunk on one of `SIDES`.
    pub fn meets(&self, other: &Self, side: usize) -> bool {
        let across = &other.edges[(side + 2) % 4];
        self.edges[side].iter().any(|a| across.iter().any(|b| a[0] == b[0] && a[1] <= b[2] && b[1] <= a[2]))
    }
}

/// The holes that some spans in a chunk are, those with the most floor first.
pub(crate) fn holes(seed: u32, pos: ChunkPos, spans: &[Span]) -> Vec<Hole> {
    let mut in_column: Vec<Vec<usize>> = vec![Vec::new(); (SIZE * SIZE) as usize];
    spans.iter().enumerate().for_each(|(i, s)| in_column[nth_column(s.x, s.z)].push(i));
    let mut seen = vec![false; spans.len()];
    let mut found = Vec::new();
    for start in 0..spans.len() {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        let (mut hole, mut next, mut at) = (Hole::default(), vec![start], 0);
        let mut stands = false;
        while let Some(&i) = next.get(at) {
            at += 1;
            let span = spans[i];
            let cell = [span.x as i16, span.low as i16, span.z as i16];
            if span.floor {
                hole.floors.push(cell);
                hole.floor += 1;
                let p = IVec3::new(pos.x * SIZE + span.x, span.low, pos.z * SIZE + span.z);
                hole.fungi += u32::from(bears_fungus(seed, p));
            }
            // Rather where one can stand.
            if span.mouth && (hole.mouth.is_none() || span.floor && !stands) {
                (hole.mouth, stands) = (Some(cell), span.floor);
            }
            for (side, (dx, dz)) in SIDES.into_iter().enumerate() {
                let (x, z) = (span.x + dx, span.z + dz);
                if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
                    let along = if dx == 0 { span.x } else { span.z };
                    hole.edges[side].push([along as i16, span.low as i16, span.high as i16]);
                    continue;
                }
                for &to in &in_column[nth_column(x, z)] {
                    let meets = spans[to].low <= span.high && span.low <= spans[to].high;
                    if meets && !std::mem::replace(&mut seen[to], true) {
                        next.push(to);
                    }
                }
            }
        }
        // What nothing can stand in only matters if it leads somewhere.
        if !hole.floors.is_empty() || hole.edges.iter().any(|edge| !edge.is_empty()) {
            found.push(hole);
        }
    }
    found.sort_by_rank(|hole| std::cmp::Reverse(hole.floors.len()));
    found.truncate(u8::MAX.into());
    found
}

const WIDE: i32 = SIZE + 2 * LIT;
/// What light has to do with a cell.
const SHUT: u8 = 0;
const OUTDOORS: u8 = 1;
const ROOFED: u8 = 2;

/// Snow does, or there would be a cave under every fern in winter.
fn lets_light_by(b: Block) -> bool {
    static LETS: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(|b| b.lets_daylight_by() || b.is_snow()));
    LETS[b as usize]
}

/// Whether it's as dark with one block as with another there.
pub(crate) fn is_as_dark(a: Block, b: Block) -> bool {
    lets_light_by(a) == lets_light_by(b) && (a.glow() > 0.0) == (b.glow() > 0.0)
}

fn holds_animals(b: Block) -> bool {
    !b.is_solid() && !b.is_wet()
}

/// Whether anything in a chunk is under a roof that one could be in. In most, nothing is.
pub(crate) fn has_roofed(chunk: &Chunk) -> bool {
    all_columns().any(|(x, z)| {
        let mut roof = false;
        chunk.under_sky(x, z).iter().rev().any(|b| {
            let lets_by = lets_light_by(*b);
            roof |= !lets_by;
            roof && lets_by && holds_animals(*b)
        })
    })
}

/// The dark holes in a chunk, given the one that's so many chunks from it along x and z. Those that aren't there let no light in.
pub(crate) fn holes_in<'a>(seed: u32, pos: ChunkPos, get: impl Fn(i32, i32) -> Option<&'a Chunk>) -> Vec<Hole> {
    let Some(chunk) = get(0, 0).filter(|chunk| has_roofed(chunk)) else { return Vec::new() };
    let around: Vec<_> = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).map(|(x, z)| get(x, z)).collect();
    let column = |x: i32, z: i32| {
        let (x, z) = (x - LIT, z - LIT);
        let chunk = around[((x.div_euclid(SIZE) + 1) * 3 + z.div_euclid(SIZE) + 1) as usize]?;
        Some(chunk.under_sky(x.rem_euclid(SIZE), z.rem_euclid(SIZE)))
    };
    let columns = || (0..WIDE).flat_map(|x| (0..WIDE).map(move |z| (x, z)));
    // One more, so that there's always something over them.
    let high = columns().filter_map(|(x, z)| column(x, z)).map(<[Block]>::len).max().unwrap_or(0) + 1;
    let at = |x: i32, y: usize, z: i32| (x * WIDE + z) as usize * high + y;
    let mut cells = vec![SHUT; (WIDE * WIDE) as usize * high];
    let mut is_open = vec![false; cells.len()];
    let (mut fires, mut roofed) = (Vec::new(), Vec::new());
    for (x, z) in columns() {
        let Some(column) = column(x, z) else { continue };
        let first = at(x, 0, z);
        cells[first + column.len()..first + high].fill(OUTDOORS);
        let mut roof = false;
        for (y, b) in column.iter().enumerate().rev() {
            if !lets_light_by(*b) {
                roof = true;
                continue;
            }
            cells[first + y] = if roof { ROOFED } else { OUTDOORS };
            is_open[first + y] = holds_animals(*b);
            if roof {
                roofed.push(first + y);
            }
            if b.glow() > 0.0 {
                fires.push(first + y);
            }
        }
    }
    let (along_x, along_z) = ((WIDE as usize * high) as isize, high as isize);
    let sides = [along_x, along_z, -along_x, -along_z, 1, -1];
    let count = cells.len();
    let beside =
        move |i: usize| sides.into_iter().filter_map(move |s| i.checked_add_signed(s)).filter(move |j| *j < count);
    // At the outermost columns, that's in the wrong one, but nothing gets from there to the chunk.
    let reach = |from: Vec<usize>| {
        let mut lit = vec![false; cells.len()];
        let mut next = from;
        for _ in 0..LIT {
            let mut on = Vec::new();
            for to in next.iter().flat_map(|&i| beside(i)) {
                if cells[to] == ROOFED && !std::mem::replace(&mut lit[to], true) {
                    on.push(to);
                }
            }
            next = on;
        }
        lit
    };
    let by_day: Vec<_> = roofed
        .iter()
        .flat_map(|&i| beside(i))
        .filter(|&i| cells[i] == OUTDOORS)
        .collect::<crate::hash::HashSet<_>>()
        .into_iter()
        .collect();
    let day = reach(by_day);
    let mut fire = if fires.is_empty() { Vec::new() } else { reach(fires.clone()) };
    fires.iter().for_each(|&i| fire[i] = true);
    let is_lit = |i: usize| day[i] || fire.get(i).is_some_and(|lit| *lit);
    // One gets out through what's lit, too, however far that goes on.
    let mut outside = vec![false; cells.len()];
    let mut next: Vec<usize> = roofed.iter().copied().filter(|&i| beside(i).any(|j| cells[j] == OUTDOORS)).collect();
    next.retain(|&i| is_open[i]);
    next.iter().for_each(|&i| outside[i] = true);
    while let Some(i) = next.pop() {
        for to in beside(i) {
            if cells[to] == ROOFED && is_open[to] && !std::mem::replace(&mut outside[to], true) {
                next.push(to);
            }
        }
    }
    let mut spans = Vec::new();
    for (x, z) in all_columns() {
        let blocks = chunk.under_sky(x, z);
        let first = at(x + LIT, 0, z + LIT);
        let is_dark = |y: usize| {
            let i = first + y;
            cells[i] == ROOFED && !is_lit(i) && holds_animals(blocks[y])
        };
        let mut y = 0;
        while y < blocks.len() {
            if !is_dark(y) {
                y += 1;
                continue;
            }
            let low = y;
            while y < blocks.len() && is_dark(y) {
                y += 1;
            }
            spans.push(Span {
                x,
                z,
                low: low as i32,
                high: y as i32 - 1,
                floor: low > 0 && blocks[low - 1].is_solid(),
                mouth: (low..y).any(|y| outside[first + y] && beside(first + y).any(is_lit)),
            });
        }
    }
    holes(seed, pos, &spans)
}

impl Hole {
    /// How much of it is the same as in another in its chunk: how many cells of floor. Where only few are kept, as those that
    /// lead on, it's all of the other's floor if any of them are the same.
    pub fn in_common(&self, other: &Self) -> u32 {
        if !self.floors.is_empty() && !other.floors.is_empty() {
            let cells: crate::HashSet<_> = self.floors.iter().collect();
            return other.floors.iter().filter(|cell| cells.contains(cell)).count() as u32;
        }
        let leads_on = |(a, b): (&Vec<_>, &Vec<_>)| a.iter().any(|cell| b.contains(cell));
        let is_same = self.mouth.is_some() && self.mouth == other.mouth;
        if is_same || self.edges.iter().zip(&other.edges).any(leads_on) { other.floor } else { 0 }
    }
}

/// What's dark in the loaded chunks, as it was when that was last looked at.
#[derive(Clone, Default)]
pub(crate) struct Known {
    all: HashMap<ChunkPos, (u64, Arc<Vec<Hole>>)>,
    /// Those that are yet to be asked whether they changed.
    next: Vec<ChunkPos>,
    /// Those that `regions` has yet to be told of.
    news: Vec<ChunkPos>,
}

impl Known {
    pub fn get(&self, pos: ChunkPos) -> Option<&Arc<Vec<Hole>>> {
        self.all.get(&pos).map(|known| &known.1)
    }

    /// Let go of those in chunks that aren't loaded anymore.
    fn keep(&mut self, is_loaded: impl Fn(&ChunkPos) -> bool) {
        self.all.retain(|pos, _| is_loaded(pos));
    }
}

fn beside(pos: ChunkPos, x: i32, z: i32) -> ChunkPos {
    ChunkPos::new(pos.x + x, pos.z + z)
}

impl World {
    /// The dark holes in a loaded chunk, as they are now.
    pub(crate) fn holes_now(&self, pos: ChunkPos) -> Vec<Hole> {
        holes_in(self.seed(), pos, |x, z| self.chunk(beside(pos, x, z)).map(Arc::as_ref))
    }

    /// The same, as they were when someone last looked. None if nobody did.
    pub(crate) fn known_holes(&self, pos: ChunkPos) -> Option<&Arc<Vec<Hole>>> {
        self.dark.get(pos)
    }

    /// The same, or as they are now if nobody did.
    pub(crate) fn holes(&self, pos: ChunkPos) -> Arc<Vec<Hole>> {
        self.dark.get(pos).cloned().unwrap_or_else(|| Arc::new(self.holes_now(pos)))
    }

    /// Whether a cell is in a dark hole, as far as someone looked.
    pub(crate) fn is_in_a_hole(&self, p: IVec3) -> bool {
        let Some(holes) = self.dark.get(ChunkPos::of_block(p.x, p.z)) else { return false };
        let (x, z) = in_chunk(p.x, p.z);
        // What's over it in the same column, too.
        let its = |hole: &&Hole| {
            let mut under = hole.floors.iter().filter(|f| (i32::from(f[0]), i32::from(f[2])) == (x, z));
            under.any(|f| {
                i32::from(f[1]) <= p.y
                    && (i32::from(f[1])..=p.y).rev().all(|y| self.at(p.with_y(y)).is_some_and(|b| !b.is_solid()))
            })
        };
        holes.iter().any(|hole| its(&hole))
    }

    /// The dark floors within so many blocks of a cell that one gets to from outside, or only where one gets to them first.
    pub(crate) fn dark_near(&self, p: IVec3, far: i32, first: bool) -> impl Iterator<Item = IVec3> {
        let around = ChunkPos::of_block(p.x, p.z).within(far.div_euclid(SIZE) + 1);
        let holes = around.into_iter().filter_map(|pos| Some((pos, self.dark.get(pos)?)));
        let cells = holes.flat_map(move |(pos, holes)| {
            let at = move |f: [i16; 3]| IVec3::new(pos.x * SIZE, 0, pos.z * SIZE) + IVec3::from(f.map(i32::from));
            holes.iter().filter(|hole| hole.mouth.is_some()).flat_map(move |hole| {
                let floors = hole.floors.iter().filter(move |_| !first);
                hole.mouth.iter().chain(floors).map(move |f| at(*f))
            })
        });
        cells.filter(move |to| off(*to, p).abs().max_element() <= far)
    }

    /// Where one stands just outside of dark holes, within so many blocks of a cell.
    pub(crate) fn outside_near(&self, p: IVec3, far: i32) -> PlaceSet<IVec3> {
        let is_solid = |p: IVec3| self.at(p).is_none_or(Block::is_solid);
        let is_out = |p: &IVec3| !self.is_in_a_hole(*p) && !is_solid(*p) && is_solid(*p - IVec3::Y);
        self.dark_near(p, far, true).flat_map(paths::beside).filter(is_out).collect()
    }

    /// Some of those chunks that someone looked at since this was last asked, and that have others all around them: light may
    /// come from there.
    pub(crate) fn news_of_dark(&mut self) -> Vec<(ChunkPos, Arc<Vec<Hole>>)> {
        let left = self.dark.news.len().saturating_sub(TOLD);
        let news = self.dark.news.split_off(left);
        news.into_iter().filter_map(|pos| Some((pos, self.dark.get(pos)?.clone()))).collect()
    }

    /// Look at one chunk that loaded, or changed, or has one beside it that did. All get their turn.
    pub(crate) fn look_for_dark(&mut self) {
        if self.dark.next.is_empty() {
            self.dark.keep(|pos| self.chunks.is_loaded(pos));
            self.dark.next = self.chunks.loaded().copied().collect();
            // Always in the same order.
            self.dark.next.sort_by_rank(|pos| (pos.x, pos.z));
        }
        for _ in 0..ASKED {
            let Some(pos) = self.dark.next.pop() else { return };
            if !self.chunks.is_loaded(&pos) {
                continue;
            }
            let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z)));
            // No two chunks have the same, nor do those go down.
            let like = around
                .map(|(x, z)| self.chunk(beside(pos, x, z)).map_or(0, |chunk| chunk.walls() + chunk.lights()))
                .fold(0u64, |all, one| all.wrapping_mul(0x100_0000_01B3).wrapping_add(one));
            if self.dark.all.get(&pos).is_some_and(|known| known.0 == like) {
                continue;
            }
            let holes = self.holes_now(pos);
            self.dark.all.insert(pos, (like, Arc::new(holes)));
            let mut around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| beside(pos, x, z)));
            if around.all(|pos| self.chunks.is_loaded(&pos)) && !self.dark.news.contains(&pos) {
                self.dark.news.push(pos);
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::cells_between;

    const POS: ChunkPos = ChunkPos { x: 0, z: 0 };

    /// Rock up to y 40, with what's hollow in it from one cell to another.
    fn rock(hollow: &[(IVec3, IVec3)]) -> Chunk {
        let mut chunk = Chunk::default();
        all_columns().for_each(|(x, z)| (0..40).for_each(|y| chunk.set(x, y, z, Block::Stone)));
        for &(lo, hi) in hollow {
            cells_between(lo, hi).for_each(|p| chunk.set(p.x, p.y, p.z, Block::Air));
        }
        chunk
    }

    fn dark(chunk: &Chunk) -> Vec<Hole> {
        holes_in(1, POS, |x, z| (x == 0 && z == 0).then_some(chunk))
    }

    fn floors(chunk: &Chunk) -> usize {
        dark(chunk).iter().map(|hole| hole.floors.len()).sum()
    }

    const ROOM: (IVec3, IVec3) = (IVec3::new(4, 10, 4), IVec3::new(7, 12, 7));

    #[test]
    fn any_dark_room_is_a_hole_until_there_is_light_or_it_is_filled() {
        let mut chunk = rock(&[ROOM]);
        assert_eq!((dark(&chunk).len(), floors(&chunk)), (1, 16));
        assert_eq!(dark(&chunk)[0].mouth, None);
        let torch = Block::ALL.iter().copied().find(|b| b.glow() > 0.5 && !b.is_solid()).unwrap();
        chunk.set(5, 10, 5, torch);
        assert_eq!(floors(&chunk), 0, "a fire lights it");
        chunk = rock(&[ROOM, (IVec3::new(5, 13, 5), IVec3::new(5, 40, 5))]);
        assert_eq!(floors(&chunk), 0, "daylight falls in");
        assert!(dark(&rock(&[])).is_empty());
    }

    #[test]
    fn a_window_in_a_roof_changes_how_dark_it_is() {
        let glass =
            Block::ALL.iter().copied().find(|b| b.is_solid() && b.lets_daylight_by() && b.glow() == 0.0).unwrap();
        let mut chunk = rock(&[ROOM]);
        let before = chunk.lights();
        chunk.set(5, 13, 5, glass);
        assert!(chunk.lights() > before, "{glass:?}");
        let before = chunk.lights();
        chunk.set(5, 13, 5, Block::Dirt);
        chunk.set(5, 13, 5, Block::Stone);
        assert_eq!(chunk.lights(), before + 1);
    }

    #[test]
    fn nothing_is_dark_only_because_snow_lies_on_it() {
        let mut chunk = rock(&[]);
        chunk.set(5, 41, 5, Block::Snow);
        assert!(dark(&chunk).is_empty());
    }

    #[test]
    fn daylight_reaches_only_so_far_into_a_tunnel() {
        // From a shaft at one end of it.
        let shaft = (IVec3::new(0, 10, 5), IVec3::new(0, 40, 5));
        let holes = dark(&rock(&[shaft, (IVec3::new(1, 10, 5), IVec3::new(15, 11, 5))]));
        assert_eq!((holes.len(), holes[0].floors.len()), (1, 15 - LIT as usize));
        assert_eq!(holes[0].mouth.map(|p| p[0]), Some(LIT as i16 + 1));
    }

    #[test]
    fn rooms_apart_are_holes_of_their_own_until_a_tunnel_joins_them() {
        let other = (IVec3::new(10, 11, 4), IVec3::new(12, 12, 7));
        assert_eq!(dark(&rock(&[ROOM, other])).len(), 2);
        assert_eq!(dark(&rock(&[ROOM, other, (IVec3::new(8, 11, 5), IVec3::new(9, 12, 5))])).len(), 1);
    }

    #[test]
    fn holes_go_on_into_the_next_chunk_where_both_are_open() {
        let east = |y: i32| dark(&rock(&[(IVec3::new(10, y, 5), IVec3::new(15, y + 1, 5))])).remove(0);
        let west = dark(&rock(&[(IVec3::new(0, 10, 5), IVec3::new(4, 11, 5))])).remove(0);
        assert!(east(10).meets(&west, 0) && west.meets(&east(11), 2));
        assert!(!east(12).meets(&west, 0) && !east(10).meets(&west, 1));
    }

    #[test]
    fn fungi_have_their_spots_on_about_as_much_of_the_floor_as_they_should() {
        let spots = (0..100).flat_map(|x| (0..100).map(move |z| IVec3::new(x, 20, z)));
        let share = spots.filter(|p| bears_fungus(1, *p)).count() as f32 / 10_000.0;
        assert!((share / FUNGI - 1.0).abs() < 0.2, "{share}");
    }
}
