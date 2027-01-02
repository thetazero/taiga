//! The rooms there can be in a forge. Each kind is a row in `KINDS`, and knows only about itself: how big and how deep it is, where
//! doorways can be, and what's in it.

use crate::blocks::{Blocks, between, side_of, square};
use crate::dungeons::Site;
use crate::dungeons::rooms::{self, Door, Kind, Room, Spot, Walls, size};
use crate::volcanoes;
use glam::{IVec2, IVec3, Vec2, Vec3Swizzles};
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::noise::{Random, hash};

/// How high the passage at the gate is, and the air over the island and its bridge.
pub(super) const HIGH: i32 = 4;
/// How much rock is between a room and the pit, at least.
const WALL: f32 = 4.0;
/// How far the next room is from the last, at least.
const NEXT: f32 = 6.0;
/// How wide the island is, from its middle, and how far down it goes.
const ISLAND: i32 = 5;
const FOOT: i32 = 8;
/// How far the bridge goes into the wall of the pit, and how far from that it's over lava.
const INTO: i32 = 3;
const SHORE: i32 = 7;
/// How many planks of the bridge are gone, but for those in its middle.
const GONE: f32 = 0.3;

const fn kind(name: &'static str, size: [IVec3; 2], deep: [f32; 2]) -> Kind {
    Kind { place: by_pit, ..rooms::kind(name, size, deep, Walls::Basalt, build) }
}

pub(super) static KINDS: [Kind; 7] = [
    Kind { more: 2, chests: [0, 1], fill: fill_store, ..kind("store", [size(7, 4, 7), size(8, 4, 11)], [0.0, 0.7]) },
    Kind {
        needed: true,
        more: 2,
        chests: [0, 1],
        fill: fill_quarters,
        ..kind("quarters", [size(7, 4, 9), size(8, 4, 13)], [0.0, 0.5])
    },
    Kind {
        needed: true,
        more: 2,
        chests: [1, 1],
        dig: dig_smithy,
        fill: fill_smithy,
        ..kind("smithy", [size(9, 5, 9), size(11, 5, 11)], [0.1, 0.9])
    },
    Kind {
        needed: true,
        chests: [1, 2],
        dig: dig_hall,
        ..kind("hall", [size(11, 6, 15), size(13, 7, 19)], [0.2, 0.9])
    },
    Kind {
        needed: true,
        door: door_at_end,
        dig: dig_lavafall,
        chests: [1, 1],
        ..kind("lavafall", [size(9, 7, 13), size(11, 8, 15)], [0.3, 0.9])
    },
    Kind {
        needed: true,
        dig: dig_crucible,
        chests: [0, 1],
        fill: fill_crucible,
        ..kind("crucible", [size(11, 6, 11), size(13, 7, 13)], [0.3, 0.9])
    },
    Kind {
        needed: true,
        more: 0,
        dead: Some(0),
        is_open: true,
        place: in_pit,
        door: door_of_island,
        dig: dig_island,
        fill: fill_island,
        ..kind("island", [size(2 * ISLAND + 1, HIGH, 0); 2], [1.0, 1.0])
    },
];

/// The pit that a forge goes around: its middle, and how far its edge is from there.
fn pit(site: &Site) -> (IVec2, f32) {
    (site.middle, volcanoes::at(site.seed, site.middle.x, site.middle.y).map_or(0.0, |(v, _)| v.pit))
}

/// The four ways, from the one that's the most like this to the one that's the least.
fn nearest_ways(to: Vec2) -> [IVec3; 4] {
    let mut ways = WAYS;
    ways.sort_by(|a, b| b.xz().as_vec2().dot(to).total_cmp(&a.xz().as_vec2().dot(to)));
    ways
}

