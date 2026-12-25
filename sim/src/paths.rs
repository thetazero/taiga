//! How animals find their way: around things, over them, or through them. All kinds do it the same way, each with its own
//! `Gait`. They look for where they want to go from where they are, so they also find out if they can't get there.

use crate::animals::{Animal, Kind, RAIDS, SWIMS};
use crate::block::Table;
use crate::body::{GAP, STEP, cells_between, columns_between};
use crate::digging::Claws;
use crate::places::{PlaceSet, Places, same};
use crate::player::GRAVITY;
use crate::torus::{near, off};
use crate::world::Lookup;
use crate::{Block, FLAT_SIDES, Point, Sim, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::LazyLock;

/// How many cells one looks at, at most: for something, and for somewhere around it to go. Once all have looked at as
/// many for something in a tick, the rest have to wait for the next.
const MOST: usize = 2000;
const AROUND_IT: usize = 250;
/// Ticks between looking for a way, also for whoever is after someone that moves.
pub(crate) const LOOKS: u32 = 60;
pub(crate) const LOOKS_QUICKLY: u32 = 20;
/// And until the young that can't get to their mother look again: many can't for long, and finding that out takes the most.
const LOOKS_FOR_MOTHER: u32 = 5 * LOOKS;
/// How far down they go at once, in blocks.
pub(crate) const DOWN: i32 = 4;
/// How much worse than land most find water, in tenths of blocks.
pub(crate) const WET: u32 = 30;
/// How many cells of a column matter to one who's in it or next to it, from right under how far down it goes.
const SPAN: usize = DOWN as usize + 8;
/// What a second of digging is worth in tenths of blocks of walking, and getting closer to what it flees from.
const DIGGING: f32 = 40.0;
const NEARS: u32 = 60;
/// How much worse a cell is where it's all in loose snow, which is as much slower.
const IN_SNOW: u32 = 40;
/// How far up in the topmost block of water they swim.
const AFLOAT: f32 = 0.55;
/// How much speed it loses before it's out of the water, as it jumps.
const SLOWED: f32 = 2.4;
/// Half as wide as any of them is, with some room.
const HALF: f32 = 0.46;
/// As wide as what they go to is, about.
const STANDS: f32 = 0.6;
/// How far ahead on the line from one point of their way to the next they aim, in blocks.
const AHEAD: f32 = 0.7;
/// How many cells they go straight, at most.
const STRAIGHT: usize = 8;
/// How far someone may get from where a way to them ends for a digger to finish the block it's at.
const KEEPS_DIGGING: f32 = 5.0;
/// How close they come to the middle of a cell before they go on.
const ARRIVES: f32 = 0.3;

/// How near a lit fire wolves and bears don't go, in blocks.
pub(crate) const FEARS_FIRE: f32 = 6.0;

/// What an animal can get over, and through.
#[derive(Default)]
pub(crate) struct Gait {
    /// How high it is, and how high it jumps, also out of water, in blocks.
    tall: f32,
    leaps: f32,
    leaps_out: f32,
    through: Through,
    /// How much worse than land it finds water, in tenths of blocks, if it goes in at all.
    wet: Option<u32>,
    /// How fast water can run for it to go in, in blocks per second, if that matters.
    stems: Option<f32>,
    /// Whether it gets through animal flaps.
    fits_flaps: bool,
    /// Whether it gets at what it wants also where it couldn't stand, like food in a crate.
    reaches_in: bool,
    /// Whether it lives under water, and whether it's a bird in the air.
    swims: bool,
    flies: bool,
    /// What it digs with, if it does.
    claws: Option<Claws>,
    /// Whether it brings down what it wants, or digs up to it.
    digs_up: bool,
    /// What it doesn't go near.
    fires: Vec<Point>,
    /// What it doesn't run into while it flees.
    flees: Option<(Point, f32)>,
}

/// What it gets through on its way.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(crate) enum Through {
    /// Nothing that has to be dug. Loose snow doesn't.
    #[default]
    Nothing,
    /// All that it can dig: see `digging`.
    Soft,
}

impl Gait {
    pub fn fleeing(self, from: Point, pos: Point) -> Self {
        Self { flees: Some((from, from.distance(pos))), ..self }
    }
}

/// What an animal is on its way to.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Aim {
    Away,
    Anywhere,
    Around,
    Meal,
    Crop,
    Store,
    Mother,
    Flock,
    Home,
    Tree,
    Prey,
    Player,
    Foe,
    Warmth,
    Perch,
    Nest,
    /// In a nest of bees, for a bear.
    Honey,
    /// The nearest dark, or the way out of it.
    Dark,
}

pub(crate) const AIMS: usize = Aim::Dark as usize + 1;

/// The way an animal goes.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    pub aim: Aim,
    /// The cells where it turns, jumps or works, up to where it ends.
    points: Vec<IVec3>,
    at: usize,
    /// Where the line to the next of them starts.
    from: Point,
    /// Whether it gets there, and doesn't just get closer.
    pub arrives: bool,
    /// The tick when it looks again whether it's still the best.
    pub until: u32,
}

impl Route {
    /// Where it goes next, unless it's at the end.
    pub fn next(&self) -> Option<IVec3> {
        self.points.get(self.at).copied()
    }

    pub fn end(&self) -> Option<IVec3> {
        self.points.last().copied()
    }

