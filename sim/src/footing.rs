//! Where animals can stand or swim in each loaded chunk, how much room is over that, and which of those spots connect. All
//! that walk find their way by it, and check it against their own `Gait`: see `paths`, and `overland` for long trips.
//!
//! It's looked up in the blocks once, and then only for columns where one of them changes: see `World::tread`. Loose snow
//! isn't in it, as they get through that any way. Nor is what they could dig.
//!
//! Spots in a chunk that all of them get between, both ways, are one `Area`. A `Link` leads from one area to another.

use crate::Block;
use crate::World;
use crate::block::Table;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, all_columns, nth_column};
use crate::chunk_manager::{ChunkEvent, ChunkListener};
use crate::hash::{HashMap, HashSet};
use crate::paths::Gait;
use crate::vitals::SAFE_FALL;
use crate::ways::SIDES;
use glam::IVec3;
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex, OnceLock};

/// How far up in the topmost block of water they swim.
const AFLOAT: f32 = 0.55;
/// Heights and the room over them are kept in such parts of a block, and how far up links are in such.
const HEIGHTS: f32 = 128.0;
const RISES: f32 = 64.0;
/// How much less room than it's tall is enough, for what's lost to that. With that, it's less than `animals::DUCKS`, or
/// they'd get stuck.
const SPARE: f32 = 0.005;
/// Under less than this, nobody fits.
const LEAST: f32 = 0.2;
/// The room in areas is known in such parts of a block, and only up to so many of those.
const TIERS: f32 = 4.0;
const MOST_ROOM: u8 = 8;
/// How far up or down all get at once on land, in blocks, and how far in water.
const EASY: f32 = 1.0;
const EASY_WET: f32 = 0.5;
/// How far up the best jumpers get, in blocks.
const HIGHEST: f32 = 2.1;
/// How many chunks are looked at in a tick before anyone needs them.
const AHEAD: usize = 2;

const WET: u8 = 1;
const FLAP: u8 = 2;
/// How many bits those take.
const FLAGS: u32 = 2;

/// What a block is to those who walk.
#[derive(Clone, Copy, PartialEq)]
struct Tread {
    /// How much of its cell it fills, from the bottom.
    filled: f32,
    is_water: bool,
    is_flap: bool,
}

fn tread(block: Block) -> Tread {
    static TREADS: LazyLock<Table<Tread>> = LazyLock::new(|| {
        Block::table(|b| {
            let is_loose = b.lying_snow().is_some_and(|(_, packed)| !packed);
            let filled = if is_loose { 0.0 } else { b.standing_height() };
            Tread { filled, is_water: b.is_water(), is_flap: b.is_flap() }
        })
    });
    TREADS[block as usize]
}

/// How much of its cell a block fills, but for loose snow.
pub(crate) fn filled(block: Block) -> f32 {
    tread(block).filled
}

/// Somewhere to stand or swim.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Spot {
    height: u16,
    /// The room over it, and then its flags in the last bits.
    room_and_flags: u16,
}

impl Spot {
    fn new(height: f32, ceiling: f32, flags: u8) -> Option<Self> {
        let room = ceiling - height;
        let kept = (height * HEIGHTS).round();
        // Ceilings are the bottoms of blocks, so nothing more is lost.
        let room_kept = (ceiling * HEIGHTS - kept).clamp(0.0, f32::from(u16::MAX >> FLAGS)) as u16;
        let room_and_flags = (room_kept << FLAGS) | u16::from(flags);
        (room >= LEAST).then(|| Self { height: kept as u16, room_and_flags })
    }

    pub fn height(self) -> f32 {
        f32::from(self.height) / HEIGHTS
    }

    /// Where the room over it ends.
    pub fn ceiling(self) -> f32 {
        self.height() + f32::from(self.room_and_flags >> FLAGS) / HEIGHTS
    }

    /// The y of the cell it's in.
    pub fn y(self) -> i32 {
        i32::from(self.height) / HEIGHTS as i32
    }

    fn flags(self) -> u8 {
        (self.room_and_flags & ((1 << FLAGS) - 1)) as u8
    }

    pub fn is_wet(self) -> bool {
        self.flags() & WET != 0
    }

