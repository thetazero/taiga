//! The way over land from one area to the next, by the links between them: see `footing`. That's rough, but quick, however
//! far it is. So it's looked for first, and only then how to get through those areas: see `paths`. Herds go by it around what
//! holds them up: see `herding`.

use crate::chunk::ChunkPos;
use crate::footing::{Area, Link};
use crate::hash::{HashMap, HashSet};
use crate::paths::Gait;
use crate::torus::near;
use crate::ways::SIDES;
use crate::{Flat, World};
use glam::{IVec2, IVec3};
use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::hash_map::Entry;
use std::collections::{BinaryHeap, VecDeque};

/// An area, by its chunk and which of those there it is.
pub(crate) type Key = (ChunkPos, u16);

/// What came of looking for a way.
pub(crate) struct Crossing {
    /// The areas on it, from the first on, up to where it wants to go, or else the nearest to that.
    pub way: Vec<Key>,
    /// Whether it gets there.
    pub arrives: bool,
    /// Whether it looked everywhere it gets to, if it doesn't.
    pub knows: bool,
    /// How many areas it looked at.
    pub looked: usize,
}

/// How far, in blocks, it is between two boxes.
pub(crate) fn apart((low, high): (IVec3, IVec3), (to_low, to_high): (IVec3, IVec3)) -> f32 {
    let by = near(to_low, low) - low;
    let (to_low, to_high) = (low + by, low + by + (to_high - to_low));
    (to_low - high).max(low - to_high).max(IVec3::ZERO).as_vec3().length()
}

/// Which ways down lead to ledges that one with some gait can't get back from.
pub(crate) struct Ledges<'a> {
    world: &'a World,
    gait: &'a Gait,
    /// What was found out about going from one to another.
    known: RefCell<HashMap<(Key, Key), bool>>,
    /// Which areas are ledges, wherever it comes from.
    ledges: RefCell<HashMap<Key, bool>>,
    /// How many areas were looked at.
    pub looked: Cell<usize>,
}

/// From where so many areas can be got to, one isn't on a ledge.
const LEDGE: usize = 200;

impl<'a> Ledges<'a> {
    pub fn new(world: &'a World, gait: &'a Gait) -> Self {
        Self { world, gait, known: RefCell::default(), ledges: RefCell::default(), looked: Cell::default() }
    }

    /// Whether it doesn't go from one area down to another, as it wouldn't get back.
    pub fn strands(&self, from: Key, to: Key) -> bool {
        // What's in the same cell or higher is never too far down to get back from.
        let drop = || Some(self.world.area(from)?.bounds(from.0).1.y - self.world.area(to)?.bounds(to.0).0.y);
        if !self.gait.returns || from == to || drop().is_none_or(|drop| drop <= 0) {
            return false;
        }
        if let Some(strands) = self.known.borrow().get(&(from, to)) {
            return *strands;
        }
        let strands = self.around(to, Some(from)).is_some();
        self.known.borrow_mut().insert((from, to), strands);
        strands
    }

    /// Whether an area is on a ledge, wherever it comes from.
    pub fn is_ledge(&self, area: Key) -> bool {
        if let Some(is_ledge) = self.ledges.borrow().get(&area) {
            return *is_ledge;
        }
        let is_ledge = self.around(area, None).is_some();
        self.ledges.borrow_mut().insert(area, is_ledge);
        is_ledge
    }

    /// All the areas that it gets to from one, if they're few, there's no unloaded land beside them, and the one to get `back`
    /// to isn't among them.
    pub fn around(&self, start: Key, back: Option<Key>) -> Option<HashSet<Key>> {
        let mut all = self.world.footing.open.lock().expect("nobody panicked with it");
        let open = all.entry(self.gait.build()).or_default();
        // Each with where it was got to from.
        let (mut seen, mut next) = (HashMap::from_iter([(start, start)]), VecDeque::from([start]));
        while let Some(key) = next.pop_front() {
            self.looked.set(self.looked.get() + 1);
            let here = self.world.area(key)?;
            let is_out = |side: usize| {
                let beside = ChunkPos::new(key.0.x + SIDES[side].0, key.0.z + SIDES[side].1);
                here.touches(side) && !self.world.chunks.is_loaded(&beside)
            };
            if open.contains(&key) || (0..SIDES.len()).any(is_out) {
                // So are all on the way there.
                let before = |key: &Key| Some(seen[key]).filter(|from| from != key);
                open.extend(std::iter::successors(Some(key), before));
                return None;
            }
            if seen.len() >= LEDGE {
                open.insert(start);
                return None;
            }
            for (to, _) in self.world.leads_to(self.gait, key, here) {
                if back == Some(to) {
                    return None;
                }
                if let Entry::Vacant(new) = seen.entry(to) {
                    new.insert(key);
                    next.push_back(to);
                }
            }
        }
        Some(seen.into_keys().collect())
    }
}