    /// Finish the block that it digs before it looks again, or it would begin another hole each time that who it's after
    /// moves. Not if they're somewhere else by now.
    pub fn keep_digging(&mut self, after: Point, ticks: u32) {
        if self.end().is_some_and(|end| center(end).distance(after) < KEEPS_DIGGING) {
            self.until = self.until.max(ticks + 2);
        }
    }

    /// Go on with it from here: where it goes next, and which way that is.
    pub fn go_on(&mut self, world: &World, pos: Point) -> Option<(IVec3, Vec3)> {
        while let Some(p) = self.next() {
            let to = center(p) - pos;
            // It falls the rest of the way, but not in loose snow.
            let lowest = if world.is_full_of_loose_snow(p) { -2.0 * GAP } else { -1.3 };
            if to.with_y(0.0).length() > ARRIVES || !(lowest..0.7).contains(&to.y) {
                break;
            }
            self.at += 1;
            self.from = center(p);
        }
        let next = self.next()?;
        // Along the line that's free, as it may not be right from here.
        let flat = |p: Point| p.with_y(0.0);
        let aim = along(flat(self.from), flat(center(next)), flat(pos), AHEAD);
        Some((next, (aim - flat(pos)).normalize_or_zero()))
    }
}

/// Where to aim from a point to get onto a line and along it.
pub(crate) fn along(from: Point, to: Point, at: Point, ahead: f32) -> Point {
    let way = to - from;
    let direction = way.normalize_or_zero();
    from + direction * ((at - from).dot(direction).max(0.0) + ahead).min(way.length())
}

pub(crate) fn center(p: IVec3) -> Point {
    Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
}

/// Those cells, and some above and below.
pub(crate) fn columns(cells: impl IntoIterator<Item = IVec3>, down: i32, up: i32) -> PlaceSet<IVec3> {
    cells.into_iter().flat_map(|p| (-down..=up).map(move |y| p + IVec3::Y * y)).collect()
}

/// What's next to a cell, and a bit above and below.
pub(crate) fn beside(p: IVec3) -> PlaceSet<IVec3> {
    columns(FLAT_SIDES.map(|side| p + side), 1, 1)
}

/// How a gait sees the world.
struct Ground<'a> {
    world: &'a World,
    gait: &'a Gait,
    blocks: Lookup<'a>,
    /// What's known of `work`.
    worked: RefCell<Places<IVec3, Option<u32>>>,
}

impl<'a> Ground<'a> {
    fn new(world: &'a World, gait: &'a Gait) -> Self {
        Self { world, gait, blocks: Lookup::new(world), worked: RefCell::default() }
    }

    fn block(&self, p: IVec3) -> Option<Block> {
        self.blocks.at(p)
    }

    /// How much of a cell is in the way, from the bottom.
    fn filled(&self, p: IVec3) -> f32 {
        static TABLE: LazyLock<Table<f32>> = LazyLock::new(|| {
            Block::table(|b| if b.lying_snow().is_some_and(|s| !s.1) { 0.0 } else { b.standing_height() })
        });
        let Some(block) = self.block(p).filter(|_| p.y >= 0) else { return 1.0 };
        if self.gait.fits_flaps && block.is_flap() {
            return 0.0;
        }
        TABLE[block as usize]
    }

    /// How high it floats in the loose snow in a cell, from the bottom: 1 if it's full of it, and 0 if there's none.
    fn snow(&self, p: IVec3) -> f32 {
        static TABLE: LazyLock<Table<bool>> =
            LazyLock::new(|| Block::table(|b| b.stands_in_snow() || b.lying_snow().is_some_and(|s| !s.1)));
        let may_have = self.block(p).is_some_and(|b| TABLE[b as usize]);
        if may_have { self.world.floats_at(p, 0).unwrap_or(0.0) } else { 0.0 }
    }

    fn is_water(&self, p: IVec3) -> bool {
        self.block(p).is_some_and(Block::is_water)
    }

    /// Whether a fish or a bird gets through a cell.
    fn is_free(&self, p: IVec3) -> bool {
        if self.gait.flies { !self.world.stops_birds(p) } else { self.is_water(p) }
    }

    /// What's around a cell, above and below.
    fn column(&self, p: IVec3) -> Column {
        let mut column = Column { low: p.y - DOWN - 1, filled: [0.0; SPAN], snow: [0.0; SPAN], wet: [false; SPAN] };
        for i in 0..SPAN {
            let p = p.with_y(column.low + i as i32);
            column.filled[i] = self.filled(p);
            column.snow[i] = self.snow(p);
            column.wet[i] = self.is_water(p);
        }
        column
    }

    /// How high it stands in a cell, or swims, if it can.
    fn floor(&self, p: IVec3) -> Option<f32> {
        self.column(p).floor(p.y)
    }

    /// What it takes to get a cell out of the way.
    fn work(&self, p: IVec3) -> Option<u32> {
        let claws = self.gait.claws.as_ref()?;
        if self.gait.through == Through::Nothing {
            return None;
        }
        let time = || self.world.clearing_time(p, claws).map(|t| (t * DIGGING) as u32);
        *self.worked.borrow_mut().entry(p).or_insert_with(time)
    }

