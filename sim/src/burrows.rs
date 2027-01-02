//! Burrows: holes that animals dig to sleep in. They cave in now and then, and whoever lives there digs a new
//! one, or a new entrance if someone is still asleep inside.

use crate::animals::{Animal, Kind};
use crate::chunk::ChunkPos;
use crate::digging::Dug;
use crate::ecology::KNOWS_CAVE;
use crate::hash::HashMap;
use crate::jobs::Job;
use crate::noise::Random;
use crate::paths::{Aim, Through, center};
use crate::places::{Places, same};
use crate::ranks::Sorts;
use crate::species::{Hole, Home};
use crate::torus::{near, off};
use crate::{Block, DAY, FLAT_SIDES, Item, Point, Setting, Sim, Sound, Turn, World, heading};
use glam::{IVec3, Vec3, Vec3Swizzles};
use std::ops::Deref;

/// How far off animals look for a burrow of their kind, in blocks.
const FINDS: f32 = 40.0;
/// How far off they dig a new one, how many places they consider, and how long it gets, in blocks.
const NEARBY: f32 = 9.0;
const PLACES: u32 = 24;
const LONGEST: i32 = 7;
/// How much of it has ground above.
const COVERED: i32 = 3;
/// Seconds between looking for a burrow.
const LOOKS: f32 = 60.0;
/// How far up in the snow over its burrow an animal can be, in blocks.
const UP: i32 = 4;
/// How far beside the way through a cave it can be, in blocks.
const BESIDE: f32 = 2.5;
/// How far from the entrance what was dug lies, and how much higher or lower, in blocks.
const HEAP_REACH: i32 = 4;
const HEAP_SLOPE: i32 = 3;
/// How often they do, in a day: those that are lived in, and others; and how much more often in heavy rain.
const CAVES_IN: f32 = 0.12;
const ABANDONED: f32 = 0.5;
const RAIN: f32 = 12.0;
/// How far from the rest of a tunnel it can go on, in blocks: each caves in by itself.
const GOES_ON: i32 = 4;
/// But not with the player this close, in blocks.
const SPARES: f32 = 3.0;

impl Kind {
    /// Those that fit within a block.
    pub(crate) fn burrows(self) -> bool {
        matches!(self.species().home, Home::Burrow(_))
    }

    /// Whether there are holes that it digs to sleep in.
    pub(crate) fn digs_holes(self) -> bool {
        self.hole().is_some()
    }

    /// Bears only dig a den for the winter.
    pub(crate) fn sleeps_in_burrow(self, hibernating: bool) -> bool {
        self.burrows() || (self.hole().is_some() && hibernating)
    }

    /// What it digs to sleep in, if it does.
    fn hole(self) -> Option<Hole> {
        match self.species().home {
            Home::Burrow(hole) | Home::Den(hole) => Some(hole),
            Home::Open | Home::Snow | Home::Lodge | Home::Cave => None,
        }
    }

    /// How many blocks high its burrow is.
    fn headroom(self) -> i32 {
        self.hole().map_or(1, |hole| hole.headroom)
    }

    /// How many blocks of what it dug are heaped up by the entrance. The rest is strewn around it.
    fn heaps(self) -> usize {
        self.hole().map_or(0, |hole| hole.heaps)
    }

    /// How many share a burrow.
    fn family(self) -> usize {
        self.hole().map_or(1, |hole| hole.family)
    }
}

pub struct Burrow {
    pub kind: Kind,
    /// The cells from just outside to where they sleep. Empty once it caved in.
    pub way: Vec<IVec3>,
    /// Whether it's a cave, which was there already, and doesn't cave in.
    pub(crate) cave: bool,
    /// Whether it's only a tunnel, which nobody lives in. Its way goes on as they dig, and may turn.
    pub(crate) tunnel: bool,
    /// Whether something is in the way that they can't dig through, so nobody goes in anymore.
    given_up: bool,
    /// Whether it caves in once nobody is in there: others would get in by it, and be shut in there later.
    closes: bool,
    /// How many live in it.
    residents: usize,
}

impl Burrow {
    pub(crate) fn new(kind: Kind, way: Vec<IVec3>) -> Self {
        Self { kind, way, cave: false, tunnel: false, given_up: false, closes: false, residents: 0 }
    }

    /// Whether some of it is open, or may be, where it isn't loaded.
    fn is_dug(&self, world: &World) -> bool {
        let is_open = |p: &IVec3| world.at(*p).is_none_or(|b| !b.is_solid() || b.is_snow());
        !self.cave && self.way.iter().skip(1).any(is_open)
    }

    /// Whether a tunnel through a cell is a part of this one.
    fn goes_on(&self, p: IVec3) -> bool {
        self.tunnel && self.way.iter().any(|w| off(*w, p).abs().max_element() <= GOES_ON)
    }

    /// What was dug, by column: its cells from the top, and which way is sideways there.
    fn columns(&self) -> Vec<(Vec<IVec3>, IVec3)> {
        if !self.tunnel {
            let sideways = |to: IVec3| IVec3::new(-to.z, 0, to.x);
            let pairs = self.way.windows(2);
            return pairs.map(|w| (passage(self.kind, w[0], w[1]), sideways((w[1] - w[0]).with_y(0)))).collect();
        }
        let mut columns: Vec<Vec<IVec3>> = Vec::new();
        for &p in self.way.iter().skip(1) {
            match columns.iter_mut().find(|c| same(c[0].xz(), p.xz())) {
                Some(column) => column.push(p),
                None => columns.push(vec![p]),
            }
        }
        columns.iter_mut().for_each(|c| c.sort_by_rank(|p| -p.y));
        // Where the ground beside it wasn't dug.
        let is_whole = |p: IVec3| columns.iter().all(|c| !same(c[0].xz(), p.xz()));
        let sideways = |p: IVec3| [IVec3::X, IVec3::Z].into_iter().find(|&to| is_whole(p + to) && is_whole(p - to));
        let sides: Vec<_> = columns.iter().map(|c| sideways(c[0]).unwrap_or(IVec3::X)).collect();
        columns.into_iter().zip(sides).collect()
    }

    /// How far along the way something is, if it's in there.
    fn index(&self, world: &World, pos: Point) -> Option<usize> {
        if self.given_up || self.tunnel {
            return None;
        }
        if self.cave {
            // It's wider than the way.
            let to = |w: &IVec3| center(*w) - pos;
            let far = |w: &IVec3| to(w).xz().length();
            let near = self.way.iter().enumerate().filter(|(_, w)| far(w) < BESIDE && to(w).y.abs() < BESIDE);
            return near.min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|n| n.0);
        }
        let p = cell(pos);
        self.way.iter().position(|w| same(w.xz(), p.xz()) && over(world, *w).any(|w| w.y == p.y))
    }

    /// The way, as it is from where something is.
    fn way_from(&self, pos: Point) -> Vec<IVec3> {
        let here = cell(pos);
        self.way.iter().map(|&p| near(p, here)).collect()
    }

    /// Where its way starts, which animals know it by.
    fn home(&self) -> Option<IVec3> {
        self.way.first().copied().filter(|_| !self.given_up && !self.tunnel)
    }

    fn is_near(&self, pos: Point, distance: f32) -> bool {
        self.home().is_some_and(|w| pos.distance(w.as_vec3()) < distance)
    }
}

/// All burrows, and which of them are where: each animal that digs them asks in every tick.
#[derive(Default)]
pub struct Burrows {
    all: Vec<Burrow>,
    /// Those whose way an animal in a chunk may be in, in the order of `all`.
    by_chunk: HashMap<ChunkPos, Vec<usize>>,
}

impl Deref for Burrows {
    type Target = [Burrow];

    fn deref(&self) -> &[Burrow] {
        &self.all
    }
}

impl Burrows {
    pub(crate) fn push(&mut self, burrow: Burrow) {
        self.note(self.all.len(), &burrow.way);
        self.all.push(burrow);
    }

