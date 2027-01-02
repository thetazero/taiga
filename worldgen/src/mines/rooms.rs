//! The rooms there can be in a mine. Each kind is a row in `KINDS`, and knows only about itself: how big and how deep it is, where
//! doorways can be, and what's in it.

use crate::blocks::{Blocks, between, side_of, square, stairs_up};
use crate::dungeons::rooms::{self, Door, Kind, Room, Walls, door_at, hollow, is_pillar, ragged, size};
use glam::{IVec2, IVec3, Vec3Swizzles};
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::noise::Random;

const fn kind(name: &'static str, size: [IVec3; 2], deep: [f32; 2]) -> Kind {
    rooms::kind(name, size, deep, Walls::Bricks, build)
}

/// How high the benches of a quarry are, and how wide.
const BENCH: i32 = 2;
/// How high the gallery of a slot is over its floor.
pub(super) const GALLERY: i32 = 5;
/// How many blocks of floor there are for each miner at the top, and at the bottom.
pub(super) const SPACE: [f32; 2] = [130.0, 28.0];
/// How far apart lamps are where they dug.
const LAMPS: usize = 7;
/// How many nuggets they dropped in the smelter.
const NUGGETS: usize = 8;

pub(super) static KINDS: [Kind; 9] = [
    Kind { needed: true, fill: fill_hall, ..kind("hall", [size(7, 4, 7), size(11, 5, 11)], [0.0, 0.0]) },
    Kind {
        needed: true,
        more: 2,
        walls: Walls::Wood,
        chests: [0, 1],
        fill: fill_quarters,
        ..kind("quarters", [size(7, 4, 7), size(8, 4, 15)], [0.05, 0.5])
    },
    Kind { needed: true, more: 0, fill: fill_kitchen, ..kind("kitchen", [size(7, 4, 7), size(9, 4, 9)], [0.05, 0.4]) },
    Kind {
        needed: true,
        more: 0,
        // Any bigger, and it would be no room to smoke, which is what its chimney is for.
        smokes: true,
        fill: fill_smelter,
        ..kind("smelter", [size(9, 4, 9), size(11, 4, 11)], [0.1, 0.5])
    },
    Kind {
        needed: true,
        chests: [1, 2],
        fill: fill_stores,
        ..kind("stores", [size(7, 4, 7), size(8, 4, 13)], [0.2, 0.7])
    },
    Kind {
        more: 3,
        walls: Walls::Rock,
        dig: dig_stope,
        chests: [0, 1],
        fill: fill_dig,
        ..kind("stope", [size(15, 4, 13), size(27, 5, 23)], [0.3, 0.9])
    },
    Kind {
        more: 2,
        walls: Walls::Rock,
        door: door_of_slot,
        dig: dig_slot,
        chests: [0, 1],
        fill: fill_dig,
        ..kind("slot", [size(5, 10, 16), size(7, 14, 26)], [0.3, 0.9])
    },
    Kind {
        walls: Walls::Rock,
        door: door_of_quarry,
        dig: dig_quarry,
        chests: [0, 1],
        fill: fill_dig,
        ..kind("quarry", [size(17, 12, 17), size(25, 16, 25)], [0.4, 0.8])
    },
    Kind {
        needed: true,
        more: 0,
        walls: Walls::Rock,
        door: door_of_last,
        dig: dig_last,
        // Besides the foreman's.
        chests: [2, 2],
        fill: fill_last,
        ..kind("last", [size(13, 6, 13), size(17, 8, 17)], [1.0, 1.0])
    },
];

/// At either end, or up on the gallery, which is along its western wall.
fn door_of_slot(room: &Room, random: &mut Random) -> Door {
    let up = between(random, 0, 1) * GALLERY;
    let way = if random.next() < 0.5 { IVec3::Z } else { IVec3::NEG_Z };
    let z = if way == IVec3::Z { room.size.z } else { -1 };
    let x = if up > 0 { 1 } else { room.size.x / 2 };
    Door { at: room.low + size(x, up, z), way }
}

/// Onto the rim, which is higher than the middle.
fn door_of_last(room: &Room, random: &mut Random) -> Door {
    door_at(room, random, 1)
}

/// On the bench at the top.
fn door_of_quarry(room: &Room, random: &mut Random) -> Door {
    door_at(room, random, quarry_deep(room.size))
}

