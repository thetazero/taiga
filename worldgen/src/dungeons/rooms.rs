//! The rooms of a dungeon, whatever's in them: how big and how deep each is, where it can be, where its doorways can be, and who
//! lies in it. What they're like is up to the kinds of each dungeon, see `Style`.

use super::builder::near_last;
use super::{Site, Style};
use crate::blocks::{Blocks, between};
use glam::{IVec2, IVec3};
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::noise::Random;

/// How far apart pillars are where a roof is too wide to hold without: rock reaches 8 blocks.
const PILLARS: i32 = 6;
/// How many are in one room at most, but for the last.
const MOST: usize = 7;

/// A way into a room: the first cell outside of it, in the middle of the passage, on its floor, and the way out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Door {
    pub at: IVec3,
    pub way: IVec3,
}

/// What its walls are.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Walls {
    Bricks,
    Wood,
    Rock,
    Basalt,
}

pub(crate) struct Kind {
    pub name: &'static str,
    /// The least and the most of how wide, high and long it is inside.
    pub size: [IVec3; 2],
    /// How deep it is, from 0 at the top of the dungeon to 1 at its bottom.
    pub deep: [f32; 2],
    /// Whether each dungeon has one, and how many more there are at most.
    pub needed: bool,
    pub more: usize,
    /// The fewest and the most chests there are in it.
    pub chests: [i32; 2],
    /// How many lie dead in it, where that isn't by how deep and how big it is.
    pub dead: Option<i32>,
    pub walls: Walls,
    /// Whether it has a chimney over its middle.
    pub smokes: bool,
    /// Whether it's under the open sky, where no rock has to be over it.
    pub is_open: bool,
    /// Where one could be, given those that are there already, how big it is, and how often it was tried.
    pub place: fn(&Site, &[Room], IVec3, i32, &mut Random) -> Spot,
    pub door: fn(&Room, &mut Random) -> Door,
    /// Dig it out, and then, once all ways in are there, put things in it.
    pub dig: fn(&mut Blocks, &Room),
    pub fill: fn(&mut Blocks, &Room),
}

/// One with nothing special about it, for a row to start from.
pub(crate) const fn kind(
    name: &'static str,
    size: [IVec3; 2],
    deep: [f32; 2],
    walls: Walls,
    dig: fn(&mut Blocks, &Room),
) -> Kind {
    let (needed, more, chests, dead, smokes, is_open) = (false, 1, [0, 0], None, false, false);
    let (place, door, fill) = (near_last, any_door, (|_, _| ()) as fn(&mut Blocks, &Room));
    Kind { name, size, deep, needed, more, chests, dead, walls, smokes, is_open, place, door, dig, fill }
}

pub(crate) const fn size(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}

/// Where a room is, without how high that is.
pub(crate) struct Spot {
    /// Its lowest corner, and how big it is.
    pub low: IVec3,
    pub size: IVec3,
    /// The way it goes, for those that aren't alike on all sides.
    pub way: IVec3,
}

pub(crate) struct Room {
    pub kind: &'static Kind,
    /// The lowest corner of what's inside, and how big that is.
    pub low: IVec3,
    pub size: IVec3,
    pub way: IVec3,
    pub deep: f32,
}

impl Room {
    pub fn middle(&self) -> IVec3 {
        self.low + (self.size / 2).with_y(0)
    }

    pub fn dig(&self, blocks: &mut Blocks) {
        (self.kind.dig)(blocks, self);
    }

    pub fn fill(&self, blocks: &mut Blocks, style: &Style) {
        self.put_chests(blocks);
        // First, or some would lie on top of things.
        self.put_dead(blocks, style);
        (self.kind.fill)(blocks, self);
    }

    /// Whether a cell is in it, or in its walls, its floor or its roof.
    pub fn has(&self, p: IVec3) -> bool {
        (p - self.low).cmpge(IVec3::NEG_ONE).all() && (p - self.low).cmple(self.size).all()
    }

    /// Every cell inside, with walls, floor and roof around it, from its lowest corner.
    pub fn cells(&self, around: i32) -> impl Iterator<Item = IVec3> + use<> {
        let to = self.size + around;
        (-around..to.x)
            .flat_map(move |x| (-around..to.y).flat_map(move |y| (-around..to.z).map(move |z| size(x, y, z))))
    }

    /// How far a cell is from the nearest wall: 0 beside it.
    pub fn from_wall(&self, off: IVec3) -> i32 {
        let far = off.min(self.size - 1 - off);
        far.x.min(far.z)
    }

    /// Those beside a long wall, on the floor, with the way to that wall. They go around it.
    pub fn along_walls(&self) -> Vec<(IVec3, IVec3)> {
        WAYS.iter().flat_map(|&way| self.beside(way).into_iter().map(move |p| (p, way))).collect()
    }

    /// The floor beside one wall, without the corners.
    pub fn beside(&self, way: IVec3) -> Vec<IVec3> {
        let long = if way.x == 0 { self.size.x } else { self.size.z };
        (1..long - 1)
            .map(|k| {
                let along = if way.x == 0 { size(k, 0, 0) } else { size(0, 0, k) };
                let out = (self.size - 1) * way.max(IVec3::ZERO);
                self.low + along + out
            })
            .collect()
    }