    fn note(&mut self, i: usize, way: &[IVec3]) {
        // As far beside it as `Burrow::index` looks.
        let beside = BESIDE.ceil() as i32;
        for w in way {
            for (x, z) in [(-beside, -beside), (-beside, beside), (beside, -beside), (beside, beside)] {
                let here = self.by_chunk.entry(ChunkPos::of_block(w.x + x, w.z + z)).or_default();
                if here.last() != Some(&i) {
                    here.push(i);
                }
            }
        }
    }

    /// Those that something here may be in, and which they are.
    fn around(&self, pos: Point) -> impl Iterator<Item = (usize, &Burrow)> {
        let here = self.by_chunk.get(&ChunkPos::containing(pos));
        here.into_iter().flatten().map(|&i| (i, &self.all[i]))
    }

    /// The one whose way starts here.
    fn at(&self, start: IVec3) -> Option<usize> {
        let here = self.by_chunk.get(&ChunkPos::of_block(start.x, start.z))?;
        here.iter().copied().find(|&i| same_home(self.all[i].home(), Some(start)))
    }

    /// Nobody goes in there anymore, but it still caves in.
    fn give_up(&mut self, i: usize) {
        self.all[i].given_up = true;
    }

    /// It's gone. It's still noted where it was, which does no harm: nothing is in an empty way.
    fn close(&mut self, i: usize) {
        self.all[i].way.clear();
    }

    fn retain(&mut self, keep: impl FnMut(&Burrow) -> bool) {
        let before = self.all.len();
        self.all.retain(keep);
        if self.all.len() < before {
            self.by_chunk.clear();
            let all = std::mem::take(&mut self.all);
            all.into_iter().for_each(|b| self.push(b));
        }
    }
}

/// What has to be clear to get from one cell of a way to the next, from the top.
fn passage(kind: Kind, from: IVec3, to: IVec3) -> Vec<IVec3> {
    let (high, low) = if from.y > to.y { (from, to) } else { (to, from) };
    // The lower one, up to where the head is in the higher one, and that.
    let column = |p: IVec3, bottom: i32| (bottom..high.y + kind.headroom()).rev().map(move |y| p.with_y(y));
    if to.y > from.y {
        column(low, low.y + 1).chain(column(high, high.y)).collect()
    } else {
        column(to, to.y).collect()
    }
}

/// How many cells of a den's way there are up to where a cub sleeps, in front of its mother.
fn cub_sleeps(length: usize) -> usize {
    length.saturating_sub(2).max(1)
}

fn same_home(a: Option<IVec3>, b: Option<IVec3>) -> bool {
    a.zip(b).is_some_and(|(a, b)| same(a, b))
}

fn cell(pos: Point) -> IVec3 {
    (pos + Vec3::Y * 0.1).floor().as_ivec3()
}

/// The cells of a column where an animal is in a cell of a way, or about to sink into it: that, the one over it, and
/// those up to on top of the snow that lies there. None if the cell is filled in: what stands on that isn't in the way.
fn over(world: &World, w: IVec3) -> impl Iterator<Item = IVec3> {
    // Land that isn't loaded may well be open.
    let is_open = world.at(w).is_none_or(|b| !b.is_solid() || b.is_snow());
    let snow = (1..UP).take_while(|&y| world.snow_at(w + IVec3::Y * y).is_some()).count() as i32;
    let cells = if is_open { 0..snow + 2 } else { 0..0 };
    cells.map(move |y| w + IVec3::Y * y)
}

/// The way an animal has to go to a cell, on level ground.
pub(crate) fn toward(animal: &Animal, p: IVec3) -> Vec3 {
    (center(p) - animal.pos).with_y(0.0)
}

/// Where a burrow left nothing under or in the ground, in a column.
#[derive(Clone, Copy)]
struct Hollow {
    bottom: IVec3,
    /// How many blocks it takes to fill it up.
    missing: usize,
    /// From where on there's ground over it.
    roof: Option<i32>,
    /// If nothing is over it, what the ground beside it is.
    like: Option<Block>,
}

/// Take a block of what a heap is of, for where there was such ground. It's that again if there's any of it left, and
/// what grew on it is back, too. If not, it's what else there is.
fn out_of_heap(heap: &mut Vec<Block>, was: Block) -> Block {
    match heap.iter().position(|&ground| Some(ground) == was.loosened()) {
        Some(i) => {
            heap.remove(i);
            was
        }
        None => heap.pop().unwrap_or(was),
    }
}

/// How high ground was that's gone, going by what's on either side of it.
fn level_between(sides: &[i32]) -> Option<i32> {
    let (low, high) = (sides.iter().min()?, sides.iter().max()?);
    Some((low + high + 1).div_euclid(2))
}

/// How much of the dirt there is goes into each hollow: always one to where the most is missing.
fn share_out(missing: &[usize], dirt: usize) -> Vec<usize> {
    let mut filled = vec![0; missing.len()];
    for _ in 0..dirt.min(missing.iter().sum()) {
        let Some(i) = (0..missing.len()).max_by_key(|&i| missing[i] - filled[i]) else { break };
        filled[i] += 1;
    }
    filled
}

impl World {
    /// Whether nothing is built over some ground.
    fn is_open_over(&self, top: IVec3) -> bool {
        let roof = |b: Block| b.is_solid() && !b.is_leaves() && !b.is_snow() && !b.is_dug_out();
        (1..8).all(|dy| !self.at(top + IVec3::Y * dy).is_some_and(roof))
    }

    /// Where the ground is in a column, if nothing is on or over it and it can be dug.
    fn open_ground(&self, p: IVec3) -> Option<i32> {
        let y = self.ground(p.x, p.z)?;
        let top = p.with_y(y);
        let on = self.at(top + IVec3::Y)?;
        let open = (!on.is_solid() || on.is_snow()) && !on.is_water() && !on.needs_floor();
        (y > self.level(p.x, p.z) && self.is_open_over(top) && open && self.at(top)?.is_diggable()).then_some(y)
    }

    /// The way that a burrow dug from a column could go.
    fn plan_burrow(&self, kind: Kind, start: IVec3, direction: IVec3) -> Option<Vec<IVec3>> {
        let mut y = self.open_ground(start)? + 1;
        let mut way = vec![start.with_y(y)];
        let mut covered = 0;
        for i in 1..=LONGEST {
            let p = start + direction * i;
            let ground = self.open_ground(p)?;
            if ground >= y + kind.headroom() {
                covered += 1;
            } else {
                y -= 1;
            }
            let p = p.with_y(y);
            let solid = ground >= y && y > self.level(p.x, p.z) && self.at(p - IVec3::Y)?.is_solid();
            let soft = |y: i32| y > ground || self.at(p.with_y(y)).is_some_and(Block::is_diggable);
            // Also over where it goes down.
            if !solid || !(y..=y + kind.headroom()).all(soft) {
                return None;
            }
            way.push(p);
            if covered == COVERED {
                return Some(way);
            }
        }
        None
    }

    /// The shortest of some ways near a point, which tends to go into a slope.
    fn place_for_burrow(&self, kind: Kind, near: Point, random: &mut Random) -> Option<Vec<IVec3>> {
        let ways = (0..PLACES).filter_map(|_| {
            let offset = Vec3::new(random.between(-NEARBY, NEARBY), 0.0, random.between(-NEARBY, NEARBY));
            let direction = FLAT_SIDES[(random.next() * 4.0) as usize % 4];
            self.plan_burrow(kind, (near + offset).floor().as_ivec3(), direction)
        });
        ways.min_by_key(Vec::len)
    }

