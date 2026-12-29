//! How animals find their way: around things, over them, or through them. All kinds do it the same way, each with its own
//! `Gait`. They look for where they want to go from where they are, so they also find out if they can't get there.
//!
//! Those that walk go by `footing`, which knows where one can stand: first from area to area, however far that is, and then
//! spot by spot through the first few of those areas. Loose snow makes no difference to their way: they float near its top,
//! and only go down in it where there's no room over it, or if that's where what they want is. Only those that can't walk
//! somewhere look at the blocks around them, for where to dig.

use crate::animals::{Animal, DECIDES, Kind, RAIDS, RESTLESS, SWIMS};
use crate::body::{GAP, STEP, cells_between, columns_between};
use crate::digging::Claws;
use crate::footing::{self, Spot, Treads, fits};
use crate::hash::{HashMap, HashSet};
use crate::heading;
use crate::overland::{Key, Ledges, apart};
use crate::places::{PlaceSet, Places, same};
use crate::player::GRAVITY;
use crate::snow::DEEPEST;
use crate::torus::{near, off};
use crate::vitals::{SAFE_FALL, survives_fall};
use crate::world::Lookup;
use crate::{Block, FLAT_SIDES, Flat, Point, Sim, World};
use glam::{IVec3, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f32::consts::FRAC_PI_2;

/// How many cells one looks at, at most: for something, and for somewhere around it to go. Once all have looked at as
/// many for something in a tick, the rest have to wait for the next.
pub(crate) const MOST: usize = 2000;
const AROUND_IT: usize = 250;
/// How many cells one looks at to stroll somewhere, at most.
const STROLLS_OVER: usize = 60;
/// How many areas one looks at, at most.
const MOST_AREAS: usize = 1000;
/// And around what it wants, to tell whether that's shut in.
const MOST_AROUND: usize = 200;
/// The same for a herd that's held up, which goes farther: areas, and cells on the way through those.
const MOST_AREAS_FAR: usize = 10_000;
const MOST_FAR: usize = 10_000;
/// Up to how many areas far it looks all around for the way, and through how many of them it plans it at a time. By the time
/// it's through those, it has looked again.
const NEARBY: usize = 3;
const PLANS: usize = 6;
/// Every how many cells of a long way are places to go by.
const PLACES: usize = 12;
/// Ticks between looking for a way, also for whoever is after someone that moves.
pub(crate) const LOOKS: u32 = 60;
pub(crate) const LOOKS_QUICKLY: u32 = 20;
/// And until the young that can't get to their mother look again: many can't for long, and finding that out takes the most.
const LOOKS_FOR_MOTHER: u32 = 5 * LOOKS;
/// How far down they go at once, in blocks.
pub(crate) const DOWN: i32 = 4;
/// How much worse than land most find water, in tenths of blocks.
pub(crate) const WET: u32 = 30;
/// What a second of digging is worth in tenths of blocks of walking, and getting closer to what it flees from.
const DIGGING: f32 = 40.0;
const NEARS: u32 = 60;
/// How eager those are who dig: walking all around it first wouldn't help, as they know that they can't walk there.
const DIGS_ON: u32 = 10;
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
/// How far ahead those that run without looking for a way want it to be clear, or at least, where it's narrow, and every how
/// far they check, in blocks.
const CLEAR_AHEAD: [f32; 2] = [3.0, 1.0];
const CHECKS: f32 = 0.5;
/// By how much they turn aside for that, in radians: never back to what they run from.
const TURNS_ASIDE: [f32; 5] = [0.0, 0.4, 0.8, 1.2, FRAC_PI_2];
/// How close they come to the middle of a cell before they go on.
const ARRIVES: f32 = 0.3;

/// How near a lit fire wolves and bears don't go, in blocks.
pub(crate) const FEARS_FIRE: f32 = 6.0;

/// What an animal can get over, and through.
#[derive(Default)]
pub(crate) struct Gait {
    /// How high it is, and how high it jumps, also out of water, in blocks.
    pub tall: f32,
    pub leaps: f32,
    pub leaps_out: f32,
    /// How far down it jumps, in blocks, and whether it only does where it could also get back.
    falls: f32,
    pub returns: bool,
    /// How much worse than land it finds water, in tenths of blocks, if it goes in at all.
    pub wet: Option<u32>,
    /// How fast water can run for it to go in, in blocks per second, if that matters.
    stems: Option<f32>,
    /// Whether it gets through animal flaps.
    pub fits_flaps: bool,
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
    /// And whom it keeps farther away from, and how far.
    shuns: Vec<(Point, f32)>,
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
        Self { flees: Some((from, from.distance(pos))), returns: false, ..self }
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
    /// On a tree or in a hoard, for a bear.
    Cones,
}

pub(crate) const AIMS: usize = Aim::Cones as usize + 1;

/// The way an animal goes.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    pub aim: Aim,
    /// The cells where it turns, jumps or works, up to where it ends.
    points: Vec<IVec3>,
    at: usize,
    /// Where the line to the next of them starts.
    from: Point,
    /// What it's for, if it gets there. The route may end on the way to that, if it's far.
    #[serde(skip)]
    goal: Option<IVec3>,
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

    /// What it's on its way to, however far that is, or where it ends if it gets to none.
    pub fn goal(&self) -> Option<IVec3> {
        self.goal.or_else(|| self.end())
    }

    /// Whether it ends on the way to its goal, as that's far.
    pub fn ends_partway(&self) -> bool {
        self.arrives && self.goal.is_some_and(|goal| self.end() != Some(goal))
    }

    /// Whether it's at such an end, and has to look for the rest of the way.
    pub fn is_through_a_part(&self) -> bool {
        self.next().is_none() && self.ends_partway()
    }

    /// Finish the block that it digs before it looks again, or it would begin another hole each time that who it's after
    /// moves. Not if they're somewhere else by now.
    pub fn keep_digging(&mut self, after: Point, ticks: u32) {
        if self.end().is_some_and(|end| center(end).distance(after) < KEEPS_DIGGING) {
            self.until = self.until.max(ticks + DECIDES + 1);
        }
    }

    /// Go on with it from here: where it goes next, and which way that is. In loose snow, its feet float so `deep`.
    pub fn go_on(&mut self, world: &World, pos: Point, deep: f32) -> Option<(IVec3, Vec3)> {
        while let Some(p) = self.next() {
            let to = center(p) - pos;
            // It falls the rest of the way. In loose snow, it floats over where it goes, but for the end.
            let lowest = match world.is_full_of_loose_snow(p) {
                true if self.goal == Some(p) => -2.0 * GAP,
                true => f32::NEG_INFINITY,
                false => -1.3,
            };
            if to.with_y(0.0).length() > ARRIVES || !(lowest..0.7).contains(&rise(world, pos, p, deep)) {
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

/// How far up a cell is from where someone is whose feet float so `deep` in loose snow. If it's on top of that, they're
/// there as soon as they float under it.
fn rise(world: &World, from: Point, p: IVec3, deep: f32) -> f32 {
    let up = center(p).y - from.y;
    let is_on_snow = !world.is_full_of_loose_snow(p) && world.is_full_of_loose_snow(p - IVec3::Y);
    if is_on_snow { less_deep(up, deep) } else { up }
}

/// How far up something on or in loose snow is from where someone is, less how deep they float under it.
fn less_deep(up: f32, deep: f32) -> f32 {
    if up > 0.0 { (up - deep).max(0.0) } else { up }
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

/// What's around those that swim, fly or dig: they go by the blocks.
struct Ground<'a> {
    world: &'a World,
    gait: &'a Gait,
    blocks: Lookup<'a>,
    treads: Treads<'a>,
    ledges: Ledges<'a>,
    /// What's known of `work`.
    worked: RefCell<Places<IVec3, Option<u32>>>,
}

impl<'a> Ground<'a> {
    fn new(world: &'a World, gait: &'a Gait) -> Self {
        let (blocks, treads, ledges) = (Lookup::new(world), Treads::new(world), Ledges::new(world, gait));
        Self { world, gait, blocks, treads, ledges, worked: RefCell::default() }
    }

    /// Whether it doesn't jump down from one spot to another, as it wouldn't get back.
    fn strands(&self, (from, here): (IVec3, Spot), (to, there): (IVec3, Spot)) -> bool {
        let back = if there.is_wet() { self.gait.leaps_out } else { self.gait.leaps };
        let areas = || self.treads.area(from).zip(self.treads.area(to));
        there.rise(here) > back && areas().is_some_and(|(from, to)| self.ledges.strands(from, to))
    }

    /// How much of a cell is in the way, from the bottom.
    fn filled(&self, p: IVec3) -> f32 {
        let Some(block) = self.blocks.at(p).filter(|_| p.y >= 0) else { return 1.0 };
        if self.gait.fits_flaps && block.is_flap() { 0.0 } else { footing::filled(block) }
    }

    fn is_water(&self, p: IVec3) -> bool {
        self.blocks.at(p).is_some_and(Block::is_water)
    }

    /// Whether a fish or a bird gets through a cell.
    fn is_free(&self, p: IVec3) -> bool {
        if self.gait.flies { !self.world.stops_birds(p) } else { self.is_water(p) }
    }

    /// How high it stands in a cell, or swims, if it can.
    fn floor(&self, p: IVec3) -> Option<f32> {
        self.treads.at(p).filter(|spot| self.gait.fits_flaps || !spot.is_flap()).map(Spot::height)
    }

    /// What it takes to get a cell out of the way.
    fn work(&self, p: IVec3) -> Option<u32> {
        let claws = self.gait.claws.as_ref()?;
        let time = || self.world.clearing_time(p, claws).map(|t| (t * DIGGING) as u32);
        *self.worked.borrow_mut().entry(p).or_insert_with(time)
    }

    /// What's in the way from one cell, where it's at a height, to another where it'll be at another.
    fn in_the_way(&self, from: (IVec3, f32), to: (IVec3, f32)) -> impl Iterator<Item = IVec3> {
        let top = (from.1.max(to.1) + self.gait.tall - 0.02).ceil() as i32;
        // Also as it steps up, its head is still over where it was.
        let above = if to.1 > from.1 { from.0.y + 1..top } else { 0..0 };
        // It may stand on what's in the cell, or else has to get that out of the way.
        let there = to.0.y + i32::from(to.1 > to.0.y as f32)..top;
        let cells = above.map(move |y| from.0.with_y(y)).chain(there.map(move |y| to.0.with_y(y)));
        cells.filter(|p| self.filled(*p) > 0.0)
    }

    /// What it costs to be somewhere, if it would be.
    fn cost(&self, p: IVec3) -> Option<u32> {
        let at = center(p);
        let shuns = self.gait.shuns.iter().any(|(p, far)| p.distance(at) < *far);
        if shuns || self.gait.fires.iter().any(|f| f.distance(at) < FEARS_FIRE) {
            return None;
        }
        let nears = self.gait.flees.is_some_and(|(from, far)| from.distance(at) < far - 1.0);
        // Nobody walks into a fire.
        if self.world.at(p).is_some_and(|b| b.fire() > 0.0) {
            return None;
        }
        let is_wet = self.is_water(p);
        let runs = || self.world.flowing(p).map_or(0.0, |f| f.velocity.length());
        if is_wet && self.gait.stems.is_some_and(|most| runs() > most) {
            return None;
        }
        let wet = if is_wet { self.gait.wet? } else { 0 };
        Some(wet + if nears { NEARS } else { 0 })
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
                if last.is_some_and(|l: (IVec3, Spot)| l.0 == p) {
                    return true;
                }
                let Some(spot) = self.treads.at(p).filter(|s| self.gait.fits_flaps || !s.is_flap()) else {
                    return false;
                };
                let before = last.map_or(spot, |l| l.1);
                *last = Some((p, spot));
                let same = before.rise(spot).abs() <= STEP && spot.is_wet() == wet && self.cost(p).is_some();
                same && fits(before.clearance(spot), self.gait.tall)
            })
        })
    }

    /// Whether something this wide gets straight on this way for so many blocks, and if so, whether it goes
    /// into water there, or doesn't get out if it's in some.
    fn runs_on(&self, pos: Point, width: f32, way: Vec3, far: f32) -> Option<bool> {
        let start = self.treads.at(self.start(pos, width)?)?;
        let aside = aside(way, width);
        let (mut here, mut meets_water) = (start, false);
        for i in 1..=(far / CHECKS) as i32 {
            let leaps = if here.is_wet() { self.gait.leaps_out } else { self.gait.leaps };
            let next = |side: Vec3, falls: f32| {
                let p = (pos + side + way * (i as f32 * CHECKS)).floor().as_ivec3();
                let gets_to = |spot: &&Spot| {
                    (-falls..=leaps).contains(&here.rise(**spot))
                        && fits(here.clearance(**spot), self.gait.tall)
                        && (self.gait.fits_flaps || !spot.is_flap())
                };
                self.treads.column(p.x, p.z).iter().rev().find(gets_to).copied()
            };
            // Its sides may be over a drop, however deep, as its middle holds it up.
            let sides = [next(aside, f32::INFINITY)?, next(-aside, f32::INFINITY)?];
            here = next(Vec3::ZERO, DOWN as f32)?;
            meets_water |= here.is_wet() || sides.into_iter().any(Spot::is_wet);
        }
        Some(if start.is_wet() { here.is_wet() } else { meets_water })
    }

    /// The cell that an animal here counts as in: the one it stands on most.
    fn start(&self, pos: Point, width: f32) -> Option<IVec3> {
        if self.gait.swims || self.gait.flies {
            let p = (pos + Vec3::Y * if self.gait.flies { 0.0 } else { 0.2 }).floor().as_ivec3();
            return Some(p).filter(|p| self.is_free(*p));
        }
        self.treads.under(pos, width)
    }
}

