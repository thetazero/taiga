//! The ways between rooms. Each kind is a row in `KINDS`, and knows only where it goes along and what's at its two ends.

use super::blocks::{Blocks, between, rails_along, side_of, stairs_up};
use super::rooms::{Door, Walls};
use glam::IVec3;
use taiga_matter::Block;
use taiga_matter::noise::Random;

/// How high they are, and how far out from their middle: three wide.
pub(super) const HIGH: i32 = 3;
pub(super) const HALF: i32 = 1;
/// How far apart frames of wood are.
const FRAMES: i32 = 4;
/// How many cells in a row have to be level and straight for rails.
const RAILED: usize = 5;
/// How likely there's something left beside each cell of a way, and how likely a miner lies there at the very bottom.
const THINGS: f32 = 0.12;
const MINERS: f32 = 0.05;
/// How far each goes straight on from a doorway, at least.
const LEAD: i32 = 3;
/// How far down a shaft with a ladder can go, and how likely there's one where there could be stairs. Climbing is no fun.
const SHAFT: [i32; 2] = [4, 7];
const LADDERS: f32 = 0.1;

/// What's at an end.
#[derive(Clone, Copy, Debug)]
pub(super) struct End {
    pub door: Door,
    pub walls: Walls,
    /// How deep that is, from 0 at the top of the mine to 1 at its bottom.
    pub deep: f32,
}

pub(super) struct Link {
    /// The middle of its floor, cell by cell, from one doorway to the other. Where it's a shaft, the same column comes twice.
    pub path: Vec<IVec3>,
    /// The second is missing where they stopped digging.
    pub from: End,
    pub to: Option<End>,
}

impl Link {
    fn has_shaft(&self) -> bool {
        self.path.windows(2).any(|w| w[0].with_y(0) == w[1].with_y(0))
    }

    fn is_between(&self, walls: Walls) -> bool {
        self.from.walls == walls && self.to.is_some_and(|to| to.walls == walls)
    }

    fn deep(&self) -> f32 {
        (self.from.deep + self.to.map_or(self.from.deep, |to| to.deep)) / 2.0
    }

    /// The way it goes at each cell: at a corner, the way it comes from.
    fn way(&self, i: usize) -> IVec3 {
        let step = |i: usize| (self.path[i + 1] - self.path[i]).with_y(0);
        let before = (0..i).rev().map(step).find(|s| *s != IVec3::ZERO);
        before.or_else(|| (i..self.path.len() - 1).map(step).find(|s| *s != IVec3::ZERO)).unwrap_or(IVec3::X)
    }

    pub fn dig(&self, blocks: &mut Blocks) {
        let chances = KINDS.each_ref().map(|kind| (kind.chance)(self));
        let mut luck = blocks.random.next() * chances.iter().sum::<f32>();
        let kind = KINDS.iter().zip(chances).find(|(_, chance)| {
            luck -= chance;
            luck < 0.0
        });
        (kind.map_or(&KINDS[0], |k| k.0).dig)(blocks, self);
        for end in [Some(self.from), self.to].into_iter().flatten() {
            open(blocks, end);
        }
        add_things(blocks, self);
    }
}

struct Kind {
    /// How likely it's this one, of those that can be there.
    chance: fn(&Link) -> f32,
    dig: fn(&mut Blocks, &Link),
}

static KINDS: [Kind; 4] = [
    Kind { chance: |_| 1.0, dig: dig_timbered },
    // What was built well is between what was built well.
    Kind { chance: |link| if link.is_between(Walls::Bricks) { 3.0 } else { 0.0 }, dig: dig_bricked },
    // The deeper, the less they cared.
    Kind { chance: |link| 2.0 * link.deep(), dig: dig_rough },
    Kind { chance: |link| if link.has_shaft() { 0.0 } else { 0.35 }, dig: dig_fallen },
];

