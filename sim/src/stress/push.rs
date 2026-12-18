//! A prototype: every block is an elastic cube that pushes and pulls on those it touches, and breaks if it's pulled apart or
//! crushed too hard. It's worked out for all that's around a player at once, in the background, going on from the last time.

use super::grids::{CHUNK, Cube, Grids, Stiff, at_corner, dot};
use crate::chunk::{Chunk, ChunkPos, SIZE};
use crate::hash::{HashMap, HashSet};
use crate::places::Places;
use crate::torus::off;
use crate::{Block, World};
use glam::IVec3;
use rayon::prelude::*;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How hard a block can be pulled, for how strong it is sideways: so that planks go about as far as they did.
const PULLED: f32 = 2.0;
/// And leaves, which bend rather than break.
const LIMBER: f32 = 6.0;
/// How many chunks around the middle one are looked at, and how many more are taken into account.
const SEEN: i32 = 2;
const AROUND: i32 = SEEN + 1;
const WIDE: i32 = (2 * AROUND + 1) * SIZE;
/// How much is taken into account under the lowest hole.
const UNDER: i32 = 10;
/// How far off balance it may be, in weight.
const OFF: f32 = 0.03;
/// Seconds that it goes on, at least, before it takes into account what changed meanwhile.
const BETWEEN: f32 = 0.2;
/// And before it takes into account weight that only moved, unless it's done.
const BETWEEN_MOVES: f32 = 6.0;
/// How far off balance it may be where something may break, in weight.
const ABOUT: f32 = 0.1;
/// What's this many times overloaded shatters at once.
const SHATTERS: f32 = 5.0;
/// It's near enough to tell what's overloaded once so many goes change no stress by more than this part of it, or of what the
/// block can take. It may still be off by a few times as much, so only what's this much over is sure to be.
const NEAR: f32 = 0.02;
const IN_GOES: usize = 3;
/// It doesn't wait for all of that once it's clear that something shatters: if it's this much more overloaded than it takes to,
/// and that changes by no more than this part of it, and nothing is further off balance than this.
const CLEARLY: f32 = 1.5;
const STEADY: f32 = 0.1;
const CALM: f32 = 3.0;
/// After so many goes, it no longer waits for that if something changed. A collapse takes about 50, and changes all the
/// time, so with fewer nothing would be told until it's over.
const PATIENT: usize = 100;
const SURE: f32 = 1.1;
/// What breaks this close together is one place, in blocks.
pub(super) const PLACE: f32 = 4.0;
/// The least stress that the view hears of.
const SHOWN: f32 = 0.05;
/// How stiff earth is, where stone is 1: so soft that it leaves it to the stone under it to hold.
const SOFT: f32 = 0.05;
/// How much a block gives when it's squeezed, sideways of that.
const BULGES: f32 = 0.2;

#[derive(Clone, Copy, Default)]
struct Cell {
    /// 0 if there's nothing.
    weight: f32,
    stiff: f32,
    pulled: f32,
    crushed: f32,
    /// On water, which holds it up.
    floats: bool,
}

struct Job {
    middle: ChunkPos,
    chunks: HashMap<ChunkPos, Arc<Chunk>>,
    loads: Vec<(IVec3, f32)>,
    /// How much snow is on what, for each column.
    snow: Vec<f32>,
    acts: HashSet<ChunkPos>,
    /// Whether it was said already what's loose.
    told: bool,
    /// Whether it was said already what's sure to break.
    warned: bool,
}

/// What came of it.
#[derive(Default)]
pub(crate) struct Verdict {
    pub floating: Vec<IVec3>,
    pub shattering: Vec<IVec3>,
    /// The worst of each place, with the worst place first.
    pub breaking: Vec<(IVec3, f32)>,
    pub stresses: HashMap<ChunkPos, Places<IVec3, f32>>,
    /// Where something changed, and it's settled what comes of that. Nothing comes down elsewhere.
    pub acts: HashSet<ChunkPos>,
    /// Where it isn't settled yet.
    waits: HashSet<ChunkPos>,
    is_done: bool,
    /// It isn't all settled, but near enough to tell what's far overloaded.
    is_near: bool,
    said: String,
}

pub struct Push {
    jobs: Sender<Job>,
    done: Receiver<Verdict>,
    asked: Option<std::time::Instant>,
    is_done: bool,
    middle: Option<ChunkPos>,
    /// How many chunks of it were there.
    loaded: usize,
    stresses: HashMap<ChunkPos, Places<IVec3, f32>>,
}