    pub fn is_flap(self) -> bool {
        self.flags() & FLAP != 0
    }

    /// How far up it is to one beside it.
    pub fn rise(self, to: Self) -> f32 {
        to.height() - self.height()
    }

    /// How tall one can be to get to one beside it. As it steps up, its head is still over where it was.
    pub fn clearance(self, to: Self) -> f32 {
        self.ceiling().min(to.ceiling()) - self.height().max(to.height())
    }

    /// The room over it, in `TIERS`.
    fn tier(self) -> u8 {
        tier(self.ceiling() - self.height())
    }
}

fn tier(room: f32) -> u8 {
    (room * TIERS).clamp(0.0, f32::from(MOST_ROOM)) as u8
}

/// Whether something this tall fits through so much room.
pub(crate) fn fits(room: f32, tall: f32) -> bool {
    room >= tall - SPARE
}

/// All in a column, from the bottom up, given its blocks. There's only air over those.
fn spots_in(column: &[Block]) -> Vec<Spot> {
    let at = |y: usize| tread(column.get(y).copied().unwrap_or_default());
    let mut spots = Vec::new();
    let mut ceiling = HEIGHT as f32;
    for y in (0..=column.len().min(HEIGHT as usize - 1)).rev() {
        let (here, bottom) = (at(y), y as f32);
        // Nobody falls out of the world.
        let under = if y == 0 { 1.0 } else { at(y - 1).filled };
        let stands = (under >= 1.0).then_some(bottom - 1.0 + under);
        let spot = if here.is_water {
            let is_top = !at(y + 1).is_water;
            is_top.then(|| Spot::new(bottom + AFLOAT, ceiling, WET)).flatten()
        } else if here.is_flap {
            stands.and_then(|height| Spot::new(height, ceiling.min(bottom + 1.0), FLAP))
        } else if here.filled == 0.0 {
            stands.and_then(|height| Spot::new(height, ceiling, 0))
        } else if here.filled < 1.0 {
            Spot::new(bottom + here.filled, ceiling, 0)
        } else {
            None
        };
        spots.extend(spot);
        if here.filled > 0.0 {
            ceiling = bottom;
        }
    }
    spots.reverse();
    spots
}

/// All in a chunk.
pub(crate) struct Spots {
    /// Where those of each column start in `all`, and where the last ends.
    starts: Vec<u16>,
    all: Vec<Spot>,
}

impl Spots {
    fn of(chunk: &Chunk) -> Self {
        let (mut starts, mut all) = (vec![0], Vec::new());
        for (x, z) in all_columns() {
            all.extend(spots_in(chunk.under_sky(x, z)));
            starts.push(all.len() as u16);
        }
        all.shrink_to_fit();
        Self { starts, all }
    }

    /// Those of a column, and which the first of them is.
    fn column(&self, i: usize) -> (usize, &[Spot]) {
        let (from, to) = (self.starts[i] as usize, self.starts[i + 1] as usize);
        (from, &self.all[from..to])
    }

    /// A block in a column changed. Returns whether that makes a difference.
    fn change(&mut self, chunk: &Chunk, i: usize) -> bool {
        let now = spots_in(chunk.under_sky(i as i32 / SIZE, i as i32 % SIZE));
        let (from, before) = self.column(i);
        if before == now {
            return false;
        }
        let (count, more) = (before.len(), now.len() as i32 - before.len() as i32);
        self.all.splice(from..from + count, now);
        self.starts[i + 1..].iter_mut().for_each(|start| *start = (i32::from(*start) + more) as u16);
        true
    }
}

/// Spots in a chunk that all get between, both ways, if they fit.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    /// The lowest and the highest cell of the box around it, in its chunk.
    low: IVec3,
    high: IVec3,
    /// In `TIERS`.
    room: u8,
    flags: u8,
}

impl Area {
    /// The box around it, in the world.
    pub fn bounds(&self, pos: ChunkPos) -> (IVec3, IVec3) {
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        (corner + self.low, corner + self.high)
    }

    pub fn is_wet(&self) -> bool {
        self.flags & WET != 0
    }