/// Walls, a floor and a roof, with posts in the corners and along the walls that hold up beams.
fn build(blocks: &mut Blocks, room: &Room) {
    let is_wood = room.kind.walls == Walls::Wood;
    let across = if room.size.x <= room.size.z { IVec3::X } else { IVec3::Z };
    for off in room.cells(1) {
        let p = room.low + off;
        let is_in = off.cmpge(IVec3::ZERO).all() && off.cmplt(room.size).all();
        if !is_in {
            match off.y {
                -1 if is_wood => blocks.floor(p, Block::DeadPlanks),
                -1 => {
                    let bricks = blocks.bricks();
                    blocks.floor(p, bricks);
                }
                _ if is_wood && off.y == room.size.y => blocks.wall(p, Block::Stone),
                _ => {
                    let block = if is_wood { Block::DeadPlanks } else { blocks.bricks() };
                    blocks.wall(p, block);
                }
            }
            continue;
        }
        let (along, long) = if across == IVec3::X { (off.z, room.size.z) } else { (off.x, room.size.x) };
        let is_frame = along % 4 == 0 || along == long - 1;
        let is_beside = if across == IVec3::X { off.x % (room.size.x - 1) } else { off.z % (room.size.z - 1) } == 0;
        // Those between the corners would be in the way of beds and doorways.
        let is_post = is_beside && (along == 0 || along == long - 1);
        let block = match () {
            _ if is_frame && off.y == room.size.y - 1 => Block::DeadLog.turned(across),
            _ if is_post => Block::DeadLog,
            _ => Block::Air,
        };
        blocks.set(p, block);
    }
}

/// A wide, low hall where they dug out a whole seam. They left pillars of rock, with wood around them.
fn dig_stope(blocks: &mut Blocks, room: &Room) {
    let seed = blocks.seed;
    let is_in = |off: IVec3| {
        let left = ragged(seed, (room.low + off).xz());
        !is_pillar(room.size, off) && room.from_wall(off) >= left && (off.y < room.size.y - 1 || left == 0)
    };
    hollow(blocks, room, is_in);
    // Props beside each pillar.
    for off in room.cells(0).filter(|off| is_pillar(room.size, *off)) {
        for way in [IVec3::X, IVec3::NEG_X] {
            let p = room.low + off + way;
            if blocks.is_air(p) {
                blocks.set(p, Block::DeadLog);
            }
        }
    }
}

/// A steep seam that they dug out from the bottom to the top: narrow, and high, with a gallery of planks along one wall, bridges
/// over to the other, and a ladder.
fn dig_slot(blocks: &mut Blocks, room: &Room) {
    let seed = blocks.seed;
    let is_in = |off: IVec3| {
        // It's narrower at the top, so there are no ledges.
        let left = ragged(seed, IVec2::new(room.low.x, room.low.z + off.z));
        let is_side = off.x == room.size.x - 1 && left > 0 && off.y > GALLERY + 3 - left;
        !is_side && !(off.y == room.size.y - 1 && ragged(seed, (room.low + off).xz()) > 0)
    };
    hollow(blocks, room, is_in);
    let (at, long) = (|x, y, z| room.low + size(x, y, z), room.size.z);
    for z in 0..long {
        for x in 0..=2 {
            blocks.set(at(x, GALLERY - 1, z), Block::DeadPlanks);
        }
        if z % 7 == 4 {
            (3..room.size.x).for_each(|x| blocks.set(at(x, GALLERY - 1, z), Block::DeadPlanks));
        }
        if z % 4 == 1 {
            (0..GALLERY - 1).for_each(|y| blocks.set(at(0, y, z), Block::DeadLog));
        }
    }
    // The ladder goes up through a hole in the planks.
    let foot = 3;
    for y in 0..GALLERY {
        blocks.wall(at(-1, y, foot), Block::Stone);
        blocks.set(at(0, y, foot), Block::DeadLadder.put_to(IVec3::NEG_X));
    }
}

fn quarry_deep(size: IVec3) -> i32 {
    let rings = (size.x.min(size.z) / 2 - 2) / 2;
    (rings * BENCH).min(size.y - 4)
}

/// How high the floor of a quarry is, this far from its walls. There are steps down its benches in the middle of its sides.
fn bench(size: IVec3, off: IVec3, from_wall: i32) -> i32 {
    let deep = quarry_deep(size);
    let is_steps = [(off.x, size.x), (off.z, size.z)].iter().any(|(k, long)| (k - long / 2).abs() <= 1);
    let down = if is_steps { from_wall - 1 } else { from_wall / 2 * BENCH };
    deep - down.clamp(0, deep)
}