impl Treads<'_> {
    /// The spot that something this wide is on, or in the loose snow over.
    pub(crate) fn under(&self, pos: Point, width: f32) -> Option<IVec3> {
        let half = width / 2.0;
        let (lo, hi) = ((pos.raw() - half).floor().as_ivec3(), (pos.raw() + half).floor().as_ivec3());
        let spots = columns_between(lo, hi).flat_map(|(x, z)| {
            let spots = self.column(x, z).iter().filter(|spot| spot.height() < pos.y + 3.0);
            spots.map(move |spot| (IVec3::new(x, spot.y(), z), *spot))
        });
        let far = spots.filter_map(|(p, spot)| {
            // Anywhere in the snow is as good.
            let up = pos.y - spot.height();
            let snowy = |y: i32| self.world.is_full_of_loose_snow(p.with_y(y));
            let up = if (p.y..pos.y.floor() as i32).all(snowy) { up.min(0.0) } else { up };
            let is_near = up.abs() <= DOWN as f32 + 1.0;
            is_near.then(|| (p, 2.0 * up.abs() + (center(p) - pos).with_y(0.0).length()))
        });
        far.min_by(|a, b| a.1.total_cmp(&b.1)).map(|c| c.0)
    }

    /// The spot to stand on for what's in a cell: that one, or the one under the loose snow that it's on.
    fn spot_for(&self, p: IVec3) -> Option<IVec3> {
        // Nobody stands in what's solid.
        if self.world.at(p).is_none_or(|b| !b.is_flap() && footing::filled(b) >= 1.0) {
            return None;
        }
        let snowy = (1..=DEEPEST).map(|down| p - IVec3::Y * down).take_while(|p| self.world.is_full_of_loose_snow(*p));
        std::iter::once(p).chain(snowy).find(|p| self.at(*p).is_some())
    }
}

struct Node {
    cost: u32,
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
    /// Where it gets to: a goal, or somewhere on the way to one that's far.
    found: Option<IVec3>,
    /// The goal that it's for, then.
    goal: Option<IVec3>,
    /// Whether it can't get to any, if it found none. Otherwise it's too far to tell.
    knows: bool,
    /// How many cells and areas were looked at.
    looked: usize,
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
    fn spread(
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
        world: &World,
        gait: &Gait,
        (pos, width): (Point, f32),
        goals: &PlaceSet<IVec3>,
        most: usize,
    ) -> Option<Self> {
        let ground = Ground::new(world, gait);
        let start = ground.start(pos, width)?;
        if gait.swims || gait.flies {
            let goal = bounds(goals.iter().copied(), start);
            let steps = |from, go: &mut dyn FnMut(IVec3, u32)| ground.free_steps(from, go);
            return Some(Self::spread(gait, (pos, start), (goal, 1), |p| goals.contains(&p), most, steps));
        }
        Some(Self::walk(&ground, (pos, start), goals, most))
    }

    fn walk(ground: &Ground, (pos, start): (Point, IVec3), goals: &PlaceSet<IVec3>, most: usize) -> Self {
        let (gait, treads) = (ground.gait, &ground.treads);
        // The spots that those are at, but for what's in reach from beside it.
        let mut ends: Places<IVec3, IVec3> = Places::default();
        for goal in goals {
            if let Some(spot) = treads.spot_for(*goal) {
                let end = ends.entry(spot).or_insert(*goal);
                *end = if goal.y < end.y { *goal } else { *end };
            }
        }
        let spread = |goal, is_goal: &dyn Fn(IVec3) -> bool, corridor: Option<&HashSet<Key>>| {
            let steps = |from, go: &mut dyn FnMut(IVec3, u32)| ground.steps(from, goals, corridor, go);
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
                ground.reaches_from(*goal, goals).for_each(|spot| want(spot, *goal));
            }
        }
        let left = |key: Key, area: &footing::Area| apart(area.bounds(key.0), goal);
        let crossing = ground.world.cross(gait, first, |key, _| wanted.contains_key(&key), left, MOST_AREAS);
        let way = &crossing.way;
        // If it's far, it only goes to the last of the areas that it plans through, or one after that.
        let is_far = crossing.arrives && way.len() > PLANS;
        let after: HashSet<Key> = if is_far { way[PLANS - 1..].iter().copied().collect() } else { HashSet::default() };
        let box_of = |key: Key| {
            let (lo, hi) = ground.world.area(key)?.bounds(key.0);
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
                let (is_shut, more) = ground.world.is_shut_off(gait, wanted.keys().copied(), first, MOST_AROUND);
                (reach.knows, looked) = (is_shut, looked + more);
            }
        }
        reach.looked = looked + ground.ledges.looked.get();
        Self { ends, ..reach }
    }

    /// The same, but it digs through what's in its way, or up to what it wants.
    fn dig(
        world: &World,
        gait: &Gait,
        (pos, width): (Point, f32),
        goals: &PlaceSet<IVec3>,
        most: usize,
    ) -> Option<Self> {
        let ground = Ground::new(world, gait);
        let start = ground.start(pos, width)?;
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| ground.digs(from, goals, go);
        let goal = bounds(goals.iter().copied(), start);
        let reach = Self::spread(gait, (pos, start), (goal, DIGS_ON), |p| goals.contains(&p), most, steps);
        Some(Self { looked: reach.looked + ground.ledges.looked.get(), ..reach })
    }

    /// Look for a way straight toward a cell, over so many cells at most. It looks at all of those unless it may end there.
    fn toward(
        world: &World,
        gait: &Gait,
        (pos, width): (Point, f32),
        (to, may_end): (IVec3, bool),
        most: usize,
    ) -> Option<Self> {
        let ground = Ground::new(world, gait);
        let start = ground.start(pos, width)?;
        let none = PlaceSet::default();
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| match gait.swims || gait.flies {
            true => ground.free_steps(from, go),
            false => ground.steps(from, &none, None, go),
        };
        let to = near(to, start);
        Some(Self::spread(gait, (pos, start), (Some((to, to)), 1), |p| may_end && same(p, to), most, steps))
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
        // From right here, if nothing is in the way.
        let here = self.pos.with_y(self.start.y as f32);
        let first = points.first().copied().unwrap_or(to);
        let from = if ground.is_level(here, first) { here } else { center(self.start) };
        points.pop();
        points.push(self.ends.get(&to).copied().unwrap_or(to));
        let arrives = self.found == Some(to);
        Route { aim, points, at: 0, from, goal: self.goal.filter(|_| arrives), arrives, until }
    }
}

