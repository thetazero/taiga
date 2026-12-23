//! Which way a herd goes around what's in its way, like a cliff. Animals only see the way for a bit: see `paths`. This
//! looks over all of the loaded land, but only roughly: from the middle of one square to the next, along the ground. So the
//! herd still finds its own way between those.

use crate::animals::Kind;
use crate::chunk::ChunkPos;
use crate::hash::HashMap;
use crate::paths::{DOWN, WET};
use crate::{Block, FLAT_SIDES, Flat, World};
use glam::{IVec2, Vec2, Vec3Swizzles};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// How wide the squares are, in blocks.
const SQUARE: i32 = 4;
/// How many blocks of walking each block of swimming is worth.
const SWIMS: u32 = 1 + WET / 10;

/// How far up deer get at once, in whole blocks.
fn up() -> i32 {
    Kind::Deer.leaps() as i32
}

/// The ground in a column, or the water over it.
#[derive(Clone, Copy)]
struct Top {
    y: i32,
    wet: bool,
}

impl Top {
    /// Of a column, given from the bottom up.
    fn of(column: &[Block]) -> Option<Self> {
        let y = column.iter().rposition(|b| b.is_ground() || b.is_water() || b.is_ice())?;
        Some(Self { y: y as i32, wet: column[y].is_water() })
    }
}

/// The way from the start to so near a goal, both as blocks from the start, by the middles of the squares on it. If nothing
/// is known of the ground at the goal, it ends where that begins, as if the rest was straight. None is if there's none.
fn find(goal: Vec2, near: f32, top: impl Fn(IVec2) -> Option<Top>) -> Option<Vec<IVec2>> {
    let left = |at: IVec2| ((at * SQUARE).as_vec2().distance(goal)) as u32;
    let leaves = top(goal.as_ivec2()).is_none();
    let mut known: HashMap<IVec2, (u32, IVec2)> = HashMap::default();
    known.insert(IVec2::ZERO, (0, IVec2::ZERO));
    let mut queue = BinaryHeap::from([(Reverse(left(IVec2::ZERO)), 0, [0, 0])]);
    while let Some((_, so_far, at)) = queue.pop() {
        let at = IVec2::from(at);
        if so_far > known[&at].0 {
            continue;
        }
        let is_out = top(at * SQUARE).is_none();
        if is_out && !leaves {
            continue;
        }
        if is_out || left(at) <= near.max(SQUARE as f32) as u32 {
            let before = |at: &IVec2| Some(known[at].1).filter(|from| from != at);
            let mut way: Vec<_> = std::iter::successors(Some(at), before).map(|at| at * SQUARE).collect();
            way.reverse();
            return Some(way);
        }
        for side in FLAT_SIDES.map(|side| side.xz()) {
            let Some(cost) = cost(at * SQUARE, side, &top) else { continue };
            let (to, cost) = (at + side, so_far + cost);
            if known.get(&to).is_none_or(|k| cost < k.0) {
                known.insert(to, (cost, at));
                queue.push((Reverse(cost + left(to)), cost, to.to_array()));
            }
        }
    }
    None
}

/// What it takes to get from the middle of a square to the next, if one can.
fn cost(from: IVec2, side: IVec2, top: impl Fn(IVec2) -> Option<Top>) -> Option<u32> {
    let mut last = top(from)?;
    let mut cost = 0;
    for i in 1..=SQUARE {
        // It leaves loaded land.
        let Some(next) = top(from + side * i) else { return Some(SQUARE as u32) };
        if !(-DOWN..=up()).contains(&(next.y - last.y)) {
            return None;
        }
        cost += if next.wet { SWIMS } else { 1 };
        last = next;
    }
    Some(cost)
}

impl World {
    /// The way on foot from one place to so near another, or to where it leaves loaded land.
    pub(crate) fn way_around(&self, from: Flat, to: Flat, near: f32) -> Option<Vec<Flat>> {
        let corner = Flat::from(from.floor());
        let top = |off: IVec2| {
            let at = (corner + off.as_vec2()).floor().as_ivec2();
            let (x, z) = (at.x, at.y);
            Top::of(self.chunk(ChunkPos::of_block(x, z))?.under_sky(x, z))
        };
        let way = find(to - corner, near, top)?;
        Some(way.into_iter().map(|off| corner + (off.as_vec2() + 0.5)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level ground 60 blocks around, with a cliff this high across the way, but for a gap at one end.
    fn field(cliff: i32) -> impl Fn(IVec2) -> Option<Top> {
        move |at| {
            let is_cliff = (18..30).contains(&at.x) && at.y < 40;
            (at.abs().max_element() < 60).then_some(Top { y: if is_cliff { 50 + cliff } else { 50 }, wet: false })
        }
    }

    #[test]
    fn it_goes_around_a_cliff_but_over_a_step() {
        let goal = Vec2::new(48.0, 0.0);
        let farthest = |cliff| find(goal, 0.0, field(cliff)).unwrap().iter().map(|at| at.y.abs()).max();
        assert_eq!(farthest(up()), Some(0));
        assert_eq!(farthest(up() + 1), Some(40));
    }

    #[test]
    fn it_ends_where_loaded_land_does() {
        let way = find(Vec2::new(0.0, -500.0), 0.0, field(9)).unwrap();
        assert_eq!(way.last(), Some(&IVec2::new(0, -60)));
    }

    #[test]
    fn it_stays_on_loaded_land_if_the_goal_is_there() {
        // The cliff goes from edge to edge.
        let across = |at: IVec2| field(0)(at).map(|top| Top { y: if at.x == 20 { 90 } else { 50 }, ..top });
        assert!(find(Vec2::new(48.0, 0.0), 0.0, across).is_none());
        assert!(find(Vec2::new(80.0, 0.0), 0.0, across).is_some());
    }

    #[test]
    fn it_only_has_to_get_near_a_goal_that_cant_be_walked_to() {
        let rock = |at: IVec2| Some(Top { y: if (at.x - 40).abs().max(at.y.abs()) < 8 { 20 } else { 0 }, wet: false });
        let ways = [4.0, 12.0].map(|near| {
            let ground = |at: IVec2| if at.abs().max_element() < 60 { rock(at) } else { None };
            find(Vec2::new(40.0, 0.0), near, ground).is_some()
        });
        assert_eq!(ways, [false, true]);
    }

    #[test]
    fn ice_that_carries_them_is_ground() {
        let river = |on_top: &[Block]| {
            let column = [&[Block::Stone, Block::Water, Block::Water], on_top].concat();
            Top::of(&column).map(|top| (top.y, top.wet))
        };
        assert_eq!(river(&[Block::ThickIce, Block::Ice]), Some((4, false)));
        assert_eq!(river(&[Block::ThinIce]), Some((3, true)));
    }

    #[test]
    fn theres_none_off_a_pillar_too_high_to_jump_from() {
        let pillar = |at: IVec2| Some(Top { y: if at == IVec2::ZERO { DOWN + 1 } else { 0 }, wet: false });
        assert!(find(Vec2::new(40.0, 0.0), 0.0, pillar).is_none());
    }

    #[test]
    fn it_only_swims_if_the_way_around_is_long() {
        let river = |long: i32| move |at: IVec2| Some(Top { y: 0, wet: (8..12).contains(&at.x) && at.y.abs() < long });
        let swims = |long| find(Vec2::new(20.0, 0.0), 0.0, river(long)).unwrap().iter().all(|at| at.y == 0);
        assert_eq!([4, 40].map(swims), [false, true]);
    }
}