    /// Whether it gets to the edge of its chunk on one of `SIDES`.
    pub fn touches(&self, side: usize) -> bool {
        let (x, z) = SIDES[side];
        let at_edge = |by: i32, low: i32, high: i32| by < 0 && low == 0 || by > 0 && high == SIZE - 1;
        at_edge(x, self.low.x, self.high.x) || at_edge(z, self.low.z, self.high.z)
    }

    /// Whether one can be in it.
    pub fn takes(&self, gait: &Gait) -> bool {
        (!self.is_wet() || gait.wet.is_some())
            && (self.flags & FLAP == 0 || gait.fits_flaps)
            && is_roomy(self.room, gait.tall)
    }
}

impl Gait {
    pub fn build(&self) -> Build {
        let room = ((self.tall - SPARE) * TIERS).ceil() as i32;
        (room, [self.leaps, self.leaps_out].map(f32::to_bits), [self.wet.is_some(), self.fits_flaps])
    }
}

/// Whether something this tall may fit under so much room, in `TIERS`: that's rounded down, and doesn't go up to the tallest.
fn is_roomy(room: u8, tall: f32) -> bool {
    room == MOST_ROOM || fits(f32::from(room + 1) / TIERS, tall)
}

/// All in a chunk.
#[derive(Default)]
pub(crate) struct Areas {
    /// Which of them each spot is in.
    of: Vec<u16>,
    pub all: Vec<Area>,
}

/// Which column is next to another on a side, if it's in the same chunk.
fn beside(i: usize, (dx, dz): (i32, i32)) -> Option<usize> {
    let (x, z) = (i as i32 / SIZE + dx, i as i32 % SIZE + dz);
    ((0..SIZE).contains(&x) && (0..SIZE).contains(&z)).then(|| nth_column(x, z))
}

/// Whether all get from one spot to another beside it, and back, if they fit in one: then so they do on the way.
fn is_easy(a: Spot, b: Spot) -> bool {
    let most = if a.is_wet() { EASY_WET } else { EASY };
    a.flags() == b.flags() && a.rise(b).abs() <= most && a.tier() == b.tier() && tier(a.clearance(b)) == a.tier()
}

impl Areas {
    fn of(spots: &Spots) -> Self {
        const NONE: u16 = u16::MAX;
        let (mut of, mut all, mut next) = (vec![NONE; spots.all.len()], Vec::new(), Vec::new());
        for column in 0..spots.starts.len() - 1 {
            let (first, here) = spots.column(column);
            for i in first..first + here.len() {
                if of[i] != NONE {
                    continue;
                }
                let (id, start) = (all.len() as u16, spots.all[i]);
                let (mut low, mut high) = (IVec3::MAX, IVec3::MIN);
                of[i] = id;
                next.push((column, i));
                while let Some((column, i)) = next.pop() {
                    let spot = spots.all[i];
                    let cell = IVec3::new(column as i32 / SIZE, spot.y(), column as i32 % SIZE);
                    (low, high) = (low.min(cell), high.max(cell));
                    for column in SIDES.into_iter().filter_map(|side| beside(column, side)) {
                        let (first, there) = spots.column(column);
                        for (j, to) in there.iter().enumerate() {
                            if of[first + j] == NONE && is_easy(spot, *to) {
                                of[first + j] = id;
                                next.push((column, first + j));
                            }
                        }
                    }
                }
                all.push(Area { low, high, room: start.tier(), flags: start.flags() });
            }
        }
        Self { of, all }
    }
}

/// A way from one area to another, in the same chunk or the next.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Link {
    pub from: u16,
    pub to: u16,
    /// Which of `SIDES` the chunk is on that it leads to, if it's another.
    pub side: Option<u8>,
    /// How far up it is, in `RISES`, or 0.
    rise: u8,
    /// In `TIERS`.
    room: u8,
}

impl Link {
    /// Whether one gets along it from such an area.
    pub fn takes(&self, gait: &Gait, from: &Area) -> bool {
        let leaps = if from.is_wet() { gait.leaps_out } else { gait.leaps };
        f32::from(self.rise) / RISES <= leaps && is_roomy(self.room, gait.tall)
    }
}