impl Default for Push {
    fn default() -> Self {
        let (jobs, todo) = channel::<Job>();
        let (tell, done) = channel();
        std::thread::spawn(move || {
            let mut solver = Solver::default();
            let next = std::cell::RefCell::new(None::<Job>);
            let mut waits = HashSet::default();
            loop {
                let Some(mut job) = next.take().or_else(|| todo.recv().ok()) else { break };
                job.acts.extend(std::mem::take(&mut waits));
                let is_interrupted = || {
                    let mut next = next.borrow_mut();
                    for mut newer in todo.try_iter() {
                        newer.acts.extend(next.take().map(|job| job.acts).unwrap_or_default());
                        *next = Some(newer);
                    }
                    next.is_some()
                };
                // What settles may come down while the rest goes on.
                loop {
                    let verdict = solver.solve(&job, &is_interrupted);
                    let goes_on = !verdict.is_done && !is_interrupted();
                    job.acts.clone_from(&verdict.waits);
                    job.told = true;
                    job.warned |= verdict.is_near || !verdict.shattering.is_empty();
                    if tell.send(verdict).is_err() {
                        return;
                    }
                    if !goes_on {
                        break;
                    }
                }
                waits = job.acts;
            }
        });
        Self { jobs, done, asked: None, is_done: true, middle: None, loaded: 0, stresses: HashMap::default() }
    }
}

impl Push {
    /// Work it out again if someone went elsewhere, or if something changed.
    pub(crate) fn go_on(&mut self, world: &mut World, here: ChunkPos) {
        if self.asked.is_some_and(|at| at.elapsed().as_secs_f32() < BETWEEN) {
            return;
        }
        let middle = self.middle.filter(|m| m.distance_squared(here) <= 2).unwrap_or(here);
        let loaded = square(middle, AROUND).filter(|p| world.chunk(*p).is_some()).count();
        let seen: HashSet<_> = square(middle, SEEN).collect();
        let is_new =
            self.middle != Some(middle) || self.loaded != loaded || world.disturbed.iter().any(|p| seen.contains(p));
        let is_free = self.is_done || self.asked.is_none_or(|at| at.elapsed().as_secs_f32() > BETWEEN_MOVES);
        if !is_new && !is_free {
            return;
        }
        let changed: Vec<_> = world.disturbed.union(&world.shifted).filter(|p| seen.contains(p)).copied().collect();
        if self.middle == Some(middle) && self.loaded == loaded && changed.is_empty() {
            return;
        }
        for pos in &changed {
            world.disturbed.remove(pos);
            world.shifted.remove(pos);
        }
        let acts = changed.into_iter().flat_map(|p| square(p, 1)).filter(|p| seen.contains(p)).collect();
        (self.middle, self.loaded) = (Some(middle), loaded);
        self.asked = Some(std::time::Instant::now());
        self.is_done = false;
        let _ = self.jobs.send(job(world, middle, acts));
    }

    /// For the stress view. Pictures don't wait for what's worked out in the background.
    pub(crate) fn seen(&self, world: &World, chunk: ChunkPos) -> Places<IVec3, f32> {
        static NOW: std::sync::Mutex<Option<HashMap<ChunkPos, Places<IVec3, f32>>>> = std::sync::Mutex::new(None);
        if let Some(middle) = std::env::var("STRESS_NOW").ok().and_then(|v| {
            let (x, z) = v.split_once(',')?;
            Some(ChunkPos::of_block(x.parse().ok()?, z.parse().ok()?))
        }) {
            let mut now = NOW.lock().unwrap();
            let all = now.get_or_insert_with(|| {
                Solver::default().solve(&job(world, middle, HashSet::default()), &|| false).stresses
            });
            return all.get(&chunk).cloned().unwrap_or_default();
        }
        // The view shows nothing of what's under less.
        let stresses = self.stresses.get(&chunk).into_iter().flat_map(|s| s.iter());
        stresses.filter(|s| *s.1 >= SHOWN).map(|(p, s)| (*p, *s)).collect()
    }

    /// What came of it, if it's done.
    pub(crate) fn finished(&mut self) -> Option<Verdict> {
        let mut verdict = self.done.try_recv().ok()?;
        self.stresses = std::mem::take(&mut verdict.stresses);
        self.is_done = verdict.is_done;
        Some(verdict)
    }

    /// For trying it out without a game: wait for it.
    pub fn now(world: &World, chunk: ChunkPos) -> (f32, usize, usize) {
        let v = Solver::default().solve(&job(world, chunk, square(chunk, SEEN).collect()), &|| false);
        if std::env::var("STRESS_WHAT").is_ok() {
            for p in v.breaking.iter().map(|b| &b.0).chain(&v.floating) {
                let column: Vec<_> = (-3..=4).map(|y| format!("{:?}", world.at(p + IVec3::Y * y))).collect();
                let beside: Vec<_> =
                    [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z].map(|s| format!("{:?}", world.at(p + s))).into();
                eprintln!("  breaks {p}: up {column:?} beside {beside:?} snow {}", world.snow_on(*p));
            }
            eprintln!("{}", v.said);
        }
        let worst = v.stresses.get(&chunk).map_or(0.0, |s| s.values().copied().fold(0.0, f32::max));
        (worst, v.breaking.len(), v.floating.len())
    }