/// Farther around the pit than the last, always the same way around, and close to it. The more often it was tried, the farther.
fn by_pit(site: &Site, rooms: &[Room], size: IVec3, n: i32, random: &mut Random) -> Spot {
    let (middle, edge) = pit(site);
    let turns = if hash(site.seed ^ 0xF04F, middle.x, middle.y).is_multiple_of(2) { 1.0 } else { -1.0 };
    let half = size.x.max(size.z) as f32 / 2.0;
    let far = edge + WALL + half + random.between(0.0, 3.0 + n as f32 / 4.0);
    let (last, clear) = match rooms.last() {
        Some(room) => (room.middle(), room.size.x.max(room.size.z) as f32 / 2.0 + half + NEXT),
        None => (site.way_in.door.at, 0.0),
    };
    let last = (last.xz() - middle).as_vec2();
    let on = (clear + random.between(0.0, 5.0 + n as f32 / 2.0)) / far * turns;
    let to = Vec2::from_angle(on).rotate(last.normalize_or(Vec2::X));
    let way = nearest_ways(to)[usize::from(random.next() < 0.4)];
    let size = if way.x == 0 { size } else { IVec3::new(size.z, size.y, size.x) };
    let at = middle + (to * far).as_ivec2();
    Spot { low: IVec3::new(at.x, 0, at.y) - size / 2, size, way }
}

/// From the middle of the pit to its wall, on the side where the last room is, or else on another.
fn in_pit(site: &Site, rooms: &[Room], _: IVec3, n: i32, _: &mut Random) -> Spot {
    let (middle, edge) = pit(site);
    let last = rooms.last().map_or(Vec2::X, |room| (room.middle().xz() - middle).as_vec2());
    let way = nearest_ways(last)[n as usize % 4];
    let (middle, aside) = (IVec3::new(middle.x, 0, middle.y), side_of(way).abs() * ISLAND);
    let [back, front] = [middle - way * ISLAND, middle + way * (edge as i32 + INTO)];
    let low = back.min(front) - aside;
    Spot { low, size: back.max(front) + aside - low + IVec3::new(1, HIGH, 1), way }
}

/// The middle of the island, on its floor.
fn island(room: &Room) -> IVec3 {
    let back = if room.way.max_element() > 0 { room.low } else { room.low + (room.size - 1).with_y(0) };
    let along = room.way.abs();
    room.middle() * (IVec3::ONE - along) + (back + room.way * ISLAND) * along
}

/// How far the bridge goes from the middle of the island.
fn bridge(room: &Room) -> i32 {
    (room.size * room.way.abs()).element_sum() - ISLAND - 1
}

fn door_of_island(room: &Room, _: &mut Random) -> Door {
    Door { at: island(room) + room.way * (bridge(room) + 1), way: room.way }
}

/// Not in the sides, where the lava goes through.
fn door_at_end(room: &Room, random: &mut Random) -> Door {
    let way = if random.next() < 0.5 { room.way } else { -room.way };
    let wide = (room.size * side_of(way).abs()).element_sum();
    let out = if way.max_element() > 0 { room.size * way } else { way };
    let along = side_of(way).abs() * between(random, 2, wide - 3);
    Door { at: room.low + out + along, way }
}

/// Where a cell is from the middle of a room: along its way, and to the side.
fn from_middle(room: &Room, p: IVec3) -> IVec2 {
    let off = p - room.middle();
    IVec2::new(off.dot(room.way), off.dot(side_of(room.way)))
}

/// Walls, a floor and a roof of bricks, with lava in cracks in the roof.
fn build(blocks: &mut Blocks, room: &Room) {
    for off in room.cells(1) {
        let is_in = off.cmpge(IVec3::ZERO).all() && off.cmplt(room.size).all();
        if is_in {
            blocks.hollow(room.low + off);
        } else {
            blocks.wall(room.low + off, Block::BasaltBricks);
        }
    }
    let (at, by) = (room.middle() + IVec3::Y * room.size.y, room.size / 4);
    for (x, z) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
        let p = at + size(x * by.x, 0, z * by.z);
        blocks.set(p, Block::Lava);
        blocks.set(p + IVec3::Y, Block::Basalt);
    }
}