impl Ground<'_> {
    /// Every cell that a fish or a bird gets to from another in a step, and what that costs.
    fn free_steps(&self, from: IVec3, go: &mut dyn FnMut(IVec3, u32)) {
        if self.gait.flies {
            let sides = || -1..=1;
            for d in sides().flat_map(|x| sides().flat_map(move |y| sides().map(move |z| IVec3::new(x, y, z)))) {
                // Not across corners.
                let (lo, hi) = (d.min(IVec3::ZERO), d.max(IVec3::ZERO));
                let mut cells = cells_between(lo, hi);
                if d != IVec3::ZERO && cells.all(|c| self.is_free(from + c)) {
                    go(from + d, [10, 14, 17][d.abs().element_sum() as usize - 1]);
                }
            }
            return;
        }
        for side in FLAT_SIDES.into_iter().chain([IVec3::Y, IVec3::NEG_Y]) {
            if self.is_free(from + side) {
                go(from + side, 10);
            }
        }
    }

    /// Whether it gets from a spot at one of the `goals` beside it that it can't stand in: it's not too high, and nothing else
    /// is in between.
    fn gets_at(&self, from: IVec3, here: Spot, goal: IVec3, goals: &PlaceSet<IVec3>) -> bool {
        let leaps = if here.is_wet() { self.gait.leaps_out } else { self.gait.leaps };
        let (height, to) = (here.height(), goal.y as f32);
        to - height <= leaps && self.in_the_way((from, height), (goal, to)).all(|p| goals.contains(&p))
    }

    /// Where one stands that gets at what's in a cell from beside it.
    fn reaches_from(&self, goal: IVec3, goals: &PlaceSet<IVec3>) -> impl Iterator<Item = IVec3> {
        let ys = goal.y - self.gait.leaps.ceil() as i32..=goal.y + DOWN;
        FLAT_SIDES.into_iter().flat_map(move |side| {
            let (p, ys) = (goal + side, ys.clone());
            let spots = self.treads.column(p.x, p.z).iter().filter(move |spot| ys.contains(&spot.y()));
            let spots = spots.map(move |spot| (p.with_y(spot.y()), *spot));
            spots.filter(move |(p, spot)| self.gets_at(*p, *spot, goal, goals)).map(|(p, _)| p)
        })
    }

    /// Every spot that it walks to from another in a step, if that's in the `corridor`, and what that costs.
    fn steps(
        &self,
        from: IVec3,
        goals: &PlaceSet<IVec3>,
        corridor: Option<&HashSet<Key>>,
        go: &mut dyn FnMut(IVec3, u32),
    ) {
        let (gait, treads) = (self.gait, &self.treads);
        let Some(here) = treads.at(from) else { return };
        let mut go_on = |to: IVec3, cost: u32| {
            if corridor.is_none_or(|areas| treads.area(to).is_some_and(|area| areas.contains(&area))) {
                go(to, cost);
            }
        };
        let gets_to = |spot: Spot, most: f32| {
            let is_open = gait.fits_flaps || !spot.is_flap();
            is_open && here.rise(spot) <= most && fits(here.clearance(spot), gait.tall)
        };
        let leaps = if here.is_wet() { gait.leaps_out } else { gait.leaps };
        let mut level = [false; 4];
        for (i, side) in FLAT_SIDES.into_iter().enumerate() {
            let beside = from + side;
            for spot in treads.column(beside.x, beside.z) {
                let (to, dy) = (beside.with_y(spot.y()), spot.y() - from.y);
                if here.rise(*spot) < -gait.falls || !gets_to(*spot, leaps) {
                    continue;
                }
                let Some(cost) = self.cost(to) else { continue };
                if self.strands((from, here), (to, *spot)) {
                    continue;
                }
                level[i] |= dy == 0 && here.rise(*spot).abs() <= STEP;
                go_on(to, cost + 10 + 8 * dy.unsigned_abs());
            }
        }
        for (x, z) in [(0, 2), (0, 3), (1, 2), (1, 3)] {
            let to = from + FLAT_SIDES[x] + FLAT_SIDES[z];
            if level[x]
                && level[z]
                && let Some(spot) = treads.at(to)
                && here.rise(spot) >= -STEP
                && gets_to(spot, STEP)
                && let Some(cost) = self.cost(to)
            {
                go_on(to, 14 + cost);
            }
        }
        if gait.reaches_in {
            for goal in FLAT_SIDES
                .into_iter()
                .flat_map(|side| (-DOWN..=gait.leaps.ceil() as i32).map(move |dy| from + side + IVec3::Y * dy))
            {
                if goals.contains(&goal) && treads.at(goal).is_none() && self.gets_at(from, here, goal, goals) {
                    go(goal, 10 + 8 * (goal.y - from.y).unsigned_abs());
                }
            }
        }
    }

    /// Whether a step to a cell takes it down onto a ledge, also if it only falls there from that cell, as where it goes for
    /// who's right below.
    fn falls_onto_ledge(&self, (from, height): (IVec3, f32), to: IVec3) -> bool {
        if !self.gait.returns {
            return false;
        }
        let lands = || {
            let below = self.treads.column(to.x, to.z).iter().rev().find(|spot| spot.y() < to.y);
            below.copied().filter(|_| self.filled(to) == 0.0 && self.filled(to - IVec3::Y) == 0.0)
        };
        let Some(there) = self.treads.at(to).or_else(lands) else { return false };
        let to = to.with_y(there.y());
        match self.treads.at(from) {
            Some(here) => self.strands((from, here), (to, there)),
            // From where it has yet to dig, it's down to any ledge. Straight down, that's from on top
            // of what it digs through.
            None => {
                let area = || self.treads.area(to);
                let above = self.treads.column(from.x, from.z).iter().find(|spot| spot.y() > from.y);
                let is_down = same((from.x, from.z), (to.x, to.z));
                let above = above.filter(|on| is_down && (from.y..on.y()).all(|y| self.filled(from.with_y(y)) > 0.0));
                let height = above.map_or(height, |on| on.height());
                height - there.height() > self.gait.leaps && area().is_some_and(|area| self.ledges.is_ledge(area))
            }
        }
    }

    /// Every cell that it gets to from another in a step if it digs, and what that costs.
    fn digs(&self, from: IVec3, goals: &PlaceSet<IVec3>, go: &mut dyn FnMut(IVec3, u32)) {
        // Those it brings down, or digs up, whoever is over or under it.
        let in_column = |p: IVec3| self.gait.digs_up && goals.iter().any(|g| same((p.x, p.z), (g.x, g.z)));
        let floor = self.floor(from);
        let height = floor.unwrap_or(from.y as f32);
        let stands = floor.is_some() || self.filled(from - IVec3::Y) > 0.0;
        let up = self.gait.leaps.ceil() as i32;
        let leaps = if self.is_water(from) { self.gait.leaps_out } else { self.gait.leaps };
        for side in FLAT_SIDES.into_iter().filter(|_| stands) {
            for dy in -DOWN..=up {
                let to = from + side + IVec3::Y * dy;
                let is_goal = goals.contains(&to);
                // What's too high may be dug down.
                let floor = self.floor(to).filter(|h| h - height <= leaps);
                let h = match floor {
                    Some(h) => h,
                    None if is_goal => to.y as f32,
                    // Nobody digs down more than a block at a time.
                    None if dy < -1 => continue,
                    None if self.filled(to) == 0.0 && !in_column(to) => continue,
                    None if self.filled(to - IVec3::Y) == 0.0 && !in_column(to) => continue,
                    None => to.y as f32,
                };
                if h - height > leaps || h - height < -SAFE_FALL {
                    continue;
                }
                let Some(cost) = self.cost(to) else { continue };
                if self.falls_onto_ledge((from, height), to) {
                    continue;
                }
                let mut in_the_way = self.in_the_way((from, height), (to, h)).filter(|p| !goals.contains(p));
                let work = in_the_way.try_fold(0, |all, p| Some(all + self.work(p).filter(|_| dy >= -1)?));
                if let Some(work) = work {
                    go(to, cost + 10 + 8 * dy.unsigned_abs() + work);
                }
            }
        }
        if in_column(from) {
            let near_ground = (1..=up).any(|down| self.filled(from - IVec3::Y * down) > 0.0);
            for to in [from - IVec3::Y, from + IVec3::Y] {
                if to.y < from.y && self.falls_onto_ledge((from, height), to) {
                    continue;
                }
                let ways = from.y > to.y || self.filled(from) > 0.0 || near_ground;
                let work = if self.filled(to) == 0.0 || goals.contains(&to) { Some(0) } else { self.work(to) };
                if let Some(work) = work.filter(|_| ways) {
                    go(to, 10 + work);
                }
            }
        }
    }
}

impl World {
    /// The way on foot from a point to so near another, by a place every few blocks, if there's one: see `cross_to`. Also
    /// returns how many cells and areas were looked at.
    pub(crate) fn way_over_land(&self, gait: &Gait, from: Point, to: Flat, near_it: f32) -> (Option<Vec<Flat>>, usize) {
        let ground = Ground::new(self, gait);
        let treads = &ground.treads;
        let Some(start) = ground.start(from, 0.0) else { return (None, 0) };
        let Some(first) = treads.area(start) else { return (None, 0) };
        let crossing = self.cross_to(gait, first, to, near_it, MOST_AREAS_FAR);
        let mut looked = crossing.looked;
        let end = crossing.way.last().copied().filter(|_| crossing.arrives);
        let Some((end, area)) = end.and_then(|end| Some((end, self.area(end)?))) else { return (None, looked) };
        let (lo, hi) = area.bounds(end.0);
        let bounds = (near(lo, start), near(lo, start) + (hi - lo));
        let corridor: HashSet<Key> = crossing.way.into_iter().collect();
        let far = |p: IVec3| center(p).xz().distance(to);
        let leaves = !self.is_loaded_at(to.floor().as_ivec2());
        let is_there = |p: IVec3| {
            let is_out = |side: IVec3| !self.is_loaded_at((p + side).xz());
            if leaves { FLAT_SIDES.into_iter().any(is_out) } else { far(p) <= near_it }
        };
        let none = PlaceSet::default();
        let mut look = |corridor: Option<&HashSet<Key>>| {
            let steps = |from, go: &mut dyn FnMut(IVec3, u32)| ground.steps(from, &none, corridor, go);
            let reach = Reach::spread(gait, (from, start), (Some(bounds), 1), is_there, MOST_FAR, steps);
            looked += reach.looked;
            // Or as near as the last area gets.
            let last = reach.seen.iter().copied().filter(|p| treads.area(*p) == Some(end));
            let nearest = || last.min_by(|a, b| far(*a).total_cmp(&far(*b)));
            let to = reach.found.or_else(nearest)?;
            Some(reach.cells(to))
        };
        let cells = look(Some(&corridor)).or_else(|| look(None));
        // The end is always one of them.
        let places = cells.map(|cells| {
            let mut places: Vec<_> = cells.iter().rev().step_by(PLACES).map(|p| center(*p).xz()).collect();
            places.reverse();
            places
        });
        (places, looked)
    }