    /// How stressed blocks are, all at once.
    pub fn at(world: &World, middle: ChunkPos, at: &[IVec3]) -> Vec<f32> {
        let v = Solver::default().solve(&job(world, middle, HashSet::default()), &|| false);
        let of = |p: &IVec3| v.stresses.get(&ChunkPos::of_block(p.x, p.z)).and_then(|s| s.get(p)).copied();
        at.iter().map(|p| of(p).unwrap_or(0.0)).collect()
    }
}

/// For trying it out: the same, solved as it is in the game and the slow way, down to almost nothing off balance.
#[derive(Default)]
pub struct Trial {
    fast: Solver,
    slow: Solver,
}

/// How that went.
#[derive(Debug)]
pub struct Compared {
    /// Until it's told what breaks, and until it's all settled.
    pub fast_ms: f32,
    pub full_ms: f32,
    /// What it would break that isn't overloaded.
    pub wrongly: usize,
    pub slow_ms: f32,
    /// How far apart stresses are, at worst, and where, and both of them there.
    pub apart: (f32, IVec3, f32, f32),
    /// How many are over 1, and how many only for one of them: not counting those that are within 0.05 of it.
    pub over: usize,
    pub differ: usize,
    /// The same for what shatters.
    pub shatter: usize,
    pub shatter_differ: usize,
    /// What's said to fall first.
    pub first: (Option<IVec3>, Option<IVec3>),
    pub said: String,
}

impl Trial {
    /// Goes on from the last time, as in the game, unless it's new.
    pub fn compare(&mut self, world: &World, middle: ChunkPos) -> Compared {
        // What's loose is left out, or that'd be all.
        let job = Job { told: true, ..job(world, middle, square(middle, SEEN).collect()) };
        let timed = |solver: &mut Solver, job: &Job| {
            let started = std::time::Instant::now();
            let verdict = solver.solve(job, &|| false);
            (verdict, started.elapsed().as_secs_f32() * 1e3)
        };
        self.slow.plainly = Some(0.004);
        let (slow, slow_ms) = timed(&mut self.slow, &job);
        let (first, fast_ms) = timed(&mut self.fast, &job);
        // The rest, as it goes on in the game.
        let warned = Job { told: true, warned: true, ..self::job(world, middle, square(middle, SEEN).collect()) };
        let (fast, full_ms) = timed(&mut self.fast, &warned);
        let slow_at =
            |p: &IVec3| slow.stresses.get(&ChunkPos::of_block(p.x, p.z)).and_then(|s| s.get(p)).copied().unwrap_or(0.0);
        let wrongly = first.shattering.iter().filter(|p| slow_at(p) < SHATTERS).count()
            + first
                .breaking
                .iter()
                .filter(|b| b.1 > 1.0 && slow.breaking.is_empty() && slow.shattering.is_empty())
                .count();
        let all = |v: &Verdict| -> HashMap<IVec3, f32> {
            v.stresses.values().flat_map(|s| s.iter().map(|(p, s)| (*p, *s))).collect()
        };
        let (a, b) = (all(&fast), all(&slow));
        let mut apart = (0.0, IVec3::ZERO, 0.0, 0.0);
        let (mut differ, mut shatter_differ) = (0, 0);
        for p in a.keys().chain(b.keys()).collect::<HashSet<_>>() {
            let of = |s: &HashMap<IVec3, f32>| s.get(p).copied().unwrap_or(0.0);
            let (x, y) = (of(&a), of(&b));
            if (x - y).abs() > apart.0 {
                apart = ((x - y).abs(), *p, x, y);
            }
            let is_apart = |at: f32| (x > at) != (y > at) && (x / at - 1.0).abs().max((y / at - 1.0).abs()) > 0.05;
            differ += usize::from(is_apart(1.0));
            shatter_differ += usize::from(is_apart(SHATTERS));
        }
        let over = |at: f32| b.values().filter(|s| **s > at).count();
        Compared {
            fast_ms,
            full_ms: fast_ms + full_ms,
            wrongly,
            slow_ms,
            apart,
            over: over(1.0),
            differ,
            shatter: over(SHATTERS),
            shatter_differ,
            first: (fast.breaking.first().map(|b| b.0), slow.breaking.first().map(|b| b.0)),
            said: format!("{}\n{}\n{}", first.said, fast.said, slow.said),
        }
    }
}

fn square(middle: ChunkPos, reach: i32) -> impl Iterator<Item = ChunkPos> {
    (-reach..=reach).flat_map(move |z| (-reach..=reach).map(move |x| ChunkPos::new(middle.x + x, middle.z + z)))
}