/// Two rows of fires on stumps.
fn dig_hall(blocks: &mut Blocks, room: &Room) {
    build(blocks, room);
    for p in room.cells(0).filter(|off| off.y == 0).map(|off| room.low + off) {
        let at = from_middle(room, p);
        if at.y.abs() == 3 && at.x.rem_euclid(4) == 2 && room.from_wall(p - room.low) > 1 {
            // Nothing stands on lava, or hangs from a roof.
            for (y, block) in [(0, Block::Obsidian), (1, Block::Obsidian), (2, Block::Lava)] {
                blocks.set(p + IVec3::Y * y, block);
            }
        }
    }
}

/// Lava comes out of one wall and runs through the floor to the other, with a bridge over it.
fn dig_lavafall(blocks: &mut Blocks, room: &Room) {
    build(blocks, room);
    for off in room.cells(0) {
        let p = room.low + off;
        let at = from_middle(room, p);
        if at.x.abs() > 1 {
            continue;
        }
        if off.y == 0 {
            blocks.set(p - IVec3::Y * 2, Block::Basalt);
            if at.y.abs() > 1 {
                blocks.set(p - IVec3::Y, Block::Lava);
            }
        }
        if off.dot(side_of(room.way).abs()) == 0 {
            blocks.set(p, Block::Lava);
        }
    }
}

/// A basin of lava in its floor, that they melted ore in, with a rim around it.
fn dig_crucible(blocks: &mut Blocks, room: &Room) {
    build(blocks, room);
    for off in square(IVec2::ZERO, 3) {
        let p = room.middle() + size(off.x, 0, off.y);
        if off.abs().max_element() < 3 {
            blocks.set(p - IVec3::Y, Block::Lava);
            blocks.set(p - IVec3::Y * 2, Block::Obsidian);
        } else if off.x != 0 && off.y != 0 {
            // But for a gap in each side.
            blocks.set(p, Block::Obsidian);
        }
    }
}

/// An island in the lake, and the bridge that goes there, on a pillar.
fn dig_island(blocks: &mut Blocks, room: &Room) {
    let (middle, way, aside) = (island(room), room.way, side_of(room.way));
    for off in square(IVec2::ZERO, ISLAND) {
        let far = off.as_vec2().length();
        if far >= ISLAND as f32 + 0.5 {
            continue;
        }
        let p = middle + size(off.x, 0, off.y);
        for down in 1..=FOOT {
            let is_rim = far > ISLAND as f32 - 0.7;
            let block = if is_rim || blocks.is_lucky(0.25) { Block::Obsidian } else { Block::Basalt };
            blocks.set(p - IVec3::Y * down, block);
        }
        (0..HIGH + 2).for_each(|y| blocks.hollow(p + IVec3::Y * y));
    }
    let long = bridge(room);
    for (n, side) in (ISLAND..=long).flat_map(|n| (-1..=1).map(move |side| (n, side))) {
        let p = middle + way * n + aside * side;
        let is_over_lava = n < long - INTO - SHORE;
        if side == 0 || !is_over_lava || !blocks.is_lucky(GONE) {
            blocks.set(p - IVec3::Y, Block::BasaltBricks);
        }
        (0..HIGH).for_each(|y| blocks.hollow(p + IVec3::Y * y));
    }
    let pillar = middle + way * ((ISLAND + long - INTO - SHORE) / 2);
    (2..=FOOT).for_each(|down| blocks.set(pillar - IVec3::Y * down, Block::Obsidian));
}

/// With two forges, which are there before anything else is put into it. Nothing is put on top of them.
fn dig_smithy(blocks: &mut Blocks, room: &Room) {
    build(blocks, room);
    for (side, holds) in [(1, Block::Cast), (-1, Block::Retort)] {
        let fire = room.middle() + size(2, 0, 2) * side;
        blocks.forge(fire, -side, holds);
        blocks.kept.extend(square(fire.xz(), 1).map(|at| IVec3::new(at.x, fire.y + 2, at.y)));
    }
}

/// What they made, and an anvil: a block of obsidian to strike on.
fn fill_smithy(blocks: &mut Blocks, room: &Room) {
    let at = room.middle();
    blocks.put(at, Block::Obsidian);
    blocks.put_near(at + size(-3, 0, 2), Block::CopperIngots12);
    blocks.put_near(at + size(3, 0, -2), Block::IronIngots12);
}