    /// Where what's dug goes around the entrance of a burrow, in order, and whether on the heap, or strewn around it.
    fn mound(&self, kind: Kind, way: &[IVec3]) -> Vec<(IVec3, bool)> {
        let [outside, first, ..] = way[..] else { return Vec::new() };
        let direction = Some((first - outside).with_y(0)).filter(|&d| d != IVec3::ZERO).unwrap_or(IVec3::X);
        let side = IVec3::new(-direction.z, 0, direction.x);
        // First to one side of it, then all around, but not in front of it or over it.
        let beside = [side, side - direction, side * 2, -direction, side - direction * 2, side * 2 - direction];
        let reach = -HEAP_REACH..=HEAP_REACH;
        let mut around: Vec<_> = reach.clone().flat_map(|x| reach.clone().map(move |z| IVec3::new(x, 0, z))).collect();
        around.retain(|to| !beside.contains(to) && to.dot(side) != 0);
        around.sort_by_rank(|to| to.length_squared());
        let free = |b: Block| b == Block::Air || b.is_loose_snow() || b.is_tall_grass() || b.is_dug_out();
        // Clearing off what's under a wall of packed snow would take that, too.
        let is_wall = |p: IVec3| {
            let snow = (0..).map_while(|y| self.at(p + IVec3::Y * y).filter(|b| b.is_snow()));
            snow.into_iter().any(|b| !b.is_loose_snow())
        };
        let mut heaps = 0;
        let mut mound = Vec::new();
        for p in beside.into_iter().chain(around).map(|to| outside + to) {
            let Some(ground) = self.ground(p.x, p.z) else { continue };
            let p = p.with_y(ground + 1);
            let is_near = (p.y - outside.y).abs() <= HEAP_SLOPE;
            if !is_near
                || is_wall(p)
                || !self.is_open_over(p - IVec3::Y)
                || !self.at(p).is_some_and(free)
                || !self.at(p - IVec3::Y).is_some_and(Block::is_opaque)
            {
                continue;
            }
            // The heap is level with the entrance, and not in front of it.
            let is_heap = heaps < kind.heaps() && p.y == outside.y && p.xz() != (outside - direction).xz();
            heaps += usize::from(is_heap);
            mound.push((p, is_heap));
        }
        mound
    }

    /// Dirt from burrows that lies around a place and can slide away, the nearest first.
    fn heaped_around(&self, at: IVec3) -> Vec<IVec3> {
        let cube = |n: i32| (-n..=n).flat_map(move |x| (-n..=n).map(move |z| IVec3::new(x, 0, z)));
        let columns = cube(HEAP_REACH).flat_map(|to| (-HEAP_SLOPE..=HEAP_SLOPE).map(move |y| at + to.with_y(y)));
        let is_free = |p: &IVec3| self.at(*p + IVec3::Y).is_some_and(|b| !b.is_solid() || b.is_snow());
        let mut all: Vec<_> = columns.filter(|&p| self.at(p).is_some_and(Block::is_dug_out)).filter(is_free).collect();
        all.sort_by_rank(|p| off(*p, at).length_squared());
        all
    }

    /// Remove a block, and what lies or grows on it.
    fn hollow_out(&mut self, p: IVec3) {
        self.set(p, Block::Air);
        self.clear_off(p + IVec3::Y);
        self.loosen(p + IVec3::Y);
    }

    /// Remove the snow, small things and dirt from burrows from here up.
    pub(crate) fn clear_off(&mut self, mut p: IVec3) {
        while let Some(block) = self.at(p).filter(|b| b.is_plant() || b.is_snow() || b.is_dug_out()) {
            self.break_up(p, block);
            self.bury(p, 0);
            self.set(p, Block::Air);
            p.y += 1;
        }
    }

    /// Put ground in a cell where a burrow was.
    fn fill_in(&mut self, p: IVec3, ground: Block) {
        self.bury(p, 0);
        self.set(p, ground);
    }

    /// Whether ground can fall or slide into a cell. What was put there holds it up.
    fn can_fill(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|b| b.can_be_crushed() || b.is_water() || b.is_snow() || b.is_dug_out())
    }

    /// What's hollow in a column of a burrow, from the top, given the cells of the way through it, also from the top, and
    /// which way is sideways. Nothing is if it's held up.
    fn hollows(&self, cells: &[IVec3], sideways: IVec3) -> Vec<Hollow> {
        let is_ground = |p: IVec3| self.at(p).is_some_and(Block::is_diggable);
        if !cells.iter().all(|&p| is_ground(p) || self.can_fill(p)) {
            return Vec::new();
        }
        let open: Vec<_> = cells.iter().copied().filter(|&p| !is_ground(p)).collect();
        let runs = open.chunk_by(|a, b| a.y == b.y + 1);
        runs.map(|run| self.hollow(run[run.len() - 1], run.len() as i32, sideways)).collect()
    }

    /// One that's so high, and open all the way.
    fn hollow(&self, bottom: IVec3, high: i32, sideways: IVec3) -> Hollow {
        let over = bottom.y + high;
        if self.at(bottom.with_y(over)).is_some_and(Block::is_diggable) {
            return Hollow { bottom, missing: high as usize, roof: Some(over), like: None };
        }
        // Up to where the ground beside it is.
        let sides = [sideways, -sideways].map(|side| bottom + side);
        let sides: Vec<_> = sides.into_iter().filter_map(|p| Some(p.with_y(self.ground(p.x, p.z)?))).collect();
        let level = level_between(&sides.iter().map(|p| p.y).collect::<Vec<_>>()).unwrap_or(over - 1);
        let missing = (level + 1 - bottom.y).clamp(0, high) as usize;
        let earth = sides.into_iter().filter(|&p| self.at(p).is_some_and(Block::is_diggable));
        let like = earth.min_by_key(|p| (p.y - level).abs()).and_then(|p| self.at(p));
        Hollow { bottom, missing, roof: None, like }
    }

    /// Whether nothing is left hanging if the ground under a cell falls: only what `clear_off` and `loosen` take away is
    /// there.
    fn can_drop(&self, p: IVec3) -> bool {
        let comes_off = |b: Block| b.is_plant() || b.is_loose_snow() || b.is_dug_out();
        let cells = (0..).map_while(|y| self.at(p + IVec3::Y * y));
        let on_that = cells.enumerate().find(|(_, b)| !comes_off(*b));
        on_that.is_none_or(|(y, b)| b == Block::Air || b.is_water() || b.is_leaves() || (y == 0 && b.needs_floor()))
    }

    /// Fill a hollow with so many blocks of a heap from below. The ground over it falls as far as is left.
    fn close_up(&mut self, hollow: &Hollow, dirt: usize, heap: &mut Vec<Block>) {
        let Hollow { bottom, missing, roof, like } = *hollow;
        let at = |y: i32| bottom.with_y(y);
        let plain = |b: Block| b.earth().unwrap_or(b);
        let under = self.at(at(bottom.y - 1)).filter(|b| b.is_diggable());
        let earth = under.or(like).or(roof.and_then(|y| self.at(at(y)))).map_or(Block::Dirt, plain);
        let filled = bottom.y + dirt as i32;
        for y in bottom.y..filled {
            // What's at the top is like what's beside it.
            let is_top = roof.is_none() && y == filled - 1;
            let ground = like.filter(|_| is_top).unwrap_or(earth);
            self.fill_in(at(y), out_of_heap(heap, ground));
        }
        let Some(low) = roof.filter(|_| dirt < missing) else { return };
        let is_ground = |y: &i32| self.at(at(*y)).is_some_and(Block::is_diggable);
        let Some(high) = (low..).take_while(is_ground).last().filter(|y| self.can_drop(at(y + 1))) else { return };
        self.clear_off(at(high + 1));
        for (y, from) in (filled..).zip(low..=high) {
            let ground = self.at(at(from)).unwrap_or(earth);
            self.fill_in(at(y), ground);
        }
        let left = filled + high - low + 1;
        (left..=high).for_each(|y| self.set(at(y), Block::Air));
        self.loosen(at(high + 1));
    }

    /// Cover ground that was filled in with as much snow as there is around it.
    fn snow_over(&mut self, p: IVec3, all: &[IVec3]) {
        let Some(ground) = self.ground(p.x, p.z) else { return };
        let top = p.with_y(ground);
        let around = FLAT_SIDES.map(|side| p + side).into_iter().filter(|q| all.iter().all(|d| !same(d.xz(), q.xz())));
        let around = around.filter_map(|q| Some(self.snow_on(q.with_y(self.ground(q.x, q.z)?))));
        let missing = around.max().unwrap_or(0) - self.snow_on(top);
        if missing > 0 && self.at(top).is_some_and(Block::is_solid) {
            let on_top = (1..8).take_while(|&y| self.snow_at(top + IVec3::Y * y).is_some()).count() as i32;
            self.pile(top + IVec3::Y * on_top, missing);
            self.log_change(top, false);
        }
    }
}

