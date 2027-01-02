//! Old mines, in hillsides. There are none where players start, and the farther north, the more there are.
//!
//! They're planned and built like all dungeons, see `dungeons`. A new kind of room is only a row in `rooms.rs`, and a new kind of
//! way is one in `links.rs`.
//!
//! What's in them is only blocks, like all of the land. A miner rises from each heap of bones. New ones only come from the pale
//! heart in the last room, which is a block too: see `sim/src/hearts.rs`.

mod links;
mod rooms;
mod way_in;

use crate::blocks::{Blocks, between};
use crate::dungeons::builder::pick_rooms;
use crate::dungeons::links::{End, HALF, HIGH};
use crate::dungeons::rooms::Walls;
use crate::dungeons::{Dungeon, Plan, Site, Space, Style};
use glam::{IVec2, IVec3, Vec3Swizzles};
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock};
use taiga_matter::hash::{HashMap, HashSet};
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
/// How many rooms there are: some mines are small, and few are huge.
const COUNT: [i32; 2] = [7, 17];
/// How much deeper than the mouth the first room is, how much deeper than that the last is for each room there is, and the lowest
/// it can be.
const FIRST: i32 = 10;
const DEEPER: f32 = 3.2;
const LOWEST: i32 = 12;
/// How many tunnels end where they stopped digging.
const ENDS: [i32; 2] = [2, 5];

static STYLE: Style = Style {
    rooms: &rooms::KINDS,
    links: &links::KINDS,
    leave: links::add_things,
    dead: Blocks::miner,
    space: rooms::SPACE,
    climbs: true,
};

pub struct Mine {
    /// Where to stand in front of it, and where it goes into the hill.
    pub door: IVec3,
    pub mouth: IVec3,
    /// The top of its chimney, which lets the smoke of the forges out.
    pub chimney: IVec3,
    /// Whether it goes down from a house, and not into a hillside.
    pub is_house: bool,
    dungeon: Dungeon,
}

impl Deref for Mine {
    type Target = Dungeon;

    fn deref(&self) -> &Dungeon {
        &self.dungeon
    }
}

/// The mine with its mouth there, if there's a place for one.
fn build(seed: u32, mouth: IVec2, mut random: Random) -> Option<Mine> {
    let way_in = WayIn::find(seed, mouth)?;
    let end = End { door: way_in.end(), walls: Walls::Wood, deep: 0.0 };
    let from = way_in.cell(-6, 0, way_in.ground);
    // The walls of a house are farther out.
    let around = IVec3::new(HALF + 2, 1, HALF + 2);
    let taken =
        vec![Space { low: from.min(end.door.at) - around, high: from.max(end.door.at) + around + IVec3::Y * HIGH }];
    // The lower of two, so that there are more small ones.
    let count = between(&mut random, COUNT[0], COUNT[1]).min(between(&mut random, COUNT[0], COUNT[1]));
    let picked = pick_rooms(&rooms::KINDS, count as usize, &mut random);
    let top = way_in.ground + 1 - FIRST;
    let bottom = (top - (DEEPER * picked.len() as f32) as i32).max(LOWEST);
    let site = Site { seed, style: &STYLE, middle: mouth, reach: REACH, way_in: end, taken, top, bottom };
    let mut plan = Plan::new(site, picked, random)?;
    let ends = between(&mut plan.random, ENDS[0], ENDS[1]);
    plan.add_ends(ends);

    let random = plan.random.clone();
    let mut blocks = Blocks { seed, random, all: HashMap::default(), kept: HashSet::default() };
    plan.dig(&mut blocks);
    way_in.build(&mut blocks);
    let [smelter, chimney] = plan.smoke()?;
    blocks.chimney(smelter + IVec3::Y, chimney.y);
    blocks.hollow(smelter);
    plan.fill(&mut blocks);
    let [door, mouth] = [-3, 0].map(|along| way_in.cell(along, 0, way_in.ground + 1));
    Some(Mine { door, mouth, chimney, is_house: way_in.is_house, dungeon: Dungeon::new(&plan, blocks) })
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
        let [door, mouth, chimney] = [self.door, self.mouth, self.chimney].map(|p| p + by3);
        Self { door, mouth, chimney, is_house: self.is_house, dungeon: self.dungeon.moved(by) }
    }

    /// Whether a tree there would be in the way of its chimney, or stand on it.
    pub(crate) fn has_chimney_at(&self, x: i32, z: i32) -> bool {
        (self.chimney.xz() - IVec2::new(x, z)).abs().max_element() <= 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::square;
    use crate::boulders;
    use crate::chunks::generate_new;
    use crate::generate::bare_ground;
    use std::sync::LazyLock;
    use taiga_matter::Block;
    use taiga_matter::block::WAYS;
    use taiga_matter::chunk::{ChunkPos, SIZE};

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
        assert_eq!(same.blocks().count(), mine.blocks().count());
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
            let roof = mine.mouth.y + HIGH;
            for (along, aside) in (0..=way_in::LEVEL).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
                let at = mine.mouth.xz() + way * along + way.perp() * aside;
                let hill = bare_ground(1, at.x, at.y);
                let blocks = mine.column(at);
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
        assert!((y..y + HIGH).all(|y| !column(y).is_solid()) && column(y - 1).is_solid(), "{:?}", mine.mouth);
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