/// Dig out all of it, with a floor of this, and steps and ladders where it goes down.
fn hollow(blocks: &mut Blocks, link: &Link, floor: Block, stairs: Block) {
    let path = &link.path;
    for (i, &p) in path.iter().enumerate() {
        for (x, z) in (-HALF..=HALF).flat_map(|x| (-HALF..=HALF).map(move |z| (x, z))) {
            let at = p + IVec3::new(x, 0, z);
            (0..HIGH).for_each(|y| blocks.hollow(at + IVec3::Y * y));
            blocks.floor(at - IVec3::Y, floor);
        }
        if i == 0 {
            continue;
        }
        let (before, down) = (path[i - 1], path[i - 1].y - p.y);
        let way = link.way(i);
        if before.with_y(0) == p.with_y(0) {
            dig_shaft(blocks, before, p, way);
        } else if down != 0 {
            let (lower, up) = if down > 0 { (p, -way) } else { (before, way) };
            for aside in -HALF..=HALF {
                let at = lower + side_of(way) * aside;
                blocks.hollow(at + IVec3::Y * HIGH);
                blocks.set(at, stairs_up(stairs, up));
            }
        }
    }
    // What was dug out later is over floors and steps of before, so those are put again.
    for (i, w) in path.windows(2).enumerate() {
        let (way, down) = (link.way(i + 1), w[0].y - w[1].y);
        if down.abs() == 1 {
            let (lower, up) = if down > 0 { (w[1], -way) } else { (w[0], way) };
            let higher = lower + up;
            for aside in -HALF..=HALF {
                blocks.set(lower + side_of(way) * aside, stairs_up(stairs, up));
                blocks.set(higher + side_of(way) * aside, floor);
            }
        }
    }
}

/// Straight down, with a ladder on the side where it's left at the top.
fn dig_shaft(blocks: &mut Blocks, from: IVec3, to: IVec3, way: IVec3) {
    let (top, foot) = if from.y > to.y { (from, to) } else { (to, from) };
    let back = if from.y > to.y { -way } else { way };
    for (x, z) in (-HALF..=HALF).flat_map(|x| (-HALF..=HALF).map(move |z| (x, z))) {
        (foot.y..top.y).for_each(|y| blocks.hollow(IVec3::new(foot.x + x, y, foot.z + z)));
    }
    for y in foot.y..top.y {
        let at = foot.with_y(y) + back * HALF;
        blocks.set(at, Block::DeadLadder.put_to(back));
        blocks.wall(at + back, Block::Stone);
    }
}

/// Frames of wood hold it up, and there are rails.
fn dig_timbered(blocks: &mut Blocks, link: &Link) {
    hollow(blocks, link, Block::Stone, Block::StoneStairs);
    widen(blocks, link, 0.85);
    add_frames(blocks, link, 1.0);
    add_rails(blocks, link);
    add_lamps(blocks, link, 0.07);
}

/// With walls and a roof of bricks.
fn dig_bricked(blocks: &mut Blocks, link: &Link) {
    hollow(blocks, link, Block::StoneBricks, Block::StoneStairs);
    for p in &link.path {
        for off in (-2..=2)
            .flat_map(|x| (-2..=2).map(move |z| (x, z)))
            .flat_map(|(x, z)| (-1..=HIGH + 1).map(move |y| IVec3::new(x, y, z)))
        {
            let bricks = blocks.bricks();
            blocks.wall(*p + off, bricks);
        }
    }
    add_lamps(blocks, link, 0.09);
}

/// Hacked through the rock in a hurry, with few props.
fn dig_rough(blocks: &mut Blocks, link: &Link) {
    hollow(blocks, link, Block::Gravel, Block::StoneStairs);
    widen(blocks, link, 0.35);
    add_frames(blocks, link, 0.3);
}

