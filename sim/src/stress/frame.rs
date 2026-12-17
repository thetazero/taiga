//! How what blocks weigh and carry passes to what holds them, and what that puts too much on.

use super::LAYER;
use crate::FLAT_SIDES;
use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::hash::HashSet;
use crate::places::{Places, same};
use crate::slides::STICKS;
use crate::torus::wrap;
use crate::{Block, World};
use glam::IVec3;
use std::borrow::Cow;
use std::ops::{Range, RangeInclusive};
/// How many layers on something weigh on it, at most.
const MOST_LAYERS: i32 = 8;
/// How much more a block carries on top of it than sideways.
const UPRIGHT: f32 = 60.0;
/// How much stress makes no difference to ground.
const EASY: f32 = 0.05;
/// How far a change makes a difference, in blocks. Nothing that reaches farther than this holds.
pub const REACH: i32 = 11;
/// How often to have loads settle, at most. Only what's about to fall anyway takes that long.
const SWEEPS: u32 = 300;
/// How much farther than needed to go each time, to get there sooner.
const HURRY: f32 = 1.6;
/// They've settled when stresses change by less than this.
const SETTLED: f32 = 3e-5;

struct Link {
    to: usize,
    /// How far sideways it reaches, like a lever, in blocks.
    lever: f32,
    strength: f32,
}

/// Blocks on top of each other.
struct Run {
    x: i32,
    z: i32,
    /// Which column of the frame that is.
    column: usize,
    /// The lowest and highest y.
    bottom: i32,
    top: i32,
    grounded: bool,
    /// What may hold it.
    links: Vec<Link>,
    /// How far it is to the ground, sideways.
    reach: f32,
    stress: f32,
    /// The block that gives way if it's grounded and too much is on it.
    crushed: Option<i32>,
}

impl Run {
    fn cell(&self, y: i32) -> IVec3 {
        IVec3::new(self.x, y, self.z)
    }
}

/// The stress of a block that goes down to the ground, by what's on it.
fn upright(load: f32, strength: f32) -> f32 {
    load / (strength * UPRIGHT)
}

/// How much harder it is to hold a run at its side than straight from there, by the top of what holds it, and whether it's
/// between that and something on its other side.
fn lever(run: RangeInclusive<i32>, top: i32, is_between: bool) -> f32 {
    // Arches and steep roofs lean on what's lower.
    let lower = (run.start() - top).max(0);
    // What's held by its foot tips over, the more the higher it goes past what holds it.
    let higher = if is_between { 0 } else { (run.end() - top - 1).max(0) };
    (1 + higher) as f32 / (1 + lower) as f32
}

/// How many blocks of a column there are from the bottom up that are stone, about.
fn stone(column: &[Block]) -> usize {
    // In big steps, as most of it is.
    let is_stone = |part: &&[Block]| part.iter().fold(true, |stone, &b| stone & (b == Block::Stone));
    column.chunks_exact(16).take_while(is_stone).count() * 16
}

/// How many blocks of a column there are from the bottom up until a run ends.
fn deep(column: &[Block]) -> i32 {
    let stone = stone(column);
    (stone + column[stone..].iter().take_while(|b| b.goes_on()).count()) as i32
}

/// What's beside each run. They're all in one list, as it's much faster than one for each.
struct Beside {
    all: Vec<(usize, f32, f32)>,
    starts: Vec<usize>,
    ends: Vec<usize>,
}

impl Beside {
    fn of(&self, run: usize) -> &[(usize, f32, f32)] {
        &self.all[self.starts[run]..self.ends[run]]
    }

    fn add(&mut self, run: usize, (other, held, holds): (usize, f32, f32)) {
        let end = self.ends[run];
        match self.all[self.starts[run]..end].iter_mut().find(|b| b.0 == other) {
            Some(b) => (b.1, b.2) = (b.1 + held, b.2 + holds),
            None => {
                self.all[end] = (other, held, holds);
                self.ends[run] += 1;
            }
        }
    }
}