/// A pit that goes down bench by bench, under a roof on pillars.
fn dig_quarry(blocks: &mut Blocks, room: &Room) {
    let is_in = |off: IVec3| !is_pillar(room.size, off) && off.y >= bench(room.size, off, room.from_wall(off));
    hollow(blocks, room, is_in);
    for off in room.cells(0).filter(|off| off.y == 0) {
        let from_wall = room.from_wall(off);
        let [here, up] = [from_wall, from_wall - 1].map(|d| bench(room.size, off, d.max(0)));
        let far = room.middle() - (room.low + off);
        // Only where it's plain which way is up.
        let way = if far.x.abs() <= 1 { IVec3::new(0, 0, -far.z.signum()) } else { IVec3::new(-far.x.signum(), 0, 0) };
        let is_steps = far.x.abs().min(far.z.abs()) <= 1 && up == here + 1;
        if is_steps && blocks.is_air(room.low + off + IVec3::Y * here) {
            blocks.set(room.low + off + IVec3::Y * here, stairs_up(Block::StoneStairs, way));
        }
    }
}

/// Round and rough, and higher in the middle, where the floor goes down.
fn dig_last(blocks: &mut Blocks, room: &Room) {
    let seed = blocks.seed;
    let half = room.size.x.min(room.size.z) / 2;
    let is_in = |off: IVec3| {
        let far = (off - room.size / 2).with_y(0);
        let out = far.length_squared() as f32;
        let edge = half as f32 + 0.4 - ragged(seed, (room.low + off).xz()) as f32 * 0.6;
        let roof = room.size.y as f32 * (1.0 - 0.6 * out / (half * half) as f32);
        out <= edge * edge && (off.y as f32) < roof.max(3.0) && !(off.y == 0 && far.abs().max_element() > 4)
    };
    hollow(blocks, room, is_in);
}

fn fill_hall(blocks: &mut Blocks, room: &Room) {
    let all = room.along_walls();
    for _ in 0..3 {
        let (p, way) = all[blocks.pick(0, all.len() as i32 - 1) as usize];
        blocks.table(p, 0.8);
        blocks.put(p - way, Block::DeadChair.put_to(-way));
    }
    for block in [Block::DeadPlanks, Block::DeadLog, Block::Gravel, Block::DeadCrate] {
        let (p, _) = all[blocks.pick(0, all.len() as i32 - 1) as usize];
        blocks.pile(p, block);
    }
    collapse(blocks, room, 0.4);
}

/// Beds along both long walls, a table between some, and a lamp.
fn fill_quarters(blocks: &mut Blocks, room: &Room) {
    let ways = if room.size.x <= room.size.z { [IVec3::X, IVec3::NEG_X] } else { [IVec3::Z, IVec3::NEG_Z] };
    for way in ways {
        for (i, head) in room.beside(way).into_iter().enumerate() {
            match i % 4 {
                0 | 2 => blocks.bed(head, way),
                1 if blocks.is_lucky(0.5) => blocks.table(head, 0.5),
                _ => (),
            }
        }
    }
    for p in room.beside(side_of(ways[0])) {
        if blocks.is_lucky(0.4) {
            blocks.put(p, Block::DeadCrate);
        }
    }
    collapse(blocks, room, 0.3);
}

fn fill_kitchen(blocks: &mut Blocks, room: &Room) {
    let middle = room.middle();
    blocks.table(middle, 1.0);
    blocks.put(middle + IVec3::Z, Block::DeadTable);
    for (off, back) in [(size(1, 0, 0), IVec3::X), (size(-1, 0, 1), IVec3::NEG_X), (size(1, 0, 1), IVec3::X)] {
        blocks.put(middle + off, Block::DeadChair.put_to(back));
    }
    let mut things = vec![Block::DeadCrate, Block::DeadPlanks, Block::DeadTable, Block::Campfire, Block::Pot];
    for (p, _) in room.along_walls().into_iter().step_by(2) {
        let Some(&block) = things.last() else { break };
        if blocks.put(p, block) {
            things.pop();
            if block == Block::Campfire {
                blocks.over(p + IVec3::Y, Block::DeadRack);
            }
        }
    }
}

/// Both forges work, and what they made is still there.
fn fill_smelter(blocks: &mut Blocks, room: &Room) {
    let at = room.middle();
    blocks.forge(at + size(2, 0, 2), -1, Block::Cast);
    blocks.forge(at + size(-2, 0, -2), 1, Block::Retort);
    blocks.light(at + size(-2, 0, 3));
    blocks.put_near(at + size(-2, 0, 2), Block::IronIngots12);
    blocks.put_near(at + size(-3, 0, 2), Block::CopperIngots12);
    blocks.put_near(at + size(3, 0, -2), Block::IronIngots12);
    blocks.pile(at + size(3, 0, -3), Block::Clay);
    for i in 0..NUGGETS {
        let off = size(blocks.pick(-3, 3), 0, blocks.pick(-3, 3));
        blocks.put_near(at + off, [Block::IronNugget, Block::CopperNugget][i % 2]);
    }
}

