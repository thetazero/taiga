//! How wolves get to the player: around things, over them, or through them.

use crate::{Block, World};
use glam::{IVec3, Vec3};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// How many cells to look at, at most.
const MOST: usize = 2000;
/// How far up a wolf jumps, and down, in blocks.
const UP: i32 = 2;
const DOWN: i32 = 4;
/// What a second of chewing is worth in blocks of walking, in tenths.
const CHEWING: f32 = 40.0;

const AROUND: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

/// Seconds for a wolf to get through a block, if it can.
pub(crate) fn chew_time(world: &World, p: IVec3) -> Option<f32> {
    let placed = || world.is_placed(p);
    match world.at(p)? {
        b if !b.is_solid() => None,
        b if b.is_leaves() || b.is_snow() => Some(1.5),
        b if b.is_log() => placed().then_some(30.0),
        Block::Stone => placed().then_some(45.0),
        Block::Planks | Block::Door | Block::Fence | Block::Gate => Some(12.0),
        b if b.bed().is_some() => Some(12.0),
        _ => Some(4.0),
    }
}

/// From each cell, the next one on the way to the player.
#[derive(Default)]
pub(crate) struct Paths {
    next: HashMap<IVec3, IVec3>,
}

impl Paths {
    /// Looks until it finds all of `wolves`. `chewing` is whether they may go through blocks.
    pub fn to(world: &World, player: Vec3, wolves: &[Vec3], chewing: bool) -> Self {
        let solid = |p: IVec3| world.at(p).is_none_or(Block::is_solid) || world.buried(p) == 8;
        // What it costs to be in a cell, besides getting there.
        let cost = |p: IVec3| match world.at(p)? {
            Block::Water => Some(30),
            _ if !solid(p) => Some(0),
            _ if chewing => chew_time(world, p).map(|t| (t * CHEWING) as u32),
            _ => None,
        };
        let stands = |p: IVec3| solid(p - IVec3::Y) || world.at(p) == Some(Block::Water);
        let is_free = |p: IVec3| !solid(p);

        let mut goal = (player + Vec3::Y * 0.1).floor().as_ivec3();
        for _ in 0..3 {
            if !stands(goal) {
                goal.y -= 1;
            }
        }
        let mut missing: Vec<_> = wolves.iter().map(|w| (*w + Vec3::Y * 0.1).floor().as_ivec3()).collect();
        let mut next = HashMap::new();
        let mut best = HashMap::from([(goal, 0)]);
        let mut queue = BinaryHeap::from([(Reverse(0), goal.to_array())]);
        let mut looked = 0;
        while let Some((Reverse(so_far), cell)) = queue.pop() {
            let to = IVec3::from_array(cell);
            if best[&to] < so_far {
                continue;
            }
            missing.retain(|w| *w != to);
            looked += 1;
            if missing.is_empty() || looked > MOST {
                break;
            }
            // From the goal backwards: where could a wolf come from to get here?
            let Some(entering) = cost(to) else { continue };
            let mut consider = |from: IVec3, distance: u32| {
                let total = so_far + entering + distance;
                if best.get(&from).is_none_or(|&b| total < b) {
                    best.insert(from, total);
                    next.insert(from, to);
                    queue.push((Reverse(total), from.to_array()));
                }
            };
            for side in AROUND {
                for dy in -UP..=DOWN {
                    let from = to + side + IVec3::Y * dy;
                    if cost(from).is_none() || !stands(from) {
                        continue;
                    }
                    // Up where it comes from, or down where it goes.
                    let column = if dy < 0 { from } else { to };
                    let clear = (1..=dy.abs()).all(|i| is_free(column + IVec3::Y * i));
                    if clear {
                        consider(from, 10 + 8 * dy.unsigned_abs());
                    }
                }
            }
            // Bring down what they stand on, or dig down to them.
            for from in [to - IVec3::Y, to + IVec3::Y] {
                let in_column = (to.x, to.z) == (goal.x, goal.z);
                let in_a_jump = (1..=UP).any(|down| solid(from - IVec3::Y * down));
                let ways = from.y > to.y || solid(from) || in_a_jump;
                if in_column && ways && cost(from).is_some() {
                    consider(from, 10);
                }
            }
        }
        Self { next }
    }

    /// Where to go from somewhere that's on the way.
    pub fn next(&self, pos: Vec3) -> Option<IVec3> {
        self.next.get(&(pos + Vec3::Y * 0.1).floor().as_ivec3()).copied()
    }
}