/// The runs in a chunk and around it.
struct Frame<'a> {
    world: &'a World,
    /// Blocks that it's as if they were there.
    added: &'a [(IVec3, Block)],
    pos: ChunkPos,
    /// The blocks of each column, up to the sky. Where it isn't loaded, whatever is there holds.
    blocks: Vec<Option<Cow<'a, [Block]>>>,
    runs: Vec<Run>,
    /// The runs in each column.
    columns: Vec<Range<usize>>,
    /// The runs that each run holds up.
    holds: Vec<Vec<usize>>,
    /// The stress in grounded runs, from where they carry others down.
    upright: Vec<(IVec3, f32)>,
}

/// What's about to come down.
#[derive(Default, Debug)]
pub struct Failing {
    /// Nothing holds these up. The lowest of each column are first.
    pub floating: Vec<IVec3>,
    /// What breaks off next, because something is overloaded.
    pub next: Option<IVec3>,
    /// How much of what it could carry that does. From 1 on, it's overloaded.
    pub stress: f32,
}

impl<'a> Frame<'a> {
    const MARGIN: i32 = 2 * REACH;
    const WIDTH: i32 = SIZE + 2 * Self::MARGIN;

    fn new(world: &'a World, pos: ChunkPos) -> Self {
        Self::with(world, pos, &[])
    }

    fn with(world: &'a World, pos: ChunkPos, added: &'a [(IVec3, Block)]) -> Self {
        let (blocks, runs, columns, holds, upright) = Default::default();
        let mut frame = Self { world, added, pos, blocks, runs, columns, holds, upright };
        let corner = frame.corner();
        for (x, z) in (0..Self::WIDTH).flat_map(|x| (0..Self::WIDTH).map(move |z| (x, z))) {
            let first = frame.runs.len();
            frame.add_column(corner.x + x, corner.z + z);
            frame.columns.push(first..frame.runs.len());
        }
        frame.link();
        frame.find_ground();
        frame.settle();
        frame.pass_loads();
        frame
    }

    fn corner(&self) -> IVec3 {
        IVec3::new(self.pos.x * SIZE - Self::MARGIN, 0, self.pos.z * SIZE - Self::MARGIN)
    }

    fn add_column(&mut self, x: i32, z: i32) {
        let runs = &mut self.runs;
        let index = self.blocks.len();
        let mut add = |bottom: i32, top: i32, grounded: bool| {
            let reach = if grounded { 0.0 } else { f32::INFINITY };
            let links = Vec::new();
            runs.push(Run { x, z, column: index, bottom, top, grounded, links, reach, stress: 0.0, crushed: None });
        };
        let Some(chunk) = self.world.chunk(ChunkPos::of_block(x, z)) else {
            self.blocks.push(None);
            return add(0, HEIGHT - 1, true);
        };
        let mut column = Cow::Borrowed(chunk.under_sky(x, z));
        for (p, block) in self.added.iter().filter(|(p, _)| same((p.x, p.z), (x, z))) {
            let column = column.to_mut();
            column.resize(column.len().max(p.y as usize + 1), Block::Air);
            column[p.y as usize] = *block;
        }
        self.world.each_run(&column, x, z, add);
        self.blocks.push(Some(column));
    }

    fn column(&self, x: i32, z: i32) -> Range<usize> {
        let corner = self.corner();
        let (x, z) = (wrap(x - corner.x), wrap(z - corner.z));
        let inside = (0..Self::WIDTH).contains(&x) && (0..Self::WIDTH).contains(&z);
        if inside { self.columns[(x * Self::WIDTH + z) as usize].clone() } else { 0..0 }
    }

    /// What's in a run's column.
    fn block(&self, run: &Run, y: i32) -> Block {
        match &self.blocks[run.column] {
            Some(column) => column.get(y as usize).copied().unwrap_or(Block::Air),
            None => Block::Stone,
        }
    }