/// One whose roof came down in the middle: one can still squeeze past.
fn dig_fallen(blocks: &mut Blocks, link: &Link) {
    hollow(blocks, link, Block::Stone, Block::StoneStairs);
    // At a corner, or where another way meets this one, it would close it.
    let is_long = |i: &usize| {
        (i.saturating_sub(4)..=i + 4).all(|i| {
            let side = side_of(link.way(i)) * (HALF + 1);
            is_plain(link, i) && [side, -side].iter().all(|&side| !blocks.is_air(link.path[i] + side))
        })
    };
    let Some(middle) = (4..link.path.len()).filter(is_long).min_by_key(|i| i.abs_diff(link.path.len() / 2)) else {
        return dig_timbered(blocks, link);
    };
    widen(blocks, link, 0.5);
    add_frames(blocks, link, 0.6);
    for i in middle - 3..middle + 3 {
        let (p, side) = (link.path[i], side_of(link.way(i)));
        for aside in 0..=HALF {
            let high = blocks.pick(1, HIGH);
            for y in 0..high {
                let block = if blocks.is_lucky(0.6) { Block::Gravel } else { Block::Stone };
                if !blocks.put(p + side * aside + IVec3::Y * y, block) {
                    break;
                }
            }
            blocks.hollow(p + side * aside + IVec3::Y * HIGH);
        }
    }
}

/// Cut back this much of the rock beside it and over it, but not where frames go, which stick out then, nor into anything else.
fn widen(blocks: &mut Blocks, link: &Link, chance: f32) {
    for i in (2..link.path.len().saturating_sub(2)).filter(|&i| i as i32 % FRAMES != 0 && is_plain(link, i)) {
        let (p, side) = (link.path[i], side_of(link.way(i)));
        for out in [side, -side] {
            let wall = p + out * (HALF + 1);
            let is_rock =
                (-1..=HIGH).all(|y| (0..2).all(|k| !blocks.all.contains_key(&(wall + out * k + IVec3::Y * y))));
            if is_rock && blocks.is_lucky(chance) {
                let from = i32::from(blocks.is_lucky(0.25));
                (from..HIGH).for_each(|y| blocks.hollow(wall + IVec3::Y * y));
                blocks.wall(wall + IVec3::Y * (from - 1), Block::Stone);
            }
        }
        let is_rock =
            |aside: i32| (0..2).all(|y| !blocks.all.contains_key(&(p + side * aside + IVec3::Y * (HIGH + y))));
        if (-HALF..=HALF).all(is_rock) && blocks.is_lucky(chance) {
            (-HALF..=HALF).for_each(|aside| blocks.hollow(p + side * aside + IVec3::Y * HIGH));
        }
    }
}

/// Whether it's level and straight at a cell and beside it.
fn is_plain(link: &Link, i: usize) -> bool {
    i > 0 && i + 1 < link.path.len() && {
        let [a, b, c] = [i - 1, i, i + 1].map(|i| link.path[i]);
        b - a == c - b && a.y == c.y && a != b
    }
}

fn add_frames(blocks: &mut Blocks, link: &Link, chance: f32) {
    for i in 2..link.path.len().saturating_sub(2) {
        if i as i32 % FRAMES == 0 && is_plain(link, i) && blocks.is_lucky(chance) {
            blocks.frame(link.path[i], link.way(i), HIGH);
        }
    }
}

fn add_rails(blocks: &mut Blocks, link: &Link) {
    let mut run = Vec::new();
    for i in 0..link.path.len() {
        if is_plain(link, i) {
            run.push(i);
            if i + 2 < link.path.len() {
                continue;
            }
        }
        if run.len() >= RAILED {
            for &i in &run {
                blocks.put(link.path[i], rails_along(link.way(i)));
            }
        }
        run.clear();
    }
}

/// What was left along the way, in what was cut out beside it, and now and then someone who never got out.
fn add_things(blocks: &mut Blocks, link: &Link) {
    const LEFT: [Block; 5] = [Block::DeadCrate, Block::DeadLog, Block::IronOre, Block::CopperOre, Block::DeadPlanks];
    for i in (0..link.path.len()).filter(|&i| is_plain(link, i)) {
        let side = side_of(link.way(i)) * if blocks.is_lucky(0.5) { 1 } else { -1 };
        let luck = blocks.random.next();
        if luck < THINGS {
            let block = LEFT[blocks.pick(0, LEFT.len() as i32 - 1) as usize];
            blocks.pile(link.path[i] + side * (HALF + 1), block);
        } else if luck < THINGS + MINERS * link.deep() {
            blocks.put(link.path[i] + side * HALF, Block::BoneHeap);
        }
    }
}