    /// What's in the way from one height to a cell where it'll be at another.
    fn in_the_way<'b>(
        &self,
        from: (IVec3, f32, &'b Column),
        to: (IVec3, f32, &'b Column),
    ) -> impl Iterator<Item = IVec3> + use<'b> {
        let top = (from.1.max(to.1) + self.gait.tall - 0.02).ceil() as i32;
        // Also as it steps up, its head is still over where it was.
        let above = if to.1 > from.1 { from.0.y + 1..top } else { 0..0 };
        // It may stand on what's in the cell, or else has to get that out of the way.
        let there = to.0.y + i32::from(to.1 > to.0.y as f32)..top;
        let above = above.filter(move |y| from.2.filled(*y) > 0.0).map(move |y| from.0.with_y(y));
        above.chain(there.filter(move |y| to.2.filled(*y) > 0.0).map(move |y| to.0.with_y(y)))
    }

    /// Whether there's room to stand in a cell.
    fn has_room(&self, p: IVec3, height: f32, column: &Column) -> bool {
        self.in_the_way((p, height, column), (p, height, column)).next().is_none()
    }

    /// What it costs to be somewhere, if it would be.
    fn cost(&self, p: IVec3) -> Option<u32> {
        let at = center(p);
        if self.gait.fires.iter().any(|f| f.distance(at) < FEARS_FIRE) {
            return None;
        }
        let nears = self.gait.flees.is_some_and(|(from, far)| from.distance(at) < far - 1.0);
        let is_wet = self.is_water(p);
        let runs = || self.world.flowing(p).map_or(0.0, |f| f.velocity.length());
        if is_wet && self.gait.stems.is_some_and(|most| runs() > most) {
            return None;
        }
        let wet = if is_wet { self.gait.wet? } else { 0 };
        let deep = if self.snow(p) >= 1.0 { IN_SNOW } else { 0 };
        Some(wet + deep + if nears { NEARS } else { 0 })
    }

    /// Whether it walks straight from the bottom of one cell to another, without a jump.
    fn is_level(&self, start: Point, to: IVec3) -> bool {
        let from = start.floor().as_ivec3();
        if from.y != to.y || self.gait.swims || self.gait.flies {
            return false;
        }
        let way = center(to) - start;
        let count = (way.length() * 4.0).ceil() as i32;
        let wet = self.is_water(from);
        let mut last = [None; 4];
        (0..=count).all(|i| {
            let at = start + way * (i as f32 / count as f32);
            last.iter_mut().enumerate().all(|(corner, last)| {
                let side = |bit: usize| if corner & bit == 0 { -HALF } else { HALF };
                let p = (at + Vec3::new(side(1), 0.5, side(2))).floor().as_ivec3();
                if last.is_some_and(|l: (IVec3, f32)| l.0 == p) {
                    return true;
                }
                let column = self.column(p);
                let Some(h) = column.floor(p.y) else { return false };
                let before = last.map_or(h, |l| l.1);
                let rises = |(q, l): (IVec3, f32)| h <= l || self.has_room(q, h, &self.column(q));
                let rises = last.is_none_or(rises);
                *last = Some((p, h));
                let same = (h - before).abs() <= STEP && self.is_water(p) == wet && self.cost(p).is_some();
                // With its head where it was, as it steps down.
                same && rises && self.has_room(p, h.max(before), &column)
            })
        })
    }

    /// The cell that an animal here counts as in: the one it stands on most.
    fn start(&self, pos: Point, width: f32) -> Option<IVec3> {
        if self.gait.swims || self.gait.flies {
            let p = (pos + Vec3::Y * if self.gait.flies { 0.0 } else { 0.2 }).floor().as_ivec3();
            return Some(p).filter(|p| self.is_free(*p));
        }
        let half = width / 2.0;
        let (lo, hi) = ((pos.raw() - half).floor().as_ivec3(), (pos.raw() + half).floor().as_ivec3());
        let y = pos.y.floor() as i32;
        let cells = columns_between(lo, hi);
        let cells = cells.flat_map(|(x, z)| (y - DOWN..=y + 2).map(move |y| IVec3::new(x, y, z)));
        let far = |p: IVec3, h: f32| 2.0 * (h - pos.y).abs() + (center(p) - pos).with_y(0.0).length();
        let cells = cells.filter_map(|p| Some((p, far(p, self.floor(p)?))));
        cells.min_by(|a, b| a.1.total_cmp(&b.1)).map(|c| c.0)
    }
}

/// Part of a column.
struct Column {
    low: i32,
    /// See `Ground::filled`.
    filled: [f32; SPAN],
    /// See `Ground::snow`.
    snow: [f32; SPAN],
    wet: [bool; SPAN],
}

impl Column {
    fn filled(&self, y: i32) -> f32 {
        self.filled.get((y - self.low) as usize).copied().unwrap_or(1.0)
    }

    fn snow(&self, y: i32) -> f32 {
        self.snow.get((y - self.low) as usize).copied().unwrap_or(0.0)
    }

    fn is_wet(&self, y: i32) -> bool {
        self.wet.get((y - self.low) as usize).copied().unwrap_or(false)
    }

