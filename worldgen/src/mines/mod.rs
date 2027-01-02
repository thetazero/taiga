//! Old mines, in hillsides. There are none where players start, and the farther north, the more there are.
//!
//! Each is planned first: its rooms are placed, from the top of the mine to its bottom, and then the ways between them. Then each of
//! those builds itself, whatever the rest is like. So a new kind of room is only a row in `rooms.rs`, and a new kind of way is
//! one in `links.rs`. See `builder.rs` for the plan.
//!
//! What's in them is only blocks, like all of the land. A miner rises from each heap of bones. New ones only come from the pale
//! heart in the last room, which is a block too: see `sim/src/hearts.rs`.

mod blocks;
mod builder;
mod links;
mod rooms;
mod way_in;

use builder::build;
use glam::{IVec2, IVec3, Vec3Swizzles};
use std::sync::{Arc, Mutex, OnceLock};
use taiga_matter::Block;
use taiga_matter::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use taiga_matter::hash::HashMap;
use taiga_matter::latitude::latitude;
use taiga_matter::noise::{Random, place_hash, place_hash01, smoothstep};
use taiga_matter::torus::{self, AROUND};
use way_in::{CLEAR, WayIn};

/// There's at most one in each square cell this wide.
const CELL: i32 = 800;
const _: () = assert!(AROUND % CELL == 0);
/// How likely one is planned in a cell in the farthest north, and between which latitudes that goes up from nothing. Where the
/// ground doesn't fit, there's none after all.
const MOST: f32 = 0.9;
const NORTH: [f32; 2] = [0.15, 0.95];
/// How many places in a cell are tried. Most aren't by a hillside, which is quickly told.
const TRIES: usize = 150;
/// How far one reaches from its mouth, at most, along x and z.
const REACH: i32 = 96;

pub struct Mine {
    /// Where to stand in front of it, and where it goes into the hill.
    pub door: IVec3,
    pub mouth: IVec3,
    /// The top of its chimney, which lets the smoke of the forges out.
    pub chimney: IVec3,
    /// Whether it goes down from a house, and not into a hillside.
    pub is_house: bool,
    /// What it's made of, by x and z, with the air in it.
    blocks: HashMap<(i32, i32), Vec<(i32, Block)>>,
    /// The middle of each room, on its floor, and what it is.
    pub rooms: Vec<(&'static str, IVec3)>,
}

/// How likely one is planned in a cell with its middle at this z.
fn chance(z: i32) -> f32 {
    MOST * smoothstep(NORTH[0], NORTH[1], -latitude(z as f32))
}

/// Those that may reach into a square, given its lowest corner and its width. Each stays in its own cell.
pub fn near(seed: u32, x: i32, z: i32, width: i32) -> Vec<Arc<Mine>> {
    let cells = |v: i32| v.div_euclid(CELL)..=(v + width - 1).div_euclid(CELL);
    cells(x).flat_map(|cx| cells(z).map(move |cz| (cx, cz))).filter_map(|(cx, cz)| in_cell(seed, cx, cz)).collect()
}

/// Whether what grows here would be in the way of its mouth.
pub(crate) fn stands_at(seed: u32, x: i32, z: i32) -> bool {
    let is_close = |mouth: IVec2| (mouth - IVec2::new(x, z)).abs().max_element() <= CLEAR;
    let cell = IVec2::new(x, z).div_euclid(IVec2::splat(CELL));
    // All trees ask this, and it takes long to plan a mine: so only where its mouth may be.
    has_luck(seed, cell * CELL)
        && mouths(seed, cell * CELL).any(|(at, _)| is_close(at) && WayIn::find(seed, at).is_some())
        && in_cell(seed, cell.x, cell.y).is_some_and(|mine| is_close(mine.mouth.xz()))
}

/// Whether there's one in a cell, if it has a place for it.
fn has_luck(seed: u32, corner: IVec2) -> bool {
    place_hash01(seed ^ 0x314E, corner.x, corner.y) < chance(corner.y + CELL / 2)
}

/// Where the mouth of the one in a cell may be, and the luck that the rest of it has there. The first that has a place for it is it.
fn mouths(seed: u32, corner: IVec2) -> impl Iterator<Item = (IVec2, Random)> {
    let mut random = Random(place_hash(seed ^ 0x314F, corner.x, corner.y));
    (0..TRIES).map(move |_| {
        let mut along = || random.between(REACH as f32, (CELL - REACH) as f32) as i32;
        let at = corner + IVec2::new(along(), along());
        (at, random.clone())
    })
}

/// The one in a cell, if there is one. Finding out takes a while, so all threads share it.
fn in_cell(seed: u32, cell_x: i32, cell_z: i32) -> Option<Arc<Mine>> {
    let corner = IVec2::new(cell_x, cell_z) * CELL;
    // Most of the world has none, so that's told first.
    if !has_luck(seed, corner) {
        return None;
    }
    const MOST_KEPT: usize = 32;
    type Found = HashMap<(u32, i32, i32), Arc<OnceLock<Option<Arc<Mine>>>>>;
    static FOUND: Mutex<Option<Found>> = Mutex::new(None);
    let slot = {
        let mut found = FOUND.lock().unwrap();
        let found = found.get_or_insert_default();
        if found.len() > MOST_KEPT {
            found.clear();
        }
        found.entry((seed, cell_x, cell_z)).or_default().clone()
    };
    let find = || {
        let laps = torus::laps(corner.x, corner.y);
        if laps != IVec2::ZERO {
            let there = in_cell(seed, cell_x - laps.x / CELL, cell_z - laps.y / CELL)?;
            return Some(Arc::new(there.moved(laps)));
        }
        mouths(seed, corner).find_map(|(at, random)| build(seed, at, random).map(Arc::new))
    };
    slot.get_or_init(find).clone()
}

impl Mine {
    /// How it's seen from some other way around the world.
    fn moved(&self, by: IVec2) -> Self {
        let by3 = IVec3::new(by.x, 0, by.y);
        let blocks = self.blocks.iter().map(|(&(x, z), column)| ((x + by.x, z + by.y), column.clone()));
        let [door, mouth, chimney] = [self.door, self.mouth, self.chimney].map(|p| p + by3);
        let rooms = self.rooms.iter().map(|&(name, p)| (name, p + by3)).collect();
        Self { door, mouth, chimney, is_house: self.is_house, blocks: blocks.collect(), rooms }
    }