    fn cells(&self, run: &Run) -> impl DoubleEndedIterator<Item = (IVec3, Block)> {
        (run.bottom..=run.top).map(|y| (run.cell(y), self.block(run, y)))
    }

    /// How well a run holds on to another beside it, from some y up.
    fn grip(&self, run: &Run, other: &Run, from: i32) -> f32 {
        // A tree doesn't hang on by its leaves.
        let by_leaves = !self.cells(run).any(|(_, b)| b.is_log());
        // And only snow hangs on by snow.
        let by_snow = self.cells(run).all(|(_, b)| b == Block::Snow);
        let pair = |y: i32, other_y: i32| {
            let block = self.block(run, y);
            let slips = (block.is_leaves() && !by_leaves) || (block == Block::Snow && !by_snow);
            if slips { 0.0 } else { block.grip(self.block(other, other_y)) }
        };
        // By its sides, and by an edge if it's a bit higher or lower.
        let mut holds = [0.0f32; 3];
        for (held, up) in holds.iter_mut().zip([0, -1, 1]) {
            let ys = run.bottom.max(other.bottom - up).max(from)..=run.top.min(other.top - up);
            let mut grips = ys.map(|y| pair(y, y + up));
            *held = if up == 0 { grips.sum() } else { grips.find(|&grip| grip > 0.0).unwrap_or(0.0) };
        }
        holds.into_iter().fold(0.0, f32::max)
    }

    fn link(&mut self) {
        for i in 0..self.runs.len() {
            let run = &self.runs[i];
            if run.grounded {
                continue;
            }
            // With the side that each is on.
            let mut links: Vec<(IVec3, Link)> = Vec::new();
            for side in FLAT_SIDES {
                for to in self.column(run.x + side.x, run.z + side.z) {
                    let other = &self.runs[to];
                    if other.top + 1 < run.bottom || other.bottom > run.top + 1 {
                        continue;
                    }
                    let strength = self.grip(run, other, 0);
                    if strength > 0.0 {
                        links.push((side, Link { to, lever: 1.0, strength }));
                    }
                }
            }
            // Leaves are too limp for it to matter. Otherwise, those of a felled tree would stay up between others.
            let is_limp = self.cells(run).all(|(_, b)| b.is_leaves());
            let sides: Vec<IVec3> = links.iter().map(|link| link.0).collect();
            for (side, link) in &mut links {
                let is_between = !is_limp && sides.contains(&-*side);
                link.lever = lever(run.bottom..=run.top, self.runs[link.to].top, is_between);
            }
            let links = links.into_iter().map(|link| link.1).collect();
            self.runs[i].links = links;
        }
    }

    /// Find how far each run is from the ground.
    fn find_ground(&mut self) {
        // What each could hold up.
        let mut above: Vec<Vec<(usize, f32)>> = vec![Vec::new(); self.runs.len()];
        for (i, run) in self.runs.iter().enumerate() {
            for link in &run.links {
                above[link.to].push((i, link.lever));
            }
        }
        let mut queue: std::collections::VecDeque<usize> =
            (0..self.runs.len()).filter(|&i| self.runs[i].grounded && !above[i].is_empty()).collect();
        while let Some(i) = queue.pop_front() {
            for &(next, lever) in &above[i] {
                let reach = self.runs[i].reach + lever;
                if reach < self.runs[next].reach - 0.001 {
                    self.runs[next].reach = reach;
                    queue.push_back(next);
                }
            }
        }
    }

    /// For each run, those beside it, with how stiffly they hold it and it holds them.
    fn beside(&self, hanging: &[usize]) -> Beside {
        let held = |i: usize| self.runs[i].links.iter().filter(|l| self.runs[l.to].reach.is_finite());
        // First find how many there may be.
        let mut starts = vec![0; self.runs.len() + 1];
        for &i in hanging {
            for link in held(i) {
                starts[i + 1] += 1;
                starts[link.to + 1] += 1;
            }
        }
        (1..starts.len()).for_each(|i| starts[i] += starts[i - 1]);
        let mut beside = Beside { all: vec![(0, 0.0, 0.0); starts[self.runs.len()]], ends: starts.clone(), starts };
        for &i in hanging {
            for link in held(i) {
                let stiffness = link.strength / link.lever;
                // The ground stays where it is.
                let back = if self.runs[link.to].grounded { stiffness } else { 0.0 };
                beside.add(i, (link.to, stiffness, back));
                beside.add(link.to, (i, 0.0, stiffness));
            }
        }
        beside
    }