impl Turn<'_> {
    /// Take what was dug for a burrow away. The ground goes on the heap outside, and anything else drops its item.
    fn take_for(&mut self, burrow: usize, p: IVec3) {
        let Burrow { way, cave, .. } = &self.animals.burrows[burrow];
        let is_ground = self.world.outermost(p).is_some_and(Block::is_diggable);
        if is_ground && !cave && !way.is_empty() {
            return self.dig_for(burrow, p);
        }
        self.dig_out(p);
        if is_ground {
            // However deep the snow is.
            self.world.clear_off(p + IVec3::Y);
        }
    }

    /// Remove a block for a burrow, and heap it up outside. No ground is lost: each block is one there, too, of the same.
    fn dig_for(&mut self, burrow: usize, p: IVec3) {
        let heaped = |y: i32| Some(self.world.at(p + IVec3::Y * y)?.dug_out()?.0);
        let ground = self.world.at(p).and_then(Block::loosened);
        // With what lay on it from another burrow.
        let dug: Vec<_> = ground.into_iter().chain((0..=1).filter_map(heaped)).collect();
        self.world.hollow_out(p);
        let Burrow { kind, way, .. } = &self.animals.burrows[burrow];
        let mut mound = self.world.mound(*kind, way);
        mound.retain(|&(p, is_heap)| {
            let there = self.world.at(p).is_some_and(Block::is_dug_out);
            !there && !(is_heap && self.entities.me.someone_overlaps(p))
        });
        for (&(p, is_heap), ground) in mound.iter().zip(&dug) {
            let block = ground.heaped(is_heap);
            if is_heap {
                // What lay there doesn't end up on top.
                self.world.clear_off(p);
                self.world.set(p, block);
            } else {
                // Under the snow, or there would be a pit in it for each.
                let snow = self.world.snow_at(p).map_or(0, |s| s.0);
                self.world.set(p, block);
                self.world.bury(p, snow);
            }
        }
        for &ground in dug.iter().skip(mound.len()) {
            self.drop_item(Item::Block(ground), 1, p.as_vec3() + 0.5);
        }
    }

    /// Dig through a cell, if something is in it.
    fn burrow_through(&mut self, animal: &mut Animal, burrow: usize, p: IVec3) -> Dug {
        let dug = self.dig_and(animal, p, |sim, p| sim.take_for(burrow, p));
        if dug == Dug::NotYet {
            animal.turn_to(toward(animal, p));
        }
        dug
    }

    /// Go on a tunnel through this cell. Returns whether nothing is in the way now.
    pub(crate) fn tunnel(&mut self, animal: &mut Animal, p: IVec3) -> bool {
        let (kind, from) = (animal.kind, cell(animal.pos));
        let dug = self.dig_and(animal, p, |sim, p| sim.dig_tunnel(kind, from, p));
        if dug == Dug::NotYet {
            animal.turn_to(toward(animal, p));
        }
        dug == Dug::Through
    }
}

impl Setting {
    /// Have the tunnel by a cell, the nearest if there are more, cave in once nobody is in there.
    pub(crate) fn close_tunnel(&mut self, kind: Kind, by: IVec3) {
        let far = |b: &Burrow| b.way.iter().map(|w| off(*w, by).length_squared()).min();
        let all = self.animals.burrows.all.iter_mut().filter(|b| b.kind == kind && b.goes_on(by));
        if let Some(tunnel) = all.min_by_key(|b| far(b)) {
            tunnel.closes = true;
        }
    }
}

impl Turn<'_> {
    /// Take away what's in a cell for a tunnel. If it's a new one, it starts at `from`.
    fn dig_tunnel(&mut self, kind: Kind, from: IVec3, p: IVec3) {
        let all = &mut self.animals.burrows;
        let i = all.iter().position(|b| b.kind == kind && b.goes_on(p)).unwrap_or_else(|| {
            all.push(Burrow { tunnel: true, ..Burrow::new(kind, vec![from]) });
            all.len() - 1
        });
        // Tilled soil is only earth once it's dug, and falls in again as that.
        if let Some(earth) = self.world.outermost(p).filter(|b| b.is_tilled()).and_then(Block::earth) {
            self.world.set(p, earth);
        }
        // What isn't ground doesn't fall in again.
        if self.world.outermost(p).is_some_and(Block::is_diggable) {
            let way = &mut self.animals.burrows.all[i].way;
            if way.iter().skip(1).all(|w| !same(*w, p)) {
                way.push(p);
            }
        }
        self.take_for(i, p);
    }
}

impl Setting {
    /// A cave for a bear to hibernate in, near a point. Returns where it is.
    fn find_cave(&mut self, pos: Point) -> Option<IVec3> {
        let kind = Kind::Bear;
        let free = |p: IVec3| self.world.at(p).is_some_and(|b| (!b.is_solid() || b.is_snow()) && !b.is_water());
        let way = self.world.land.dens_near(pos.xz(), KNOWS_CAVE).into_iter().find(|way| {
            let taken =
                self.animals.burrows.iter().any(|b| same_home(b.home(), way.first().copied()) && b.residents > 0);
            // Not if the player closed it.
            !taken && way.windows(2).all(|w| passage(kind, w[0], w[1]).into_iter().all(free))
        })?;
        let start = way[0];
        // It may be known from before.
        self.animals.burrows.retain(|b| !same_home(b.home(), Some(start)));
        self.animals.burrows.push(Burrow { cave: true, residents: 1, ..Burrow::new(kind, way) });
        Some(start)
    }

    /// A burrow for an animal here, which must get to it if it's known: one that's there already, or else a new one.
    /// Returns where it is.
    fn find_burrow(&mut self, kind: Kind, pos: Point, caves: bool, who: Option<&Animal>) -> Option<IVec3> {
        if kind == Kind::Bear
            && caves
            && let Some(cave) = self.find_cave(pos)
        {
            return Some(cave);
        }
        let gets_to =
            |start: IVec3| who.is_none_or(|a| a.could_reach(&self.world, &over(&self.world, start).collect()));
        let room = |b: &Burrow| b.kind == kind && !b.cave && b.residents < kind.family() && b.is_near(pos, FINDS);
        let distance = |i: &usize| pos.distance(self.animals.burrows[*i].way[0].as_vec3());
        let mut there: Vec<_> = (0..self.animals.burrows.len()).filter(|i| room(&self.animals.burrows[*i])).collect();
        there.sort_by_rank(distance);
        if let Some(i) = there.into_iter().find(|i| gets_to(self.animals.burrows[*i].way[0])) {
            self.animals.burrows.all[i].residents += 1;
            return Some(self.animals.burrows[i].way[0]);
        }
        let animals = &mut self.animals;
        let way = self.world.place_for_burrow(kind, pos, &mut animals.random)?;
        let start = way[0];
        if !who.is_none_or(|a| a.could_reach(&self.world, &over(&self.world, start).collect())) {
            return None;
        }
        animals.burrows.push(Burrow { residents: 1, ..Burrow::new(kind, way) });
        Some(start)
    }

    fn burrow_at(&self, start: IVec3) -> Option<usize> {
        self.animals.burrows.at(start)
    }

    /// The burrow of its kind that an animal is in.
    fn burrow_around(&self, animal: &Animal) -> Option<IVec3> {
        let near = |b: &&Burrow| b.is_near(animal.pos, b.way.len().max(LONGEST as usize) as f32 + 3.0);
        let mut near =
            self.animals.burrows.around(animal.pos).map(|(_, b)| b).filter(near).filter(|b| b.kind == animal.kind);
        near.find(|b| b.index(&self.world, animal.pos).is_some_and(|at| at > 0))?.home()
    }
}