fn cell(block: Block) -> Cell {
    let Some((weight, strength)) = block.bearing() else { return Cell::default() };
    let is_loose = block.earth().is_some() || matches!(block, Block::Gravel | Block::Sand | Block::Snow | Block::Mud);
    // What's brittle is crushed far less easily than it's pulled apart.
    let pulled = match block {
        _ if block.is_leaves() || block == Block::Snow => LIMBER,
        _ if is_loose => 1.5 * PULLED,
        _ => PULLED,
    };
    let crushed = match block {
        _ if is_loose => 18.0,
        _ if block.is_stone() || block.is_ore() => 20.0,
        _ => 10.0,
    };
    let stiff = if block == Block::Snow {
        0.01
    } else if block.is_leaves() {
        0.1
    } else if is_loose {
        SOFT
    } else {
        1.0
    };
    Cell { weight: weight.max(0.01), stiff, pulled: strength * pulled, crushed: strength * crushed, floats: false }
}

fn job(world: &World, middle: ChunkPos, acts: HashSet<ChunkPos>) -> Job {
    let chunks: HashMap<_, _> = square(middle, AROUND).filter_map(|p| Some((p, world.chunk(p)?.clone()))).collect();
    let corner = corner_of(middle);
    let mut snow = vec![0.0; (WIDE * WIDE) as usize];
    for (i, snow) in snow.iter_mut().enumerate() {
        let (x, z) = (corner.x + i as i32 % WIDE, corner.z + i as i32 / WIDE);
        let Some(chunk) = chunks.get(&ChunkPos::of_block(x, z)) else { continue };
        if let Some(y) = chunk.under_sky(x, z).iter().rposition(|b| b.bearing().is_some()) {
            *snow = world.snow_on(IVec3::new(x, y as i32, z)).min(8) as f32 * super::LAYER;
        }
    }
    let loads = world.loads.iter().map(|(p, w)| (*p, *w)).collect();
    Job { middle, chunks, loads, snow, acts, told: false, warned: false }
}

fn corner_of(middle: ChunkPos) -> IVec3 {
    IVec3::new((middle.x - AROUND) * SIZE, 0, (middle.z - AROUND) * SIZE)
}

impl Job {
    /// The lowest corner of what matters, how high that is, and what's in it.
    fn cells(&self) -> (IVec3, i32, Vec<Cell>) {
        let corner = corner_of(self.middle);
        let column = |i: usize| {
            let (x, z) = (corner.x + i as i32 % WIDE, corner.z + i as i32 / WIDE);
            self.chunks.get(&ChunkPos::of_block(x, z)).map(|chunk| chunk.under_sky(x, z))
        };
        let columns: Vec<_> = (0..(WIDE * WIDE) as usize).map(column).collect();
        let hole = |c: &&[Block]| c.iter().position(|b| b.bearing().is_none()).unwrap_or(c.len()) as i32;
        let lowest = columns.iter().flatten().map(hole).min().unwrap_or(0);
        let top = columns.iter().flatten().map(|c| c.len()).max().unwrap_or(1) as i32;
        // In steps, so that it stays the same for longer.
        let bottom = ((lowest - UNDER).max(0) / 8 * 8).min(top - 1);
        let (high, corner) = (top - bottom, corner + IVec3::Y * bottom);
        let layer = (WIDE * WIDE) as usize;
        let mut cells = vec![Cell::default(); layer * high as usize];
        cells.par_chunks_mut(layer).enumerate().for_each(|(y, cells)| {
            let y = y + bottom as usize;
            for (cell_, column) in cells.iter_mut().zip(&columns) {
                let Some(column) = column else {
                    let strong = f32::INFINITY;
                    *cell_ = Cell { weight: 0.01, stiff: 1.0, pulled: strong, crushed: strong, floats: false };
                    continue;
                };
                let at = |y: usize| column.get(y).copied().unwrap_or(Block::Air);
                *cell_ = cell(at(y));
                // Plants deep in snow hold what's on them.
                if cell_.weight == 0.0 && at(y).is_plant() && at(y + 1) == Block::Snow {
                    *cell_ = cell(Block::Snow);
                }
            }
        });
        for (i, column) in columns.iter().enumerate() {
            let Some(column) = column else { continue };
            let mut highest = None;
            for y in 0..high as usize {
                let is_wet = |y: usize| column.get(y).is_some_and(|b| b.is_wet());
                let n = y * layer + i;
                if cells[n].weight > 0.0 {
                    let y_there = y + bottom as usize;
                    cells[n].floats = y > 0 && cells[n - layer].floats || y_there > 0 && is_wet(y_there - 1);
                    highest = Some(n);
                }
            }
            if let Some(n) = highest {
                cells[n].weight += self.snow[i];
            }
        }
        for (p, weight) in &self.loads {
            let p = off(*p, corner);
            if p.min_element() >= 0 && p.x < WIDE && p.z < WIDE && p.y < high {
                let n = ((p.y * WIDE + p.z) * WIDE + p.x) as usize;
                if cells[n].weight > 0.0 {
                    cells[n].weight += weight;
                }
            }
        }
        (corner, high, cells)
    }
}