    /// Where something stands, floats or is about to land: the cell that others go to.
    pub(crate) fn cell_under(&self, pos: Point) -> IVec3 {
        let p = (pos + Vec3::Y * 0.1).floor().as_ivec3();
        let p = if self.at(p).is_some_and(Block::has_step) { p + IVec3::Y } else { p };
        if self.has_water(p) {
            let up = (0..8).find(|y| !self.has_water(p + IVec3::Y * (y + 1)));
            let top = p + IVec3::Y * up.unwrap_or(0);
            // Around some blocks, like ladders, nothing can stay, as their cells count as if they were dry.
            if !self.is_soaked(top) || Treads::new(self).at(top).is_some() {
                return top;
            }
        }
        // As deep in loose snow as it is, or on top of that.
        if [p, p - IVec3::Y].into_iter().any(|p| self.is_full_of_loose_snow(p)) {
            return p;
        }
        // Only what fits through it is in one.
        if self.at(p).is_some_and(Block::is_flap) {
            return p;
        }
        // It may hang over an edge.
        Treads::new(self).under(pos, STANDS).unwrap_or(p)
    }
}

/// How far it is from the middle of something this wide to its right side, as it goes this way.
fn aside(way: Vec3, width: f32) -> Vec3 {
    Vec3::new(-way.z, 0.0, way.x) * (width / 2.0 - GAP)
}

/// The ways that lead away from something, the straightest first. Of two that are as good, it's the one on the side that
/// it's `going` to already.
fn ways_off(away: Vec3, going: Vec3) -> impl Iterator<Item = Vec3> {
    let yaw = heading::yaw(away);
    let side = if heading::angle(heading::yaw(going) - yaw) < 0.0 { -1.0 } else { 1.0 };
    TURNS_ASIDE
        .into_iter()
        .flat_map(move |turn| [turn * side, -turn * side])
        .skip(1)
        .map(move |by| heading::ahead(yaw + by))
}

/// How many ticks it takes until one that found no way looks for one again.
fn gives_up_for(aim: Aim) -> u32 {
    if aim == Aim::Mother { LOOKS_FOR_MOTHER } else { LOOKS }
}