/// Of those between the same areas, only those that some need.
fn thin_out(mut links: Vec<Link>) -> Vec<Link> {
    links.sort_unstable_by_key(|l| (l.from, l.side, l.to, l.rise, std::cmp::Reverse(l.room)));
    // The least of the rise comes first, so the last that was kept has the most room.
    links.dedup_by(|link, kept| {
        (link.from, link.side, link.to) == (kept.from, kept.side, kept.to) && link.room <= kept.room
    });
    links.shrink_to_fit();
    links
}

/// What's known of a chunk. It's worked out once someone asks, or it's its turn.
#[derive(Default)]
struct Known {
    spots: OnceLock<Spots>,
    areas: OnceLock<Areas>,
    /// Those that start in it.
    links: OnceLock<Vec<Link>>,
}

/// What of a gait matters for which areas and links it takes: its room in `TIERS`, how far it leaps on land and out of water,
/// and whether it goes into water and through flaps.
pub(crate) type Build = (i32, [u32; 2], [bool; 2]);

/// What's known of the loaded chunks.
#[derive(Default)]
pub(crate) struct Footing {
    chunks: HashMap<ChunkPos, Known>,
    /// The areas that are known to lead on far, for each build, until any links change: see `overland::Ledges`.
    pub open: Mutex<HashMap<Build, HashSet<(ChunkPos, u16)>>>,
    /// Those that nobody looked at since they were loaded.
    next: VecDeque<ChunkPos>,
    /// Those whose links aren't known anymore, as something changed there or beside them.
    again: VecDeque<ChunkPos>,
}

fn neighbor(pos: ChunkPos, side: usize) -> ChunkPos {
    ChunkPos::new(pos.x + SIDES[side].0, pos.z + SIDES[side].1)
}

impl Footing {
    /// The links from and to a chunk are others now.
    fn unlink(&mut self, pos: ChunkPos) {
        self.open.get_mut().expect("nobody panicked with it").clear();
        for pos in (0..SIDES.len()).map(|side| neighbor(pos, side)).chain([pos]) {
            if self.chunks.get_mut(&pos).is_some_and(|known| known.links.take().is_some()) {
                self.again.push_back(pos);
            }
        }
    }

    fn change(&mut self, pos: ChunkPos, chunk: &Chunk, column: usize) {
        let Some(known) = self.chunks.get_mut(&pos) else { return };
        if known.spots.get_mut().is_some_and(|spots| spots.change(chunk, column)) {
            known.areas.take();
            self.unlink(pos);
        }
    }
}

/// Kept for loaded chunks.
impl ChunkListener for Footing {
    fn hear(&mut self, events: &[ChunkEvent]) {
        for event in events {
            match event {
                ChunkEvent::Loaded(pos) => {
                    self.chunks.insert(*pos, Known::default());
                    self.next.push_back(*pos);
                    self.unlink(*pos);
                }
                ChunkEvent::Evicted { pos, .. } => {
                    self.chunks.remove(pos);
                    self.unlink(*pos);
                }
                ChunkEvent::Generated { .. } | ChunkEvent::Noted { .. } | ChunkEvent::Changed(_) => {}
            }
        }
    }
}

impl World {
    /// A block that's in a chunk became another. If that matters to those who walk, look at its column again.
    pub(crate) fn tread(&mut self, p: IVec3, before: Block, now: Block) {
        let pos = ChunkPos::of_block(p.x, p.z);
        if tread(before) != tread(now)
            && let Some(chunk) = self.chunks.get(&pos)
        {
            self.footing.change(pos, chunk, nth_column(p.x, p.z));
        }
    }

    /// Whether nobody has looked yet at some that were loaded.
    pub(crate) fn awaits_footing(&self) -> bool {
        !self.footing.next.is_empty()
    }

    /// Look at some chunks that were loaded or changed, before anyone has to wait for that: a long way may go by many.
    pub(crate) fn look_for_footing(&mut self) {
        for _ in 0..AHEAD {
            let Footing { next, again, .. } = &mut self.footing;
            let Some(pos) = next.pop_front().or_else(|| again.pop_front()) else { return };
            self.links(pos);
        }
    }