    /// How high an animal stands in a cell, or swims, if it can. In a cell that's full of loose snow, it's at the bottom.
    fn floor(&self, y: i32) -> Option<f32> {
        if self.is_wet(y) {
            return (!self.is_wet(y + 1)).then_some(y as f32 + AFLOAT);
        }
        let snow = Some(self.snow(y)).filter(|snow| *snow < 1.0);
        match self.filled(y) {
            0.0 if self.snow(y) > 0.0 => Some(y as f32 + snow.unwrap_or(0.0)),
            0.0 => Some(self.filled(y - 1).max(self.snow(y - 1))).filter(|u| *u >= 1.0).map(|u| (y - 1) as f32 + u),
            filled if filled < 1.0 => Some(y as f32 + filled.max(snow.unwrap_or(0.0))),
            _ => None,
        }
    }
}

struct Node {
    cost: u32,
    height: f32,
    from: IVec3,
    done: bool,
}

/// Where an animal can get to.
pub(crate) struct Reach {
    /// Where it is.
    pos: Point,
    start: IVec3,
    nodes: Places<IVec3, Node>,
    /// Those that were looked at, the nearest first.
    seen: Vec<IVec3>,
    /// The goal that it gets to.
    found: Option<IVec3>,
}

impl Reach {
    /// Looks for the nearest of some goals, among at most so many cells, from where something this wide is.
    pub fn look(
        world: &World,
        gait: &Gait,
        (pos, width): (Point, f32),
        goals: &PlaceSet<IVec3>,
        most: usize,
    ) -> Option<Self> {
        let ground = Ground::new(world, gait);
        let start = ground.start(pos, width)?;
        // Whichever way around they're known from.
        let mut near = goals.iter().map(|g| near(*g, start));
        let any = near.next().unwrap_or(start);
        let (lo, hi) = near.fold((any, any), |(lo, hi), g| (lo.min(g), hi.max(g)));
        // At least this far.
        let left = |p: IVec3| {
            if goals.is_empty() {
                return 0;
            }
            let d = (p - p.clamp(lo, hi)).abs();
            if gait.flies {
                // Or a bit more, as there's a lot of air to look through.
                let (most, least) = (d.max_element(), d.min_element());
                let between = d.element_sum() - most - least;
                return (15 * most + 6 * between + 4 * least) as u32;
            }
            (10 * d.x.max(d.z) + 4 * d.x.min(d.z)) as u32
        };
        let height = ground.floor(start).unwrap_or(start.y as f32);
        let mut reach = Self { pos, start, nodes: Places::default(), seen: Vec::new(), found: None };
        reach.nodes.insert(start, Node { cost: 0, height, from: start, done: false });
        let mut queue = BinaryHeap::from([(Reverse(left(start)), start.to_array())]);
        while let Some((_, cell)) = queue.pop() {
            let from = IVec3::from_array(cell);
            let node = reach.nodes.get_mut(&from).expect("it's queued");
            if std::mem::replace(&mut node.done, true) {
                continue;
            }
            let (so_far, height) = (node.cost, node.height);
            reach.seen.push(from);
            if goals.contains(&from) {
                reach.found = Some(from);
                break;
            }
            if reach.seen.len() >= most {
                break;
            }
            let nodes = &mut reach.nodes;
            ground.steps(from, height, goals, |to, height, cost| {
                let cost = so_far + cost;
                if nodes.get(&to).is_none_or(|n| cost < n.cost && !n.done) {
                    nodes.insert(to, Node { cost, height, from, done: false });
                    queue.push((Reverse(cost + left(to)), to.to_array()));
                }
            });
        }
        Some(reach)
    }

    /// The cell that scores the most, given how many blocks it is to it, if it's another than this.
    fn best(&self, score: impl Fn(IVec3, f32) -> f32) -> Option<IVec3> {
        let scored = self.seen.iter().map(|&p| (score(p, self.nodes[&p].cost as f32 / 10.0), p));
        scored.max_by(|a, b| a.0.total_cmp(&b.0)).map(|s| s.1).filter(|p| *p != self.start)
    }

    /// The cell that's closest to any of the goals, if that's closer than this.
    fn closest(&self, goals: &PlaceSet<IVec3>) -> Option<IVec3> {
        let far = |p: IVec3| goals.iter().map(|g| off(*g, p).as_vec3().length()).fold(f32::INFINITY, f32::min);
        self.best(|p, way| -far(p) - 0.01 * way).filter(|p| far(*p) < far(self.start) - 1.0)
    }

    /// Every cell on the way to one that it gets to.
    fn cells(&self, to: IVec3) -> Vec<IVec3> {
        let before = |p: &IVec3| Some(self.nodes[p].from).filter(|from| from != p);
        let mut cells: Vec<_> = std::iter::successors(Some(to), before).collect();
        cells.reverse();
        cells
    }

    /// The way to a cell that it gets to.
    fn route(&self, world: &World, gait: &Gait, aim: Aim, to: IVec3, until: u32) -> Route {
        let ground = Ground::new(world, gait);
        let cells = self.cells(to);
        // From corner to corner.
        let (mut points, mut i) = (Vec::new(), 0);
        while i + 1 < cells.len() {
            let mut next = i + 1;
            while next + 1 < cells.len() && next - i < STRAIGHT && ground.is_level(center(cells[i]), cells[next + 1]) {
                next += 1;
            }
            points.push(cells[next]);
            i = next;
        }
        if points.is_empty() {
            points.push(to);
        }
        // From right here, if nothing is in the way.
        let here = self.pos.with_y(self.start.y as f32);
        let from = if ground.is_level(here, points[0]) { here } else { center(self.start) };
        Route { aim, points, at: 0, from, arrives: self.found == Some(to), until }
    }
}