impl Animal {
    pub(crate) fn gait(&self) -> Gait {
        let jump = self.jump_speed();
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
            tall: self.stooped(),
            fits_flaps: self.fits_flaps(),
            leaps: self.leaps(),
            leaps_out: (jump - SLOWED).powi(2) / (2.0 * GRAVITY),
            falls: SAFE_FALL,
            // Tame ones follow whoever looks after them, those that fly get out of anywhere, and frost walkers only want warmth.
            returns: !self.is_starving() && !self.life.tame && !self.kind.flies() && self.kind != Kind::FrostWalker,
            wet,
            stems,
            swims: self.kind.swims(),
            claws: Some(self.kind.claws()),
            ..Gait::default()
        }
    }

    /// Whether it has so little food left that it goes where it may not get back from.
    fn is_starving(&self) -> bool {
        self.food < RESTLESS
    }

    /// Get off a ledge that there's no other way from, if it's starving: where it falls the least, if it survives that. Returns whether
    /// there's one.
    fn leaps_off(&mut self, world: &World, until: u32, suits: impl Fn(IVec3) -> bool) -> bool {
        if !self.is_starving() || self.life.tame || self.kind.flies() {
            return false;
        }
        let gait = Gait { falls: survives_fall(self.health), ..self.gait() };
        let ground = Ground::new(world, &gait);
        let start = ground.start(self.pos, self.size().0).and_then(|start| ground.treads.area(start));
        let Some(ledge) = start.and_then(|start| ground.ledges.around(start, None)) else { return false };
        // The sun would burn those of the dark.
        let kind = self.kind;
        let lands = |p: IVec3| !kind.lives_in_caves() || suits(p);
        let is_off = |p: IVec3| ground.treads.area(p).is_some_and(|area| !ledge.contains(&area)) && lands(p);
        let reach = Reach::look(world, &gait, (self.pos, self.size().0), &PlaceSet::default(), AROUND_IT);
        let route = reach.and_then(|r| {
            // It floats in the snow at the edge, so it falls from higher up.
            let is_loose = |p: IVec3| world.snow_at(p).is_some_and(|(_, packed)| !packed);
            let snow = |p: IVec3| (0..=DEEPEST).take_while(|up| is_loose(p + IVec3::Y * up)).count() as i32;
            let falls = |w: &[IVec3]| match w[0].y - w[1].y {
                down if down > 1 => down + snow(w[0]),
                down => down,
            };
            let most = |to: IVec3| r.cells(to).windows(2).map(falls).max().unwrap_or(0) as f32;
            let score = |p: IVec3, way: f32| match is_off(p).then(|| most(p)) {
                Some(most) if most <= gait.falls => -1000.0 * most - way,
                _ => f32::NEG_INFINITY,
            };
            let to = r.best(score).filter(|p| is_off(*p) && most(*p) <= gait.falls)?;
            let cells = r.cells(to);
            // It looks again after each fall that may hurt, by the health it has left.
            let falls = cells.windows(2).find(|w| falls(w) as f32 >= SAFE_FALL).map(|w| w[1]);
            let to = falls.or(cells.last().copied()).filter(|p| lands(*p))?;
            Some(r.route(world, &gait, Aim::Anywhere, to, until))
        });
        let found = route.is_some();
        if found {
            self.route = route;
        }
        found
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
        let deep = self.floats_deep();
        let on = self.route.as_mut().and_then(|r| r.go_on(world, self.pos, deep));
        let Some((next, way)) = on else { return Vec3::ZERO };
        let is_over = (center(next) - self.pos).with_y(0.0).length() <= ARRIVES;
        // Ways are on the ground. In snow that's deep, it floats over that, and only goes down to what it wants there, or
        // where something is in its way up here.
        let is_wanted = self.route.as_ref().is_some_and(|r| r.goal == Some(next)) && is_over;
        if self.pos.y > next.y as f32 && (is_wanted || self.blocked) {
            self.level = Some(next.y as f32);
        }
        if is_wanted && self.level.is_some() {
            // Not onto the edge of what's next to it.
            return ((center(next) - self.pos).with_y(0.0) * 4.0).clamp_length_max(speed);
        }
        self.hops = self.rise_to(world, next) > STEP || self.can_get_over(world, Vec3::ZERO, way);
        way * speed
    }

    /// Run straight away from a point, and only aside for what's right ahead: how it moves. It doesn't look for a way, so it
    /// may get cornered.
    pub(crate) fn run_from(&mut self, world: &World, from: Point, speed: f32) -> Vec3 {
        self.route = None;
        let away = (self.pos - from).with_y(0.0).try_normalize().unwrap_or(heading::ahead(self.heading));
        let (gait, width) = (self.gait(), self.size().0);
        let ground = Ground::new(world, &gait);
        let find = |wet: bool| {
            let is_open = |way: Vec3, far| ground.runs_on(self.pos, width, way, far) == Some(wet);
            CLEAR_AHEAD.into_iter().find_map(|far| ways_off(away, self.velocity).find(|way| is_open(*way, far)))
        };
        // Only into water if there's nowhere else to go.
        let way = find(false).or_else(|| find(true));
        let Some(way) = way else { return Vec3::ZERO };
        // As in `walk`: what's in its way over the snow may not be on the ground.
        if self.blocked
            && let Some(under) = ground.start(self.pos, width).filter(|p| self.pos.y > p.y as f32)
        {
            self.level = Some(under.y as f32);
        }
        // What only one side of it runs into is in its way too.
        let aside = aside(way, width);
        self.hops = [Vec3::ZERO, aside, -aside].into_iter().any(|side| self.can_get_over(world, side, way));
        way * speed
    }

    /// How far up a cell is, on top of loose snow from where it floats under that.
    pub(crate) fn rise_to(&self, world: &World, p: IVec3) -> f32 {
        rise(world, self.pos, p, self.floats_deep())
    }

    /// The same for where someone is, who may also be in the snow.
    pub(crate) fn rise_to_someone(&self, world: &World, at: Point) -> f32 {
        let (p, up) = ((at + Vec3::Y * 0.1).floor().as_ivec3(), at.y - self.pos.y);
        let is_snowy = [p, p - IVec3::Y].into_iter().any(|p| world.is_full_of_loose_snow(p));
        if is_snowy { less_deep(up, self.floats_deep()) } else { up }
    }

    /// Whether what's right ahead isn't too high, as seen from so far to a side of its middle.
    fn can_get_over(&self, world: &World, side: Vec3, way: Vec3) -> bool {
        let gait = self.gait();
        let ahead = (self.pos + side + way * (self.size().0 / 2.0 + 0.3)).floor().as_ivec3();
        let ground = Ground::new(world, &gait);
        let top = |y: i32| y as f32 + ground.filled(ahead.with_y(y));
        let filled = |y: &i32| top(*y) > *y as f32;
        (ahead.y..ahead.y + 4).take_while(filled).last().is_some_and(|y| top(y) - self.pos.y <= gait.leaps)
    }

    /// Set off to about a point nearby, to a cell that suits it. Where it can't get there, it's as close as it finds.
    /// From where it doesn't suit it, as in a lake, it looks all around for the way out.
    pub(crate) fn amble(&mut self, world: &World, to: Point, until: u32, suits: impl Fn(IVec3) -> bool) {
        if self.is_in_the_air() {
            return;
        }
        if self.leaps_off(world, until, &suits) {
            return;
        }
        let (gait, at) = (self.gait(), (self.pos, self.size().0));
        let score =
            |p: IVec3, way: f32| -(center(p) - to).with_y(0.0).length() - 0.3 * way - if suits(p) { 0.0 } else { 20.0 };
        if Ground::new(world, &gait).start(at.0, at.1).is_some_and(|start| !suits(start)) {
            return self.pick(world, &gait, Aim::Anywhere, until, score);
        }
        let cell = to.floor().as_ivec3();
        let treads = Treads::new(world);
        let spots = treads.column(cell.x, cell.z).iter().filter(|s| footing::fits(s.clearance(**s), gait.tall));
        let there = spots.map(|s| cell.with_y(s.y())).filter(|p| suits(*p)).min_by_key(|p| (p.y - cell.y).abs());
        let reach = Reach::toward(world, &gait, at, (there.unwrap_or(cell), there.is_some()), STROLLS_OVER);
        self.route = reach.and_then(|r| {
            let end = r.found.or_else(|| r.best(score))?;
            // It's not after anything there.
            Some(Route { goal: None, arrives: false, ..r.route(world, &gait, Aim::Anywhere, end, until) })
        });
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
        reach.is_some_and(|r| r.found.is_some() || !r.knows)
    }

    /// Whether it would look for a way now, rather than go on with the one it's on or wait.
    pub(crate) fn looks_again(&self, aim: Aim, ticks: u32) -> bool {
        let on_it = self.route.as_ref().is_some_and(|r| r.aim == aim && ticks < r.until && !r.is_through_a_part());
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
        let gait = animal.gait();
        let ground = Ground::new(&self.world, &gait);
        let here = (animal.pos + Vec3::Y * 0.1).floor().as_ivec3();
        // Its way goes along the ground under the snow that it floats in, and it goes down where it has to: see `Animal::walk`.
        let under = || {
            let p = ground.treads.under(animal.pos, 0.0)?;
            Some((p, ground.treads.at(p)?.height()))
        };
        let floats = [here, here - IVec3::Y].into_iter().any(|p| self.world.is_full_of_loose_snow(p));
        let from = if floats { under() } else { None }.unwrap_or((here, animal.pos.y));
        let height = ground.floor(next).filter(|h| h - from.1 <= gait.leaps).unwrap_or(next.y as f32);
        let mut in_the_way = ground.in_the_way(from, (next, height));
        in_the_way.find(|p| ground.work(*p).is_some())
    }

    /// The nearest by foot of some cells that an animal gets to. If it's too far to tell, it's the nearest one.
    pub(crate) fn nearest_reached(&self, animal: &Animal, goals: &PlaceSet<IVec3>) -> Option<IVec3> {
        let looks = &self.animals.looks;
        if self.have_looked_enough() || animal.is_in_the_air() {
            return None;
        }
        let reach = Reach::look(&self.world, &animal.gait(), (animal.pos, animal.size().0), goals, MOST)?;
        looks.set(looks.get() + reach.looked);
        let far = |p: &IVec3| center(*p).distance(animal.pos);
        let nearest = || goals.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)));
        reach.goal.or_else(|| nearest().filter(|_| !reach.knows))
    }

    /// Set an animal on its way to a point, or at least closer. Returns whether it can.
    pub(crate) fn gets_to(&self, animal: &mut Animal, aim: Aim, at: Point) -> bool {
        let goal = || PlaceSet::from_iter([self.world.cell_under(at)]);
        self.finds_way(animal, aim, (Through::Nothing, true), goal) == Some(true)
    }

    /// Whether all animals have looked at so much in this tick that the rest have to wait for the next.
    pub(crate) fn have_looked_enough(&self) -> bool {
        self.animals.looks.get() >= MOST
    }

    /// Whether an animal can't look for a new way in this tick: it's in the air, or others have looked at so much already.
    pub(crate) fn has_to_wait(&self, animal: &Animal) -> bool {
        animal.cant_turn() || self.have_looked_enough()
    }

    /// Whom an animal keeps away from on its way to something, or it would go by them and be scared off again and again.
    /// If one is right by its lodge, it gets by them anyway. If one is close to it already, it can still go away from them.
    fn shunned_by(&self, animal: &Animal, aim: Aim, goals: &PlaceSet<IVec3>) -> Vec<(Point, f32)> {
        let works = animal.kind.has_lodge() && animal.fear <= 0.0 && matches!(aim, Aim::Tree | Aim::Store | Aim::Home);
        if !works || animal.life.tame {
            return Vec::new();
        }
        let far = animal.kind.keeps_off();
        let is_by_goal = |at: Point| goals.iter().any(|g| center(*g).distance(at) < far);
        let players = self.those_up().map(|p| p.player.pos);
        let shunned = players.filter(|&at| aim != Aim::Home || !is_by_goal(at));
        shunned.map(|at| (at, far.min(at.distance(animal.pos) - 1.0))).collect()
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
        let is_fresh = |r: &&Route| r.aim == aim && self.ticks < r.until && !r.is_through_a_part();
        if let Some(route) = animal.route.as_ref().filter(is_fresh) {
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
        let fires = if animal.fears_fires() { self.burning().collect() } else { Vec::new() };
        // Those that would work their way to something also get at it without.
        let reaches_in = through != Through::Nothing;
        let gait = Gait {
            fires,
            shuns: self.shunned_by(animal, aim, &goals),
            reaches_in,
            digs_up: matches!(aim, Aim::Player | Aim::Prey | Aim::Foe),
            ..animal.gait()
        };
        // Nobody is safe from them in a pit, and the young stay with their mother. Up a tree is where some flee, and
        // the sun burns those of the dark.
        let flees = aim == Aim::Tree && animal.fear > 0.0;
        let burns = aim == Aim::Dark && self.is_sunny();
        let jumps = flees || burns || matches!(aim, Aim::Player | Aim::Foe | Aim::Mother);
        let gait = Gait { returns: gait.returns && !jumps, ..gait };
        let at = (if gait.flies { animal.middle() } else { animal.pos }, animal.size().0);
        let look = |digs: bool| {
            let reach = if digs { Reach::dig } else { Reach::look }(&self.world, &gait, at, &goals, MOST);
            looks.set(looks.get() + reach.as_ref().map_or(0, |r| r.looked));
            reach
        };
        let mut reach = if goals.is_empty() { None } else { look(false) };
        // Only if it knows that it can't walk there, however far that is.
        if reaches_in && reach.as_ref().is_some_and(|r| r.found.is_none() && r.knows) {
            reach = look(true).filter(|r| r.found.is_some()).or(reach);
        }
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
    fn it_ambles_to_where_it_wants_and_not_into_water_or_through_walls() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 1);
        for (x, z) in (-7..=7).flat_map(|x| (-7..=7).map(move |z| (x, z))) {
            (-2..5).for_each(|y| {
                let is_lake = x > 3 && y == -1;
                let block = if is_lake {
                    Block::Water
                } else if y < 0 {
                    Block::Stone
                } else {
                    Block::Air
                };
                world.set(middle + IVec3::new(x, y, z), block);
            });
            // A wall on the other side.
            if x == -3 {
                (0..4).for_each(|y| world.set(middle + IVec3::new(x, y, z), Block::Stone));
            }
        }
        let ends = |to: IVec3| {
            let mut deer = Animal::at(Kind::Deer, center(middle));
            deer.amble(&world, center(middle + to), 100, |p| !world.at(p).is_some_and(Block::is_water));
            off(deer.route.as_ref().and_then(Route::end).unwrap(), middle)
        };
        assert_eq!(ends(IVec3::Z * 6), IVec3::Z * 6);
        // Wherever it wants to go up or down.
        assert_eq!(ends(IVec3::new(2, 2, -5)), IVec3::new(2, 0, -5));
        assert_eq!(ends(IVec3::X * 6), IVec3::X * 3, "up to the shore");
        assert_eq!(ends(IVec3::X * -6), IVec3::X * -2, "up to the wall");
    }

    #[test]
    fn it_ambles_out_of_a_lake_also_if_the_shore_is_behind_it() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 1);
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
            let ground = if x > -5 { Block::Water } else { Block::Stone };
            world.set(middle + IVec3::new(x, -2, z), Block::Stone);
            world.set(middle + IVec3::new(x, -1, z), ground);
            (0..5).for_each(|y| world.set(middle + IVec3::new(x, y, z), Block::Air));
        }
        let mut deer = Animal::at(Kind::Deer, center(middle - IVec3::Y));
        deer.amble(&world, center(middle + IVec3::X * 6), 100, |p| !world.at(p).is_some_and(Block::is_water));
        let end = deer.route.as_ref().and_then(Route::end).unwrap();
        assert_eq!(off(end, middle), IVec3::X * -5);
    }

    #[test]
    fn it_finishes_a_block_unless_who_it_is_after_is_gone() {
        let end = IVec3::new(3, 20, 3);
        let until = |after: IVec3| {
            let mut route = Route {
                points: vec![end],
                at: 0,
                from: center(end),
                aim: Aim::Prey,
                until: 10,
                goal: None,
                arrives: true,
            };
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

    /// A floor of stone in the sky with nothing on it, `WIDE` blocks to each side of the cell that's returned.
    fn bare() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let middle = IVec3::Y * (made::GROUND + 30);
        let all = (-WIDE..=WIDE).flat_map(|x| (-WIDE..=WIDE).map(move |z| middle + IVec3::new(x, -1, z)));
        all.for_each(|p| sim.world.put(p, Block::Stone));
        (sim, middle)
    }

    const WIDE: i32 = 30;

    /// Put something in all columns of a line along z, so many blocks high.
    fn wall(sim: &mut Sim, foot: IVec3, zs: std::ops::RangeInclusive<i32>, high: i32, block: Block) {
        zs.flat_map(|z| (0..high).map(move |y| foot + IVec3::new(0, y, z))).for_each(|p| sim.world.put(p, block));
    }

    #[test]
    fn it_turns_aside_as_little_as_it_can_and_never_back() {
        let ways: Vec<_> = ways_off(Vec3::X, Vec3::new(0.5, 0.0, 1.0)).collect();
        assert!(ways[0].distance(Vec3::X) < 1e-5);
        assert!(ways.windows(2).all(|w| w[0].x >= w[1].x - 1e-5) && ways.iter().all(|w| w.x > -1e-5));
        assert!(ways[1].z > 0.0 && ways[2].z < 0.0, "first the way it's going");
    }

    /// Where a deer gets to from the middle of a floor in some seconds, as it runs from what's west of it.
    fn runs(sim: &Sim, middle: IVec3, seconds: f32) -> Vec3 {
        let mut deer = Animal::at(Kind::Deer, center(middle));
        let from = center(middle - IVec3::X * 5);
        for _ in 0..(seconds * crate::TICK_RATE) as u32 {
            let wanted = deer.run_from(&sim.world, from, 6.0);
            deer.step(&sim.world, wanted, deer.hops);
        }
        assert!(deer.route.is_none(), "it plans nothing");
        deer.pos - center(middle)
    }

    #[test]
    fn a_deer_runs_straight_away_and_around_whats_ahead() {
        let (mut sim, middle) = bare();
        let open = runs(&sim, middle, 3.0);
        assert!(open.x > 12.0 && open.z.abs() < 0.1, "{open}");
        // A trunk, and something to jump onto.
        wall(&mut sim, middle + IVec3::X * 6, 0..=0, 4, Block::Stone);
        wall(&mut sim, middle + IVec3::X * 10, -20..=20, 1, Block::Stone);
        let past = runs(&sim, middle, 4.0);
        assert!(past.x > 12.0, "{past}");
    }

    #[test]
    fn a_deer_jumps_onto_what_only_its_side_runs_into() {
        let (mut sim, middle) = bare();
        // It runs along the middle of the cells at z = 0, half a block from this.
        wall(&mut sim, middle + IVec3::X * 4, 1..=1, 1, Block::Stone);
        let mut deer = Animal::at(Kind::Deer, center(middle) + Vec3::new(3.0, 0.0, 0.3));
        deer.run_from(&sim.world, deer.pos + Vec3::X * -5.0, 6.0);
        assert!(deer.hops);
    }

    #[test]
    fn a_deer_right_at_a_wall_runs_along_it() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X, -10..=10, 4, Block::Stone);
        let mut deer = Animal::at(Kind::Deer, center(middle));
        deer.pos += Vec3::X * (0.5 - deer.size().0 / 2.0 - GAP);
        let way = deer.run_from(&sim.world, deer.pos + Vec3::X * -5.0, 6.0);
        assert!(way.z.abs() > 5.9, "{way}");
    }

    #[test]
    fn a_deer_runs_on_past_a_drop_beside_it() {
        let (mut sim, middle) = bare();
        // One that's a block wide, over a floor far below, and only under its side.
        sim.world.put(middle + IVec3::new(2, -1, 1), Block::Air);
        sim.world.put(middle + IVec3::new(2, -9, 1), Block::Stone);
        let mut deer = Animal::at(Kind::Deer, center(middle) + Vec3::Z * 0.3);
        let way = deer.run_from(&sim.world, deer.pos + Vec3::X * -5.0, 6.0);
        assert!(way.x > 5.9, "{way}");
    }

    #[test]
    fn a_deer_only_runs_into_water_if_it_has_to_and_gets_out_where_its_near() {
        let (mut sim, middle) = bare();
        // Water all along the east, over a floor.
        for (x, z) in (2..=12).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            sim.world.put(middle + IVec3::new(x, -2, z), Block::Stone);
            sim.world.put(middle + IVec3::new(x, -1, z), Block::Water);
        }
        let way = |sim: &Sim, at: IVec3, from: IVec3| {
            let mut deer = Animal::at(Kind::Deer, center(at));
            deer.run_from(&sim.world, center(at + from), 1.0)
        };
        let along = way(&sim, middle + IVec3::X, IVec3::X * -5);
        assert!(along.x < 0.1 && along.length() > 0.9, "{along}");
        // The bank is only so long.
        for z in [-2, 2] {
            wall(&mut sim, middle + IVec3::X, z..=z, 4, Block::Stone);
        }
        let narrow = way(&sim, middle + IVec3::X, IVec3::X * -5);
        assert!(narrow.x < 0.1 && narrow.length() > 0.9, "{narrow}");
        // From in there, with the danger to the south, land is to the west.
        let out = way(&sim, middle + IVec3::new(3, -1, 10), IVec3::Z * 5);
        assert!(out.x < -0.5, "{out}");
    }

    #[test]
    fn a_deer_runs_along_a_wall_and_not_off_a_cliff() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X * 6, -6..=6, 4, Block::Stone);
        let past = runs(&sim, middle, 5.0);
        assert!(past.x > 7.0, "{past}");
        let edge = runs(&sim, middle, 15.0);
        assert!(edge.y > -1.0, "{edge}");
    }

    /// The way that an animal finds, after looking once.
    fn way(sim: &Sim, animal: &mut Animal, through: Through, goal: IVec3) -> Option<Route> {
        sim.animals.looks.set(0);
        (animal.route, animal.looked) = (None, Default::default());
        sim.finds_way(animal, Aim::Meal, (through, false), || PlaceSet::from_iter([goal]));
        animal.route.clone()
    }

    #[test]
    fn it_finds_the_way_through_a_maze_however_long_that_is() {
        let (mut sim, middle) = bare();
        // From one end of each wall to the other.
        for (i, x) in (-24..=24).step_by(6).enumerate() {
            let zs = if i % 2 == 0 { -WIDE..=WIDE - 3 } else { 3 - WIDE..=WIDE };
            wall(&mut sim, middle + IVec3::X * x, zs, 3, Block::Stone);
        }
        let goal = middle + IVec3::X * 28;
        let mut hare = Animal::at(Kind::Hare, center(middle - IVec3::X * 28));
        assert!(hare.could_reach(&sim.world, &PlaceSet::from_iter([goal])));
        // It plans only some of the way at a time.
        let plans = (1..200).find(|_| {
            let route = way(&sim, &mut hare, Through::Nothing, goal).expect("there's a way");
            assert_eq!(route.goal(), Some(goal));
            hare.pos = center(route.end().unwrap());
            route.end() == Some(goal)
        });
        assert!(plans.is_some_and(|plans| plans > 5), "{plans:?}");
    }

    #[test]
    fn it_looks_for_the_rest_of_the_way_as_soon_as_it_is_through_a_part() {
        let (mut sim, middle) = bare();
        for (i, x) in (-24..=24).step_by(6).enumerate() {
            let zs = if i % 2 == 0 { -WIDE..=WIDE - 3 } else { 3 - WIDE..=WIDE };
            wall(&mut sim, middle + IVec3::X * x, zs, 3, Block::Stone);
        }
        let goal = middle + IVec3::X * 28;
        let mut hare = Animal::at(Kind::Hare, center(middle - IVec3::X * 28));
        let mut route = way(&sim, &mut hare, Through::Nothing, goal).expect("there's a way");
        assert!(route.ends_partway() && !route.is_through_a_part() && !hare.looks_again(Aim::Meal, sim.ticks));
        hare.pos = center(route.end().unwrap());
        route.at = route.points.len();
        hare.route = Some(route);
        assert!(hare.looks_again(Aim::Meal, sim.ticks));
        sim.animals.looks.set(0);
        let goals = || PlaceSet::from_iter([goal]);
        assert_eq!(sim.finds_way(&mut hare, Aim::Meal, (Through::Nothing, false), goals), Some(true));
        assert!(hare.is_under_way(Aim::Meal));
    }

    #[test]
    fn it_digs_only_if_it_cannot_walk_there() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X * 3, -WIDE..=WIDE - 1, 3, Block::Dirt);
        let goal = middle + IVec3::X * 6;
        let mut wolf = Animal::at(Kind::Wolf, center(middle));
        let goes_through = |sim: &Sim, wolf: &mut Animal| {
            let route = way(sim, wolf, Through::Soft, goal).expect("there's a way");
            route.points.iter().all(|p| p.z.abs() < 10)
        };
        assert!(!goes_through(&sim, &mut wolf), "it can go around, though that's far");
        wall(&mut sim, middle + IVec3::X * 3, WIDE..=WIDE, 3, Block::Dirt);
        assert!(goes_through(&sim, &mut wolf));
        assert!(way(&sim, &mut wolf, Through::Nothing, goal).is_none());
    }

    #[test]
    fn snowfall_changes_no_ways_and_they_swim_through_it_but_lower_under_a_lintel() {
        let (mut sim, middle) = bare();
        // The only way is through a doorway.
        wall(&mut sim, middle, -WIDE..=WIDE, 4, Block::Stone);
        wall(&mut sim, middle, 0..=0, 2, Block::Air);
        let goal = middle + IVec3::X * 8;
        let mut deer = Animal::at(Kind::Deer, center(middle - IVec3::X * 8));
        let turns = |route: Route| route.points[..route.points.len() - 1].to_vec();
        let before = way(&sim, &mut deer, Through::Nothing, goal).map(turns);
        for x in (-WIDE..=WIDE).filter(|x| *x != 0) {
            wall(&mut sim, middle + IVec3::X * x, -5..=5, 3, Block::Snow);
        }
        wall(&mut sim, middle, 0..=0, 2, Block::Snow);
        let top = goal + IVec3::Y * 3;
        deer.pos.y += 3.0;
        assert_eq!(way(&sim, &mut deer, Through::Nothing, top).map(turns), before);
        let (mut lowest, mut highest) = (f32::INFINITY, f32::NEG_INFINITY);
        let gets_there = (0..60 * 60).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.finds_way(&mut deer, Aim::Meal, (Through::Nothing, false), || PlaceSet::from_iter([top]));
            let wanted = deer.walk(&sim.world, 2.0);
            deer.step(&sim.world, wanted, deer.hops);
            let up = deer.pos.y - middle.y as f32;
            (lowest, highest) = if deer.pos.x.floor() == 0.0 { (lowest.min(up), highest) } else { (lowest, up) };
            (deer.pos - center(top)).with_y(0.0).length() < 0.5
        });
        assert!(gets_there && lowest < 0.6 && (1.7..1.9).contains(&highest), "{} {lowest} {highest}", deer.pos);
    }

    #[test]
    fn rats_get_at_no_food_through_a_floor_or_on_a_high_shelf() {
        let (mut sim, middle) = bare();
        let mut rat = Animal::at(Kind::Rat, center(middle));
        let mut finds = |foot: Block, up: i32| {
            let goal = middle + IVec3::new(5, up, 0);
            sim.world.put(goal - IVec3::Y, foot);
            sim.world.put(goal, Block::Crate);
            let finds = way(&sim, &mut rat, Through::Soft, goal).is_some();
            sim.world.put(goal, Block::Air);
            finds
        };
        assert!(finds(Block::Stone, 0));
        assert!(!finds(Block::Stone, 4) && !finds(Block::Stone, -3));
    }

    /// Looks for a way to a goal from a point, among at most so many cells.
    fn look(sim: &Sim, gait: &Gait, from: IVec3, goal: IVec3, most: usize) -> Reach {
        Reach::look(&sim.world, gait, (center(from), 0.5), &PlaceSet::from_iter([goal]), most).unwrap()
    }

    #[test]
    fn it_goes_another_way_if_a_fire_is_in_the_shortest() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle, -WIDE..=WIDE, 3, Block::Stone);
        [4, 28].into_iter().for_each(|z| wall(&mut sim, middle, z..=z, 3, Block::Air));
        let (from, goal) = (middle + IVec3::new(-26, 0, 4), middle + IVec3::new(26, 0, 4));
        let fires = |zs: &[i32]| zs.iter().map(|z| center(middle + IVec3::Z * *z)).collect();
        let gait = |zs: &[i32]| Gait { fires: fires(zs), ..Animal::at(Kind::Wolf, center(from)).gait() };
        assert!([&[][..], &[4]].into_iter().all(|zs| look(&sim, &gait(zs), from, goal, MOST).goal == Some(goal)));
        assert!(look(&sim, &gait(&[4, 28]), from, goal, MOST).found.is_none());
        // And by whom it shuns.
        let shuns = |zs: &[i32]| Gait { shuns: gait(zs).fires.into_iter().map(|p| (p, 7.0)).collect(), ..gait(&[]) };
        assert_eq!(look(&sim, &shuns(&[4]), from, goal, MOST).goal, Some(goal));
        assert!(look(&sim, &shuns(&[4, 28]), from, goal, MOST).found.is_none());
    }

    #[test]
    fn it_only_goes_down_what_does_not_hurt() {
        let goes_down = |top: Block| {
            let (mut sim, middle) = bare();
            (0..4).for_each(|y| sim.world.set(middle + IVec3::Y * y, Block::Stone));
            sim.world.set(middle + IVec3::Y * 4, top);
            let (from, goal) = (middle + IVec3::Y * 4, middle + IVec3::X * 6);
            let gait = Gait { returns: false, ..Animal::at(Kind::Hare, center(from)).gait() };
            look(&sim, &gait, from, goal, MOST).goal == Some(goal)
        };
        assert_eq!([Block::Air, Block::Slab].map(goes_down), [true, false]);
    }

    /// A floor with a ledge so far down beside it, 5 blocks wide, with another floor far below that. The ledge is on the
    /// far side of a wall, but for where one gets down to it.
    fn ledge(down: i32, below: i32) -> (Sim, IVec3, IVec3) {
        let (mut sim, middle) = bare();
        for (x, z) in (2..=WIDE).flat_map(|x| (-WIDE..=WIDE).map(move |z| (x, z))) {
            let is_ledge = x <= 6 && z.abs() <= 2;
            let y = if is_ledge { -1 - down } else { -1 - below };
            sim.world.put(middle + IVec3::new(x, -1, z), Block::Air);
            sim.world.put(middle + IVec3::new(x, y, z), Block::Stone);
        }
        (sim, middle, middle + IVec3::new(4, -down, 0))
    }

    #[test]
    fn it_only_jumps_down_where_it_gets_back_unless_it_flees_starves_or_hunts_a_player() {
        let gets = |down: i32, food: f32, aim: Aim| {
            let (sim, middle, goal) = ledge(down, 12);
            let mut hare = Animal::at(Kind::Hare, center(middle));
            hare.food = food;
            let found = sim.finds_way(&mut hare, aim, (Through::Nothing, false), || PlaceSet::from_iter([goal]));
            // It's no use to look for it in another way.
            assert_eq!(found, Some(hare.could_reach(&sim.world, &PlaceSet::from_iter([goal])) || aim == Aim::Player));
            found == Some(true)
        };
        assert!(gets(1, 1.0, Aim::Meal), "it gets back up");
        assert!(!gets(3, 1.0, Aim::Meal));
        assert!(gets(3, 0.1, Aim::Meal) && gets(3, 1.0, Aim::Player));
        let (sim, middle, goal) = ledge(3, 12);
        let gait = Animal::at(Kind::Hare, center(middle)).gait().fleeing(center(middle - IVec3::X * 5), center(middle));
        assert_eq!(look(&sim, &gait, middle, goal, MOST).goal, Some(goal));
        // It may be a long way around.
        let (mut sim, middle, goal) = ledge(3, 12);
        for (i, y) in [(3, -3), (4, -2), (5, -1)] {
            sim.world.put(middle + IVec3::new(2, y - 1, i), Block::Stone);
        }
        sim.world.put(middle + IVec3::new(1, -1, 5), Block::Stone);
        assert!(Animal::at(Kind::Hare, center(middle)).could_reach(&sim.world, &PlaceSet::from_iter([goal])));
    }

    #[test]
    fn frost_walkers_and_the_young_after_their_mother_jump_down_anyway() {
        let (sim, middle, goal) = ledge(3, 12);
        let gets = |kind: Kind, aim: Aim| {
            let goals = || PlaceSet::from_iter([goal]);
            sim.animals.looks.set(0);
            sim.finds_way(&mut Animal::at(kind, center(middle)), aim, (Through::Nothing, false), goals) == Some(true)
        };
        assert!(gets(Kind::FrostWalker, Aim::Warmth) && gets(Kind::Deer, Aim::Mother));
        assert!(!gets(Kind::Deer, Aim::Meal));
    }

    #[test]
    fn it_does_not_dig_its_way_onto_a_ledge_either() {
        let (mut sim, middle, goal) = ledge(3, 12);
        for x in [0, 1] {
            wall(&mut sim, middle + IVec3::X * x, -WIDE..=WIDE, 4, Block::PackedSnow);
        }
        let digs = |food: f32| {
            let mut hare = Animal::at(Kind::Hare, center(middle - IVec3::X * 2));
            hare.food = food;
            way(&sim, &mut hare, Through::Soft, goal).is_some()
        };
        assert_eq!([0.1, 1.0].map(digs), [true, false]);
    }

    #[test]
    fn one_that_starves_on_a_ledge_leaps_off_if_that_does_not_kill_it() {
        let ends = |food: f32, below: i32| {
            let (sim, _, on) = ledge(3, below);
            let mut deer = Animal::at(Kind::Deer, center(on));
            deer.food = food;
            deer.amble(&sim.world, center(on - IVec3::X * 3), 100, |_| true);
            deer.route.as_ref().and_then(Route::end).map_or(0, |end| off(end, on).y)
        };
        assert_eq!(ends(0.1, 9), -6);
        assert_eq!((ends(1.0, 9), ends(0.1, 28)), (0, 0));
    }

    #[test]
    fn it_leaps_off_where_it_falls_the_least_but_not_if_its_tame() {
        let (mut sim, _, on) = ledge(3, 12);
        // It's 9 down right beside it, but only 5 at the far end.
        let low = on + IVec3::new(2, -5, 2);
        for (x, z) in (1..=3).flat_map(|x| (0..=2).map(move |z| (x, z))) {
            sim.world.put(low + IVec3::new(x, -1, z), Block::Stone);
        }
        let mut deer = Animal::at(Kind::Deer, center(on - IVec3::Z * 2));
        deer.food = 0.1;
        assert!(deer.leaps_off(&sim.world, 100, |_| true));
        let points = &deer.route.as_ref().unwrap().points;
        assert!(points.iter().any(|p| off(*p, on).y == -5), "{points:?}");
        deer.life.tame = true;
        assert!(!deer.leaps_off(&sim.world, 100, |_| true));
    }

    #[test]
    fn it_falls_farther_from_on_top_of_deep_snow() {
        let leaps = |snow: i32| {
            let (mut sim, _, on) = ledge(3, 11);
            for p in columns((-2..=2).flat_map(|x| (-2..=2).map(move |z| on + IVec3::new(x, 0, z))), 0, snow - 1) {
                sim.world.put(p, Block::Snow);
            }
            let mut deer = Animal::at(Kind::Deer, center(on + IVec3::Y * snow));
            // It survives a bit over 8 blocks.
            (deer.food, deer.health) = (0.1, 40.0);
            deer.leaps_off(&sim.world, 100, |_| true)
        };
        assert_eq!([0, 3].map(leaps), [true, false]);
    }

    #[test]
    fn a_wolf_does_not_fall_on_its_prey_on_a_ledge() {
        for (down, is_under_snow) in [(4, false), (4, true), (3, true)] {
            let (mut sim, middle, on) = ledge(down, 12);
            if is_under_snow {
                sim.world.put(middle + IVec3::new(2, -1, 0), Block::PackedSnow);
            }
            let gets = |food: f32| {
                let mut wolf = Animal::at(Kind::Wolf, center(middle));
                wolf.food = food;
                sim.animals.looks.set(0);
                let goals = || PlaceSet::from_iter([on - IVec3::X * 2]);
                sim.finds_way(&mut wolf, Aim::Prey, (Through::Soft, false), goals) == Some(true)
            };
            assert_eq!([0.1, 0.6].map(gets), [true, false], "{down} {is_under_snow}");
        }
    }

    #[test]
    fn a_starving_beetle_does_not_leap_out_into_the_sun() {
        let leaps = |kind: Kind, suits: bool| {
            let (sim, _, on) = ledge(3, 9);
            let mut animal = Animal::at(kind, center(on));
            animal.food = 0.1;
            animal.leaps_off(&sim.world, 100, |_| suits)
        };
        assert_eq!([true, false].map(|suits| leaps(Kind::Beetle, suits)), [true, false]);
        assert!(leaps(Kind::Deer, false), "others do");
    }

    #[test]
    fn a_beetle_drops_into_the_dark_only_by_day() {
        let (mut sim, middle, goal) = ledge(3, 12);
        let mut gets = |hour: f32| {
            sim.time = (hour / 24.0 * crate::DAY as f32) as _;
            let mut beetle = Animal::at(Kind::Beetle, center(middle));
            beetle.food = 1.0;
            sim.animals.looks.set(0);
            let goals = || PlaceSet::from_iter([goal]);
            let found = sim.finds_way(&mut beetle, Aim::Dark, (Through::Nothing, true), goals);
            (sim.is_sunny(), found == Some(true) && beetle.route.as_ref().is_some_and(|r| r.arrives))
        };
        assert_eq!([0.0, 12.0].map(&mut gets), [(false, false), (true, true)]);
    }

    #[test]
    fn it_jumps_down_to_a_tree_when_it_flees() {
        let (sim, middle, goal) = ledge(3, 12);
        let gets = |fear: f32| {
            let mut squirrel = Animal::at(Kind::Squirrel, center(middle));
            (squirrel.food, squirrel.fear) = (1.0, fear);
            sim.animals.looks.set(0);
            let goals = || PlaceSet::from_iter([goal]);
            sim.finds_way(&mut squirrel, Aim::Tree, (Through::Nothing, false), goals) == Some(true)
        };
        assert_eq!([0.0, 1.0].map(gets), [false, true]);
    }

    #[test]
    fn it_looks_again_after_each_fall_that_hurts() {
        let (mut sim, _, on) = ledge(3, 23);
        // A terrace all around, halfway down.
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))).filter(|(x, z)| *x > 2 || i32::abs(*z) > 2) {
            if x > -2 {
                sim.world.put(on + IVec3::new(x, -11, z), Block::Stone);
            }
        }
        // It could also get there by steps, so that's a part of the ledge.
        for (z, down) in [(-2, 3), (-1, 6), (0, 9)] {
            sim.world.put(on + IVec3::new(3, -1 - down, z), Block::Stone);
        }
        let mut deer = Animal::at(Kind::Deer, center(on));
        // Enough for one of the two falls.
        (deer.food, deer.health) = (0.1, 100.0);
        assert!(deer.leaps_off(&sim.world, 100, |_| true));
        assert_eq!(off(deer.route.as_ref().and_then(Route::end).unwrap(), on).y, -10);
    }

    #[test]
    fn it_does_not_jump_down_a_block_and_a_half_if_it_cannot_get_back() {
        let goes = |edge: Block| {
            let (mut sim, middle, goal) = ledge(1, 12);
            // All of the edge is that high, over a ledge a block under the floor.
            for z in -WIDE..=WIDE {
                sim.world.put(middle + IVec3::new(1, 0, z), edge);
            }
            Animal::at(Kind::Hare, center(middle)).could_reach(&sim.world, &PlaceSet::from_iter([goal]))
        };
        assert_eq!([Block::Air, Block::Slab].map(goes), [true, false]);
    }

    #[test]
    fn a_wild_beaver_at_work_shuns_players() {
        let sim = made::sim(1, 1);
        let mut beaver = Animal::at(Kind::Beaver, sim.player.pos);
        let here = PlaceSet::from_iter([sim.player.pos.floor().as_ivec3()]);
        let shuns = |beaver: &Animal, aim| !sim.shunned_by(beaver, aim, &here).is_empty();
        assert!(shuns(&beaver, Aim::Tree) && !shuns(&beaver, Aim::Meal));
        assert!(!shuns(&beaver, Aim::Home), "it still gets home");
        assert_eq!(sim.shunned_by(&beaver, Aim::Home, &PlaceSet::default()).len(), 1);
        let far_at = |away: f32| {
            let beaver = Animal::at(Kind::Beaver, sim.player.pos + Vec3::X * away);
            sim.shunned_by(&beaver, Aim::Tree, &here)[0].1
        };
        assert!(far_at(5.0) < 5.0 && far_at(20.0) == Kind::Beaver.keeps_off(), "it can always leave");
        beaver.life.tame = true;
        assert!(!shuns(&beaver, Aim::Tree));
    }

    #[test]
    fn it_does_not_know_that_there_is_no_way_if_it_stopped_looking() {
        let (mut sim, middle) = bare();
        let (goal, gait) = (middle + IVec3::X * 20, Animal::at(Kind::Hare, center(middle)).gait());
        let reach = look(&sim, &gait, middle, goal, 5);
        assert!(reach.found.is_none() && !reach.knows);
        columns(FLAT_SIDES.map(|side| goal + side), 0, 2).into_iter().for_each(|p| sim.world.put(p, Block::Stone));
        let reach = look(&sim, &gait, middle, goal, MOST);
        assert!(reach.found.is_none() && reach.knows);
    }

    #[test]
    fn a_rat_digs_its_way_to_food_deep_in_the_snow() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle + IVec3::X * 3, -WIDE..=WIDE, 3, Block::Dirt);
        (4..8).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, 3, Block::Snow));
        let goal = middle + IVec3::X * 5;
        let mut rat = Animal::at(Kind::Rat, center(middle));
        let route = way(&sim, &mut rat, Through::Soft, goal).expect("it digs");
        assert_eq!((route.end(), route.goal()), (Some(goal), Some(goal)));
    }

    #[test]
    fn they_wade_on_the_ground_and_swim_with_their_head_out_where_snow_is_deeper() {
        for (kind, deep) in [(Kind::Deer, 1), (Kind::Deer, 3), (Kind::Hare, 1), (Kind::Bear, 1), (Kind::Wolf, 4)] {
            let (mut sim, middle) = bare();
            (-3..=3).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, deep, Block::Snow));
            for from in [0.0, deep as f32] {
                let mut animal = Animal::at(kind, center(middle) + Vec3::Y * from);
                (0..60 * 5).for_each(|_| animal.step(&sim.world, Vec3::ZERO, false));
                let (up, tall) = (animal.pos.y - middle.y as f32, animal.size().1);
                let expected = (deep as f32 - 0.8 * tall).max(0.0);
                assert!((up - expected).abs() < 0.01, "{kind:?} in {deep} from {from}: {up}, not {expected}");
                assert!(animal.on_ground && !animal.is_in_the_air());
            }
        }
    }

    #[test]
    fn what_is_in_snow_is_in_the_cell_that_it_floats_in() {
        let (mut sim, middle) = bare();
        (-2..=2).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -2..=2, 3, Block::Snow));
        let under = |up: f32| sim.world.cell_under(center(middle) + Vec3::Y * up).y - middle.y;
        assert_eq!([0.0, 1.5, 2.95, 3.0].map(under), [0, 1, 3, 3]);
        let hare = Animal::at(Kind::Hare, center(middle + IVec3::X * 6));
        assert!(hare.could_reach(&sim.world, &PlaceSet::from_iter([middle + IVec3::Y * 3])));
    }

    #[test]
    fn it_finds_the_way_to_someone_at_a_ladder_in_deep_water() {
        let (mut sim, middle) = bare();
        for y in 0..3 {
            sim.world.set(middle + IVec3::Y * y, Block::Water);
            sim.world.set(middle + IVec3::Y * y, Block::Ladder);
        }
        let under = sim.world.cell_under(center(middle) + Vec3::Y * 2.0);
        assert!(Treads::new(&sim.world).at(under).is_some(), "{}", under - middle);
    }

    #[test]
    fn it_finds_the_way_onto_snow_as_deep_as_it_gets() {
        let (mut sim, middle) = bare();
        (-1..=1).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -1..=1, DEEPEST, Block::Snow));
        let hare = Animal::at(Kind::Hare, center(middle + IVec3::X * 6));
        assert!(hare.could_reach(&sim.world, &PlaceSet::from_iter([middle + IVec3::Y * DEEPEST])));
    }

    #[test]
    fn it_arrives_on_top_of_snow_without_a_jump() {
        for kind in [Kind::Wolf, Kind::Deer, Kind::Bear] {
            let (mut sim, middle) = bare();
            (-6..=6).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, 2, Block::Snow));
            let top = middle + IVec3::new(3, 2, 0);
            let mut animal = Animal::at(kind, center(middle + IVec3::new(-3, 2, 0)));
            (0..60).for_each(|_| animal.step(&sim.world, Vec3::ZERO, false));
            sim.finds_way(&mut animal, Aim::Player, (Through::Soft, true), || PlaceSet::from_iter([top]));
            assert!(animal.is_under_way(Aim::Player));
            let arrives = (0..60 * 10).any(|_| {
                let wanted = animal.walk(&sim.world, 2.0);
                animal.step(&sim.world, wanted, animal.hops);
                assert!(!animal.is_in_the_air(), "{kind:?}");
                !animal.is_under_way(Aim::Player)
            });
            assert!(arrives, "{kind:?}: {}", animal.pos);
            assert!(animal.rise_to_someone(&sim.world, center(top)).abs() < 0.1, "{kind:?}");
        }
    }

    #[test]
    fn it_jumps_into_a_low_opening_with_snow_in_it() {
        let (mut sim, middle) = bare();
        // Only through there, a step up, with 2 blocks of room.
        (0..3).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -WIDE..=WIDE, 5, Block::Stone));
        for x in 0..3 {
            sim.world.put(middle + IVec3::new(x, 1, 0), Block::Snow5);
            sim.world.put(middle + IVec3::new(x, 2, 0), Block::Air);
        }
        let mut deer = Animal::at(Kind::Deer, center(middle - IVec3::X * 4));
        let goal = middle + IVec3::X * 6;
        let gets_there = (0..20 * 60).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.finds_way(&mut deer, Aim::Meal, (Through::Nothing, false), || PlaceSet::from_iter([goal]));
            let wanted = deer.walk(&sim.world, 2.0);
            deer.step(&sim.world, wanted, deer.hops);
            deer.pos.distance(center(goal)) < 0.5
        });
        assert!(gets_there, "{}", deer.pos);
    }

    #[test]
    fn nobody_digs_out_what_is_over_a_doorway_that_it_can_duck_through() {
        let (mut sim, middle) = bare();
        wall(&mut sim, middle, -3..=3, 4, Block::Dirt);
        wall(&mut sim, middle, 0..=0, 2, Block::Air);
        (-4..0).for_each(|x| wall(&mut sim, middle + IVec3::X * x, -3..=3, 2, Block::Snow));
        let wolf = Animal::at(Kind::Wolf, center(middle + IVec3::new(-1, 2, 0)));
        assert_eq!(sim.obstacle(&wolf, middle), None);
        sim.world.put(middle, Block::Dirt);
        assert_eq!(sim.obstacle(&wolf, middle), Some(middle));
    }
}