fn add_lamps(blocks: &mut Blocks, link: &Link, chance: f32) {
    for i in 0..link.path.len() {
        if is_plain(link, i) && blocks.is_lucky(chance) {
            blocks.put(link.path[i] + side_of(link.way(i)) * HALF, Block::PaleLantern);
        }
    }
}

/// Make sure one gets in, and make it look like the room was opened there: bricks around the doorway of one that's bricked, and
/// rubble in one that was broken into.
fn open(blocks: &mut Blocks, end: End) {
    let Door { at, way } = end.door;
    let side = side_of(way);
    // Rock was left in the way in rough rooms, more or less of it.
    let deep = (3..12).find(|&into| (0..2).all(|y| blocks.is_air(at - way * into + IVec3::Y * y))).unwrap_or(3);
    for (into, aside) in (0..=deep).flat_map(|into| (-HALF..=HALF).map(move |aside| (into, aside))) {
        let p = at - way * into + side * aside;
        for y in 0..HIGH {
            blocks.wall(p + IVec3::Y * y, Block::Air);
            if into <= 2 && y < 2 {
                blocks.kept.insert(p + IVec3::Y * y);
            }
        }
        blocks.wall(p - IVec3::Y, Block::Stone);
    }
    for (aside, y) in (-HALF - 1..=HALF + 1).flat_map(|aside| (-1..=HIGH).map(move |y| (aside, y))) {
        let p = at + side * aside + IVec3::Y * y;
        let is_frame = aside.abs() > HALF || y == HIGH;
        match end.walls {
            Walls::Bricks if is_frame => {
                let bricks = blocks.bricks();
                blocks.brace(p, bricks);
            }
            Walls::Wood if is_frame => {
                let log = if y == HIGH { Block::DeadLog.turned(side) } else { Block::DeadLog };
                blocks.brace(p, log);
            }
            _ if y == -1 && !is_frame => {
                let block = if blocks.is_lucky(0.5) { Block::Gravel } else { Block::Stone };
                blocks.set(p, block);
            }
            _ => (),
        }
    }
}

/// The columns of a way from one doorway to another, both included, if it doesn't turn back on itself. The farther it may wander,
/// the more it bends.
pub(super) fn bend(from: Door, to: Door, wander: i32, random: &mut Random) -> Option<Vec<IVec3>> {
    let [start, end] = [from, to].map(|door| (door.at + door.way * LEAD).with_y(0));
    let far = (end - start).abs().element_sum();
    let count = if far > 24 { 2 } else { 1 };
    let mut path: Vec<_> = (0..=LEAD).map(|k| (from.at + from.way * k).with_y(0)).collect();
    let mut way = from.way;
    let mut points: Vec<_> = (1..=count)
        .map(|i| {
            let mut off = || between(random, -wander, wander);
            start + (end - start) * i / (count + 1) + IVec3::new(off(), 0, off())
        })
        .collect();
    points.push(end);
    for to in points {
        let mut at = *path.last()?;
        // On the way it goes already as far as needed, and then to the side.
        let first = if way.x == 0 { IVec3::Z } else { IVec3::X };
        for axis in [first, IVec3::X + IVec3::Z - first] {
            let off = (to - at) * axis;
            let step = off.signum();
            for _ in 0..off.abs().element_sum() {
                at += step;
                path.push(at);
                way = step;
            }
        }
    }
    path.extend((0..LEAD).rev().map(|k| (to.at + to.way * k).with_y(0)));
    // It's three wide, with a wall between.
    let is_apart = |i: usize, j: usize| (path[i] - path[j]).abs().max_element() > 2 * HALF + 1;
    let folds = (0..path.len()).any(|i| (i + 5..path.len()).any(|j| !is_apart(i, j) && (j - i) as i32 > 2 * HALF + 5));
    let turns_back = path.windows(3).any(|w| w[0] == w[2]);
    (!folds && !turns_back).then_some(path)
}

