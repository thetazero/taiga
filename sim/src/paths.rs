//! How wolves get to the player: around things, over them, or through them.

use crate::{Block, World, generate};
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

/// How near a lit fire wolves don't go, in blocks.
pub(crate) const FEARS_FIRE: f32 = 6.0;

const AROUND: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

/// Seconds for a wolf to get through a block, if it can.
pub(crate) fn chew_time(world: &World, p: IVec3) -> Option<f32> {
    match world.at(p)? {
        b if !b.is_solid() || is_hard(b) => None,
        b if b.is_leaves() || b.is_snow() => Some(1.5),
        // Not the ground under a wall.
        _ => (p.y > generate::ground(world.seed(), p.x, p.z) || !holds_up_hard(world, p)).then_some(4.0),
    }
}

/// Stone, ice, or anything made of wood.
fn is_hard(block: Block) -> bool {
    block.is_log()
        || block.is_fence()
        || block.bed().is_some()
        || block.holds_food()
        || block.is_ice()
        || matches!(block, Block::Stone | Block::RockSalt | Block::Planks | Block::Door | Block::DoorTop)
}

/// Whether the first thing over it that isn't ground is stone or wood.
fn holds_up_hard(world: &World, p: IVec3) -> bool {
    let above = (1..).map(|y| world.at(p + IVec3::Y * y).unwrap_or_default());
    let mut above = above.skip_while(|b| b.is_solid() && !is_hard(*b) && !b.is_leaves() && !b.is_snow());
    above.next().is_some_and(is_hard)
}

/// From each cell, the next one on the way to the player.
#[derive(Default)]
pub(crate) struct Paths {
    next: HashMap<IVec3, IVec3>,
}

impl Paths {
    /// Looks until it finds all of `wolves`. They keep away from `fires`.
    pub fn to(world: &World, player: Vec3, wolves: &[Vec3], fires: &[Vec3]) -> Self {
        let solid = |p: IVec3| world.at(p).is_none_or(Block::is_solid) || world.buried(p) == 8;
        // What it costs to be in a cell, besides getting there.
        let cost = |p: IVec3| match world.at(p)? {
            _ if fires.iter().any(|f| f.distance(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)) < FEARS_FIRE) => None,
            b if b.is_water() => Some(30),
            _ if !solid(p) => Some(0),
            _ => chew_time(world, p).map(|t| (t * CHEWING) as u32),
        };
        let stands = |p: IVec3| solid(p - IVec3::Y) || world.at(p).is_some_and(Block::is_water);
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
