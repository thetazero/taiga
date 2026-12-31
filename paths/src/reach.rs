//! Where a body can get to from where it is, and the way there.

use crate::footing::Area;
use crate::moves::Moves;
use crate::overland::{Key, apart};
use crate::path::Path;
use crate::{Gait, Ground, center};
use glam::IVec3;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use taiga_matter::Point;
use taiga_matter::hash::{HashMap, HashSet};
use taiga_matter::places::{PlaceSet, Places, same};
use taiga_matter::torus::{near, off};

/// How many areas one looks at, at most.
pub(crate) const MOST_AREAS: usize = 1000;
/// And around what it wants, to tell whether that's shut in.
pub(crate) const MOST_AROUND: usize = 200;
/// Up to how many areas far it looks all around for the way, and through how many of them it plans it at a time. By the time
/// it's through those, it has looked again.
const NEARBY: usize = 3;
const PLANS: usize = 6;
/// How eager those are who dig: walking all around it first wouldn't help, as they know that they can't walk there.
const DIGS_ON: u32 = 10;
/// How many cells one goes or flies straight, at most.
pub(crate) const STRAIGHT: usize = 8;

pub(crate) struct Node {
    cost: u32,
    from: IVec3,
    done: bool,
}

/// Where a body can get to.
pub struct Reach {
    /// Where it is.
    pos: Point,
    start: IVec3,
    pub(crate) nodes: Places<IVec3, Node>,
    /// Those that were looked at, the nearest first.
    pub seen: Vec<IVec3>,
    /// Where it gets to: a goal, or somewhere on the way to one that's far.
    pub found: Option<IVec3>,
    /// The goal that it's for, then.
    pub goal: Option<IVec3>,
    /// Whether it can't get to any, if it found none. Otherwise it's too far to tell.
    pub knows: bool,
    /// How many cells and areas were looked at.
    pub looked: usize,
    /// Where it ends up when it goes to a cell, if that's another.
    ends: Places<IVec3, IVec3>,
}

/// At least how much it costs to get to a cell in some box.
fn at_least(gait: &Gait, p: IVec3, (lo, hi): (IVec3, IVec3)) -> u32 {
    let d = (p - p.clamp(lo, hi)).abs();
    if gait.flies {
        // Or a bit more, as there's a lot of air to look through.
        let (most, least) = (d.max_element(), d.min_element());
        let between = d.element_sum() - most - least;
        return (15 * most + 6 * between + 4 * least) as u32;
    }
    (10 * d.x.max(d.z) + 4 * d.x.min(d.z)) as u32
}