impl Ground<'_> {
    /// Every cell that it gets to from another in a step, how high it is there, and what that costs.
    fn steps(&self, from: IVec3, height: f32, goals: &PlaceSet<IVec3>, mut go: impl FnMut(IVec3, f32, u32)) {
        if self.gait.flies {
            let sides = || -1..=1;
            for d in sides().flat_map(|x| sides().flat_map(move |y| sides().map(move |z| IVec3::new(x, y, z)))) {
                // Not across corners.
                let (lo, hi) = (d.min(IVec3::ZERO), d.max(IVec3::ZERO));
                let mut cells = cells_between(lo, hi);
                if d != IVec3::ZERO && cells.all(|c| self.is_free(from + c)) {
                    let cost = [10, 14, 17][d.abs().element_sum() as usize - 1];
                    go(from + d, (from + d).y as f32, cost);
                }
            }
            return;
        }
        if self.gait.swims {
            for side in FLAT_SIDES.into_iter().chain([IVec3::Y, IVec3::NEG_Y]) {
                let to = from + side;
                if self.is_free(to) {
                    go(to, to.y as f32, 10);
                }
            }
            return;
        }
        let reaches_in = self.gait.reaches_in;
        // Those it brings down, or digs up, whoever is over or under it.
        let in_column = |p: IVec3| self.gait.digs_up && goals.iter().any(|g| same((p.x, p.z), (g.x, g.z)));
        let here = self.column(from);
        let stands = here.floor(from.y).is_some() || self.filled(from - IVec3::Y) > 0.0;
        let mut level = [false; 4];
        let up = self.gait.leaps.ceil() as i32;
        let leaps = if self.is_water(from) { self.gait.leaps_out } else { self.gait.leaps };
        for (i, side) in FLAT_SIDES.into_iter().enumerate().filter(|_| stands) {
            let there = self.column(from + side);
            for dy in -DOWN..=up {
                let to = from + side + IVec3::Y * dy;
                let is_goal = reaches_in && goals.contains(&to);
                // What's too high may be dug down.
                let floor = there.floor(to.y).filter(|h| h - height <= leaps);
                let h = match floor {
                    Some(h) => h,
                    None if is_goal => to.y as f32,
                    // Nobody digs down more than a block at a time.
                    None if self.gait.claws.is_none() || dy < -1 => continue,
                    None if there.filled(to.y) == 0.0 && !in_column(to) => continue,
                    None if there.filled(to.y - 1) == 0.0 && !in_column(to) => continue,
                    None => to.y as f32,
                };
                if h - height > leaps {
                    continue;
                }
                let Some(mut cost) = self.cost(to) else { continue };
                let in_the_way = self
                    .in_the_way((from, height, &here), (to, h, &there))
                    .filter(|p| !(reaches_in && goals.contains(p)));
                let mut work = Some(0);
                for p in in_the_way {
                    work = work.zip(self.work(p)).filter(|_| dy >= -1).map(|(a, b)| a + b);
                    if work.is_none() {
                        break;
                    }
                }
                let Some(work) = work else { continue };
                // On the way down, it goes through what's above that too.
                let through = (to.y + 1..from.y + 1).filter(|y| there.snow(*y) >= 1.0).count() as u32;
                cost += 10 + 8 * dy.unsigned_abs() + work + IN_SNOW * through;
                level[i] |= dy == 0 && work == 0 && floor.is_some_and(|h| (h - height).abs() <= STEP);
                go(to, h, cost);
            }
        }
        for (x, z) in [(0, 2), (0, 3), (1, 2), (1, 3)] {
            let to = from + FLAT_SIDES[x] + FLAT_SIDES[z];
            if !(level[x] && level[z]) {
                continue;
            }
            let there = self.column(to);
            if let Some(h) = there.floor(to.y).filter(|h| (h - height).abs() <= STEP)
                && let Some(cost) = self.cost(to)
                && self.has_room(to, h.max(height), &there)
                && self.has_room(from, h.max(height), &here)
            {
                go(to, h, 14 + cost);
            }
        }
        // Up and down through loose snow.
        for (to, lower) in [(from + IVec3::Y, from), (from - IVec3::Y, from - IVec3::Y)] {
            // What's packed on top of it is in the way.
            let is_loose = here.filled(lower.y) == 0.0 && here.filled(lower.y + 1) == 0.0;
            if is_loose
                && here.snow(lower.y) >= 1.0
                && let Some(h) = here.floor(to.y)
                && self.has_room(to, h, &here)
                && let Some(cost) = self.cost(to)
            {
                go(to, h, 10 + cost);
            }
        }
        if in_column(from) {
            let near_ground = (1..=up).any(|down| self.filled(from - IVec3::Y * down) > 0.0);
            for to in [from - IVec3::Y, from + IVec3::Y] {
                let ways = from.y > to.y || self.filled(from) > 0.0 || near_ground;
                let work = if self.filled(to) == 0.0 || goals.contains(&to) { Some(0) } else { self.work(to) };
                if let Some(work) = work.filter(|_| ways) {
                    go(to, to.y as f32, 10 + work);
                }
            }
        }
    }
}