/// What they dug up last and never got to smelt, in heaps along the walls.
fn fill_stores(blocks: &mut Blocks, room: &Room) {
    const KEPT: [Block; 6] =
        [Block::IronOre, Block::CopperOre, Block::DeadPlanks, Block::DeadLog, Block::Clay, Block::DeadCrate];
    let mut block = KEPT[0];
    for (i, (p, _)) in room.along_walls().into_iter().enumerate() {
        if i % 3 == 0 {
            block = KEPT[(i / 3) % KEPT.len()];
        }
        if blocks.is_lucky(0.55) {
            blocks.pile(p, block);
        }
    }
    let middle = room.middle();
    blocks.light(middle + size(blocks_side(room), 0, 0));
}

fn blocks_side(room: &Room) -> i32 {
    room.size.x / 2 - 1
}

/// A lamp on whatever floor is highest in this column of a room.
fn light_top(blocks: &mut Blocks, room: &Room, x: i32, z: i32) {
    let mut ys = (0..room.size.y).rev().map(|y| room.low + size(x, y, z)).skip_while(|&p| !blocks.is_air(p));
    let lowest = ys.by_ref().take_while(|&p| blocks.is_air(p)).last();
    if let Some(p) = lowest {
        blocks.put(p, Block::PaleLantern);
    }
}

/// Where they dug: rubble, a few props, and lamps, so that one sees how big it is.
fn fill_dig(blocks: &mut Blocks, room: &Room) {
    for (x, z) in (0..room.size.x).step_by(LAMPS).flat_map(|x| (0..room.size.z).step_by(LAMPS).map(move |z| (x, z))) {
        let off = [blocks.pick(1, 3), blocks.pick(1, 3)];
        if blocks.is_lucky(0.8) {
            light_top(blocks, room, (x + off[0]).min(room.size.x - 2), (z + off[1]).min(room.size.z - 2));
        }
    }
    let floor = room.size.x * room.size.z;
    for _ in 0..floor / 70 {
        let off = size(blocks.pick(2, room.size.x - 3), 0, blocks.pick(2, room.size.z - 3));
        let Some(p) = (0..room.size.y).map(|y| room.low + off.with_y(y)).find(|&p| blocks.is_air(p)) else { continue };
        match blocks.pick(0, 2) {
            0 => blocks.pile(p, Block::DeadLog),
            _ => {
                let high = blocks.pick(1, 2);
                blocks.heap(p, high);
            }
        }
    }
}

/// What they dug for, with rubble and lamps at its corners. Its sides are free, for fires. The foreman's chest is right by it.
fn fill_last(blocks: &mut Blocks, room: &Room) {
    let at = room.middle();
    for off in square(IVec2::ZERO, 1) {
        let p = at + size(off.x, 0, off.y);
        if off.abs() == IVec2::ONE {
            blocks.set(p, Block::Gravel);
            blocks.set(p + IVec3::Y, Block::PaleLantern);
        } else {
            blocks.hollow(p);
        }
    }
    blocks.set(at, Block::PaleHeart);
    blocks.put_near(at + size(3, 0, 3), Block::ForemansChest);
    let far = room.size.x.min(room.size.z) / 2 - 3;
    for way in WAYS {
        let side = side_of(way);
        light_top(
            blocks,
            room,
            room.size.x / 2 + (way.x + side.x) * far * 3 / 4,
            room.size.z / 2 + (way.z + side.z) * far * 3 / 4,
        );
    }
}

/// This likely, a part of the roof came down: a hole in it by a wall, and what it was under that.
fn collapse(blocks: &mut Blocks, room: &Room, chance: f32) {
    if !blocks.is_lucky(chance) {
        return;
    }
    let all = room.along_walls();
    let (p, _) = all[blocks.pick(0, all.len() as i32 - 1) as usize];
    for off in square(IVec2::ZERO, 2).filter(|off| off.length_squared() < 5) {
        let roof = p + size(off.x, room.size.y, off.y);
        let is_inside = |p: IVec3| (p - room.low).cmpge(IVec3::ZERO).all() && (p - room.low).x < room.size.x;
        if is_inside(roof.with_y(room.low.y)) && (roof - room.low).z < room.size.z {
            blocks.hollow(roof - IVec3::Y);
            blocks.hollow(roof);
            if off.length_squared() < 2 {
                blocks.hollow(roof + IVec3::Y);
            }
        }
    }
    blocks.heap(p, 3);
}