/// The box around some cells, whichever way around they're known from.
fn bounds(cells: impl Iterator<Item = IVec3>, start: IVec3) -> Option<(IVec3, IVec3)> {
    let boxes = cells.map(|p| near(p, start)).map(|p| (p, p));
    boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

impl Reach {
    /// Looks around from a cell, at no more than so many, for one that `is_goal`. They're about in this `goal`. The more `eager`,
    /// the more it looks toward that first, though there may be better ways.
    pub(crate) fn spread(
        gait: &Gait,
        (pos, start): (Point, IVec3),
        (goal, eager): (Option<(IVec3, IVec3)>, u32),
        is_goal: impl Fn(IVec3) -> bool,
        most: usize,
        steps: impl Fn(IVec3, &mut dyn FnMut(IVec3, u32)),
    ) -> Self {
        let left = |p: IVec3| goal.map_or(0, |goal| eager * at_least(gait, p, goal));
        let (mut nodes, mut seen, mut found) = (Places::default(), Vec::new(), None);
        nodes.insert(start, Node { cost: 0, from: start, done: false });
        let mut queue = BinaryHeap::from([(Reverse(left(start)), start.to_array())]);
        while let Some((_, cell)) = queue.pop() {
            let from = IVec3::from_array(cell);
            let node = nodes.get_mut(&from).expect("it's queued");
            if std::mem::replace(&mut node.done, true) {
                continue;
            }
            let so_far = node.cost;
            seen.push(from);
            if is_goal(from) {
                found = Some(from);
                break;
            }
            if seen.len() >= most {
                break;
            }
            steps(from, &mut |to, cost| {
                let cost = so_far + cost;
                if nodes.get(&to).is_none_or(|n| cost < n.cost && !n.done) {
                    nodes.insert(to, Node { cost, from, done: false });
                    queue.push((Reverse(cost + left(to)), to.to_array()));
                }
            });
        }
        let (knows, looked) = (found.is_some() || seen.len() < most, seen.len());
        Self { pos, start, nodes, seen, found, goal: found, knows, looked, ends: Places::default() }
    }

    /// Looks for the nearest of some goals, among at most so many cells, from where something this wide is. It doesn't dig.
    pub fn look(
        ground: Ground,
        gait: &Gait,
        (pos, width): (Point, f32),
        goals: &PlaceSet<IVec3>,
        most: usize,
    ) -> Option<Self> {
        let moves = Moves::new(ground, gait);
        let start = moves.start(pos, width)?;
        if gait.swims || gait.flies {
            let goal = bounds(goals.iter().copied(), start);
            let steps = |from, go: &mut dyn FnMut(IVec3, u32)| moves.free_steps(from, go);
            return Some(Self::spread(gait, (pos, start), (goal, 1), |p| goals.contains(&p), most, steps));
        }
        Some(Self::walk(&moves, (pos, start), goals, most))
    }

    fn walk(moves: &Moves, (pos, start): (Point, IVec3), goals: &PlaceSet<IVec3>, most: usize) -> Self {
        let (gait, treads) = (moves.gait, &moves.treads);
        // The spots that those are at, but for what's in reach from beside it.
        let mut ends: Places<IVec3, IVec3> = Places::default();
        for goal in goals {
            if let Some(spot) = treads.spot_for(*goal) {
                let end = ends.entry(spot).or_insert(*goal);
                *end = if goal.y < end.y { *goal } else { *end };
            }
        }
        let spread = |goal, is_goal: &dyn Fn(IVec3) -> bool, corridor: Option<&HashSet<Key>>| {
            let steps = |from, go: &mut dyn FnMut(IVec3, u32)| moves.steps(from, goals, corridor, go);
            Self::spread(gait, (pos, start), (goal, 1), is_goal, most, steps)
        };
        let is_goal = |p: IVec3| ends.contains_key(&p) || gait.reaches_in && goals.contains(&p);
        let goal = bounds(goals.iter().copied(), start);
        let Some((goal, first)) = goal.zip(treads.area(start)) else {
            return spread(goal, &is_goal, None);
        };
        // The areas that those are in, or get at from beside them, each with the nearest of them.
        let mut wanted: HashMap<Key, IVec3> = HashMap::default();
        let mut want = |spot: IVec3, goal: IVec3| {
            let far = |goal: IVec3| (off(goal, start).length_squared(), goal.to_array());
            if let Some(area) = treads.area(spot) {
                let nearest = wanted.entry(area).or_insert(goal);
                *nearest = if far(goal) < far(*nearest) { goal } else { *nearest };
            }
        };
        ends.iter().for_each(|(spot, goal)| want(*spot, *goal));
        if gait.reaches_in {
            for goal in goals.iter().filter(|goal| treads.at(**goal).is_none()) {
                moves.reaches_from(*goal, goals).for_each(|spot| want(spot, *goal));
            }
        }
        let left = |key: Key, area: &Area| apart(area.bounds(key.0), goal);
        let crossing = moves.ground.cross(gait, first, |key, _| wanted.contains_key(&key), left, MOST_AREAS);
        let way = &crossing.way;
        // If it's far, it only goes to the last of the areas that it plans through, or one after that.
        let is_far = crossing.arrives && way.len() > PLANS;
        let after: HashSet<Key> = if is_far { way[PLANS - 1..].iter().copied().collect() } else { HashSet::default() };
        let box_of = |key: Key| {
            let (lo, hi) = moves.ground.area(key)?.bounds(key.0);
            Some((near(lo, start), near(lo, start) + (hi - lo)))
        };
        let toward = if is_far { box_of(way[PLANS - 1]).unwrap_or(goal) } else { goal };
        let is_there = |p: IVec3| is_goal(p) || is_far && treads.area(p).is_some_and(|area| after.contains(&area));
        let corridor: Option<HashSet<Key>> =
            (!crossing.arrives || way.len() > NEARBY).then(|| way.iter().take(PLANS).copied().collect());
        let mut reach = spread(Some(toward), &is_there, corridor.as_ref());
        let mut looked = crossing.looked + reach.looked;
        // The areas don't tell of all that may be in the way, as fires, or a river that runs too fast.
        if reach.found.is_none() && crossing.arrives && corridor.is_some() {
            reach = spread(Some(toward), &is_there, None);
            looked += reach.looked;
        }
        reach.goal = reach.found.and_then(|p| match ends.get(&p) {
            Some(goal) => Some(*goal),
            None if is_goal(p) => Some(p),
            None => wanted.get(way.last()?).copied(),
        });
        if !crossing.arrives {
            reach.knows = crossing.knows;
            if !crossing.knows {
                // What it wants may be shut in, though there's no end to the land around it.
                let (is_shut, more) = moves.ground.is_shut_off(gait, wanted.keys().copied(), first, MOST_AROUND);
                (reach.knows, looked) = (is_shut, looked + more);
            }
        }
        reach.looked = looked;
        Self { ends, ..reach }
    }

    /// The same, but it digs through what's in its way, or up to what it wants.
    pub fn dig(
        ground: Ground,
        gait: &Gait,
        (pos, width): (Point, f32),
        goals: &PlaceSet<IVec3>,
        most: usize,
    ) -> Option<Self> {
        let moves = Moves::new(ground, gait);
        let start = moves.start(pos, width)?;
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| moves.digs(from, goals, go);
        let goal = bounds(goals.iter().copied(), start);
        Some(Self::spread(gait, (pos, start), (goal, DIGS_ON), |p| goals.contains(&p), most, steps))
    }

    /// Look for a way straight toward a cell, over so many cells at most. It looks at all of those unless it may end there.
    pub fn toward(
        ground: Ground,
        gait: &Gait,
        (pos, width): (Point, f32),
        (to, may_end): (IVec3, bool),
        most: usize,
    ) -> Option<Self> {
        let moves = Moves::new(ground, gait);
        let start = moves.start(pos, width)?;
        let none = PlaceSet::default();
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| match gait.swims || gait.flies {
            true => moves.free_steps(from, go),
            false => moves.steps(from, &none, None, go),
        };
        let to = near(to, start);
        Some(Self::spread(gait, (pos, start), (Some((to, to)), 1), |p| may_end && same(p, to), most, steps))
    }

    /// The cell that scores the most, given how many blocks it is to it, if it's another than this.
    pub fn best(&self, score: impl Fn(IVec3, f32) -> f32) -> Option<IVec3> {
        let scored = self.seen.iter().map(|&p| (score(p, self.nodes[&p].cost as f32 / 10.0), p));
        scored.max_by(|a, b| a.0.total_cmp(&b.0)).map(|s| s.1).filter(|p| *p != self.start)
    }

    /// The cell that's closest to any of the goals, if that's closer than this.
    pub fn closest(&self, goals: &PlaceSet<IVec3>) -> Option<IVec3> {
        let far = |p: IVec3| goals.iter().map(|g| off(*g, p).as_vec3().length()).fold(f32::INFINITY, f32::min);
        self.best(|p, way| -far(p) - 0.01 * way).filter(|p| far(*p) < far(self.start) - 1.0)
    }

    /// Every cell on the way to one that it gets to.
    pub(crate) fn cells(&self, to: IVec3) -> Vec<IVec3> {
        let before = |p: &IVec3| Some(self.nodes[p].from).filter(|from| from != p);
        let mut cells: Vec<_> = std::iter::successors(Some(to), before).collect();
        cells.reverse();
        cells
    }

    /// The way to a cell that it gets to.
    pub fn path(&self, ground: Ground, gait: &Gait, to: IVec3) -> Path {
        let moves = Moves::new(ground, gait);
        let cells = self.cells(to);
        // From corner to corner.
        let (mut points, mut i) = (Vec::new(), 0);
        while i + 1 < cells.len() {
            let mut next = i + 1;
            while next + 1 < cells.len() && next - i < STRAIGHT && moves.is_level(center(cells[i]), cells[next + 1]) {
                next += 1;
            }
            points.push(cells[next]);
            i = next;
        }
        // From right here, if nothing is in the way.
        let here = self.pos.with_y(self.start.y as f32);
        let first = points.first().copied().unwrap_or(to);
        let from = if moves.is_level(here, first) { here } else { center(self.start) };
        points.pop();
        points.push(self.ends.get(&to).copied().unwrap_or(to));
        let arrives = self.found == Some(to);
        let mut path = Path::through(from, points);
        (path.goal, path.arrives) = (self.goal.filter(|_| arrives), arrives);
        path
    }
    /// The way for something that's wider than a block to the nearest spot that `suits` it, given the cell that its feet are in
    /// there, and how much was looked at. It only goes where all of it fits.
    pub fn to_room(
        ground: Ground,
        gait: &Gait,
        (pos, width): (Point, f32),
        suits: impl Fn(IVec3) -> bool,
        most: usize,
    ) -> Option<(Option<Path>, usize)> {
        let moves = Moves::new(ground, gait);
        let start = moves.start(pos, width)?;
        let known: RefCell<Places<IVec3, Option<f32>>> = RefCell::default();
        let holds = |p: IVec3| *known.borrow_mut().entry(p).or_insert_with(|| moves.treads.holds(p, width, gait));
        let feet = |p: IVec3| p.with_y(holds(p).map_or(p.y, |y| y.floor() as i32));
        let none = PlaceSet::default();
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| {
            let height = holds(from).unwrap_or(pos.y);
            moves.steps(from, &none, None, &mut |to, cost| {
                if holds(to).is_some_and(|to| to - height <= gait.leaps) {
                    go(to, cost);
                }
            });
        };
        let is_goal = |p| holds(p).is_some() && suits(feet(p));
        let reach = Self::spread(gait, (pos, start), (None, 1), is_goal, most, steps);
        // It may not fit in the middle of the cell that it's in, as beside a wall.
        let points = |to| reach.cells(to).into_iter().skip(usize::from(to != start)).map(feet).collect();
        Some((reach.found.map(|to| Path::through(pos, points(to))), reach.looked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::footing::Treads;
    use crate::sky::{Sky, Y, walker};
    use glam::Vec3;
    use taiga_matter::{Block, FLAT_SIDES};

    const WIDE: i32 = 30;
    const MOST: usize = 2000;
    const MIDDLE: IVec3 = IVec3::new(0, Y, 0);

    fn sky() -> Sky {
        Sky::new(WIDE, 3)
    }

    /// Looks for a way to a goal from a cell, among at most so many.
    fn look(sky: &Sky, gait: &Gait, from: IVec3, goal: IVec3, most: usize) -> Reach {
        Reach::look(sky.ground(), gait, (center(from), 0.5), &PlaceSet::from_iter([goal]), most).unwrap()
    }

    #[test]
    fn it_goes_another_way_if_what_it_shuns_is_in_the_shortest() {
        let mut sky = sky();
        sky.wall(MIDDLE, -WIDE..WIDE, 3, Block::Stone);
        [4, 28].into_iter().for_each(|z| sky.wall(MIDDLE, z..z + 1, 3, Block::Air));
        let (from, goal) = (IVec3::new(-26, Y, 4), IVec3::new(26, Y, 4));
        let looks = |zs: &[i32]| {
            let shuns = zs.iter().map(|z| (center(MIDDLE + IVec3::Z * *z), 6.0)).collect();
            look(&sky, &Gait { shuns, ..walker() }, from, goal, MOST)
        };
        assert!([&[][..], &[4]].into_iter().all(|zs| looks(zs).goal == Some(goal)));
        assert!(looks(&[4, 28]).found.is_none());
    }

    #[test]
    fn it_only_goes_down_what_does_not_hurt() {
        let goes_down = |top: Block| {
            let mut sky = sky();
            sky.wall(MIDDLE, 0..1, 4, Block::Stone);
            sky.put(MIDDLE + IVec3::Y * 4, top);
            let goal = MIDDLE + IVec3::X * 6;
            look(&sky, &walker(), MIDDLE + IVec3::Y * 4, goal, MOST).goal == Some(goal)
        };
        assert_eq!([Block::Air, Block::Slab].map(goes_down), [true, false]);
    }

    #[test]
    fn it_does_not_know_that_there_is_no_way_if_it_stopped_looking() {
        let mut sky = sky();
        let goal = MIDDLE + IVec3::X * 20;
        let reach = look(&sky, &walker(), MIDDLE, goal, 5);
        assert!(reach.found.is_none() && !reach.knows);
        FLAT_SIDES.into_iter().for_each(|side| sky.wall(goal + side, 0..1, 3, Block::Stone));
        let reach = look(&sky, &walker(), MIDDLE, goal, MOST);
        assert!(reach.found.is_none() && reach.knows);
    }

    #[test]
    fn it_finds_the_way_to_someone_at_a_ladder_in_deep_water() {
        let mut sky = sky();
        for p in (0..3).map(|y| MIDDLE + IVec3::Y * y) {
            sky.put(p, Block::Ladder);
            sky.chunks.set_fill(p, Some(16));
        }
        let under = sky.ground().cell_under(center(MIDDLE) + Vec3::Y * 2.0);
        assert!(Treads::new(sky.ground()).at(under).is_some(), "{}", under - MIDDLE);
    }
}