    /// Put what's in a chunk of it there. `tops` are how high the ground is in each column, which is as high as its roof or
    /// floor under the sky after that.
    pub(crate) fn lay(&self, chunk: &mut Chunk, pos: ChunkPos, tops: &mut [i32]) {
        for (cx, cz) in all_columns() {
            let Some(column) = self.blocks.get(&(pos.x * SIZE + cx, pos.z * SIZE + cz)) else { continue };
            column.iter().for_each(|&(y, block)| chunk.lay(cx, y, cz, block));
            let top = &mut tops[(cx * SIZE + cz) as usize];
            while *top > 0 && !chunk.get(cx, *top, cz).is_solid() {
                *top -= 1;
            }
        }
    }

    /// Whether a tree there would be in the way of its chimney, or stand on it.
    pub(crate) fn has_chimney_at(&self, x: i32, z: i32) -> bool {
        (self.chimney.xz() - IVec2::new(x, z)).abs().max_element() <= 2
    }

    /// All that it's made of.
    pub fn blocks(&self) -> impl Iterator<Item = (IVec3, Block)> {
        self.blocks.iter().flat_map(|(&(x, z), column)| column.iter().map(move |&(y, b)| (IVec3::new(x, y, z), b)))
    }

    /// Where there are blocks like this.
    pub fn find(&self, is: impl Fn(Block) -> bool) -> Vec<IVec3> {
        let mut found: Vec<_> = self.blocks().filter(|c| is(c.1)).map(|c| c.0).collect();
        found.sort_by_key(|p| (p.x, p.y, p.z));
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boulders;
    use crate::chunks::generate_new;
    use crate::generate::bare_ground;
    use blocks::square;
    use std::sync::LazyLock;
    use taiga_matter::block::WAYS;
    use taiga_matter::hash::HashSet;

    /// Some in the far north.
    fn some() -> &'static [Arc<Mine>] {
        static SOME: LazyLock<Vec<Arc<Mine>>> = LazyLock::new(|| near(1, -3200, -8800, 2400));
        assert!(SOME.len() > 1, "{}", SOME.len());
        &SOME
    }