impl World {
    /// Where something stands, floats or is about to land: the cell that others go to.
    pub(crate) fn cell_under(&self, pos: Point) -> IVec3 {
        let p = (pos + Vec3::Y * 0.1).floor().as_ivec3();
        let p = if self.at(p).is_some_and(Block::has_step) { p + IVec3::Y } else { p };
        if self.at(p).is_some_and(Block::is_water) {
            let up = (0..8).find(|y| !self.at(p + IVec3::Y * (y + 1)).is_some_and(Block::is_water));
            return p + IVec3::Y * up.unwrap_or(0);
        }
        // Only what fits through it is in one.
        if self.at(p).is_some_and(Block::is_flap) {
            return p;
        }
        // It may hang over an edge.
        Ground::new(self, &Gait::default()).start(pos, STANDS).unwrap_or(p)
    }
}

/// How many ticks it takes until one that found no way looks for one again.
fn gives_up_for(aim: Aim) -> u32 {
    if aim == Aim::Mother { LOOKS_FOR_MOTHER } else { LOOKS }
}

impl Animal {
    pub(crate) fn gait(&self) -> Gait {
        let jump = self.kind.jump_speed();
        let wet = match self.kind {
            Kind::Beaver | Kind::Goose => Some(0),
            // They're swept off.
            Kind::Chipmunk if self.on_ground => None,
            // Only as much as it's slower.
            Kind::Rat => Some((10.0 / SWIMS) as u32 - 10),
            _ => Some(WET),
        };
        // Nor do rats go in where they would be. Those that are in it already get out wherever they can.
        let stems = (self.kind == Kind::Rat && self.on_ground).then_some(RAIDS * SWIMS);
        Gait {
            tall: self.size().1,
            fits_flaps: self.fits_flaps(),
            leaps: self.kind.leaps(),
            leaps_out: (jump - SLOWED).powi(2) / (2.0 * GRAVITY),
            wet,
            stems,
            swims: self.kind.swims(),
            claws: Some(self.kind.claws()),
            ..Gait::default()
        }
    }

    /// Whether it's in the middle of a jump or a fall, and can't change its mind.
    pub(crate) fn is_in_the_air(&self) -> bool {
        self.airborne > 0.0
    }

    /// Where it's going next, if it's on its way there.
    pub(crate) fn next_to(&self, aim: Aim) -> Option<IVec3> {
        self.route.as_ref().filter(|r| r.aim == aim)?.next()
    }

    /// Go on with the way it's on: how it moves.
    pub(crate) fn walk(&mut self, world: &World, speed: f32) -> Vec3 {
        let on = self.route.as_mut().and_then(|r| r.go_on(world, self.pos));
        let Some((next, way)) = on else { return Vec3::ZERO };
        let is_over = (center(next) - self.pos).with_y(0.0).length() <= ARRIVES;
        if world.is_full_of_loose_snow(next) && is_over && self.pos.y > next.y as f32 {
            self.level = Some(next.y as f32);
            // Not onto the edge of what's next to it.
            return ((center(next) - self.pos).with_y(0.0) * 4.0).clamp_length_max(speed);
        }
        if self.body().under_snow(world) > 0.0 {
            self.level = Ground::new(world, &self.gait()).floor(next);
        }
        self.hops = next.y as f32 > self.pos.y + STEP || self.can_get_over(world, way);
        way * speed
    }

    /// Whether what's right ahead isn't too high.
    fn can_get_over(&self, world: &World, way: Vec3) -> bool {
        let gait = self.gait();
        let ahead = (self.pos + way * (self.size().0 / 2.0 + 0.3)).floor().as_ivec3();
        let ground = Ground::new(world, &gait);
        let top = |y: i32| y as f32 + ground.filled(ahead.with_y(y));
        let filled = |y: &i32| top(*y) > *y as f32;
        (ahead.y..ahead.y + 4).take_while(filled).last().is_some_and(|y| top(y) - self.pos.y <= gait.leaps)
    }

    /// Go wherever scores the most of the places around it, given how many blocks it is to them.
    pub(crate) fn pick(&mut self, world: &World, gait: &Gait, aim: Aim, until: u32, score: impl Fn(IVec3, f32) -> f32) {
        if self.is_in_the_air() {
            return;
        }
        let reach = Reach::look(world, gait, (self.pos, self.size().0), &PlaceSet::default(), AROUND_IT);
        self.route = reach.and_then(|r| Some(r.route(world, gait, aim, r.best(score)?, until)));
    }

    /// The way through the air until its middle is at a point, if there's one: where it turns, and that point.
    pub(crate) fn way_by_air(&self, world: &World, to: Point) -> Option<Vec<Point>> {
        let (from, size) = (self.middle(), self.size());
        if world.is_open(from, to, size) {
            return Some(vec![to]);
        }
        let gait = Gait { flies: true, ..Gait::default() };
        let goal = to.floor().as_ivec3();
        let reach = Reach::look(world, &gait, (from, size.0), &PlaceSet::from_iter([goal]), MOST)?;
        let mut ways: Vec<_> = reach.cells(reach.found?).into_iter().map(|p| Point::from(p.as_vec3() + 0.5)).collect();
        if !world.is_open(*ways.last()?, to, size) {
            return None;
        }
        ways.push(to);
        // From corner to corner.
        let (mut points, mut at, mut i) = (Vec::new(), from, 0);
        while i < ways.len() {
            let last = (i + STRAIGHT).min(ways.len() - 1);
            let next = (i + 1..=last).rev().find(|&j| world.is_open(at, ways[j], size)).unwrap_or(i);
            at = ways[next];
            points.push(at);
            i = next + 1;
        }
        Some(points)
    }