    /// Beside a wall, on whatever floor is there.
    fn put_chests(&self, blocks: &mut Blocks) {
        let [least, most] = self.kind.chests;
        let count = blocks.pick(least, most);
        let mut left = count;
        let all = self.along_walls();
        for _ in 0..count * 40 {
            let (p, _) = all[blocks.pick(0, all.len() as i32 - 1) as usize];
            let into = (self.middle() - p).with_y(0).signum() * blocks.pick(0, 3);
            let floor = (0..self.size.y).map(|y| p + into + IVec3::Y * y).find(|&p| blocks.is_air(p));
            // Between two walls, it would close the way past it.
            let is_open = |p: IVec3| {
                let is_free = |way: IVec3| blocks.is_air(p + way) || blocks.is_air(p - way);
                let is_on_chest = blocks.all.get(&(p - IVec3::Y)).is_some_and(|b| b.is_chest());
                is_free(IVec3::X) && is_free(IVec3::Z) && !is_on_chest
            };
            let place = floor.filter(|&p| is_open(p));
            if left > 0 && place.is_some_and(|p| blocks.put(p, Block::OldChest)) {
                left -= 1;
            }
        }
    }

    fn put_dead(&self, blocks: &mut Blocks, style: &Style) {
        let count = dead(self.size.x * self.size.z, self.deep, style.space);
        let count = self.kind.dead.map_or(count, |count| count as f32);
        // Nobody waits in a corner that one only sees from the inside, and seldom two in the same place.
        let mut left = count.floor() as usize + usize::from(blocks.is_lucky(count.fract()));
        for _ in 0..left * 12 {
            if left == 0 {
                break;
            }
            let at = [self.size.x, self.size.z].map(|long| blocks.pick(1, long - 2));
            // Up on a gallery, too, from where they jump down on whoever comes in.
            let column = (0..self.size.y).map(|y| self.low + size(at[0], y, at[1]));
            let floors: Vec<_> = column.filter(|p| blocks.is_air(*p) && !blocks.is_air(*p - IVec3::Y)).collect();
            if !floors.is_empty() {
                let p = floors[blocks.pick(0, floors.len() as i32 - 1) as usize];
                left -= usize::from((style.dead)(blocks, p));
            }
        }
    }
}

/// How many are in a room with this much floor, on average. The deeper, the more.
fn dead(floor: i32, deep: f32, space: [f32; 2]) -> f32 {
    let space = space[0] + (space[1] - space[0]) * deep;
    let most = if deep >= 1.0 { MOST + 2 } else { MOST };
    (floor as f32 / space).min(most as f32)
}

pub(crate) fn door_at(room: &Room, random: &mut Random, up: i32) -> Door {
    let way = WAYS[between(random, 0, 3) as usize];
    let long = if way.x == 0 { room.size.x } else { room.size.z };
    let k = between(random, 2, long - 3);
    let along = if way.x == 0 { size(k, up, 0) } else { size(0, up, k) };
    let out = way.max(IVec3::ZERO) * (room.size - 1) + way;
    Door { at: room.low + along + out, way }
}

fn any_door(room: &Room, random: &mut Random) -> Door {
    door_at(room, random, 0)
}

/// Dig out what this holds for, by how far it is from the lowest corner, with rock for a floor.
pub(crate) fn hollow(blocks: &mut Blocks, room: &Room, is: impl Fn(IVec3) -> bool) {
    for off in room.cells(0).filter(|off| is(*off)) {
        blocks.hollow(room.low + off);
        if off.y == 0 || !is(off - IVec3::Y) {
            blocks.floor(room.low + off - IVec3::Y, Block::Stone);
        }
    }
}

/// Whether there's a pillar left standing in a roof that's too wide.
pub(crate) fn is_pillar(size: IVec3, off: IVec3) -> bool {
    let is_on = |k: i32, long: i32| {
        // In the middle between walls, or evenly from there.
        let count = (long - 2) / (PILLARS + 2);
        (1..=count).any(|i| (k - long * i / (count + 1)).abs() * 2 < 2 && long > 2 * PILLARS)
    };
    is_on(off.x, size.x) && is_on(off.z, size.z)
}

/// How much rock was left at the walls there, so that they aren't straight: a few blocks at a time are the same.
pub(crate) fn ragged(seed: u32, p: IVec2) -> i32 {
    const LONG: i32 = 3;
    let at = p.div_euclid(IVec2::splat(LONG));
    (taiga_matter::noise::hash01(seed ^ 0x57E9, at.x, at.y) * 3.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_more_dead_the_deeper_and_the_bigger_it_is() {
        let by_depth = [0.0, 0.3, 0.6, 1.0].map(|deep| dead(100, deep, [130.0, 28.0]));
        assert!(by_depth.is_sorted_by(|a, b| a < b) && by_depth[0] < 1.0 && by_depth[3] > 3.0, "{by_depth:?}");
        assert!(dead(50, 0.5, [130.0, 28.0]) < dead(100, 0.5, [130.0, 28.0]));
        assert_eq!(dead(10_000, 0.9, [130.0, 28.0]), MOST as f32);
    }

    /// No part of a roof is farther than rock reaches from a wall or a pillar.
    #[test]
    fn pillars_hold_up_wide_roofs() {
        for [x, z] in [[15, 13], [17, 17], [21, 19], [25, 25], [27, 23]] {
            let room = size(x, 4, z);
            let holds = |p: IVec3| p.x < 0 || p.z < 0 || p.x >= x || p.z >= z || is_pillar(room, p);
            let all = (0..x).flat_map(|x| (0..z).map(move |z| size(x, 0, z)));
            let far = all.map(|p| {
                (0..20).find(|&far| {
                    (-far..=far).any(|dx| {
                        let dz = far - i32::abs(dx);
                        holds(p + size(dx, 0, dz)) || holds(p + size(dx, 0, -dz))
                    })
                })
            });
            assert!(far.max().flatten().unwrap() <= 8, "{x} {z}");
        }
    }
}