/// How what's between a cube's corners changes along each axis, somewhere in it.
fn slopes(at: [f32; 3]) -> [[f32; 3]; 8] {
    std::array::from_fn(|c| {
        let far = at_corner(c);
        let part = |d: usize| if far[d] == 1 { at[d] } else { 1.0 - at[d] };
        let sign = |d: usize| if far[d] == 1 { 1.0 } else { -1.0 };
        [sign(0) * part(1) * part(2), part(0) * sign(1) * part(2), part(0) * part(1) * sign(2)]
    })
}

fn inside() -> [[f32; 3]; 8] {
    let a = 0.5 - 0.5 / 3f32.sqrt();
    std::array::from_fn(|c| at_corner(c).map(|far| if far == 1 { 1.0 - a } else { a }))
}

fn lame() -> (f32, f32) {
    (BULGES / ((1.0 + BULGES) * (1.0 - 2.0 * BULGES)), 1.0 / (2.0 * (1.0 + BULGES)))
}

fn stiffness() -> Stiff {
    let (l, m) = lame();
    let mut k = [[0.0; 24]; 24];
    for at in inside() {
        let b = slopes(at);
        for (p, q) in (0..24).flat_map(|p| (0..24).map(move |q| (p, q))) {
            let (a, i, c, j) = (p / 3, p % 3, q / 3, q % 3);
            let same = if i == j { (0..3).map(|d| b[a][d] * b[c][d]).sum::<f32>() } else { 0.0 };
            k[p][q] += (l * b[a][i] * b[c][j] + m * (b[a][j] * b[c][i] + same)) / 8.0;
        }
    }
    k
}

/// The most and the least that it's pulled, in any direction.
fn extremes(s: [[f32; 3]; 3]) -> (f32, f32) {
    let mean = (s[0][0] + s[1][1] + s[2][2]) / 3.0;
    let off = s[0][1].powi(2) + s[0][2].powi(2) + s[1][2].powi(2);
    let p = (((0..3).map(|i| (s[i][i] - mean).powi(2)).sum::<f32>() + 2.0 * off) / 6.0).sqrt();
    if p < 1e-9 {
        return (mean, mean);
    }
    let b = |i: usize, j: usize| (s[i][j] - if i == j { mean } else { 0.0 }) / p;
    let det = b(0, 0) * (b(1, 1) * b(2, 2) - b(1, 2) * b(2, 1)) - b(0, 1) * (b(1, 0) * b(2, 2) - b(1, 2) * b(2, 0))
        + b(0, 2) * (b(1, 0) * b(2, 1) - b(1, 1) * b(2, 0));
    let turn = (det / 2.0).clamp(-1.0, 1.0).acos() / 3.0;
    (mean + 2.0 * p * turn.cos(), mean + 2.0 * p * (turn + std::f32::consts::TAU / 3.0).cos())
}

const NODES: usize = WIDE as usize + 1;

#[derive(Default)]
struct Solver {
    /// How far each corner of a block moved, last time, if there was one, and where that was.
    moved: Vec<[f32; 3]>,
    corner: IVec3,
    high: i32,
    /// For comparing: without bigger cubes, and how far off balance it may be then.
    plainly: Option<f32>,
}