impl Sim {
    /// Find or make a burrow near a point, dug out already. Returns where it is, and the middle of where they sleep.
    pub fn settle(&mut self, kind: Kind, pos: Point) -> Option<(IVec3, Point)> {
        let start = self.find_burrow(kind, pos, true, None)?;
        let i = self.burrow_at(start)?;
        let way = self.animals.burrows[i].way.clone();
        let bed = way.last()?.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        if self.animals.burrows[i].cave {
            return Some((start, bed.into()));
        }
        // Nor in a fenced garden: it would be shut in there.
        if self.world.paths().may_be_shut_in(&Animal::at(kind, pos).gait(), center(start)) {
            return None;
        }
        // Not if something was built in there.
        let is_free = |b: Block| b.is_diggable() || b.is_snow() || (!b.is_solid() && !b.is_water());
        let free = |p: IVec3| self.world.at(p).is_some_and(is_free);
        let passages: Vec<_> = way.windows(2).flat_map(|w| passage(kind, w[0], w[1])).collect();
        if !passages.iter().all(|&p| free(p)) {
            return None;
        }
        for p in passages {
            if self.world.at(p) != Some(Block::Air) {
                self.turn().dig_for(i, p);
            }
        }
        Some((start, bed.into()))
    }
}

impl Turn<'_> {
    /// What an animal does that wants to sleep: how it moves.
    pub(crate) fn turn_in(&mut self, animal: &mut Animal) -> Vec3 {
        animal.until_home -= animal.since_it_did();
        // In harness, it stays with the sled.
        let burrows = animal.pull.is_none() && animal.kind.sleeps_in_burrow(animal.hibernating);
        if !burrows {
            animal.home = None;
        }
        // A cub goes where its mother is.
        if burrows && animal.shares_den() && animal.mother_home.is_some() && !same_home(animal.home, animal.mother_home)
        {
            animal.home = animal.mother_home;
        }
        // It may have been loaded in there.
        if burrows && animal.home.is_none() && animal.asleep {
            animal.home = self.burrow_around(animal);
        }
        let looks = burrows && animal.home.is_none() && animal.until_home <= 0.0;
        if looks && (!animal.asleep || animal.hibernating) {
            animal.until_home = LOOKS;
            animal.home = self.find_burrow(animal.kind, animal.pos, !animal.shuns_caves, Some(animal));
            // That it couldn't get home was about the old one.
            animal.looked[Aim::Home as usize] = 0;
        }
        let Some(home) = animal.home else {
            // Where it is, once it's out of the water.
            if animal.airborne > 0.0 || self.world.reaches_water(cell(animal.pos), animal.pos.y) {
                return animal.wander_off(
                    &self.around.world,
                    self.ticks,
                    animal.strolls(&self.world),
                    &mut self.around.animals.random,
                );
            }
            animal.asleep = true;
            return Vec3::ZERO;
        };
        let Some(i) = self.burrow_at(home) else {
            // It caved in, and it looks for another right away.
            (animal.home, animal.until_home) = (None, 0.0);
            return Vec3::ZERO;
        };
        let mut way = self.animals.burrows[i].way_from(animal.pos);
        if animal.shares_den() && same_home(animal.home, animal.mother_home) {
            way.truncate(cub_sleeps(way.len()));
        }
        let Some(at) = self.animals.burrows[i].index(&self.world, animal.pos) else {
            animal.asleep = false;
            let goals = || over(&self.world, way[0]).collect();
            if self.finds_way(animal, Aim::Home, (Through::Nothing, true), goals) == Some(false) {
                // It can't get there.
                animal.shuns_caves |= self.animals.burrows[i].cave;
                animal.home = None;
                return Vec3::ZERO;
            }
            return animal.walk(&self.world, animal.heads_on(&self.world));
        };
        let at = at.min(way.len() - 1);
        let Some(&next) = way.get(at + 1) else {
            // Next to the others.
            let angle = animal.habit * 40.0;
            let apart = if animal.kind.family() > 1 { 0.2 } else { 0.0 };
            let to = toward(animal, way[at]) + Vec3::new(angle.cos(), 0.0, angle.sin()) * apart;
            animal.asleep = animal.asleep || to.length() < 0.1;
            if animal.asleep && animal.kind == Kind::Bear && at > 0 {
                // It's too long to lie any other way than with its head toward the entrance.
                animal.turn_to(toward(animal, way[at - 1]));
            }
            return if animal.asleep { Vec3::ZERO } else { to.clamp_length_max(0.25) * 4.0 };
        };
        animal.asleep = false;
        self.go_through(animal, i, way[at], next, 1.5)
    }

    /// Get out of a burrow, if it's in one: how it moves.
    pub(crate) fn turn_out(&mut self, animal: &mut Animal, speed: f32) -> Option<Vec3> {
        if !animal.kind.digs_holes() {
            return None;
        }
        let near = |b: &Burrow| b.is_near(animal.pos, b.way.len().max(LONGEST as usize) as f32 + 3.0);
        let (i, at) = {
            let mut inside = self.animals.burrows.around(animal.pos).filter(|(_, b)| near(b));
            inside.find_map(|(i, b)| Some((i, b.index(&self.world, animal.pos).filter(|&at| at > 0)?)))?
        };
        let way = self.animals.burrows[i].way_from(animal.pos);
        let (from, to) = (way[at], way[at - 1]);
        // And then on that way, instead of back in.
        let out = (to - from).as_vec3();
        (animal.heading, animal.until_turn) = (heading::yaw(out), 2.0);
        Some(self.go_through(animal, i, from, to, speed))
    }

    fn go_through(&mut self, animal: &mut Animal, burrow: usize, from: IVec3, to: IVec3, speed: f32) -> Vec3 {
        let cave = self.animals.burrows[burrow].cave;
        for p in passage(animal.kind, from, to) {
            // It goes through what snow blew in, and walks over it where it's packed.
            if self.world.is_loose_snow(p) || cave && self.world.snow_at(p).is_some() {
                continue;
            }
            match self.burrow_through(animal, burrow, p) {
                Dug::Through => {}
                Dug::NotYet => {
                    // Or it'd float up again in the snow around its hole.
                    animal.level = Some(from.y as f32);
                    return Vec3::ZERO;
                }
                Dug::Never => {
                    // It's given up.
                    self.animals.burrows.give_up(burrow);
                    animal.home = None;
                    return Vec3::ZERO;
                }
            }
        }
        if cave {
            // Around corners, not into them.
            let aside = toward(animal, from).reject_from((to - from).with_y(0).as_vec3());
            if aside.length() > 0.04 {
                return aside.clamp_length_max(0.25) * 6.0;
            }
        }
        // The way is known to be good.
        animal.hops = true;
        animal.level = Some(to.y as f32);
        toward(animal, to).normalize_or_zero() * speed
    }
}

impl Sim {
    pub(crate) fn tick_burrows(&mut self) {
        let animals = &mut self.around.animals;
        let mut residents: Places<IVec3, usize> = Places::default();
        for home in self.entities.animals.iter().filter(|a| !a.is_dead()).filter_map(|a| a.home) {
            *residents.entry(home).or_default() += 1;
        }
        for burrow in &mut animals.burrows.all {
            burrow.residents = burrow.home().and_then(|home| residents.get(&home).copied()).unwrap_or(0);
        }
        let weather = self.weather();
        let days = f64::from(Job::Burrows.seconds()) / DAY;
        for i in 0..self.animals.burrows.len() {
            let burrow = &self.animals.burrows[i];
            let Some(&p) = burrow.way.first().filter(|_| burrow.is_dug(&self.world)) else { continue };
            let often = if burrow.residents > 0 { CAVES_IN } else { ABANDONED };
            let chance = often * (1.0 + RAIN * weather.at(p.as_vec3()).rain) * days as f32;
            let is_left = burrow.closes && !burrow.way.iter().skip(1).any(|&p| self.entities.animal_overlaps(p));
            if self.animals.random.next() < chance || is_left {
                self.cave_in(i);
            }
        }
        self.around.animals.burrows.retain(|b| b.residents > 0 || b.is_dug(&self.around.world));
    }