    /// Find how far each run sags, with what it carries passed on to those beside it that sag less. Past a link, that's
    /// by the load times the lever, for its strength.
    fn settle(&mut self) {
        let hangs = |run: &Run| !run.grounded && run.reach.is_finite();
        let mut order: Vec<usize> = (0..self.runs.len()).filter(|&i| hangs(&self.runs[i])).collect();
        order.sort_by(|&a, &b| self.runs[a].reach.total_cmp(&self.runs[b].reach));
        let beside = self.beside(&order);
        let weights: Vec<f32> = order.iter().map(|&i| self.weight(&self.runs[i])).collect();
        // Each starts out with something lower to rest on.
        let mut sag: Vec<f32> = self.runs.iter().map(|r| if hangs(r) { r.reach * 0.01 } else { 0.0 }).collect();
        let mut unsettled = vec![true; self.runs.len()];
        // Others might go back and forth if hurried.
        let even: Vec<bool> = (0..self.runs.len()).map(|i| beside.of(i).iter().all(|b| b.1 == b.2)).collect();
        for _ in 0..SWEEPS {
            let mut done = true;
            for (&i, &weight) in order.iter().zip(&weights) {
                if !std::mem::take(&mut unsettled[i]) {
                    continue;
                }
                let mut next = sag[i];
                for _ in 0..4 {
                    let (mut pull, mut stiffness) = (weight, 0.0);
                    for &(other, held, holds) in beside.of(i) {
                        let k = if sag[other] < next { held } else { holds };
                        pull += k * sag[other];
                        stiffness += k;
                    }
                    let before = next;
                    next = if stiffness > 0.0 {
                        pull / stiffness
                    } else {
                        // All that could hold it sags more.
                        let held = beside.of(i).iter().filter(|b| b.1 > 0.0).map(|b| sag[b.0] + weight / b.1);
                        held.fold(f32::INFINITY, f32::min)
                    };
                    // What holds it may be what it held.
                    if even[i] || (next - before).abs() < SETTLED {
                        break;
                    }
                }
                if even[i] {
                    next = (sag[i] + HURRY * (next - sag[i])).max(0.0);
                }
                if (next - sag[i]).abs() > SETTLED * (1.0 + next) {
                    done = false;
                    unsettled[i] = even[i];
                    beside.of(i).iter().for_each(|b| unsettled[b.0] = true);
                }
                sag[i] = next;
            }
            if done {
                break;
            }
        }
        for i in order {
            self.runs[i].stress = sag[i];
        }
    }