/// How it goes down, or up, from the y of one end to that of the other: evenly, or all in one go, by stairs, or with a ladder.
/// Corners and doorways are level.
pub(super) fn descend(columns: &[IVec3], from: i32, to: i32, random: &mut Random) -> Option<Vec<IVec3>> {
    let down = from - to;
    let turns = |i: usize| i > 0 && i + 1 < columns.len() && columns[i] - columns[i - 1] != columns[i + 1] - columns[i];
    let last = columns.len().checked_sub(3)?;
    let steps: Vec<_> = (2..last).filter(|&i| !turns(i) && !turns(i + 1)).collect();
    let shafts: Vec<_> = (4..last.saturating_sub(2)).filter(|&i| !(i - 3..=i + 3).any(turns)).collect();
    let fits = steps.len() as i32 >= down.abs();
    let is_short = (SHAFT[0]..=SHAFT[1]).contains(&down.abs());
    let by_ladder = is_short && !shafts.is_empty() && (!fits || random.next() < LADDERS);
    let level = |y: i32, p: &IVec3| p.with_y(y);
    if by_ladder {
        let at = shafts[between(random, 0, shafts.len() as i32 - 1) as usize];
        let before = columns[..=at].iter().map(|p| level(from, p));
        return Some(before.chain(columns[at..].iter().map(|p| level(to, p))).collect());
    }
    if !fits {
        return None;
    }
    let count = down.unsigned_abs() as usize;
    let taken: Vec<_> = if random.next() < 0.5 {
        let first = between(random, 0, (steps.len() - count) as i32) as usize;
        steps[first..first + count].to_vec()
    } else {
        (0..count).map(|k| steps[k * steps.len() / count]).collect()
    };
    let mut y = from;
    let mut path = Vec::with_capacity(columns.len());
    for (i, p) in columns.iter().enumerate() {
        path.push(level(y, p));
        if taken.contains(&i) {
            y -= down.signum();
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doors() -> [Door; 2] {
        [Door { at: IVec3::new(0, 50, 0), way: IVec3::X }, Door { at: IVec3::new(30, 40, 18), way: IVec3::NEG_Z }]
    }

    #[test]
    fn a_way_goes_from_door_to_door_in_steps_of_one() {
        let [from, to] = doors();
        let mut random = Random(7);
        let all: Vec<_> = (0..40).filter_map(|_| bend(from, to, 6, &mut random)).collect();
        assert!(all.len() > 5, "{}", all.len());
        for path in &all {
            assert!(path[0] == from.at.with_y(0) && *path.last().unwrap() == to.at.with_y(0));
            assert!(path.windows(2).all(|w| (w[1] - w[0]).abs().element_sum() == 1), "{path:?}");
        }
        assert!(all.iter().any(|path| *path != all[0]), "they aren't all the same");
    }

    #[test]
    fn it_goes_down_by_stairs_or_by_ladder_and_not_if_it_is_too_short() {
        let mut random = Random(7);
        let columns: Vec<_> = (0..30).map(|x| IVec3::X * x).collect();
        let mut ladders = 0;
        for _ in 0..50 {
            let path = descend(&columns, 46, 40, &mut random).unwrap();
            assert!(path[0].y == 46 && path.last().unwrap().y == 40);
            let drops: Vec<_> = path.windows(2).map(|w| w[0].y - w[1].y).filter(|d| *d != 0).collect();
            assert!(drops == [6] || drops == [1; 6], "{drops:?}");
            ladders += usize::from(drops.len() == 1);
        }
        assert!((1..15).contains(&ladders), "{ladders}");
        // Never a long one.
        assert!((0..50).all(|_| {
            let path = descend(&columns, 50, 40, &mut random).unwrap();
            path.windows(2).all(|w| (w[0].y - w[1].y).abs() <= 1)
        }));
        assert!(descend(&columns[..8], 50, 45, &mut random).is_none());
        assert!(descend(&columns, 40, 44, &mut random).unwrap().is_sorted_by_key(|p| p.y));
    }
}