    /// Whether it gets to one of these cells, as far as it can tell from here.
    pub(crate) fn could_reach(&self, world: &World, goals: &PlaceSet<IVec3>) -> bool {
        if goals.is_empty() {
            return false;
        }
        let reach = Reach::look(world, &self.gait(), (self.pos, self.size().0), goals, MOST);
        reach.is_some_and(|r| r.found.is_some() || r.seen.len() >= MOST)
    }

    /// Whether it would look for a way now, rather than go on with the one it's on or wait.
    pub(crate) fn looks_again(&self, aim: Aim, ticks: u32) -> bool {
        let on_it = self.route.as_ref().is_some_and(|r| r.aim == aim && ticks < r.until);
        !on_it && ticks >= self.looked[aim as usize]
    }

    /// Keep to the way it's on until this tick, before it looks for a better one.
    pub(crate) fn go_on_until(&mut self, tick: u32) {
        if let Some(route) = &mut self.route {
            route.until = tick;
        }
    }

    /// Whether it's in the air, so that it goes on as it does.
    fn cant_turn(&self) -> bool {
        self.is_in_the_air() && !self.kind.swims()
    }

    pub(crate) fn is_under_way(&self, aim: Aim) -> bool {
        self.next_to(aim).is_some()
    }
}

impl Sim {
    /// What's in an animal's way to the cell it goes to next.
    pub(crate) fn obstacle(&self, animal: &Animal, next: IVec3) -> Option<IVec3> {
        let gait = Gait { through: Through::Soft, ..animal.gait() };
        let ground = Ground::new(&self.world, &gait);
        let here = (animal.pos + Vec3::Y * 0.1).floor().as_ivec3();
        let (from, to) = (ground.column(here), ground.column(next));
        let height = to.floor(next.y).filter(|h| h - animal.pos.y <= gait.leaps).unwrap_or(next.y as f32);
        let in_the_way = ground.in_the_way((here, animal.pos.y, &from), (next, height, &to));
        in_the_way.into_iter().find(|p| ground.work(*p).is_some())
    }