    #[test]
    fn there_are_more_the_farther_north_and_none_at_the_start_or_in_the_south() {
        let rows = [0, -2000, -4000, -6000, -8000].map(chance);
        assert!(rows[0] == 0.0 && rows[1..].is_sorted_by(|a, b| a < b), "{rows:?}");
        assert!([1000, 4000, 8000, 12_000].iter().all(|&z| chance(z) == 0.0));
        assert!(near(1, -1000, 0, 4000).is_empty());
        assert!(some().len() > 1, "{}", some().len());
    }

    #[test]
    fn each_is_the_same_from_the_other_way_around_the_world() {
        let mine = &some()[0];
        let there = near(1, mine.mouth.x + AROUND, mine.mouth.z, 1);
        let same = there.iter().find(|d| d.mouth == mine.mouth + IVec3::X * AROUND).expect("it's there too");
        assert_eq!(same.blocks.len(), mine.blocks.len());
    }

    /// All miners and rooms can be walked to from the mouth, up and down ladders too.
    #[test]
    fn all_of_one_can_be_walked_to_from_its_mouth() {
        for mine in some() {
            // What isn't its own is rock.
            let blocks: HashMap<_, _> = mine.blocks().collect();
            let is_open = |p: IVec3| blocks.get(&p).is_some_and(|b| !b.is_solid());
            let climbs = |p: IVec3| blocks.get(&p).is_some_and(|b| b.is_ladder());
            let stands = |p: IVec3| {
                is_open(p) && is_open(p + IVec3::Y) && (!is_open(p - IVec3::Y) || climbs(p) || climbs(p - IVec3::Y))
            };
            assert!(stands(mine.mouth), "{:?}", mine.mouth);
            let (mut seen, mut next) = (HashSet::from_iter([mine.mouth]), vec![mine.mouth]);
            while let Some(from) = next.pop() {
                let beside = WAYS.iter().flat_map(|way| [-1, 0, 1].map(|y| from + *way + IVec3::Y * y));
                for p in beside.chain([from + IVec3::Y, from - IVec3::Y]) {
                    if stands(p) && seen.insert(p) {
                        next.push(p);
                    }
                }
            }
            let bones = mine.find(Block::is_bone_heap);
            assert!(bones.len() >= 8, "{bones:?}");
            let chests = mine.find(Block::is_chest);
            let lost: Vec<_> = bones.iter().filter(|p| !seen.contains(p)).collect();
            assert!(lost.is_empty(), "{:?}: {lost:?} of {}, {:?}", mine.mouth, bones.len(), mine.rooms);
            // One can stand beside each chest, too.
            let by = |p: &IVec3| WAYS.iter().any(|way| (-1..=1).any(|y| seen.contains(&(*p + *way + IVec3::Y * y))));
            assert!(chests.len() >= 4 && chests.iter().all(by), "{:?}: {chests:?}", mine.mouth);
            let last = mine.rooms.iter().find(|r| r.0 == "last").unwrap().1;
            assert_eq!(chests.iter().filter(|p| (**p - last).abs().max_element() <= 10).count(), 3, "{:?}", mine.mouth);
            for (name, at) in &mine.rooms {
                let is_near = |p: &IVec3| (*p - *at).with_y(0).abs().max_element() <= 4 && (p.y - at.y).abs() < 12;
                assert!(seen.iter().any(is_near), "{:?}: {name} at {at}", mine.mouth);
            }
        }
    }

    #[test]
    fn there_is_one_heart_with_room_for_fires_and_one_chest_of_the_foreman() {
        for mine in some() {
            let hearts = mine.find(|b| b == Block::PaleHeart);
            assert!(hearts.len() == 1 && mine.find(|b| b == Block::ForemansChest).len() == 1, "{}", mine.mouth);
            let blocks: HashMap<_, _> = mine.blocks().collect();
            assert!(WAYS.iter().all(|&way| blocks[&(hearts[0] + way)] == Block::Air), "{}", mine.mouth);
        }
    }

