//! The ways between rooms of a mine. Each kind is a row in `KINDS`, and knows only where it goes along and what's at its two ends.

use crate::blocks::{Blocks, rails_along, side_of};
use crate::dungeons::links::{HALF, HIGH, Kind, Link, hollow, is_plain};
use crate::dungeons::rooms::Walls;
use glam::IVec3;
use taiga_matter::Block;

/// How far apart frames of wood are.
const FRAMES: i32 = 4;
/// How many cells in a row have to be level and straight for rails.
const RAILED: usize = 5;
/// How likely there's something left beside each cell of a way, and how likely a miner lies there at the very bottom.
const THINGS: f32 = 0.12;
const MINERS: f32 = 0.05;

pub(super) static KINDS: [Kind; 4] = [
    Kind { chance: |_| 1.0, dig: dig_timbered },
    // What was built well is between what was built well.
    Kind { chance: |link| if link.is_between(Walls::Bricks) { 3.0 } else { 0.0 }, dig: dig_bricked },
    // The deeper, the less they cared.
    Kind { chance: |link| 2.0 * link.deep(), dig: dig_rough },
    Kind { chance: |link| if link.has_shaft() { 0.0 } else { 0.35 }, dig: dig_fallen },
];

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
pub(super) fn add_things(blocks: &mut Blocks, link: &Link) {
    const LEFT: [Block; 5] = [Block::DeadCrate, Block::DeadLog, Block::IronOre, Block::CopperOre, Block::DeadPlanks];
    for i in (0..link.path.len()).filter(|&i| is_plain(link, i)) {
        let side = side_of(link.way(i)) * if blocks.is_lucky(0.5) { 1 } else { -1 };
        let luck = blocks.random.next();
        if luck < THINGS {
            let block = LEFT[blocks.pick(0, LEFT.len() as i32 - 1) as usize];
            blocks.pile(link.path[i] + side * (HALF + 1), block);
        } else if luck < THINGS + MINERS * link.deep() {
            blocks.miner(link.path[i] + side * HALF);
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