    /// The nearest by foot of some cells that an animal gets to. If it's too far to tell, it's the nearest one.
    pub(crate) fn nearest_reached(&self, animal: &Animal, goals: &PlaceSet<IVec3>) -> Option<IVec3> {
        let looks = &self.animals.looks;
        if self.have_looked_enough() || animal.is_in_the_air() {
            return None;
        }
        let reach = Reach::look(&self.world, &animal.gait(), (animal.pos, animal.size().0), goals, MOST)?;
        looks.set(looks.get() + reach.seen.len());
        let far = |p: &IVec3| center(*p).distance(animal.pos);
        let nearest = || goals.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)));
        reach.found.or_else(|| nearest().filter(|_| reach.seen.len() >= MOST))
    }

    /// Set an animal on its way to a point, or at least closer. Returns whether it can.
    pub(crate) fn gets_to(&self, animal: &mut Animal, aim: Aim, at: Point) -> bool {
        let goal = || PlaceSet::from_iter([self.world.cell_under(at)]);
        self.finds_way(animal, aim, (Through::Nothing, true), goal) == Some(true)
    }

    /// Whether all animals have looked at so much in this tick that the rest have to wait for the next.
    fn have_looked_enough(&self) -> bool {
        self.animals.looks.get() >= MOST
    }

    /// Whether an animal can't look for a new way in this tick: it's in the air, or others have looked at so much already.
    pub(crate) fn has_to_wait(&self, animal: &Animal) -> bool {
        animal.cant_turn() || self.have_looked_enough()
    }

    /// Set an animal on its way to the nearest of some goals. Returns whether it gets there, or at least `closer`, if it
    /// can tell already.
    pub(crate) fn finds_way(
        &self,
        animal: &mut Animal,
        aim: Aim,
        (through, closer): (Through, bool),
        goals: impl FnOnce() -> PlaceSet<IVec3>,
    ) -> Option<bool> {
        let quick = matches!(aim, Aim::Prey | Aim::Player | Aim::Foe);
        // Not all at once.
        let apart = (animal.habit * LOOKS_QUICKLY as f32) as u32;
        let until = self.ticks + apart + if quick { LOOKS_QUICKLY } else { LOOKS };
        let is_on_it = animal.route.as_ref().is_some_and(|r| r.aim == aim);
        if animal.cant_turn() {
            return is_on_it.then_some(true);
        }
        if let Some(route) = animal.route.as_ref().filter(|r| r.aim == aim && self.ticks < r.until) {
            return Some(route.arrives || route.next().is_some());
        }
        // It knows that it can't.
        if self.ticks < animal.looked[aim as usize] {
            return Some(false);
        }
        let looks = &self.animals.looks;
        if self.have_looked_enough() {
            return is_on_it.then_some(true);
        }
        animal.looked[aim as usize] = self.ticks + apart + gives_up_for(aim);
        let goals = goals();
        let fires = if animal.fights() { self.burning().collect() } else { Vec::new() };
        // Those that would work their way to something also get at it without.
        let reaches_in = through != Through::Nothing;
        let gait = Gait {
            through,
            fires,
            reaches_in,
            digs_up: matches!(aim, Aim::Player | Aim::Prey | Aim::Foe),
            ..animal.gait()
        };
        let at = (if gait.flies { animal.middle() } else { animal.pos }, animal.size().0);
        let reach = if goals.is_empty() { None } else { Reach::look(&self.world, &gait, at, &goals, MOST) };
        looks.set(looks.get() + reach.as_ref().map_or(0, |r| r.seen.len()));
        let closest = |reach: &Reach| if closer { reach.closest(&goals) } else { None };
        let to = reach.as_ref().and_then(|reach| reach.found.or_else(|| closest(reach)));
        let route = reach.zip(to).map(|(reach, to)| reach.route(&self.world, &gait, aim, to, until));
        let found = route.is_some();
        if found || is_on_it {
            animal.route = route;
        }
        // It may look again at once if it has gone another way since.
        if found {
            animal.looked[aim as usize] = 0;
        }
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn nobody_plans_to_go_through_packed_snow_that_lies_on_loose_snow() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let here = IVec3::new(3, made::GROUND + 20, 3);
        // One column of loose snow, with stone all around.
        for p in columns((-1..=1).flat_map(|x| (-1..=1).map(move |z| here + IVec3::new(x, 0, z))), 1, 1) {
            let is_open = (p.x, p.z) == (here.x, here.z) && p.y >= here.y;
            world.set(p, if is_open { Block::Snow } else { Block::Stone });
        }
        let up = PlaceSet::from_iter([here + IVec3::Y]);
        let beaver = Animal::at(Kind::Beaver, center(here));
        assert!(beaver.could_reach(&world, &up));
        world.set(here + IVec3::Y, Block::PackedSnow);
        assert!(!beaver.could_reach(&world, &up));
    }

    #[test]
    fn it_goes_down_through_loose_snow_to_what_is_under_it() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 1);
        for (x, z) in (-5..=5).flat_map(|x| (-5..=5).map(move |z| (x, z))) {
            (-1..6).for_each(|y| {
                let block = [Block::Stone, Block::Snow, Block::Snow][(y + 1).min(2) as usize];
                sim.world.set(middle + IVec3::new(x, y, z), if y < 2 { block } else { Block::Air });
            });
        }
        for kind in [Kind::Hare, Kind::Rat, Kind::Deer, Kind::Bear] {
            let mut animal = Animal::at(kind, center(middle + IVec3::Y * 2));
            let goals = || PlaceSet::from_iter([middle + IVec3::X * 2]);
            let gets_there = (0..60 * 60).any(|_| {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                sim.finds_way(&mut animal, Aim::Meal, (Through::Nothing, false), goals);
                let wanted = animal.walk(&sim.world, 1.2);
                animal.step(&sim.world, wanted, animal.hops);
                (animal.pos - center(middle + IVec3::X * 2)).length() < ARRIVES + 0.05
            });
            assert!(gets_there, "{kind:?}: {}", animal.pos);
        }
    }

    #[test]
    fn it_finishes_a_block_unless_who_it_is_after_is_gone() {
        let end = IVec3::new(3, 20, 3);
        let until = |after: IVec3| {
            let mut route =
                Route { points: vec![end], at: 0, from: center(end), aim: Aim::Prey, until: 10, arrives: true };
            route.keep_digging(center(after), 50);
            route.until
        };
        assert!(until(end + IVec3::X * 2) > 50);
        assert_eq!(until(end + IVec3::X * 9), 10);
    }

    #[test]
    fn young_that_cannot_get_to_their_mother_wait_before_they_look_again() {
        let mut sim = made::sim(1, 1);
        let mut hare = Animal::at(crate::animals::Kind::Hare, sim.world.prepare(8, 8));
        // Nothing to get to.
        let mut looks = |sim: &Sim| {
            let mut looked = false;
            sim.finds_way(&mut hare, Aim::Mother, (Through::Nothing, true), || {
                looked = true;
                PlaceSet::default()
            });
            looked
        };
        assert!(looks(&sim) && !looks(&sim));
        sim.ticks += LOOKS_FOR_MOTHER - 1;
        assert!(!looks(&sim));
        sim.ticks += 1 + LOOKS_QUICKLY;
        assert!(looks(&sim));
    }

    #[test]
    fn nobody_steps_up_with_its_head_under_a_branch() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let (here, side) = (IVec3::new(3, made::GROUND + 20, 3), IVec3::X);
        for p in columns((-2..=4).flat_map(|x| (-2..=2).map(move |z| here + IVec3::new(x, 0, z))), 1, 3) {
            world.set(p, if p.y < here.y { Block::Stone } else { Block::Air });
        }
        // There's only one way out, up half a block.
        for p in [here - IVec3::X, here + IVec3::Z, here - IVec3::Z].into_iter().flat_map(|p| columns([p], 0, 2)) {
            world.set(p, Block::Stone);
        }
        world.set(here + side, Block::Slab);
        let wolf = Animal::at(Kind::Wolf, center(here));
        let goals = PlaceSet::from_iter([here + side * 3]);
        assert!(wolf.could_reach(&world, &goals));
        world.set(here + IVec3::Y, Block::SpruceLeaves);
        assert!(!wolf.could_reach(&world, &goals));
        // A hare is low enough.
        assert!(Animal::at(Kind::Hare, center(here)).could_reach(&world, &goals));
    }
}