    /// Pass what hangs on to what holds it, down to the ground.
    fn pass_loads(&mut self) {
        self.holds = vec![Vec::new(); self.runs.len()];
        // What grounded runs carry, and how high up.
        let mut carried: Vec<(usize, i32, f32)> = Vec::new();
        for (i, run) in self.runs.iter().enumerate().filter(|(_, r)| !r.grounded && r.reach.is_finite()) {
            for link in run.links.iter().filter(|l| self.runs[l.to].reach.is_finite()) {
                let other = &self.runs[link.to];
                if other.grounded {
                    carried.push((link.to, run.bottom, run.stress * link.strength / link.lever));
                }
                if other.grounded || other.stress < run.stress {
                    self.holds[link.to].push(i);
                }
            }
        }
        carried.sort_unstable_by_key(|c| (c.0, -c.1));
        let mut carried = carried.into_iter().peekable();
        for i in 0..self.runs.len() {
            let run = &self.runs[i];
            let Some(column) = self.blocks[run.column].as_ref().filter(|_| run.grounded) else {
                while carried.next_if(|part| part.0 == i).is_some() {}
                continue;
            };
            let holds_any = carried.peek().is_some_and(|part| part.0 == i);
            let bottom = if holds_any {
                run.bottom
            } else {
                let from = (run.bottom as usize).max(stone(column));
                let crushable = column.iter().take(run.top as usize + 1).skip(from).position(|b| b.is_crushable());
                let Some(up) = crushable else { continue };
                (from + up) as i32
            };
            let (mut load, mut stress, mut hangs) = (0.0, 0.0f32, false);
            let mut crushed = None;
            for y in (bottom..=run.top).rev() {
                while let Some(part) = carried.next_if(|part| part.0 == i && part.1 >= y) {
                    load += part.2;
                    hangs = true;
                }
                let block = self.block(run, y);
                let Some((weight, strength)) = block.bearing() else { continue };
                load += weight + self.put_on(run.cell(y));
                let here = upright(load, strength);
                let is_crushed = block.is_crushable() && here > EASY;
                if hangs || is_crushed {
                    self.upright.push((run.cell(y), here));
                }
                if (hangs || is_crushed) && here > stress {
                    stress = here;
                    crushed = is_crushed.then_some(y);
                }
            }
            (self.runs[i].stress, self.runs[i].crushed) = (stress, crushed);
        }
    }

    fn weight(&self, run: &Run) -> f32 {
        let snow = self.world.snow_on(run.cell(run.top)).min(MOST_LAYERS) as f32 * LAYER;
        // Of what's yet to slide, only as much counts as stays anywhere.
        let has_slid = self.world.has_slid(ChunkPos::of_block(run.x, run.z));
        let snow = if has_slid { snow } else { snow.min(STICKS as f32 * LAYER) };
        let weight = |b: Block| if b == Block::Snow && !has_slid { 0.0 } else { b.weight() };
        self.cells(run).map(|(p, b)| weight(b) + self.put_on(p)).sum::<f32>() + snow
    }

    /// The weight of what's in or on a block.
    fn put_on(&self, p: IVec3) -> f32 {
        self.world.loads.get(&p).copied().unwrap_or(0.0)
    }

    /// Of a run, the block that doesn't hold up any others: of a thick ceiling, that's the lowest.
    fn loosest(&self, run: &Run) -> IVec3 {
        // Neither loose snow nor plants in it come down by themselves.
        let falls = |b: Block| b != Block::Snow && b.bearing().is_some();
        let cells: Vec<_> = self.cells(run).filter(|(_, b)| falls(*b)).map(|(p, _)| p).collect();
        let (Some(&low), Some(&high)) = (cells.first(), cells.last()) else { return run.cell(run.bottom) };
        let rest = Run { bottom: low.y + 1, top: high.y, links: Vec::new(), ..*run };
        let held = run.links.iter().any(|l| self.grip(&rest, &self.runs[l.to], low.y + 1) > 0.0);
        // On top of others, rubble would just land where it was.
        let stays = self.block(run, high.y).rubble().is_some();
        if held || stays { low } else { high }
    }

    /// For each run, the most stress there is in it and in what it rests on.
    fn rests_on(&self) -> Vec<f32> {
        let mut most: Vec<f32> =
            self.runs.iter().map(|run| if run.reach.is_finite() { run.stress } else { f32::INFINITY }).collect();
        let mut order: Vec<usize> = (0..self.runs.len()).filter(|&i| !self.holds[i].is_empty()).collect();
        // From the ground up.
        order.sort_by(|&a, &b| {
            let [a, b] = [a, b].map(|i| &self.runs[i]);
            b.grounded.cmp(&a.grounded).then(a.stress.total_cmp(&b.stress))
        });
        for i in order {
            for &held in &self.holds[i] {
                most[held] = most[held].max(most[i]);
            }
        }
        most
    }