    /// The spots in a chunk, if it's loaded.
    fn spots(&self, pos: ChunkPos) -> Option<&Spots> {
        let (known, chunk) = (self.footing.chunks.get(&pos)?, self.chunks.get(&pos)?);
        Some(known.spots.get_or_init(|| Spots::of(chunk)))
    }

    pub(crate) fn areas(&self, pos: ChunkPos) -> Option<&Areas> {
        let spots = self.spots(pos)?;
        Some(self.footing.chunks.get(&pos)?.areas.get_or_init(|| Areas::of(spots)))
    }

    /// The links that start in a chunk, in the order of the areas that they lead from.
    pub(crate) fn links(&self, pos: ChunkPos) -> Option<&[Link]> {
        let known = self.footing.chunks.get(&pos)?;
        self.spots(pos)?;
        Some(known.links.get_or_init(|| self.find_links(pos)))
    }

    fn find_links(&self, pos: ChunkPos) -> Vec<Link> {
        let known = |pos| self.spots(pos).zip(self.areas(pos));
        let Some(here) = known(pos) else { return Vec::new() };
        let around: [_; 4] = std::array::from_fn(|side| known(neighbor(pos, side)));
        let mut links = Vec::new();
        for (x, z) in all_columns() {
            let column = nth_column(x, z);
            let (first, spots) = here.0.column(column);
            for (side, by) in SIDES.into_iter().enumerate() {
                let is_same = beside(column, by).is_some();
                let Some((there, areas)) = (if is_same { Some(here) } else { around[side] }) else { continue };
                let (first_there, spots_there) = there.column(nth_column(x + by.0, z + by.1));
                for (i, a) in spots.iter().enumerate() {
                    for (j, b) in spots_there.iter().enumerate() {
                        let (from, to) = (here.1.of[first + i], areas.of[first_there + j]);
                        let (rise, room) = (a.rise(*b), tier(a.clearance(*b)));
                        let gets_there = rise >= -SAFE_FALL && rise <= HIGHEST && room > 0;
                        if is_same && from == to || !gets_there {
                            continue;
                        }
                        links.push(Link {
                            from,
                            to,
                            side: (!is_same).then_some(side as u8),
                            rise: (rise.max(0.0) * RISES) as u8,
                            room,
                        });
                    }
                }
            }
        }
        thin_out(links)
    }
}

/// Looks up spots. It's quicker for many that are near each other, as it goes by the last one's chunk.
pub(crate) struct Treads<'a> {
    pub world: &'a World,
    last: Cell<Option<(ChunkPos, Option<&'a Spots>)>>,
}

impl<'a> Treads<'a> {
    pub fn new(world: &'a World) -> Self {
        Self { world, last: Cell::default() }
    }

    /// Those in a column, from the bottom up, and which of its chunk the first of them is.
    fn numbered(&self, x: i32, z: i32) -> (usize, &'a [Spot]) {
        let pos = ChunkPos::of_block(x, z);
        let spots = match self.last.get() {
            Some((last, spots)) if last == pos => spots,
            _ => {
                let spots = self.world.spots(pos);
                self.last.set(Some((pos, spots)));
                spots
            }
        };
        spots.map_or((0, &[]), |spots| spots.column(nth_column(x, z)))
    }

