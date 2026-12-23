//! Which way a herd goes around what's in its way, like a cliff. Animals only see the way for a bit: see `paths`. This
//! looks over all of the loaded land, but only roughly: from the middle of one square to the next, along the ground. So the
//! herd still finds its own way between those. As that's a lot of land, it takes many ticks: see `LOOKS`.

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
/// How many squares a herd looks at in a tick. More would find the way sooner, but one tick mustn't take long.
const LOOKS: usize = 20;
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

/// What came of looking for a way.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Looked {
    /// It isn't done yet.
    On,
    NoWay,
    /// By these places, from where it starts.
    Way(Vec<Flat>),
}

/// Looks for the way on foot from one place to so near another, some of it in each tick. If nothing is known of the ground at
/// the goal, it ends where that begins, as if the rest was straight.
#[derive(Clone)]
pub(crate) struct Search {
    corner: Flat,
    /// In blocks from the corner.
    goal: Vec2,
    near: f32,
    /// How far each square is, and from which one that is.
    known: HashMap<IVec2, (u32, IVec2)>,
    queue: BinaryHeap<(Reverse<u32>, u32, [i32; 2])>,
}

impl Search {
    pub(crate) fn new(from: Flat, to: Flat, near: f32) -> Self {
        let corner = Flat::from(from.floor());
        let mut known = HashMap::default();
        known.insert(IVec2::ZERO, (0, IVec2::ZERO));
        let queue = BinaryHeap::from([(Reverse(0), 0, [0, 0])]);
        Self { corner, goal: to - corner, near: near.max(SQUARE as f32), known, queue }
    }

    /// Look on for a tick.
    pub(crate) fn go_on(&mut self, world: &World) -> Looked {
        let corner = self.corner;
        self.look(LOOKS, |off| {
            let at = (corner + off.as_vec2()).floor().as_ivec2();
            Top::of(world.chunk(ChunkPos::of_block(at.x, at.y))?.under_sky(at.x, at.y))
        })
    }

    /// Look at so many more squares.
    fn look(&mut self, squares: usize, top: impl Fn(IVec2) -> Option<Top>) -> Looked {
        let goal = self.goal;
        let left = |at: IVec2| (at * SQUARE).as_vec2().distance(goal) as u32;
        let leaves = top(goal.as_ivec2()).is_none();
        for _ in 0..squares {
            let Some((_, so_far, at)) = self.queue.pop() else { return Looked::NoWay };
            let at = IVec2::from(at);
            let is_out = top(at * SQUARE).is_none();
            if so_far > self.known[&at].0 || is_out && !leaves {
                continue;
            }
            if is_out || left(at) <= self.near as u32 {
                return Looked::Way(self.way_to(at));
            }
            for side in FLAT_SIDES.map(|side| side.xz()) {
                let Some(cost) = cost(at * SQUARE, side, &top) else { continue };
                let (to, cost) = (at + side, so_far + cost);
                if self.known.get(&to).is_none_or(|k| cost < k.0) {
                    self.known.insert(to, (cost, at));
                    self.queue.push((Reverse(cost + left(to)), cost, to.to_array()));
                }
            }
        }
        Looked::On
    }

    /// The way from the start to a square, by the middles of those on it.
    fn way_to(&self, at: IVec2) -> Vec<Flat> {
        let before = |at: &IVec2| Some(self.known[at].1).filter(|from| from != at);
        let place = |at: IVec2| self.corner + ((at * SQUARE).as_vec2() + 0.5);
        let mut way: Vec<_> = std::iter::successors(Some(at), before).map(place).collect();
        way.reverse();
        way
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The way to a goal, in blocks from the start.
    fn find(goal: Vec2, near: f32, top: impl Fn(IVec2) -> Option<Top>) -> Option<Vec<IVec2>> {
        let mut search = Search::new(Flat::default(), goal.into(), near);
        match search.look(usize::MAX, top) {
            Looked::Way(way) => Some(way.into_iter().map(|at| (at - Flat::default()).floor().as_ivec2()).collect()),
            _ => None,
        }
    }

    #[test]
    fn it_finds_the_same_a_bit_at_a_time() {
        let look = |squares: usize| {
            let mut search = Search::new(Flat::default(), Vec2::new(48.0, 0.0).into(), 0.0);
            let looked = std::iter::repeat_with(|| search.look(squares, field(9)));
            let mut looked = looked.enumerate().skip_while(|(_, looked)| *looked == Looked::On);
            looked.next().unwrap()
        };
        let ((once, all), (often, bits)) = (look(usize::MAX), look(20));
        assert!(once == 0 && often > 5 && all == bits && matches!(all, Looked::Way(_)), "{often}");
    }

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