struct Reached {
    cost: u32,
    from: Option<Key>,
    done: bool,
}

impl World {
    pub(crate) fn area(&self, key: Key) -> Option<&Area> {
        self.areas(key.0)?.all.get(usize::from(key.1))
    }

    /// The areas that one gets to from another in a step.
    fn leads_to<'a>(&'a self, gait: &'a Gait, key: Key, here: &'a Area) -> impl Iterator<Item = (Key, &'a Area)> {
        let links = self.links(key.0).unwrap_or_default();
        let first = links.partition_point(|link| link.from < key.1);
        links[first..].iter().take_while(move |link| link.from == key.1).filter_map(move |link| {
            let by = link.side.map_or((0, 0), |side| SIDES[usize::from(side)]);
            let to = (ChunkPos::new(key.0.x + by.0, key.0.z + by.1), link.to);
            let there = self.area(to).filter(|there| there.takes(gait))?;
            link.takes(gait, here).then_some((to, there))
        })
    }

    /// Looks for the way from an area to the first that `is_goal`, among at most so many. `left` is how far it still is from
    /// one, in blocks, at least.
    pub(crate) fn cross(
        &self,
        gait: &Gait,
        start: Key,
        is_goal: impl Fn(Key, &Area) -> bool,
        left: impl Fn(Key, &Area) -> f32,
        most: usize,
    ) -> Crossing {
        let mut reached = HashMap::from_iter([(start, Reached { cost: 0, from: None, done: false })]);
        let mut queue = BinaryHeap::from([(Reverse(0), Reverse(0u32), start.0.x, start.0.z, start.1)]);
        let (mut best, mut end, mut looked) = ((f32::INFINITY, start), None, 0);
        let ledges = Ledges::new(self, gait);
        while let Some((_, _, x, z, area)) = queue.pop() {
            let key = (ChunkPos::new(x, z), area);
            let Some(node) = reached.get_mut(&key).filter(|node| !node.done) else { continue };
            node.done = true;
            let (so_far, Some(here)) = (node.cost, self.area(key)) else { continue };
            looked += 1;
            let far = left(key, here);
            if far < best.0 {
                best = (far, key);
            }
            if is_goal(key, here) {
                end = Some(key);
                break;
            }
            if looked >= most {
                break;
            }
            for (to, there) in self.leads_to(gait, key, here) {
                let (low, high) = (here.bounds(key.0), there.bounds(to.0));
                let middles = (low.0 + low.1 - high.0 - high.1).as_vec3().length() / 2.0;
                let wet = if there.is_wet() { gait.wet.unwrap_or(0) as f32 / 10.0 } else { 0.0 };
                let cost = so_far + (middles.max(1.0) * (1.0 + wet) * 10.0) as u32;
                if reached.get(&to).is_none_or(|r| cost < r.cost && !r.done) && !ledges.strands(key, to) {
                    reached.insert(to, Reached { cost, from: Some(key), done: false });
                    let whole = cost + (left(to, there) * 10.0) as u32;
                    queue.push((Reverse(whole), Reverse(cost), to.0.x, to.0.z, to.1));
                }
            }
        }
        let before = |key: &Key| reached[key].from;
        let mut way: Vec<_> = std::iter::successors(Some(end.unwrap_or(best.1)), before).collect();
        way.reverse();
        let knows = end.is_some() || looked < most;
        Crossing { way, arrives: end.is_some(), knows, looked: looked + ledges.looked.get() }
    }

    /// Whether nothing leads from an area to any of some others, and how many it looked at to tell: it looks back from those,
    /// at most at so many. If there are more, it can't tell.
    pub(crate) fn is_shut_off(
        &self,
        gait: &Gait,
        from: impl Iterator<Item = Key>,
        start: Key,
        most: usize,
    ) -> (bool, usize) {
        let mut next: Vec<Key> = from.collect();
        let mut seen: HashSet<Key> = next.iter().copied().collect();
        let mut looked = 0;
        let ledges = Ledges::new(self, gait);
        while let Some(to) = next.pop() {
            if to == start || looked >= most {
                return (false, looked + ledges.looked.get());
            }
            looked += 1;
            if !self.area(to).is_some_and(|area| area.takes(gait)) {
                continue;
            }
            for (x, z) in SIDES.into_iter().chain([(0, 0)]) {
                let pos = ChunkPos::new(to.0.x + x, to.0.z + z);
                let leads_here = |link: &&Link| {
                    let by = link.side.map_or((0, 0), |side| SIDES[usize::from(side)]);
                    link.to == to.1 && by == (-x, -z)
                };
                for link in self.links(pos).unwrap_or_default().iter().filter(leads_here) {
                    let key = (pos, link.from);
                    let is_way = self.area(key).is_some_and(|area| area.takes(gait) && link.takes(gait, area));
                    if is_way && !seen.contains(&key) && !ledges.strands(key, to) {
                        seen.insert(key);
                        next.push(key);
                    }
                }
            }
        }
        (true, looked + ledges.looked.get())
    }

    /// Whether the chunk is loaded that a column is in.
    pub(crate) fn is_loaded_at(&self, column: IVec2) -> bool {
        self.chunks.is_loaded(&ChunkPos::of_block(column.x, column.y))
    }

    /// The areas on the way from one to so near a point, among at most so many. If nothing is known of the land there, it ends
    /// where that begins, as if the rest was straight.
    pub(crate) fn cross_to(&self, gait: &Gait, start: Key, to: Flat, near_it: f32, most: usize) -> Crossing {
        let goal = to.floor().as_ivec2();
        let leaves = !self.is_loaded_at(goal);
        let far = |key: Key, area: &Area| {
            let (low, high) = area.bounds(key.0);
            let goal = IVec3::new(goal.x, low.y, goal.y);
            apart((low, high), (goal, goal))
        };
        let is_edge = |key: Key, area: &Area| {
            let is_out = |side: usize| {
                let next = ChunkPos::new(key.0.x + SIDES[side].0, key.0.z + SIDES[side].1);
                area.touches(side) && !self.chunks.is_loaded(&next)
            };
            (0..SIDES.len()).any(is_out)
        };
        let is_goal = |key: Key, area: &Area| far(key, area) <= near_it || leaves && is_edge(key, area);
        self.cross(gait, start, is_goal, far, most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::{Animal, Kind};
    use crate::chunk::SIZE;
    use crate::{Block, made};
    use glam::Vec2;

    /// Loaded land around the origin with a floor of stone in the sky, `HALF` blocks to each side, and the y over it.
    fn floor() -> (World, i32) {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        let y = made::GROUND + 40;
        for (x, z) in (-HALF..HALF).flat_map(|x| (-HALF..HALF).map(move |z| (x, z))) {
            world.put(IVec3::new(x, y - 1, z), Block::Stone);
        }
        (world, y)
    }

    const HALF: i32 = SIZE;

    /// The way of a deer from one side to the other.
    fn way(world: &World, y: i32) -> Option<Vec<Flat>> {
        let from = crate::paths::center(IVec3::new(-10, y, 0));
        world.way_over_land(&Animal::at(Kind::Deer, from).gait(), from, Vec2::new(10.0, 0.0).into(), 1.0).0
    }

    #[test]
    fn it_goes_around_a_wall_but_over_a_step() {
        let (mut world, y) = floor();
        let farthest = |world: &World| {
            let aside = |at: &Flat| (*at - Flat::default()).y;
            way(world, y).map(|way| way.iter().map(aside).fold(0.0, f32::max))
        };
        let mut wall = |up: i32, zs: std::ops::Range<i32>, block| {
            zs.for_each(|z| world.put(IVec3::new(4, y + up, z), block));
            farthest(&world)
        };
        assert!(wall(0, -HALF..HALF, Block::Stone).unwrap() < 8.0);
        wall(2, -HALF..HALF, Block::Stone);
        assert_eq!(wall(1, -HALF..HALF, Block::Stone), None);
        for up in 0..3 {
            wall(up, HALF - 2..HALF, Block::Air);
        }
        assert!(farthest(&world).unwrap() > 8.0);
    }

    #[test]
    fn it_only_has_to_get_near_a_goal_and_ends_where_loaded_land_does() {
        let (world, y) = floor();
        let from = crate::paths::center(IVec3::new(-10, y, 0));
        let gait = Animal::at(Kind::Deer, from).gait();
        let to = |x: f32, near| world.way_over_land(&gait, from, Vec2::new(x, 0.0).into(), near).0;
        // It can't get down from the floor.
        assert_eq!([4.0, 12.0].map(|near| to(HALF as f32 + 10.0, near).is_some()), [false, true]);
        let below = crate::paths::center(IVec3::new(0, made::GROUND + 1, 0));
        let end = *world.way_over_land(&gait, below, Vec2::new(500.0, 0.0).into(), 1.0).0.unwrap().last().unwrap();
        let end = ChunkPos::of_block((end - Flat::default()).x as i32, (end - Flat::default()).y as i32);
        assert!(world.chunk(end).is_some() && world.chunk(ChunkPos::new(end.x + 1, end.z)).is_none());
    }

    #[test]
    fn it_gets_to_the_edge_of_loaded_land_even_if_that_leads_away_first() {
        let (mut world, _) = floor();
        let y = made::GROUND + 1;
        // Shut in but for the west.
        let ends = (-6..=6).map(|z| (4, z));
        let sides = (-10..=4).flat_map(|x| [(x, -6), (x, 6)]);
        for (x, z) in ends.chain(sides) {
            (-4..6).for_each(|up| world.put(IVec3::new(x, y + up, z), Block::Stone));
        }
        let from = crate::paths::center(IVec3::new(2, y, 0));
        let gait = Animal::at(Kind::Deer, from).gait();
        let way = world.way_over_land(&gait, from, Vec2::new(500.0, 0.0).into(), 1.0).0.expect("there's a way");
        let end = (*way.last().unwrap() - Flat::default()).floor().as_ivec2();
        let beside = SIDES.map(|(x, z)| end + IVec2::new(x, z));
        assert!(world.is_loaded_at(end) && beside.into_iter().any(|p| !world.is_loaded_at(p)), "{end}");
    }

    #[test]
    fn what_is_fenced_in_is_shut_off_however_much_land_is_around() {
        let (mut world, y) = floor();
        let gait = Animal::at(Kind::Wolf, crate::paths::center(IVec3::new(0, y, 0))).gait();
        let is_shut = |world: &World, most| {
            let area = |p| crate::footing::Treads::new(world).area(p).unwrap();
            let (inside, outside) = (area(IVec3::new(7, y, 7)), area(IVec3::new(-10, y, -10)));
            world.is_shut_off(&gait, std::iter::once(inside), outside, most).0
        };
        assert!(!is_shut(&world, 100));
        let fence = (4..=10).flat_map(|i| [(i, 4), (i, 10), (4, i), (10, i)]);
        fence.for_each(|(x, z)| (0..3).for_each(|up| world.put(IVec3::new(x, y + up, z), Block::Stone)));
        assert!(is_shut(&world, 100) && !is_shut(&world, 0));
    }

    #[test]
    #[ignore = "a report"]
    fn report_longest_look_of_a_herd() {
        let mut sim = made::sim(1, crate::LOAD_RADIUS);
        let from = sim.world.prepare(8, 8);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let world = &mut sim.world;
        println!("{} chunks", world.chunks.loaded().count());
        let gait = Animal::at(Kind::Deer, from).gait();
        while world.awaits_footing() {
            world.look_for_footing();
        }
        // Nobody gets so near to anywhere.
        for (name, to, near) in [("nothing", 100.0, -1.0), ("nearby", 60.0, 10.0), ("off land", 2000.0, 10.0)] {
            let start = std::time::Instant::now();
            let (way, looked) = world.way_over_land(&gait, from, Vec2::new(to, 0.0).into(), near);
            let took = start.elapsed().as_secs_f64() * 1000.0;
            println!("{name}: found {}, looked at {looked}, {took:.1} ms", way.is_some());
        }
    }

    #[test]
    fn boxes_that_touch_are_not_apart() {
        let at = |x: i32| (IVec3::new(x, 0, 0), IVec3::new(x + 3, 2, 3));
        assert_eq!([2, 3, 10, -10].map(|x| apart(at(0), at(x))), [0.0, 0.0, 7.0, 7.0]);
    }
}
