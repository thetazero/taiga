//! The ways between rooms of a forge. Each kind is a row in `KINDS`, and knows only where it goes along and what's at its two ends.

use crate::blocks::{Blocks, side_of, square};
use crate::dungeons::Plan;
use crate::dungeons::links::{HALF, HIGH, Kind, Link, hollow, is_plain};
use glam::{IVec3, Vec3Swizzles};
use taiga_matter::Block;

/// How far apart lights are in the roof, and ribs that hold it up.
const LIGHTS: usize = 5;
const RIBS: usize = 4;
/// How likely a smith lies beside each cell of a way at the very bottom.
const SMITHS: f32 = 0.03;

pub(super) static KINDS: [Kind; 2] = [
    Kind { chance: |_| 1.0, dig: dig_bricked },
    // The deeper, the less they cared.
    Kind { chance: |link| link.deep(), dig: dig_hewn },
];

fn dig_bricked(blocks: &mut Blocks, link: &Link) {
    hollow(blocks, link, Block::BasaltBricks, Block::StoneStairs);
    line(blocks, link, Block::BasaltBricks);
}

/// Through bare basalt, with ribs of obsidian.
fn dig_hewn(blocks: &mut Blocks, link: &Link) {
    hollow(blocks, link, Block::Basalt, Block::StoneStairs);
    for i in (2..link.path.len().saturating_sub(2)).step_by(RIBS).filter(|&i| is_plain(link, i)) {
        let side = side_of(link.way(i));
        for (aside, y) in [-2, 2].into_iter().flat_map(|aside| (0..=HIGH).map(move |y| (aside, y))) {
            blocks.wall(link.path[i] + side * aside + IVec3::Y * y, Block::Obsidian);
        }
    }
    line(blocks, link, Block::Basalt);
}

/// Walls and a roof of this.
fn line(blocks: &mut Blocks, link: &Link, with: Block) {
    for p in &link.path {
        for (at, y) in square(p.xz(), HALF + 1).flat_map(|at| (-1..=HIGH + 1).map(move |y| (at, y))) {
            blocks.wall(IVec3::new(at.x, p.y + y, at.y), with);
        }
    }
}

/// Now and then, someone who never got out.
pub(super) fn add_things(blocks: &mut Blocks, link: &Link) {
    for i in (0..link.path.len()).filter(|&i| is_plain(link, i)) {
        if blocks.is_lucky(SMITHS * link.deep()) {
            blocks.put(link.path[i] + side_of(link.way(i)) * HALF, Block::AshHeap);
        }
    }
}

/// Lava stands in cracks in the roof, and shines through. Once all is dug, so that nobody walks into it.
pub(super) fn add_lights(blocks: &mut Blocks, plan: &Plan) {
    for link in &plan.links {
        for i in (LIGHTS / 2..link.path.len()).step_by(LIGHTS).filter(|&i| is_plain(link, i)) {
            let p = link.path[i] + IVec3::Y * HIGH;
            let is_roof = |p: IVec3| matches!(blocks.all.get(&p), Some(Block::Basalt | Block::BasaltBricks));
            let is_under_room = plan.rooms.iter().any(|room| room.has(p + IVec3::Y * 2));
            if is_roof(p) && is_roof(p + IVec3::Y) && !is_under_room {
                blocks.set(p, Block::Lava);
                blocks.set(p + IVec3::Y, Block::Basalt);
            }
        }
    }
}