    /// Let a burrow cave in, but not on anyone. The heap outside slides back in, and where that isn't enough, the ground
    /// falls. If nobody is in there, that's the end of it.
    pub fn cave_in(&mut self, burrow: usize) {
        let Burrow { way, cave, .. } = &self.animals.burrows[burrow];
        let middle = |p: IVec3| p.as_vec3() + 0.5;
        let spared = way.iter().any(|&p| self.far_from_players(middle(p).into()) < SPARES);
        // Where the heap may be, too.
        let corners = [(-1, -1), (-1, 1), (1, -1), (1, 1)].map(|(x, z)| IVec3::new(x, 0, z) * HEAP_REACH);
        let around = way.iter().take(1).flat_map(|&start| corners.map(|to| start + to));
        let is_loaded = way.iter().copied().chain(around).all(|p| self.world.at(p).is_some());
        if *cave || spared || !is_loaded {
            return;
        }
        // Whoever is asleep in it is still there.
        let is_taken = |c: &(Vec<IVec3>, IVec3)| c.0.iter().any(|&p| self.entities.animal_overlaps(p));
        let (taken, free): (Vec<_>, Vec<_>) = self.animals.burrows[burrow].columns().into_iter().partition(is_taken);
        let hollows: Vec<_> = free.iter().flat_map(|(cells, side)| self.world.hollows(cells, *side)).collect();
        let heap = way.first().map(|&start| self.world.heaped_around(start)).unwrap_or_default();
        let shares = share_out(&hollows.iter().map(|h| h.missing).collect::<Vec<_>>(), heap.len());
        let mut dug = Vec::new();
        for &p in heap.iter().take(shares.iter().sum()) {
            dug.extend(self.world.at(p).and_then(Block::dug_out).map(|(ground, _)| ground));
            // Snow around it stays.
            self.around.world.set(p, self.around.world.left_without(p));
        }
        for (hollow, &dirt) in hollows.iter().zip(&shares) {
            self.world.close_up(hollow, dirt, &mut dug);
        }
        let filled: Vec<_> = hollows.iter().map(|h| h.bottom).collect();
        for &p in &filled {
            self.world.snow_over(p, &filled);
        }
        if let Some(&p) = filled.first() {
            self.block_noise(Sound::Break, Block::Dirt, p);
        }
        if taken.is_empty() {
            self.animals.burrows.close(burrow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torus::AROUND;

    #[test]
    fn dirt_goes_to_where_the_most_is_missing() {
        assert_eq!(share_out(&[1, 2, 1], 9), [1, 2, 1]);
        assert_eq!(share_out(&[1, 3, 0], 2), [0, 2, 0]);
        assert_eq!(share_out(&[2, 2], 2), [1, 1]);
        assert!(share_out(&[], 3).is_empty());
    }

    #[test]
    fn ground_that_is_gone_was_as_high_as_what_is_beside_it() {
        assert_eq!(level_between(&[5, 5]), Some(5));
        assert_eq!(level_between(&[4, 6]), Some(5));
        assert_eq!((level_between(&[7]), level_between(&[])), (Some(7), None));
    }

    /// How high the ground around there is, and how many blocks of ground there are.
    fn land(sim: &Sim, around: IVec3) -> (Vec<i32>, usize) {
        let columns = (-9..=9).flat_map(|x| (-9..=9).map(move |z| around + IVec3::new(x, 0, z)));
        let ground = |p: IVec3| {
            let is_ground = move |y: &i32| sim.world.at(p + IVec3::Y * *y).is_some_and(Block::is_diggable);
            (-6..12).filter(is_ground).collect::<Vec<_>>()
        };
        let all: Vec<_> = columns.map(ground).collect();
        (all.iter().map(|ys| *ys.last().unwrap()).collect(), all.iter().map(Vec::len).sum())
    }

    #[test]
    fn a_burrow_leaves_the_land_as_it_was_however_often_it_is_dug_and_caves_in() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals[0].pos = center(way[0] - IVec3::X * 6);
        let heap = sim.world.heaped_around(way[0]).len();
        let cells = way.windows(2).flat_map(|w| passage(Kind::Hare, w[0], w[1]));
        let (_, open) = land(&sim, way[0]);
        sim.cave_in(0);
        let whole = land(&sim, way[0]);
        assert_eq!(whole.1, open + heap, "each block is in the heap, and goes back");
        assert!(heap >= COVERED as usize && heap <= cells.count());
        assert!(sim.world.heaped_around(way[0]).is_empty() && sim.entities.drops.is_empty());
        for kind in [Kind::Hare, Kind::Bear, Kind::Rat, Kind::Bear] {
            for x in [0, 3, 6] {
                sim.animals.burrows.retain(|_| false);
                let near = center(way[0] + IVec3::new(x, 0, 0));
                sim.settle(kind, near).expect("there's room");
                assert_ne!(land(&sim, way[0]).1, whole.1, "{kind:?}");
                sim.cave_in(0);
                assert_eq!(land(&sim, way[0]), whole, "{kind:?} {x}");
            }
        }
    }

    #[test]
    fn the_ground_falls_where_the_heap_was_taken() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        let bed = *way.last().unwrap();
        let top = (bed.y..).take_while(|&y| y == bed.y || sim.world.at(bed.with_y(y)) == Some(Block::Dirt)).last();
        let top = bed.with_y(top.unwrap());
        sim.world.set(top, Block::Grass);
        sim.world.set(top + IVec3::Y, Block::Mushroom);
        for p in sim.world.heaped_around(way[0]) {
            sim.world.set(p, Block::Air);
        }
        sim.cave_in(0);
        assert_eq!([top, top - IVec3::Y].map(|p| sim.world.at(p).unwrap()), [Block::Air, Block::Grass]);
        assert!(sim.world.at(bed).unwrap().is_solid());
        assert!(sim.world.at(top + IVec3::Y) == Some(Block::Air), "nothing floats");
    }

    /// The burrow of `hare_at_home` without its heap, the ground over the bed, and nobody there.
    fn without_heap() -> (Sim, Vec<IVec3>, IVec3) {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        for p in sim.world.heaped_around(way[0]) {
            sim.world.set(p, Block::Air);
        }
        let bed = *way.last().unwrap();
        let top = (bed.y + 1..).take_while(|&y| sim.world.at(bed.with_y(y)) == Some(Block::Dirt)).last();
        (sim, way, bed.with_y(top.unwrap()))
    }

    #[test]
    fn a_tunnel_under_a_wall_closes_again_with_its_own_dirt() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        sim.cave_in(0);
        // On the level, with a wall across it and a roof behind that.
        let outside = way[0] - IVec3::X * 6;
        let at = |x: i32, y: i32| outside + IVec3::new(x, y, 0);
        for z in -5..=5 {
            for (x, y) in [(2, 0), (2, 1), (2, 2), (3, 2), (4, 2), (5, 2)] {
                sim.world.set(at(x, y) + IVec3::Z * z, Block::Planks);
            }
        }
        let whole = land(&sim, outside);
        let dug = [at(1, -1), at(2, -1), at(3, -1)];
        dug.iter().for_each(|&p| sim.turn().dig_tunnel(Kind::Rat, outside, p));
        assert_eq!(sim.animals.burrows.iter().filter(|b| b.tunnel).count(), 1);
        let heap = sim.world.heaped_around(outside);
        assert_eq!(heap.len(), dug.len());
        assert!(heap.iter().all(|&p| sim.world.is_open_over(p - IVec3::Y)), "none in the house");
        let last = sim.animals.burrows.len() - 1;
        sim.cave_in(last);
        assert!(land(&sim, outside) == whole && sim.world.at(at(2, 0)) == Some(Block::Planks));
        assert!(sim.world.heaped_around(outside).is_empty() && sim.entities.drops.is_empty());
    }