    /// The stress of each block in the chunk that's under any. What hangs is at least as bad off as what it rests on,
    /// because it's what falls if that gives way.
    fn stresses(&self) -> Places<IVec3, f32> {
        let here = |p: IVec3| ChunkPos::of_block(p.x, p.z) == self.pos;
        let mut out: Places<IVec3, f32> = self.upright.iter().copied().filter(|(p, _)| here(*p)).collect();
        let rests_on = self.rests_on();
        for (run, &most) in self.runs.iter().zip(&rests_on).filter(|(run, _)| !run.grounded && here(run.cell(0))) {
            // With the snow on it.
            let snow = run.cell(run.top + 1);
            let snow = self.world.snow_at(snow).map(|_| snow);
            out.extend(self.cells(run).map(|(p, _)| p).chain(snow).map(|p| (p, most)));
        }
        out
    }

    /// A run, and everything that rests on it.
    fn resting_on(&self, run: usize) -> Vec<usize> {
        let mut resting = vec![run];
        let mut seen = HashSet::from_iter([run]);
        let mut next = 0;
        while next < resting.len() {
            resting.extend(self.holds[resting[next]].iter().filter(|&&i| seen.insert(i)));
            next += 1;
        }
        resting
    }

    fn failing(&self) -> Failing {
        let corner = self.corner() + IVec3::splat(REACH);
        let near = |r: &Run| {
            let width = 0..Self::WIDTH - 2 * REACH;
            width.contains(&(r.x - corner.x)) && width.contains(&(r.z - corner.z))
        };
        let mut failing = Failing::default();
        let mut worst = None;
        for (i, run) in self.runs.iter().enumerate().filter(|(_, r)| near(r)) {
            if run.reach.is_infinite() {
                failing.floating.extend(self.cells(run).map(|(p, _)| p));
            } else if run.stress > failing.stress {
                failing.stress = run.stress;
                worst = Some(i);
            }
        }
        if failing.stress > 1.0
            && let Some(worst) = worst
        {
            let farthest = self.resting_on(worst).into_iter().max_by(|&a, &b| {
                let [a_run, b_run] = [a, b].map(|i| &self.runs[i]);
                // What sags the most is the farthest from support. Of those as far, the lowest.
                let hangs = b_run.grounded.cmp(&a_run.grounded);
                hangs.then(a_run.stress.total_cmp(&b_run.stress)).then(b_run.bottom.cmp(&a_run.bottom)).then(a.cmp(&b))
            });
            failing.next = farthest.map(|i| {
                let run = &self.runs[i];
                run.crushed.filter(|_| run.grounded).map_or_else(|| self.loosest(run), |y| run.cell(y))
            });
        }
        failing
    }
}

impl World {
    /// The lowest and highest y of each run in a column, and whether the ground bears it.
    fn each_run(&self, column: &[Block], x: i32, z: i32, mut add: impl FnMut(i32, i32, bool)) {
        // Most of what's above is air.
        let top = column.iter().rposition(|&b| b != Block::Air).map_or(0, |y| y as i32 + 1);
        // And most of what's below is one run of ground.
        let deep = deep(&column[..top as usize]);
        let mut start = (deep > 0).then_some(0);
        for y in deep..=top {
            let block = column.get(y as usize).copied().unwrap_or(Block::Air);
            // Plants deep in snow have more of it on top.
            let buried = || block.is_plant() && self.snow_at(IVec3::new(x, y, z)).is_some_and(|s| s.0 == 8);
            match (start, block.bearing()) {
                (None, Some(_)) => start = Some(y),
                // It's gnawed to a point, so nothing rests on it.
                (Some(bottom), bears) if column[y as usize - 1] == Block::Stump => {
                    add(bottom, y - 1, bottom == 0);
                    start = bears.map(|_| y);
                }
                (Some(bottom), None) if !buried() => {
                    // Ice floats.
                    let floats = bottom > 0 && column[bottom as usize].is_any_ice() && {
                        let below = column[bottom as usize - 1];
                        below.is_wet()
                    };
                    add(bottom, y - 1, bottom == 0 || floats);
                    start = None;
                }
                _ => {}
            }
        }
    }