    #[test]
    fn they_are_not_all_alike() {
        let counts: HashSet<_> = some().iter().map(|mine| mine.rooms.len()).collect();
        assert!(counts.len() > 1, "{counts:?}");
        for mine in some() {
            let low = mine.rooms.iter().min_by_key(|r| r.1.y).unwrap();
            let names: HashSet<_> = mine.rooms.iter().map(|r| r.0).collect();
            assert!(mine.mouth.y - low.1.y > 20 && names.len() > 5, "{:?}", mine.rooms);
            let last = mine.rooms.iter().find(|r| r.0 == "last").unwrap();
            assert!(last.1.y < mine.mouth.y - 20, "{:?}", mine.rooms);
        }
    }

    #[test]
    fn the_hill_has_no_little_steps_by_the_roof_of_the_way_in() {
        for mine in some() {
            if mine.is_house {
                continue;
            }
            let way = (mine.mouth - mine.door).signum().xz();
            let roof = mine.mouth.y + links::HIGH;
            for (along, aside) in (0..=way_in::LEVEL).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
                let at = mine.mouth.xz() + way * along + way.perp() * aside;
                let hill = bare_ground(1, at.x, at.y);
                let blocks = mine.blocks.get(&(at.x, at.y)).map_or(&[][..], |b| b);
                let is_cut = (roof + 1..=hill).all(|y| blocks.contains(&(y, Block::Air)));
                assert!(is_cut || hill > roof + way_in::STEPS, "{at} {hill} {roof}");
            }
        }
    }

    #[test]
    fn what_they_smelted_and_what_they_did_not_get_to_is_still_there() {
        for mine in some() {
            let count = |is: fn(Block) -> bool| mine.find(is).len();
            let stacks = count(|b| b.ingots().is_some());
            let nuggets = count(|b| matches!(b, Block::IronNugget | Block::CopperNugget));
            assert!(stacks == 3 && nuggets >= 2, "{}: {stacks} {nuggets}", mine.mouth);
        }
    }

    #[test]
    fn trees_keep_away_from_its_mouth_and_only_there() {
        for mouth in some().iter().map(|mine| mine.mouth) {
            let stands = |off: i32| stands_at(1, mouth.x + off, mouth.z - off);
            assert!(stands(0) && stands(CLEAR) && !stands(CLEAR + 1), "{mouth}");
        }
    }

    #[test]
    fn smoke_gets_out_through_the_chimney_and_no_snow_gets_in() {
        for mine in some() {
            let blocks: HashMap<_, _> = mine.blocks().collect();
            let top = mine.chimney;
            let smelter = mine.rooms.iter().find(|r| r.0 == "smelter").unwrap().1;
            let shaft = (smelter.y + 3..=top.y).map(|y| IVec3::new(top.x, y, top.z));
            assert!(shaft.clone().count() > 3 && shaft.clone().all(|p| blocks[&p] == Block::Air), "{top}");
            assert!(WAYS.iter().all(|&way| blocks[&(top + way)] == Block::Air) && blocks[&(top + IVec3::Y)].is_slab());
            assert!(top.y > bare_ground(1, top.x, top.z), "{top}");
            assert!(square(top.xz(), 2).all(|p| boulders::at(1, p.x, p.y).is_none()), "{top}");
        }
    }

    #[test]
    fn it_is_in_the_land_with_nothing_in_the_way_in() {
        let mine = &some()[0];
        let IVec3 { x, y, z } = mine.mouth;
        let pos = ChunkPos::of_block(x, z);
        let chunk = generate_new(1, pos);
        let column = |y| chunk.get(x - pos.x * SIZE, y, z - pos.z * SIZE);
        assert!((y..y + links::HIGH).all(|y| !column(y).is_solid()) && column(y - 1).is_solid(), "{:?}", mine.mouth);
    }

    #[test]
    fn each_has_a_forge_and_beds() {
        for mine in some() {
            let has = |block: Block| !mine.find(|b| b == block).is_empty();
            assert!([Block::Bellows, Block::Cast, Block::Retort, Block::Pot].into_iter().all(has), "{:?}", mine.mouth);
            assert!(!mine.find(|b| b.bed().is_some()).is_empty(), "{:?}", mine.mouth);
        }
    }
}