    pub fn column(&self, x: i32, z: i32) -> &'a [Spot] {
        self.numbered(x, z).1
    }

    /// The one in a cell.
    pub fn at(&self, p: IVec3) -> Option<Spot> {
        self.column(p.x, p.z).iter().copied().find(|spot| spot.y() == p.y)
    }

    /// The area that a cell is in.
    pub fn area(&self, p: IVec3) -> Option<(ChunkPos, u16)> {
        let (first, spots) = self.numbered(p.x, p.z);
        let i = first + spots.iter().position(|spot| spot.y() == p.y)?;
        let pos = ChunkPos::of_block(p.x, p.z);
        Some((pos, self.world.areas(pos)?.of[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    fn spots(blocks: &[Block]) -> Vec<(f32, f32, bool)> {
        let round = |v: f32| (v * 100.0).round() / 100.0;
        let all = spots_in(blocks).into_iter();
        all.map(|s| (round(s.height()), round(s.ceiling().min(20.0)), s.is_wet())).collect()
    }

    #[test]
    fn whoever_fits_exactly_may_fit_by_the_rough_room() {
        // As a bear under a bridge over water. Much lower, it doesn't.
        for tall in [0.5, 1.0, 1.4, 1.5, 1.9] {
            let rooms = [tall, tall + 0.05, tall + 0.2, tall + 1.0];
            assert!(rooms.into_iter().all(|room| is_roomy(tier(room), tall)), "{tall}");
            assert!(!is_roomy(tier(tall - 0.4), tall), "{tall}");
        }
    }

    #[test]
    fn whoever_is_a_bit_too_tall_does_not_fit() {
        for up in 0..80 {
            let height = 100.0 + up as f32 / 100.0;
            let (spot, room) = (Spot::new(height, 101.0, 0).unwrap(), 101.0 - height);
            assert!(fits(spot.clearance(spot), room) && !fits(spot.clearance(spot), room + 0.01), "{room}");
        }
    }

    #[test]
    fn spots_are_on_the_ground_on_water_and_under_roofs() {
        use Block::*;
        let high = |blocks: &[Block]| spots(blocks).iter().map(|s| s.0).collect::<Vec<_>>();
        assert_eq!(high(&[Stone, Stone]), [2.0]);
        assert_eq!(high(&[Stone, Slab]), [1.5]);
        assert_eq!(high(&[Stone, Fence]), [2.5]);
        assert_eq!(high(&[Stone, Water, Water]), [2.55]);
        assert_eq!(spots(&[Stone, Air, Air, Planks]), [(1.0, 3.0, false), (4.0, 20.0, false)]);
        assert_eq!(high(&[Stone, SpruceLog, SpruceLog]), [3.0], "nobody stands in a trunk");
    }

    #[test]
    fn loose_snow_makes_no_difference_but_packed_snow_does() {
        use Block::*;
        assert_eq!(spots(&[Stone, Snow, Snow, Snow3]), spots(&[Stone]));
        assert_eq!(spots(&[Stone, PackedSnow]), spots(&[Stone, Stone]));
        assert!(tread(Snow) == tread(Air) && tread(PackedSnow) != tread(Air));
    }

    /// A floor of stone in the sky, over the whole chunk at the origin, and the y over it.
    fn floor() -> (World, i32) {
        let mut world = made::world(1, 2);
        world.prepare(8, 8);
        let y = made::GROUND + 40;
        all_columns().for_each(|(x, z)| world.set(IVec3::new(x, y - 1, z), Block::Stone));
        (world, y)
    }

    #[test]
    fn it_changes_only_with_blocks_that_matter_and_is_then_as_if_looked_up_anew() {
        let (mut world, y) = floor();
        let pos = ChunkPos::new(0, 0);
        world.links(pos);
        let is_known = |world: &World| world.footing.chunks[&pos].links.get().is_some();
        world.set(IVec3::new(3, y, 3), Block::Snow3);
        assert!(is_known(&world), "it only snowed");
        for (p, block) in [([4, y, 4], Block::Planks), ([4, y + 3, 4], Block::Planks), ([4, y, 4], Block::Air)] {
            world.links(pos);
            world.set(p.into(), block);
            assert!(!is_known(&world));
            let (now, anew) = (world.spots(pos).unwrap(), Spots::of(world.chunk(pos).unwrap()));
            assert!(now.all == anew.all && now.starts == anew.starts);
        }
    }

    #[test]
    fn what_changed_is_looked_at_again_before_anyone_asks() {
        let (mut world, y) = floor();
        while world.awaits_footing() {
            world.look_for_footing();
        }
        world.set(IVec3::new(4, y, 4), Block::Planks);
        let is_known = |world: &World| world.footing.chunks[&ChunkPos::new(0, 0)].links.get().is_some();
        assert!(!is_known(&world) && !world.awaits_footing(), "herds don't wait for that");
        // The ones beside it, too.
        (0..(1 + SIDES.len()).div_ceil(AHEAD)).for_each(|_| world.look_for_footing());
        assert!(is_known(&world) && world.footing.again.is_empty());
    }

    #[test]
    fn what_all_get_between_is_one_area_and_a_wall_makes_two() {
        let (mut world, y) = floor();
        let area = |world: &World, x: i32| Treads::new(world).area(IVec3::new(x, y, 5)).unwrap();
        assert_eq!(area(&world, 1), area(&world, 14));
        (0..SIZE).for_each(|z| (0..3).for_each(|up| world.set(IVec3::new(8, y + up, z), Block::Planks)));
        assert_ne!(area(&world, 1), area(&world, 14));
        // What's low enough to jump on leads on from one to the next.
        (0..SIZE).for_each(|z| (1..3).for_each(|up| world.set(IVec3::new(8, y + up, z), Block::Air)));
        assert_eq!(area(&world, 1), area(&world, 14));
    }

    #[test]
    fn only_links_that_someone_needs_are_kept() {
        let link = |rise, room| Link { from: 0, to: 1, side: None, rise, room };
        let kept = |links: &[Link]| thin_out(links.to_vec()).iter().map(|l| (l.rise, l.room)).collect::<Vec<_>>();
        assert_eq!(kept(&[link(64, 4), link(0, 8), link(0, 8)]), [(0, 8)]);
        assert_eq!(kept(&[link(64, 8), link(0, 4)]), [(0, 4), (64, 8)]);
    }

    #[test]
    #[ignore = "a report"]
    fn report_time_and_memory() {
        use std::time::Instant;
        for (name, x, z) in [("start", 0, 0), ("elsewhere", 3000, -2000), ("north", 1000, -9000)] {
            let mut world = World::new(1, 6);
            world.waits = true;
            world.stream(&[ChunkPos::of_block(x, z)]);
            while !world.is_settled() {
                world.stream(&[ChunkPos::of_block(x, z)]);
            }
            let all: Vec<_> = world.chunks.loaded().copied().collect();
            let count = all.len() as f64;
            let time = |what: &dyn Fn(ChunkPos)| {
                let start = Instant::now();
                all.iter().for_each(|pos| what(*pos));
                start.elapsed().as_secs_f64() * 1e6 / count
            };
            let spots = time(&|pos| _ = world.spots(pos));
            let areas = time(&|pos| _ = world.areas(pos));
            let links = time(&|pos| _ = world.links(pos));
            let sum = |of: &dyn Fn(&Known) -> usize| {
                let all = world.footing.chunks.values().map(of);
                (all.clone().sum::<usize>() as f64 / count, all.max().unwrap())
            };
            let bytes = |known: &Known| {
                let (spots, areas) = (known.spots.get().unwrap(), known.areas.get().unwrap());
                size_of::<Known>()
                    + size_of_val(&spots.all[..])
                    + size_of_val(&spots.starts[..])
                    + size_of_val(&areas.of[..])
                    + size_of_val(&areas.all[..])
                    + size_of_val(&known.links.get().unwrap()[..])
            };
            let memory = sum(&bytes);
            let counts = [
                sum(&|known| known.spots.get().unwrap().all.len()),
                sum(&|known| known.areas.get().unwrap().all.len()),
                sum(&|known| known.links.get().unwrap().len()),
            ];
            // A block that comes and goes on the ground of each chunk.
            let (mut change, mut anew) = (0.0, 0.0);
            for pos in &all {
                let (x, z) = (pos.x * SIZE + 5, pos.z * SIZE + 9);
                let p = IVec3::new(x, world.top(x, z).unwrap() + 1, z);
                let was = world.at(p).unwrap();
                world.chunks.edit(pos).unwrap().set(5, p.y, 9, Block::Planks);
                let start = Instant::now();
                world.tread(p, was, Block::Planks);
                change += start.elapsed().as_secs_f64() * 1e6 / count;
                let start = Instant::now();
                world.links(*pos);
                anew += start.elapsed().as_secs_f64() * 1e6 / count;
            }
            println!("{name}: {count} chunks; us each: spots {spots:.1}, areas {areas:.1}, links {links:.1}");
            println!("  a change: column {change:.2} us, areas and links once needed {anew:.1} us");
            println!("  bytes (mean, most) {memory:.0?}; spots, areas, links {counts:.0?}");
        }
    }
}