    #[test]
    fn what_is_dug_stays_what_it_is_on_the_heap_and_back_in_the_ground() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        sim.cave_in(0);
        let outside = way[0] - IVec3::X * 6;
        let dug = [1, 2, 3].map(|x| outside + IVec3::new(x, -1, 0));
        for (p, ground) in dug.into_iter().zip([Block::LushGrass, Block::Sand, Block::DarkEarth]) {
            sim.world.set(p, ground);
        }
        let sorted = |mut all: Vec<Block>| {
            all.sort_by_key(|b| *b as u16);
            all
        };
        let ground = |sim: &Sim| sorted(dug.iter().filter_map(|&p| sim.world.at(p)?.loosened()).collect());
        let whole = ground(&sim);
        dug.iter().for_each(|&p| sim.turn().dig_tunnel(Kind::Rat, outside, p));
        let heap = sim.world.heaped_around(outside);
        assert_eq!(sorted(heap.iter().filter_map(|&p| Some(sim.world.at(p)?.dug_out()?.0)).collect()), whole);
        let last = sim.animals.burrows.len() - 1;
        sim.cave_in(last);
        assert_eq!(ground(&sim), whole);
        assert!(sim.world.heaped_around(outside).is_empty() && sim.entities.drops.is_empty());
    }

    #[test]
    fn what_grew_on_the_ground_is_back_only_if_the_heap_has_that_ground() {
        let mut heap = vec![Block::DarkEarth, Block::Dirt];
        assert_eq!(out_of_heap(&mut heap, Block::Grass), Block::Grass);
        assert_eq!(out_of_heap(&mut heap, Block::Grass), Block::DarkEarth);
        assert!(heap.is_empty());
    }

    #[test]
    fn each_gap_in_a_column_is_filled_and_the_ground_between_falls() {
        for dirt in [true, false] {
            let (mut sim, way) = hare_at_home();
            sim.entities.animals.clear();
            sim.cave_in(0);
            let outside = way[0] - IVec3::X * 6;
            let whole = land(&sim, outside);
            let gaps = [-1, -3].map(|y| outside + IVec3::new(1, y, 0));
            gaps.iter().for_each(|&p| sim.turn().dig_tunnel(Kind::Rat, outside, p));
            if !dirt {
                sim.world.heaped_around(outside).into_iter().for_each(|p| sim.world.set(p, Block::Air));
            }
            let last = sim.animals.burrows.len() - 1;
            sim.cave_in(last);
            let is_solid = |y: i32| sim.world.at(gaps[0].with_y(outside.y + y)).unwrap().is_solid();
            // Without any, both are missing at the top.
            assert_eq!([-1, -2, -3].map(is_solid), [dirt, dirt, true]);
            assert_eq!(land(&sim, outside) == whole, dirt);
        }
    }

    #[test]
    fn a_way_out_closes_once_nobody_is_in_there() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        sim.cave_in(0);
        let outside = way[0] - IVec3::X * 6;
        let whole = land(&sim, outside);
        let dug = [1, 2, 3].map(|x| outside + IVec3::new(x, -1, 0));
        dug.iter().for_each(|&p| sim.turn().dig_tunnel(Kind::Rat, outside, p));
        sim.close_tunnel(Kind::Rat, dug[2]);
        sim.entities.animals.push(Animal::at(Kind::Hare, center(dug[1])));
        sim.tick_burrows();
        assert!(dug.iter().all(|&p| sim.world.at(p) == Some(Block::Air)));
        sim.entities.animals.clear();
        sim.tick_burrows();
        assert!(land(&sim, outside) == whole);
    }

    #[test]
    fn beside_a_tunnel_is_where_none_of_it_is() {
        let at = |x: i32, z: i32| IVec3::new(x, 60, z);
        // It turns, and goes on past a gap.
        let way = vec![at(0, 0), at(1, 0), at(2, 0), at(2, 1), at(2, 2), at(4, 5)];
        let tunnel = Burrow { tunnel: true, ..Burrow::new(Kind::Rat, way) };
        let sides: Vec<_> = tunnel.columns().into_iter().map(|c| c.1).collect();
        assert_eq!(sides, [IVec3::Z, IVec3::X, IVec3::X, IVec3::X, IVec3::X]);
    }

    #[test]
    fn the_heap_of_another_burrow_does_not_keep_one_open() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        sim.world.set(way[1], Block::Mound);
        sim.cave_in(0);
        assert!(way[1..].iter().all(|&p| sim.world.at(p).is_some_and(Block::is_diggable)));
    }

    #[test]
    fn the_ground_does_not_fall_from_under_what_stands_on_it() {
        for on_it in [Block::SpruceLog, Block::Planks, Block::Soil, Block::PackedSnow, Block::OpenGate, Block::Ladder] {
            let (mut sim, _, top) = without_heap();
            // Also through snow.
            sim.world.set(top + IVec3::Y, Block::Snow);
            sim.world.set(top + IVec3::Y * 2, on_it);
            sim.cave_in(0);
            assert_eq!(sim.world.at(top + IVec3::Y * 2), Some(on_it));
            assert_eq!(sim.world.at(top), Some(Block::Dirt), "{on_it:?}");
            let (mut sim, _, top) = without_heap();
            sim.world.set(top + IVec3::Y, on_it);
            sim.cave_in(0);
            assert_eq!(sim.world.at(top), Some(Block::Dirt), "{on_it:?}");
            assert_eq!(sim.world.at(top + IVec3::Y), Some(on_it));
        }
    }

    #[test]
    fn a_burrow_between_stone_is_filled() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        let first = way[1];
        for side in [IVec3::Z, -IVec3::Z] {
            for y in (-5..12).map(|y| first.y + y) {
                let p = (first + side).with_y(y);
                if sim.world.at(p).is_some_and(Block::is_diggable) {
                    sim.world.set(p, Block::Stone);
                }
            }
        }
        sim.cave_in(0);
        assert!(way[1..].iter().all(|&p| sim.world.at(p).unwrap().is_solid()));
    }

    #[test]
    fn dirt_is_not_heaped_into_walls_of_packed_snow() {
        let (mut sim, way) = hare_at_home();
        for p in sim.world.heaped_around(way[0]) {
            sim.world.set(p, Block::Air);
        }
        let places = |sim: &Sim| sim.world.mound(Kind::Hare, &way).into_iter().map(|m| m.0).collect::<Vec<_>>();
        let [wall, under_wall, loose] = places(&sim)[..3] else { panic!("there's room") };
        sim.world.set(wall, Block::PackedSnow);
        sim.world.set(under_wall, Block::Snow);
        sim.world.set(under_wall + IVec3::Y, Block::PackedSnow);
        sim.world.set(loose, Block::Snow);
        let after = places(&sim);
        assert!(!after.contains(&wall) && !after.contains(&under_wall) && after.contains(&loose));
    }

    #[test]
    fn a_burrow_only_caves_in_once_the_land_its_heap_may_be_on_is_loaded() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        // All of this one is on loaded land, but not all around its entrance.
        let edge = |sim: &Sim, p: IVec3| sim.world.at(p).is_none();
        let start = (0..200).map(|x| way[0] + IVec3::X * x).find(|&p| edge(&sim, p + IVec3::X * HEAP_REACH)).unwrap();
        let far: Vec<_> = (0..3).map(|i| start - IVec3::X * i).collect();
        far.iter().for_each(|&p| sim.world.set(p, Block::Air));
        sim.animals.burrows.push(Burrow::new(Kind::Hare, far));
        sim.cave_in(1);
        assert!(!sim.animals.burrows[1].way.is_empty(), "it waits");
        sim.cave_in(0);
        assert!(sim.animals.burrows[0].way.is_empty());
    }

    #[test]
    fn what_was_put_in_a_burrow_is_not_buried() {
        for (block, fills) in [
            (Block::Rails, false),
            (Block::Campfire, false),
            (Block::OpenGate, false),
            (Block::Shrub, true),
            (Block::Water, true),
        ] {
            let (mut sim, way) = hare_at_home();
            sim.entities.animals.clear();
            let bed = *way.last().unwrap();
            sim.world.set(bed, block);
            sim.cave_in(0);
            assert_eq!(sim.world.at(bed), Some(if fills { Block::Dirt } else { block }));
        }
    }

    /// A gentle slope of dirt, and a hare with a burrow in it.
    fn hare_at_home() -> (Sim, Vec<IVec3>) {
        let mut sim = crate::made::sim(1, 2);
        sim.world.prepare(0, 0);
        let middle = IVec3::Y * (crate::made::GROUND + 1);
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
            for y in -5..12 {
                sim.world.set(middle + IVec3::new(x, y, z), if y < x.max(0) / 2 { Block::Dirt } else { Block::Air });
            }
        }
        // Not so close to the player that it's spared.
        sim.entities.me.player.pos = (middle + IVec3::new(-12, 0, -12)).as_vec3().into();
        let way = sim.world.plan_burrow(Kind::Hare, middle, IVec3::X).unwrap();
        sim.animals.burrows.push(Burrow { residents: 1, ..Burrow::new(Kind::Hare, way.clone()) });
        for p in way.windows(2).flat_map(|w| passage(Kind::Hare, w[0], w[1])) {
            sim.turn().dig_for(0, p);
        }
        let mut hare = Animal::at(Kind::Hare, center(way[0]));
        hare.home = Some(way[0]);
        sim.entities.animals.push(hare);
        (sim, way)
    }

    #[test]
    fn what_stands_on_a_filled_in_burrow_is_not_in_it() {
        let (mut sim, way) = hare_at_home();
        let on_top = center(way[1] + IVec3::Y);
        assert!(sim.world.at(way[1] + IVec3::Y).is_some_and(|b| !b.is_solid()));
        assert_eq!(sim.animals.burrows[0].index(&sim.world, on_top), Some(1), "about to sink in");
        sim.world.set(way[1], Block::Dirt);
        assert_eq!(sim.animals.burrows[0].index(&sim.world, on_top), None);
        assert_eq!(sim.animals.burrows[0].index(&sim.world, center(way[2])), Some(2), "still inside");
    }

    #[test]
    fn what_hops_off_a_ledge_over_the_entrance_is_not_in_it_but_what_is_up_in_the_snow_is() {
        let (mut sim, way) = hare_at_home();
        let up = center(way[0] + IVec3::Y * 2);
        assert_eq!(sim.animals.burrows[0].index(&sim.world, up), None);
        (0..2).for_each(|y| _ = sim.world.set(way[0] + IVec3::Y * y, Block::Snow4));
        assert_eq!(sim.animals.burrows[0].index(&sim.world, up), Some(0));
    }

    #[test]
    fn a_burrow_that_caves_in_is_given_up_unless_someone_is_inside() {
        let (mut sim, way) = hare_at_home();
        let bed = *way.last().unwrap();
        sim.entities.animals[0].pos = center(bed);
        sim.cave_in(0);
        assert_eq!(sim.burrow_at(way[0]), Some(0));
        assert!(sim.world.at(way[1]).unwrap().is_solid() && !sim.world.at(bed).unwrap().is_solid());

        let (mut sim, way) = hare_at_home();
        sim.entities.animals[0].pos = center(way[0] - IVec3::X * 6);
        sim.cave_in(0);
        assert_eq!(sim.burrow_at(way[0]), None);
        let mut hare = sim.entities.animals.remove(0);
        // It had only just found the old one.
        hare.until_home = LOOKS;
        // It forgets the old one, and then looks for a place for another.
        (0..2).for_each(|_| _ = sim.turn().turn_in(&mut hare));
        assert!(hare.home.is_some_and(|home| sim.burrow_at(home).is_some()), "it digs a new one");
    }

    #[test]
    fn caves_do_not_cave_in_and_are_forgotten_once_nobody_lives_there() {
        let (mut sim, way) = hare_at_home();
        sim.animals.burrows.all[0].cave = true;
        sim.entities.animals.clear();
        sim.cave_in(0);
        assert!(!sim.world.at(way[1]).unwrap().is_solid());
        sim.tick_burrows();
        assert!(sim.animals.burrows.is_empty());
    }

    #[test]
    fn a_burrow_that_is_given_up_still_caves_in() {
        let (mut sim, way) = hare_at_home();
        sim.entities.animals.clear();
        sim.animals.burrows.give_up(0);
        assert!(sim.burrow_at(way[0]).is_none() && sim.animals.burrows[0].is_dug(&sim.world));
        sim.cave_in(0);
        assert!(way[1..].iter().all(|&p| sim.world.at(p).unwrap().is_solid()));
    }

    #[test]
    fn a_burrow_with_its_entrance_blocked_is_not_chosen_and_one_out_of_sight_is_not_blocked() {
        let (mut sim, way) = hare_at_home();
        let mut hare = sim.entities.animals.remove(0);
        hare.pos = center(way[0] - IVec3::X * 6);
        sim.animals.burrows.all[0].residents = 0;
        assert_eq!(sim.find_burrow(Kind::Hare, hare.pos, false, Some(&hare)), Some(way[0]));
        sim.world.set(way[0], Block::Planks);
        assert_ne!(sim.find_burrow(Kind::Hare, hare.pos, false, Some(&hare)), Some(way[0]));
        // Also when it's the one it was going to.
        hare.home = Some(way[0]);
        for _ in 0..10 {
            sim.turn().turn_in(&mut hare);
            sim.ticks += 1;
        }
        assert!(!hare.asleep && hare.home.is_some_and(|home| !same(home, way[0])), "it goes to another");
        let far = way[0] + IVec3::X * 1000;
        assert!(sim.world.at(far).is_none() && over(&sim.world, far).count() > 0);
    }

    #[test]
    fn an_animal_on_its_filled_in_burrow_gets_back_in() {
        let (mut sim, way) = hare_at_home();
        // As in worlds from before burrows were given up.
        for &p in &way[1..] {
            sim.world.fill_in(p, Block::Dirt);
        }
        sim.animals.spawning = false;
        sim.time = 23.5 / 24.0 * DAY;
        sim.entities.animals[0].pos = center(way[1] + IVec3::Y);
        let slept = (0..60 * 60).any(|_| {
            sim.tick(&crate::Input::default());
            sim.entities.animals[0].asleep
        });
        assert!(
            slept && same(cell(sim.entities.animals[0].pos), *way.last().unwrap()),
            "{}",
            sim.entities.animals[0].pos
        );
    }

    #[test]
    fn a_burrow_is_found_from_all_along_its_way_and_from_around_the_world() {
        let way = |x: i32| (0..4).map(|i| IVec3::new(x + i, 60, 5)).collect::<Vec<_>>();
        let mut burrows = Burrows::default();
        // The second one goes on in the next chunk.
        for x in [100, 14, 40] {
            burrows.push(Burrow { residents: 1, ..Burrow::new(Kind::Hare, way(x)) });
        }
        let around = |b: &Burrows, p: IVec3| b.around(center(p)).map(|(i, _)| i).collect::<Vec<_>>();
        for p in way(14).into_iter().chain(way(14 + AROUND)) {
            assert_eq!(around(&burrows, p), [1]);
        }
        assert!(around(&burrows, IVec3::new(70, 60, 5)).is_empty());
        assert_eq!((burrows.at(way(14 + AROUND)[0]), burrows.at(way(14)[1])), (Some(1), None));

        burrows.all[0].residents = 0;
        burrows.retain(|b| b.residents > 0);
        assert_eq!((burrows.at(way(100)[0]), burrows.at(way(14)[0]), burrows.at(way(40)[0])), (None, Some(0), Some(1)));
        burrows.close(0);
        assert_eq!(burrows.at(way(14)[0]), None);
    }
}