    /// Whether this much on a block could make anything fall. Ground that goes all the way down doesn't feel what's light.
    pub(super) fn is_strained_by(&self, p: IVec3, weight: f32) -> bool {
        let Some(chunk) = self.chunk(ChunkPos::of_block(p.x, p.z)) else { return false };
        let column = chunk.under_sky(p.x, p.z);
        let mut on = None;
        self.each_run(column, p.x, p.z, |bottom, top, grounded| {
            if grounded && (bottom..=top).contains(&p.y) {
                on = Some(bottom);
            }
        });
        let Some(bottom) = on else { return true };
        let strengths = column[bottom as usize..=p.y as usize].iter().filter_map(|b| b.bearing()).map(|b| b.1);
        upright(weight, strengths.fold(f32::INFINITY, f32::min)) > EASY
    }

    /// What's about to come down in and around a chunk.
    pub fn failing(&self, pos: ChunkPos) -> Failing {
        Frame::new(self, pos).failing()
    }

    /// How close blocks in a chunk are to falling: how much of what they, or those they rest on, could carry they do.
    /// From 1 on, they're about to.
    pub fn stresses(&self, pos: ChunkPos) -> Places<IVec3, f32> {
        Frame::new(self, pos).stresses()
    }

    /// The most stress there would be in these blocks, if they were there, and in what hangs on to them. From 1 on,
    /// something would fall.
    pub fn stress_with(&self, added: &[(IVec3, Block)]) -> f32 {
        let Some((first, _)) = added.first() else { return 0.0 };
        let frame = Frame::with(self, ChunkPos::of_block(first.x, first.z), added);
        let rests_on = frame.rests_on();
        let of = |p: IVec3| {
            let mut column = frame.column(p.x, p.z);
            let run = column.find(|&i| (frame.runs[i].bottom..=frame.runs[i].top).contains(&p.y));
            let with =
                run.map_or_else(Vec::new, |i| if frame.runs[i].grounded { vec![i] } else { frame.resting_on(i) });
            with.into_iter().map(|i| rests_on[i]).fold(0.0, f32::max)
        };
        added.iter().map(|(p, _)| of(*p)).fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn ground_is_one_run_up_to_what_holds_nothing() {
        let column = |stone, dirt| [vec![Block::Stone; stone], vec![Block::Dirt; dirt], vec![Block::Air; 40]].concat();
        for (stone, dirt) in [(0, 0), (5, 0), (16, 0), (37, 3), (64, 20)] {
            assert_eq!(deep(&column(stone, dirt)), (stone + dirt) as i32);
        }
        let mut cave = column(64, 3);
        cave[20] = Block::Air;
        assert_eq!(deep(&cave), 20);
        assert_eq!(deep(&[]), 0);
    }

    /// Whether anything is about to come down over a room this wide and long, 3 high, under 6 blocks of ground. With props,
    /// there's one every 3 blocks.
    fn caves_in(ground: Block, wide: i32, long: i32, props: bool) -> bool {
        // As far as whatever could matter.
        let mut world = made::world(1, 3);
        let middle = world.prepare(8, 8).floor().as_ivec3();
        for (x, z) in (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
            for y in -12..30 {
                let in_room = (0..wide).contains(&(x + wide / 2)) && (0..long).contains(&(z + long / 2));
                let is_prop = props && x.rem_euclid(3) == 0 && z.rem_euclid(3) == 0;
                let block = match y {
                    0.. => Block::Air,
                    -9..-6 if in_room => {
                        if is_prop {
                            Block::SpruceLog
                        } else {
                            Block::Air
                        }
                    }
                    _ => ground,
                };
                world.put(middle + IVec3::new(x, y, z), block);
            }
        }
        let around = ChunkPos::of_block(middle.x, middle.z).within(1);
        around.into_iter().any(|pos| world.failing(pos).next.is_some())
    }

    #[test]
    fn wide_mines_need_props() {
        for ground in [Block::Dirt, Block::Stone] {
            assert!(!caves_in(ground, 3, 20, false), "narrow tunnels are safe");
        }
        assert!(caves_in(Block::Dirt, 9, 9, false));
        assert!(!caves_in(Block::Dirt, 9, 9, true));
        assert!(!caves_in(Block::Stone, 9, 9, false));
        assert!(caves_in(Block::Stone, 23, 23, false));
    }

    #[test]
    fn only_what_is_held_from_one_side_tips_over() {
        assert_eq!(lever(5..=5, 5, false), 1.0);
        assert_eq!(lever(5..=8, 5, true), 1.0);
        assert_eq!(lever(5..=8, 5, false), 3.0);
        assert_eq!(lever(6..=6, 5, false), 0.5, "it leans on it");
    }

    /// The worst stress around a floor of planks, 7 from wall to wall, with these on it, from its middle.
    fn floor_with(on: &[([i32; 3], Block)]) -> f32 {
        let mut world = made::world(1, 3);
        let middle = world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 3;
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            for y in if x == -4 || x == 4 { -6..1 } else { 0..1 } {
                world.set(middle + IVec3::new(x, y, z), if x.abs() == 4 { Block::Stone } else { Block::Planks });
            }
        }
        on.iter().for_each(|&(p, block)| world.set(middle + IVec3::from(p), block));
        world.failing(ChunkPos::of_block(middle.x, middle.z)).stress
    }