/// Where they slept, along both sides.
fn fill_quarters(blocks: &mut Blocks, room: &Room) {
    for way in [side_of(room.way), -side_of(room.way)] {
        for (i, head) in room.beside(way).into_iter().enumerate() {
            match i % 4 {
                0 | 2 => blocks.bed(head, way),
                1 if blocks.is_lucky(0.3) => blocks.table(head, 0.0),
                _ => (),
            }
        }
    }
}

fn fill_crucible(blocks: &mut Blocks, room: &Room) {
    let all = room.along_walls();
    for what in [Block::IronIngots12, Block::CopperIngots12] {
        let (p, _) = all[blocks.pick(0, all.len() as i32 - 1) as usize];
        blocks.pile(p, what);
    }
}

/// Ingots, and crates to put them in, along the walls.
fn fill_store(blocks: &mut Blocks, room: &Room) {
    for (p, _) in room.along_walls() {
        match blocks.pick(0, 5) {
            0 => blocks.pile(p, Block::CopperIngots12),
            1 => blocks.pile(p, Block::IronIngots12),
            2 | 3 => blocks.pile(p, Block::StoneCrate),
            _ => (),
        }
    }
}

/// The ember heart on a block, between four fires. What they made with it is behind it, and a chest.
fn fill_island(blocks: &mut Blocks, room: &Room) {
    let (middle, way, aside) = (island(room), room.way, side_of(room.way));
    blocks.set(middle, Block::Obsidian);
    blocks.set(middle + IVec3::Y, Block::EmberHeart);
    for (x, z) in [(-3, -3), (-3, 3), (3, -3), (3, 3)] {
        let p = middle + size(x, 0, z);
        (0..3).for_each(|y| blocks.set(p + IVec3::Y * y, if y == 2 { Block::Lava } else { Block::Obsidian }));
    }
    let behind = middle - way * 3;
    blocks.set(behind, Block::BasaltBricks);
    blocks.set(behind + IVec3::Y, Block::EmberLantern);
    blocks.put(middle - way * 2 + aside * 2, Block::ForemansChest);
    for side in [-2, 2] {
        blocks.put(middle + way + aside * side, Block::AshHeap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forges::STYLE;
    use taiga_matter::hash::{HashMap, HashSet};

    /// A room of a kind by itself, of this size, going this way.
    fn made(name: &str, size: IVec3, way: IVec3, seed: u32) -> Blocks {
        let kind = KINDS.iter().find(|kind| kind.name == name).unwrap();
        let room = Room { kind, low: IVec3::new(0, 50, 0), size, way, deep: 0.5 };
        let mut blocks = Blocks { seed, random: Random(seed), all: HashMap::default(), kept: HashSet::default() };
        room.dig(&mut blocks);
        room.fill(&mut blocks, &STYLE);
        blocks
    }

    #[test]
    fn lava_falls_down_one_wall_however_wide_the_room_is() {
        for (wide, way) in (9..=11).flat_map(|wide| WAYS.map(|way| (wide, way))) {
            let size = if way.x == 0 { size(wide, 7, 13) } else { size(13, 7, wide) };
            let blocks = made("lavafall", size, way, 1);
            // Not what's in the floor and the roof.
            let falls = blocks.all.iter().filter(|(p, b)| b.is_lava() && (50..57).contains(&p.y));
            assert_eq!(falls.count(), 3 * 7, "{wide} {way}");
        }
    }

    #[test]
    fn a_smithy_keeps_its_chest_and_both_forges() {
        for seed in 0..200 {
            let blocks = made("smithy", size(9, 5, 9), IVec3::Z, seed * 1000);
            let count = |is: fn(Block) -> bool| blocks.all.values().filter(|b| is(**b)).count();
            let [chests, fires] = [count(Block::is_chest), count(|b| b == Block::Campfire)];
            assert!(chests == 1 && fires == 2, "{seed}: {chests} {fires}");
        }
    }
}