impl Solver {
    fn solve(&mut self, job: &Job, is_interrupted: &dyn Fn() -> bool) -> Verdict {
        let started = std::time::Instant::now();
        let (corner, high, cells) = job.cells();
        let wide = WIDE as usize;
        let layer = wide * wide;
        let place = |i: usize| IVec3::new((i % wide) as i32, (i / layer) as i32, (i / wide % wide) as i32);
        let is_edge = |p: IVec3| p.x == 0 || p.z == 0 || p.x == WIDE - 1 || p.z == WIDE - 1;
        // What hangs together with the ground, or with what's farther off.
        let spread = |held: &mut Vec<bool>| {
            let mut next: Vec<usize> = (0..cells.len()).filter(|&i| held[i]).collect();
            while let Some(i) = next.pop() {
                let p = place(i);
                let mut go = |is_in: bool, to: usize| {
                    if is_in && cells[to].weight > 0.0 && !held[to] {
                        held[to] = true;
                        next.push(to);
                    }
                };
                go(p.x > 0, i.wrapping_sub(1));
                go(p.x < WIDE - 1, i + 1);
                go(p.z > 0, i.wrapping_sub(wide));
                go(p.z < WIDE - 1, i + wide);
                go(p.y > 0, i.wrapping_sub(layer));
                go(p.y < high - 1, i + layer);
            }
        };
        let is_held = |i: usize| cells[i].weight > 0.0 && (i < layer || is_edge(place(i)));
        let mut held: Vec<bool> = (0..cells.len()).map(is_held).collect();
        spread(&mut held);
        // A floe that touches nothing neither falls nor strains.
        let mut afloat: Vec<bool> = cells.iter().map(|c| c.floats).collect();
        spread(&mut afloat);
        let acts = |p: IVec3| job.acts.contains(&ChunkPos::of_block(p.x, p.z));
        let mut verdict = Verdict::default();
        let is_loose = |i: &usize| cells[*i].weight > 0.0 && !held[*i] && !afloat[*i];
        let loose = (0..cells.len()).filter(is_loose).map(|i| corner + place(i));
        verdict.floating = loose.filter(|p| acts(*p)).collect();

        let per = NODES * NODES;
        let solid: Vec<usize> = (0..cells.len()).filter(|&i| held[i]).collect();
        let spot = |i: usize, c: usize| {
            let (p, [dx, dy, dz]) = (place(i), at_corner(c));
            (((p.y as usize + dy) * NODES) + p.z as usize + dz) * NODES + p.x as usize + dx
        };
        let mut stands = vec![false; cells.len()];
        for &i in &solid {
            stands[i] = i < layer || stands[i - layer];
        }
        let mut weight = Vec::new();
        let fixed = |blocks: &super::grids::Grid| {
            let count = 3 * blocks.spots.len();
            weight = vec![0.0f32; count];
            let mut fixed = vec![false; count];
            for cube in blocks.cubes.iter() {
                let (i, p) = (cube.at, place(cube.at));
                for (c, n) in cube.corners.iter().enumerate() {
                    let (n, [dx, dy, dz]) = (3 * *n as usize, at_corner(c));
                    // Water carries what's on it.
                    weight[n + 1] -= if cells[i].floats { 0.0 } else { cells[i].weight / 8.0 };
                    let (x, z) = (p.x + dx as i32, p.z + dz as i32);
                    // What's farther off keeps it from bulging, and holds what doesn't stand.
                    let (at_x, at_z) = (x == 0 || x == WIDE, z == 0 || z == WIDE);
                    let is_bottom = p.y == 0 && dy == 0;
                    fixed[n] |= at_x || is_bottom;
                    fixed[n + 2] |= at_z || is_bottom;
                    fixed[n + 1] |= (at_x || at_z) && !stands[i] || is_bottom;
                }
            }
            fixed
        };
        let size = [wide, high as usize, wide];
        let mut grids = Grids::new(stiffness(), size, &solid, |i| cells[i].stiff, fixed, self.plainly.is_none());
        let cubes = grids.blocks().cubes.clone();
        let spots = grids.blocks().spots.clone();
        let free = grids.blocks().free.clone();
        let count = free.len();

        // Start from where it was, or else from how far each column would be squeezed by itself.
        let (l, m) = lame();
        let mut squeezed = vec![0.0f32; per * (high as usize + 1)];
        let mut carries = vec![0.0f32; cells.len()];
        for i in (0..cells.len()).rev() {
            let above = carries.get(i + layer).copied().unwrap_or(0.0);
            carries[i] = if stands[i] { above + cells[i].weight } else { 0.0 };
        }
        for &i in solid.iter().filter(|&&i| stands[i]) {
            let down = squeezed[spot(i, 0)] - (carries[i] - cells[i].weight / 2.0) / (cells[i].stiff * (l + 2.0 * m));
            for c in [2, 3, 6, 7] {
                squeezed[spot(i, c)] = down;
            }
        }
        let by = off(corner, self.corner);
        let same = !self.moved.is_empty();
        let old_at = |p: IVec3| {
            let is_in = |v: i32| (0..NODES as i32).contains(&v);
            (same && is_in(p.x) && is_in(p.z) && (0..=self.high).contains(&p.y))
                .then(|| self.moved[(p.y as usize * NODES + p.z as usize) * NODES + p.x as usize])
                .filter(|was| !was[0].is_nan())
        };
        let mut moved = vec![0.0f32; count];
        moved.par_chunks_mut(3).zip(&spots[..]).for_each(|(moved, &s)| {
            let p = IVec3::new((s % NODES) as i32, (s / per) as i32, (s / NODES % NODES) as i32) + by;
            // It may look deeper or less deep than it did, so that all of it is squeezed more or less.
            let was = old_at(p).map(|was| {
                let deeper = match by.y {
                    0 => 0.0,
                    ..0 => squeezed[(-by.y) as usize * per + s % per],
                    1.. => -old_at(IVec3::new(p.x, by.y, p.z)).map_or(0.0, |b| b[1]),
                };
                [was[0], was[1] + deeper, was[2]]
            });
            moved.copy_from_slice(&was.unwrap_or([0.0, squeezed[s], 0.0]));
        });
        moved.iter_mut().zip(&free).for_each(|(m, f)| *m *= f32::from(*f > 0.0));
        let prepared = started.elapsed();
        let mut pull = vec![0.0f32; count];
        grids.pulls(&moved, &mut pull);
        let mut left: Vec<f32> = (0..count).map(|q| if free[q] > 0.0 { weight[q] - pull[q] } else { 0.0 }).collect();
        let mut eased = vec![0.0f32; count];
        let mut way = vec![0.0f32; count];
        let (mut was, mut goes) = (0.0f64, 0);
        let is_settled = |left: &[f32]| {
            let off = left.iter().enumerate().filter(|(_, l)| l.abs() > ABOUT);
            let mut chunks = off.map(|(n, _)| {
                let s = spots[n / 3];
                ChunkPos::of_block(corner.x + (s % NODES) as i32, corner.z + (s / NODES % NODES) as i32)
            });
            !job.acts.is_empty() && !chunks.any(|pos| job.acts.contains(&pos))
        };
        let all = inside().map(slopes);
        let stress = |cube: &Cube, moved: &[f32]| {
            let (mut pulled, mut crushed) = (0.0f32, 0.0f32);
            for b in &all {
                let turn =
                    |i: usize, j: usize| (0..8).map(|c| moved[3 * cube.corners[c] as usize + i] * b[c][j]).sum::<f32>();
                let h: [[f32; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| turn(i, j)));
                let swells = l * (h[0][0] + h[1][1] + h[2][2]);
                let (most, least) = extremes(std::array::from_fn(|i| {
                    std::array::from_fn(|j| cube.stiff * (m * (h[i][j] + h[j][i]) + if i == j { swells } else { 0.0 }))
                }));
                pulled = pulled.max(most);
                // What hems it in helps.
                crushed = crushed.max(-least + 3.0 * most.min(0.0));
            }
            (pulled / cells[cube.at].pulled).max(crushed / cells[cube.at].crushed)
        };
        let is_seen = |v: i32| (SIZE..WIDE - SIZE).contains(&v);
        let judged: Vec<&Cube> = cubes
            .iter()
            .filter(|c| {
                let p = place(c.at);
                is_seen(p.x) && is_seen(p.z) && acts(corner + p)
            })
            .collect();
        let (mut sure, mut is_clear) = (HashSet::<usize>::default(), false);
        let (mut before, mut is_near) = (std::collections::VecDeque::<Vec<f32>>::new(), false);
        // What's loose changes everything, so that's first. And nothing is clear yet the first time.
        if job.told {
            verdict.floating.clear();
        }
        let is_loose = !verdict.floating.is_empty();
        let may_warn = self.plainly.is_none() && !job.warned && !job.acts.is_empty();
        let enough = self.plainly.unwrap_or(OFF);
        while goes < if self.plainly.is_some() { 60_000 } else { 5000 }
            && !is_loose
            && !is_near
            && !is_clear
            && !((!may_warn || goes >= PATIENT) && is_interrupted())
            && !(self.plainly.is_none() && is_settled(&left))
            && left.par_chunks(CHUNK).any(|l| l.iter().any(|l| l.abs() > enough))
        {
            grids.ease(&left, &mut eased);
            let now = dot(&left, &eased);
            let keep = if goes == 0 { 0.0 } else { (now / was) as f32 };
            was = now;
            way.par_chunks_mut(CHUNK)
                .zip(eased.par_chunks(CHUNK))
                .for_each(|(w, e)| w.iter_mut().zip(e).for_each(|(w, e)| *w = e + keep * *w));
            grids.pulls(&way, &mut pull);
            let step = (now / dot(&way, &pull)) as f32;
            moved
                .par_chunks_mut(CHUNK)
                .zip(way.par_chunks(CHUNK))
                .for_each(|(m, w)| m.iter_mut().zip(w).for_each(|(m, w)| *m += step * w));
            left.par_chunks_mut(CHUNK).zip(pull.par_chunks(CHUNK)).zip(free.par_chunks(CHUNK)).for_each(
                |((l, p), f)| {
                    l.iter_mut().zip(p).zip(f).for_each(|((l, p), f)| *l = if *f > 0.0 { *l - step * p } else { 0.0 });
                },
            );
            goes += 1;
            if may_warn {
                let now: Vec<f32> = judged.par_iter().map(|c| stress(c, &moved)).collect();
                if before.len() == IN_GOES {
                    let was = before.pop_front().expect("it's there");
                    let clearly = |a: f32, b: f32| a > CLEARLY * SHATTERS && (a - b).abs() <= STEADY * a;
                    let is_calm = left.par_chunks(CHUNK).all(|l| l.iter().all(|l| l.abs() <= CALM));
                    is_clear = is_calm && now.par_iter().zip(&was).any(|(a, b)| clearly(*a, *b));
                    if is_clear {
                        let all = judged.iter().zip(now.iter().zip(&was));
                        sure = all.filter(|(_, (a, b))| clearly(**a, **b)).map(|(c, _)| c.at).collect();
                    }
                    is_near = now.par_iter().zip(&was).all(|(a, b)| (a - b).abs() <= NEAR * a.max(1.0));
                }
                before.push_back(now);
            }
        }
        let solved = started.elapsed();
        let mut unsettled = HashSet::default();
        for (n, _) in left.iter().enumerate().filter(|(_, l)| l.abs() > ABOUT) {
            let s = spots[n / 3];
            unsettled.insert(ChunkPos::of_block(corner.x + (s % NODES) as i32, corner.z + (s / NODES % NODES) as i32));
        }
        verdict.is_near = is_near;
        verdict.is_done = !is_loose && left.iter().all(|l| l.abs() <= OFF);
        (verdict.waits, verdict.acts) = job.acts.iter().partition(|p| is_loose || unsettled.contains(*p));
        let near = |c: &&Cube| is_seen(place(c.at).x) && is_seen(place(c.at).z);
        let stresses: Vec<_> = cubes
            .par_iter()
            .filter(near)
            .map(|c| (corner + place(c.at), stress(c, &moved)))
            .filter(|s| s.1 > 0.02)
            .collect();
        let settled = |p: IVec3| verdict.acts.contains(&ChunkPos::of_block(p.x, p.z));
        let mut bad: Vec<_> = stresses
            .iter()
            .copied()
            .filter(|s| s.1 > 1.0 && settled(s.0) || s.1 > SURE && is_near && acts(s.0))
            .collect();
        bad.sort_by(|a, b| b.1.total_cmp(&a.1));
        let is_sure = |p: IVec3| {
            let p = p - corner;
            sure.contains(&(((p.y * WIDE + p.z) * WIDE + p.x) as usize))
        };
        let shatters = |s: &&(IVec3, f32)| {
            s.1 > SHATTERS && settled(s.0) || s.1 > SURE * SHATTERS && is_near && acts(s.0) || is_sure(s.0)
        };
        verdict.shattering = stresses.iter().filter(shatters).map(|s| s.0).collect();
        if !verdict.shattering.is_empty() {
            // It'll all be different without those.
            bad.clear();
        }
        // Of what hangs from there, what sags the most comes off first, as that may save the rest. Not what's farther up:
        // it sags as well, but by what's under it.
        let sag = |i: usize| {
            let cube = &cubes[solid.binary_search(&i).expect("it's held")];
            -[0, 1, 4, 5].iter().map(|&c| moved[3 * cube.corners[c] as usize + 1]).sum::<f32>() / 4.0
        };
        let comes_off = |from: IVec3| {
            let start = from - corner;
            let index = |p: IVec3| ((p.y * WIDE + p.z) * WIDE + p.x) as usize;
            let is_in = |p: IVec3| p.min_element() >= 0 && p.x < WIDE && p.z < WIDE && p.y < high;
            let mut seen = HashSet::from_iter([index(start)]);
            let mut next = vec![start];
            let mut best = None::<(f32, IVec3)>;
            while let Some(p) = next.pop() {
                let here = sag(index(p));
                let below = p - IVec3::Y;
                if is_in(below) && cells[index(below)].weight == 0.0 && best.is_none_or(|b| here > b.0) {
                    best = Some((here, p));
                }
                for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::NEG_Y] {
                    let to = p + side;
                    if is_in(to) && held[index(to)] && sag(index(to)) >= here && seen.insert(index(to)) {
                        next.push(to);
                    }
                }
            }
            best.map_or(from, |b| corner + b.1)
        };
        for (p, stress) in bad {
            // It's only a few of many that are about the same thing.
            if verdict.breaking.len() >= 8 {
                break;
            }
            let p = comes_off(p);
            if verdict.breaking.iter().all(|(o, _)| off(*o, p).as_vec3().length() >= PLACE) {
                verdict.breaking.push((p, stress));
            }
        }
        let worst = stresses.iter().map(|s| s.1).fold(0.0, f32::max);
        square(job.middle, SEEN).for_each(|pos| drop(verdict.stresses.insert(pos, Places::default())));
        for (p, stress) in stresses {
            verdict.stresses.get_mut(&ChunkPos::of_block(p.x, p.z)).expect("it's seen").insert(p, stress);
        }
        // What's about to come off looks as bad as what it hangs from.
        for (p, stress) in &verdict.breaking {
            if let Some(stresses) = verdict.stresses.get_mut(&ChunkPos::of_block(p.x, p.z)) {
                stresses.insert(*p, *stress);
            }
        }
        (self.corner, self.high) = (corner, high);
        self.moved = vec![[f32::NAN; 3]; per * (high as usize + 1)];
        for (n, &s) in spots.iter().enumerate() {
            self.moved[s].copy_from_slice(&moved[3 * n..][..3]);
        }
        verdict.said = format!(
            "stress around {:?}: {} blocks, {goes} goes, {:.0} ms, {:.0} of it getting ready and {:.0} after, worst {worst:.2}, {} breaking, {} floating, {} shattering",
            job.middle,
            cubes.len(),
            started.elapsed().as_secs_f32() * 1e3,
            prepared.as_secs_f32() * 1e3,
            (started.elapsed() - solved).as_secs_f32() * 1e3,
            verdict.breaking.len(),
            verdict.floating.len(),
            verdict.shattering.len()
        );
        if std::env::var("STRESS_LOG").is_ok() {
            eprintln!("{}", verdict.said);
        }
        verdict
    }
}