    #[test]
    fn floors_bear_a_stack_about_as_well_as_the_same_spread_out() {
        let stack = floor_with(&[1, 2, 3].map(|y| ([0, y, 0], Block::StoneBricks)));
        let spread = floor_with(&[-1, 0, 1].map(|z| ([0, 1, z], Block::StoneBricks)));
        assert!(spread < stack && stack < 1.5 * spread, "{spread} {stack}");
    }

    #[test]
    fn too_much_on_a_pillar_crushes_its_weakest_block() {
        let mut world = made::world(1, 2);
        let foot = world.prepare(8, 8).floor().as_ivec3();
        let pos = ChunkPos::of_block(foot.x, foot.z);
        (1..=20).for_each(|y| world.set(foot + IVec3::Y * y, Block::Stone));
        for (block, gives_way) in [(Block::Planks, false), (Block::SpruceLeaves, true), (Block::Dirt, false)] {
            world.set(foot, block);
            world.loads = Places::from_iter([(foot + IVec3::Y * 20, 150.0)]);
            assert_eq!(world.failing(pos).next, gives_way.then_some(foot), "{block:?}");
        }
    }

    #[test]
    fn ground_bears_what_is_light_easily() {
        let mut world = made::world(1, 2);
        let ground = world.prepare(8, 8).floor().as_ivec3() - IVec3::Y;
        world.set(ground, Block::Dirt);
        assert!(!world.is_strained_by(ground, 10.0) && world.is_strained_by(ground, 100.0));
        let bridge = ground + IVec3::Y * 4;
        world.set(bridge, Block::Planks);
        assert!(world.is_strained_by(bridge, 1.0));
        world.set(ground, Block::Water);
        world.set(ground + IVec3::Y, Block::ThickIce);
        assert!(!world.is_strained_by(ground + IVec3::Y, 10.0), "it floats");
    }

    #[test]
    fn snow_weighs_the_same_on_a_slab() {
        let mut world = made::world(1, 2);
        let p = world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 20;
        for layers in [0, 1, 3, 8] {
            for block in [Block::Planks, Block::Slab] {
                (0..3).for_each(|y| world.set(p + IVec3::Y * y, Block::Air));
                world.set(p, block);
                world.pile(p, layers);
                assert_eq!(world.snow_on(p).min(MOST_LAYERS), layers, "{block:?}");
            }
        }
    }
}
