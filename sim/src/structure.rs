//! What holds blocks up. Each has a weight, which passes to what holds it, down to the ground, and a strength. Reaching
//! sideways multiplies the load, like a lever. It's the same for what was built, dug and generated.
//!
//! Blocks on top of each other are a run, which holds together. One that goes all the way down is grounded, and
//! others hang on to the runs beside them. They share what they carry between all of those, like a net that sags: the
//! stress is how far it does, so it's the most in the middle of a roof and at the tip of a beam.

use crate::FLAT_SIDES;
use crate::animals::Animal;
use crate::block::Table;
use crate::body::Body;
use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::food::Batch;
use crate::hash::HashSet;
use crate::item::Item;
use crate::places::{Places, same};
use crate::player::{self, GRAVITY};
use crate::players::{PlayerId, chunks_from};
use crate::slides::STICKS;
use crate::snow::STEEPEST;
use crate::standing::add_up;
use crate::torus::{off, wrap};
use crate::vitals::CRUSHED;
use crate::{Block, Point, Sim, Sound, TICK, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::LazyLock;

/// The weight of a layer of snow. That of planks is 1.
pub(crate) const LAYER: f32 = 0.1;
/// How many layers on something weigh on it, at most.
const MOST_LAYERS: i32 = 8;
/// How much more a block carries on top of it than sideways.
const UPRIGHT: f32 = 60.0;
/// How much of what something carries makes no difference to it.
const EASY: f32 = 0.05;
/// How far a change makes a difference, in blocks. Nothing that reaches farther than this holds.
pub const REACH: i32 = 11;
/// How often to have loads settle, at most. Only what's about to fall anyway takes that long.
const SWEEPS: u32 = 300;
/// How much farther than needed to go each time, to get there sooner.
const HURRY: f32 = 1.6;
/// They've settled when stresses change by less than this.
const SETTLED: f32 = 3e-5;
/// Ticks between looking at places where something changed.
const CHECK_TICKS: u32 = 6;
/// And between weighing who and what moves around. Each time, it takes a look at where they are, so it's less often.
const WEIGH_TICKS: u32 = 5 * CHECK_TICKS;
/// Seconds that something creaks before it falls: the first block, and those after it.
const WARNING: f32 = 3.0;
const NEXT: f32 = 1.0;
/// Seconds between creaks.
const CREAK: f32 = 0.6;
/// Those this close together are about the same thing, in blocks.
const TOGETHER: f32 = 20.0;
/// How much what falls hurts, for each of its weight and block per second.
const HURTS: f32 = 1.0;
/// Slow enough to fall less than a block each tick.
const MAX_SPEED: f32 = 40.0;

impl Block {
    /// Its weight and strength, if it holds and has to be held.
    #[inline]
    pub(crate) fn bearing(self) -> Option<(f32, f32)> {
        // It's asked all the time.
        static BEARINGS: LazyLock<Table<Option<(f32, f32)>>> = LazyLock::new(|| Block::table(Block::find_bearing));
        BEARINGS[self as usize]
    }

    /// Whether a run of blocks goes on past it.
    fn goes_on(self) -> bool {
        // It's asked all the time.
        static GOES: LazyLock<Table<bool>> =
            LazyLock::new(|| Block::table(|b| b.bearing().is_some() && b != Block::Stump));
        GOES[self as usize]
    }

    fn find_bearing(self) -> Option<(f32, f32)> {
        self.stands().then(|| {
            let Some(strength) = self.made_strength() else { return self.own_bearing() };
            // Each half of those.
            let blocks = if self.is_door() || self.bed().is_some() { 2.0 } else { 1.0 };
            (Item::Block(self).weight() / blocks, strength)
        })
    }

    fn stands(self) -> bool {
        (self.is_solid() && self != Block::Mound) || self.is_opened() || self.in_fence()
    }

    /// The strength of what's made of other things, and weighs what those do.
    fn made_strength(self) -> Option<f32> {
        use Block::*;
        Some(match self.in_spruce() {
            // As the whole block.
            _ if self.is_stairs() => self.whole().own_bearing().1,
            Slab | TopSlab | ShingleSlab | ShingleTopSlab => 15.0,
            StoneSlab | StoneTopSlab => 68.0,
            ClaySlab | ClayTopSlab => 27.0,
            StoneWall => 45.0,
            ClayWall => 18.0,
            PackedSnow => 8.0,
            Cast | Pot | Mill => 15.0,
            _ if self.turner().is_some() || self.engine().is_some() => 40.0,
            Window | Crate | Chest | Bellows | Rack | OpenGate => 10.0,
            _ if self.is_chair() || self.has_slots() => 10.0,
            _ if self.is_fence() || self.is_door() || self.trapdoor().is_some() => 10.0,
            _ if self.bed().is_some() || self.is_beehive() => 10.0,
            _ => return None,
        })
    }

    /// The weight and strength of anything else.
    fn own_bearing(self) -> (f32, f32) {
        use Block::*;
        match self {
            Stone | SmallSpring | Spring | LargeSpring | HotSpring => (2.6, 100.0),
            _ if self.is_ore() => (2.6, 100.0),
            StoneBricks => (2.6, 100.0),
            ClayBricks => (1.8, 40.0),
            RockSalt => (2.2, 60.0),
            CoalSeam => (1.3, 60.0),
            Gravel => (1.8, 5.0),
            Sand | SandyLichen => (1.6, 5.0),
            Mud | Clay => (1.6, 15.0),
            _ if self.is_planks() || self.is_shingles() => (1.0, 22.0),
            Snow => (8.0 * LAYER, 3.0),
            _ if self.is_any_ice() => (0.9 * f32::from(self.ice_layers().unwrap_or(8)) / 8.0, 8.0),
            Lodge | Branches => (0.6, 22.0),
            Stump => (0.4, 15.0),
            // As much as the planks that they're cut up into.
            _ if self.is_thin_log() => (2.0, 75.0),
            _ if self.is_log() => (4.0, 133.0),
            _ if self.is_leaves() => (0.05, 2.7),
            Glass => (0.5, 10.0),
            // All of what an engine weighs is in the block with its axle.
            EnginePart => (0.1, 40.0),
            // Dirt, and what grows on it.
            _ => (1.6, 7.0),
        }
    }

    /// The weight of a block that isn't made of other things. It's 0 for what doesn't have to be held.
    pub(crate) fn own_weight(self) -> f32 {
        if self.stands() { self.own_bearing().0 } else { 0.0 }
    }

    pub(crate) fn weight(self) -> f32 {
        self.bearing().map_or(0.0, |b| b.0)
    }

    /// How well it holds on to another that's beside it: as well as the weaker of them does. Nothing else holds on to
    /// leaves and loose snow.
    fn grip(self, other: Block) -> f32 {
        let slips = |is: fn(Block) -> bool| is(other) && !is(self);
        let strength = |b: Block| b.bearing().map_or(0.0, |b| b.1);
        if slips(Block::is_leaves) || slips(|b| b == Block::Snow) { 0.0 } else { strength(self).min(strength(other)) }
    }

    /// Whether it stops what falls. Only snow doesn't, unless it's been made into a block to build with.
    fn stops_falling(self) -> bool {
        self.is_solid() && self != Block::Snow
    }

    /// What it lies there as after it fell, if not as an item.
    fn rubble(self) -> Option<Self> {
        use Block::*;
        match self {
            _ if self.earth().is_some() => self.earth(),
            Stone | Gravel | Mud | Clay | Peat | BogMoss | RockSalt | CoalSeam => Some(self),
            _ if self.is_spring() || self.is_ore() => Some(self),
            _ => None,
        }
    }
}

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
    /// The lowest and highest y.
    bottom: i32,
    top: i32,
    grounded: bool,
    /// What may hold it.
    links: Vec<Link>,
    /// How far it is to the ground, sideways.
    reach: f32,
    stress: f32,
}

impl Run {
    fn cell(&self, y: i32) -> IVec3 {
        IVec3::new(self.x, y, self.z)
    }
}

/// How many blocks of a column there are from the bottom up until a run ends.
fn deep(column: &[Block]) -> i32 {
    // In big steps, as most of it is stone.
    let is_stone = |part: &&[Block]| part.iter().fold(true, |stone, &b| stone & (b == Block::Stone));
    let stone = column.chunks_exact(16).take_while(is_stone).count() * 16;
    (stone + column[stone..].iter().take_while(|b| b.goes_on()).count()) as i32
}

/// The runs in a chunk and around it.
struct Frame<'a> {
    world: &'a World,
    /// Blocks that it's as if they were there.
    added: &'a [(IVec3, Block)],
    pos: ChunkPos,
    runs: Vec<Run>,
    /// Those in each column.
    columns: Vec<std::ops::Range<usize>>,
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
        let (runs, columns, holds, upright) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut frame = Self { world, added, pos, runs, columns, holds, upright };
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
        let mut add = |bottom: i32, top: i32, grounded: bool| {
            let reach = if grounded { 0.0 } else { f32::INFINITY };
            let links = Vec::new();
            runs.push(Run { x, z, bottom, top, grounded, links, reach, stress: 0.0 });
        };
        let Some(chunk) = self.world.chunk(ChunkPos::of_block(x, z)) else {
            // Whatever is there, it holds.
            return add(0, HEIGHT - 1, true);
        };
        let mut column = Cow::Borrowed(chunk.under_sky(x.rem_euclid(SIZE), z.rem_euclid(SIZE)));
        for (p, block) in self.added.iter().filter(|(p, _)| same((p.x, p.z), (x, z))) {
            let column = column.to_mut();
            column.resize(column.len().max(p.y as usize + 1), Block::Air);
            column[p.y as usize] = *block;
        }
        // Most of what's above is air.
        let top = column.iter().rposition(|&b| b != Block::Air).map_or(0, |y| y as i32 + 1);
        // And most of what's below is one run of ground.
        let deep = deep(&column[..top as usize]);
        let mut start = (deep > 0).then_some(0);
        for y in deep..=top {
            let block = column.get(y as usize).copied().unwrap_or(Block::Air);
            // Plants deep in snow have more of it on top.
            let buried = || block.is_plant() && self.world.snow_at(IVec3::new(x, y, z)).is_some_and(|s| s.0 == 8);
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

    fn column(&self, x: i32, z: i32) -> std::ops::Range<usize> {
        let corner = self.corner();
        let (x, z) = (wrap(x - corner.x), wrap(z - corner.z));
        let inside = (0..Self::WIDTH).contains(&x) && (0..Self::WIDTH).contains(&z);
        if inside { self.columns[(x * Self::WIDTH + z) as usize].clone() } else { 0..0 }
    }

    fn at(&self, p: IVec3) -> Block {
        let added = self.added.iter().find(|a| same(a.0, p)).map(|a| a.1);
        added.or_else(|| self.world.at(p)).unwrap_or(Block::Stone)
    }

    fn cells(&self, run: &Run) -> impl Iterator<Item = (IVec3, Block)> {
        (run.bottom..=run.top).map(|y| IVec3::new(run.x, y, run.z)).map(|p| (p, self.at(p)))
    }

    /// How well a run holds on to another beside it, from some y up.
    fn grip(&self, run: &Run, other: &Run, from: i32) -> f32 {
        // A tree doesn't hang on by its leaves.
        let by_leaves = !self.cells(run).any(|(_, b)| b.is_log());
        // And only snow hangs on by snow.
        let by_snow = self.cells(run).all(|(_, b)| b == Block::Snow);
        let pair = |y: i32, other_y: i32| {
            let block = self.at(run.cell(y));
            let slips = (block.is_leaves() && !by_leaves) || (block == Block::Snow && !by_snow);
            if slips { 0.0 } else { block.grip(self.at(other.cell(other_y))) }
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
            let mut links = Vec::new();
            for side in FLAT_SIDES {
                for to in self.column(run.x + side.x, run.z + side.z) {
                    let other = &self.runs[to];
                    if other.top + 1 < run.bottom || other.bottom > run.top + 1 {
                        continue;
                    }
                    let strength = self.grip(run, other, 0);
                    // Arches and steep roofs lean on what's lower.
                    let lower = if other.grounded { run.bottom - other.top } else { run.bottom - other.bottom };
                    // What's held by its foot tips over, the more the higher it goes past what holds it.
                    let higher = run.top - other.top - 1;
                    let lever = (1 + higher.max(0)) as f32 / (1 + lower.max(0)) as f32;
                    if strength > 0.0 {
                        links.push(Link { to, lever, strength });
                    }
                }
            }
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

    /// Find how far each run sags, with what it carries passed on to those beside it that sag less. Past a link, that's
    /// by the load times the lever, for its strength.
    fn settle(&mut self) {
        let hangs = |run: &Run| !run.grounded && run.reach.is_finite();
        let mut order: Vec<usize> = (0..self.runs.len()).filter(|&i| hangs(&self.runs[i])).collect();
        order.sort_by(|&a, &b| self.runs[a].reach.total_cmp(&self.runs[b].reach));
        // For each run, those beside it, with how stiffly they hold it and it holds them.
        let mut beside: Vec<Vec<(usize, f32, f32)>> = vec![Vec::new(); self.runs.len()];
        for &i in &order {
            for link in self.runs[i].links.iter().filter(|l| self.runs[l.to].reach.is_finite()) {
                let stiffness = link.strength / link.lever;
                for (run, other, held, holds) in [(i, link.to, stiffness, 0.0), (link.to, i, 0.0, stiffness)] {
                    // The ground stays where it is.
                    let holds = if self.runs[other].grounded { held } else { holds };
                    match beside[run].iter_mut().find(|b| b.0 == other) {
                        Some(b) => (b.1, b.2) = (b.1 + held, b.2 + holds),
                        None => beside[run].push((other, held, holds)),
                    }
                }
            }
        }
        let weights: Vec<f32> = order.iter().map(|&i| self.weight(&self.runs[i])).collect();
        // Each starts out with something lower to rest on.
        let mut sag: Vec<f32> = self.runs.iter().map(|r| if hangs(r) { r.reach * 0.01 } else { 0.0 }).collect();
        let mut unsettled = vec![true; self.runs.len()];
        // Others might go back and forth if hurried.
        let even: Vec<bool> = beside.iter().map(|b| b.iter().all(|b| b.1 == b.2)).collect();
        for _ in 0..SWEEPS {
            let mut done = true;
            for (&i, &weight) in order.iter().zip(&weights) {
                if !std::mem::take(&mut unsettled[i]) {
                    continue;
                }
                let mut next = sag[i];
                for _ in 0..4 {
                    let (mut pull, mut stiffness) = (weight, 0.0);
                    for &(other, held, holds) in &beside[i] {
                        let k = if sag[other] < next { held } else { holds };
                        pull += k * sag[other];
                        stiffness += k;
                    }
                    let before = next;
                    next = if stiffness > 0.0 {
                        pull / stiffness
                    } else {
                        // All that could hold it sags more.
                        let held = beside[i].iter().filter(|b| b.1 > 0.0).map(|b| sag[b.0] + weight / b.1);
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
                    beside[i].iter().for_each(|b| unsettled[b.0] = true);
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
        for parts in carried.chunk_by(|a, b| a.0 == b.0) {
            let run = &self.runs[parts[0].0];
            let (mut load, mut stress, mut parts_left) = (0.0, 0.0f32, parts.iter().peekable());
            for y in (run.bottom..=run.top).rev() {
                while let Some(part) = parts_left.next_if(|part| part.1 >= y) {
                    load += part.2;
                }
                let Some((weight, strength)) = self.at(run.cell(y)).bearing() else { continue };
                load += weight + self.put_on(run.cell(y));
                if parts_left.len() < parts.len() {
                    let here = load / (strength * UPRIGHT);
                    self.upright.push((run.cell(y), here));
                    stress = stress.max(here);
                }
            }
            self.runs[parts[0].0].stress = stress;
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

    /// The weight of what's in a crate or a chest, or on a rack, and of who and what stands on a block.
    fn put_on(&self, p: IVec3) -> f32 {
        [&self.world.stored, &self.world.resting].into_iter().filter_map(|weights| weights.get(&p)).sum()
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
        let stays = self.at(high).rubble().is_some();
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
            failing.next = farthest.map(|i| self.loosest(&self.runs[i]));
        }
        failing
    }
}

impl World {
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

    /// Whether a weight on a block makes no difference, as it carries far more: upright if it's ground all the way down, or
    /// ice that floats, and otherwise even at the end of the longest lever.
    fn bears_easily(&self, p: IVec3, weight: f32) -> bool {
        let Some(chunk) = self.chunk(ChunkPos::of_block(p.x, p.z)) else { return true };
        let column = chunk.under_sky(p.x.rem_euclid(SIZE), p.z.rem_euclid(SIZE));
        let mut weakest = f32::INFINITY;
        let mut above = Block::Air;
        let mut carries = UPRIGHT;
        for &block in column.iter().take(p.y as usize + 1).rev() {
            if !block.goes_on() {
                if !(above.is_any_ice() && block.is_wet()) {
                    carries = 1.0 / REACH as f32;
                }
                break;
            }
            weakest = weakest.min(block.bearing().map_or(0.0, |b| b.1));
            above = block;
        }
        weakest.is_finite() && weight < weakest * carries * EASY
    }

    /// Something changed, so others may fall.
    pub(crate) fn disturb(&mut self, p: IVec3, before: Option<Block>, after: Block) {
        let is_stump = |b: Block| b == Block::Stump;
        if before.and_then(Block::bearing) != after.bearing() || before.is_some_and(is_stump) != is_stump(after) {
            self.disturbed.insert(ChunkPos::of_block(p.x, p.z));
        }
    }

    /// Have the loose snow on top of a cell fall to whatever is below it.
    pub(crate) fn drop_snow(&mut self, p: IVec3) {
        let (mut above, mut layers) = (p + IVec3::Y, 0);
        while let Some((n, _)) = self.snow_at(above).filter(|_| self.at(above) != Some(Block::PackedSnow)) {
            layers += i32::from(n);
            if self.at(above).is_some_and(Block::is_snow) {
                self.set(above, Block::Air);
            } else {
                self.bury(above, 0);
            }
            above.y += 1;
        }
        self.pile_below(p, layers);
    }

    /// Add layers to whatever is below a cell. They spread, rather than make a tower.
    pub(crate) fn pile_below(&mut self, p: IVec3, layers: i32) {
        // In layers.
        let height = |world: &Self, floor: IVec3| floor.y * 8 + world.snow_at(floor).map_or(8, |s| i32::from(s.0));
        for _ in 0..layers {
            let mut floor = self.floor_below(p);
            for _ in 0..12 {
                let over = floor + IVec3::Y;
                let open =
                    |side: &IVec3| [over, floor].map(|q| q + side).iter().any(|&q| self.at(q) == Some(Block::Air));
                let around = FLAT_SIDES.into_iter().filter(open).map(|side| self.floor_below(over + side + IVec3::Y));
                let Some(next) = around.min_by_key(|&next| height(self, next)) else { break };
                if height(self, next) > height(self, floor) - STEEPEST {
                    break;
                }
                floor = next;
            }
            if self.at(floor).is_none() {
                break;
            }
            self.pile(floor, 1);
            self.log_change(floor + IVec3::Y, true);
        }
    }
}

/// Something creaks, as it's overloaded.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Creak {
    /// What will break off.
    pub at: IVec3,
    /// Seconds until it does.
    left: f32,
    until_heard: f32,
}

/// A block that's coming down.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FallingBlock {
    pub block: Block,
    /// Its lowest corner.
    pub pos: Point,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Point,
    speed: f32,
    /// What it gives if it doesn't stay a block.
    pub(crate) gives: Vec<(Item, Batch)>,
    /// Each only once.
    has_hurt: Vec<PlayerId>,
}

impl FallingBlock {
    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    pub(crate) fn middle(&self) -> Point {
        self.pos + Vec3::splat(0.5)
    }

    /// Whether it only now hits an animal, so that it hurts each once.
    fn hits(&self, animal: &Animal) -> bool {
        let overlap = |pos: Point, body: Body| body.touches(pos, Vec3::ONE);
        let before = Body { pos: animal.previous_pos, ..animal.body() };
        !animal.is_dead() && overlap(self.pos, animal.body()) && !overlap(self.previous_pos, before)
    }

    fn touches(&self, player: &player::Player) -> bool {
        let half = player::WIDTH / 2.0;
        let to = player.pos - self.pos;
        let beside = |v: f32| (-half..1.0 + half).contains(&v);
        beside(to.x) && beside(to.z) && (-player.body().height..1.0).contains(&to.y)
    }
}

/// The chunks where weights aren't what they were, but for those that make no difference: animals are always on the move,
/// and what's been built would have to wait for a look at the ground under each.
fn changed(world: &World, before: &Places<IVec3, f32>, after: &Places<IVec3, f32>) -> HashSet<ChunkPos> {
    let matters = |p: &&IVec3| {
        let [before, after] = [before, after].map(|weights| weights.get(p).copied().unwrap_or(0.0));
        before != after && !world.bears_easily(**p, before.max(after))
    };
    before.keys().chain(after.keys()).filter(matters).map(|p| ChunkPos::of_block(p.x, p.z)).collect()
}

impl Sim {
    pub(crate) fn tick_structures(&mut self) {
        if !self.collapses {
            return;
        }
        if self.ticks.is_multiple_of(CHECK_TICKS) {
            self.weigh_stored();
            if self.ticks.is_multiple_of(WEIGH_TICKS) {
                self.weigh_resting();
            }
            let centers = self.centers();
            let nearest = |p: &&ChunkPos| (chunks_from(&centers, **p), p.x, p.z);
            if let Some(pos) = self.world.disturbed.iter().min_by_key(nearest).copied() {
                self.world.disturbed.remove(&pos);
                if self.world.chunk(pos).is_some() {
                    self.check(pos);
                }
            }
        }
        let mut heard = Vec::new();
        for creak in &mut self.creaks {
            creak.left -= TICK;
            creak.until_heard -= TICK;
            if creak.until_heard <= 0.0 {
                creak.until_heard = CREAK;
                heard.push(creak.at);
            }
        }
        for at in heard {
            let block = self.world.at(at).unwrap_or_default();
            self.block_noise(Sound::Creak, block, at);
        }
        for creak in self.creaks.extract_if(.., |c| c.left <= 0.0).collect::<Vec<_>>() {
            // It may have been propped up.
            let failing = self.world.failing(ChunkPos::of_block(creak.at.x, creak.at.z));
            if let Some(next) = failing.next {
                self.last_fall = Some((next, self.time));
            }
            for p in failing.floating.into_iter().chain(failing.next) {
                self.let_fall(p);
            }
            self.world.disturbed.insert(ChunkPos::of_block(creak.at.x, creak.at.z));
        }
        self.tick_falling_blocks();
    }

    /// What's put in crates and chests, and on racks, tables and shelves, weighs on what holds them.
    fn weigh_stored(&mut self) {
        let stored = self.crates.iter().map(|(&p, s)| (p, s.weight()));
        let chests = self.chests.iter().map(|(&p, c)| (p, c.items.weight()));
        let tables = self.tables.iter().map(|(&p, laid)| (p, laid.weight()));
        let stored: Places<_, _> = stored.chain(chests).chain(tables).collect();
        self.world.disturbed.extend(changed(&self.world, &self.world.stored, &stored));
        self.world.stored = stored;
    }

    /// So do players, animals, sleds, carts, trains and boats on what they're on.
    fn weigh_resting(&mut self) {
        let resting = add_up(&self.resting());
        self.world.disturbed.extend(changed(&self.world, &self.world.resting, &resting));
        self.world.resting = resting;
    }

    /// Have what nothing holds up fall in and around a chunk, and creak what's overloaded.
    fn check(&mut self, pos: ChunkPos) {
        let failing = self.world.failing(pos);
        for p in failing.floating {
            self.let_fall(p);
        }
        let Some(next) = failing.next else { return };
        let near = |p: IVec3| off(p, next).as_vec3().length() < TOGETHER;
        if !self.creaks.iter().any(|c| near(c.at)) {
            let going_on = self.last_fall.is_some_and(|(p, time)| near(p) && self.time - time < f64::from(2.0 * NEXT));
            let left = if going_on { NEXT } else { WARNING };
            self.creaks.push(Creak { at: next, left, until_heard: 0.0 });
        }
    }

    /// Not one for each of many that fall together.
    fn crash(&mut self, block: Block, p: IVec3) {
        if self.noises.iter().filter(|n| matches!(n.sound, Sound::Break(_))).count() < 4 {
            self.block_noise(Sound::Break, block, p);
        }
    }

    fn let_fall(&mut self, p: IVec3) {
        let Some(block) = self.world.at(p).filter(|b| b.bearing().is_some()) else { return };
        self.crash(block, p);
        if let Some((layers, _)) = block.snow() {
            self.world.set(p, Block::Air);
            self.world.drop_snow(p);
            self.world.pile_below(p, i32::from(layers));
            return;
        }
        let mut snow = p;
        snow.y = self.world.door_at(p).map_or(p.y, |other| p.y.max(other.y));
        let gives = self.gather(p, block);
        self.world.drop_snow(snow);
        let pos = p.as_vec3();
        self.falling_blocks.push(FallingBlock {
            block,
            pos: pos.into(),
            previous_pos: pos.into(),
            speed: 0.0,
            gives,
            has_hurt: Vec::new(),
        });
    }

    fn tick_falling_blocks(&mut self) {
        let mut landed = Vec::new();
        let mut hit = Vec::new();
        let mut hit_players = Vec::new();
        let players: Vec<_> = self.those_up().map(|p| (p.id, p.player.clone())).collect();
        let world = &self.world;
        for falling in &mut self.falling_blocks {
            falling.hold_still();
            falling.speed = (falling.speed + GRAVITY * TICK).min(MAX_SPEED);
            falling.pos.y -= falling.speed * TICK;
            let hurts = falling.block.weight() * falling.speed * HURTS;
            let animals = self.animals.all.iter().enumerate().filter(|(_, a)| falling.hits(a));
            hit.extend(animals.map(|(i, _)| (i, hurts, falling.middle())));
            for (id, player) in &players {
                if falling.touches(player) && !falling.has_hurt.contains(id) {
                    falling.has_hurt.push(*id);
                    hit_players.push((*id, hurts));
                }
            }
        }
        let holds = |f: &mut FallingBlock| {
            let cell = f.pos.floor().as_ivec3();
            cell.y < 0 || world.at(cell).is_none_or(Block::stops_falling)
        };
        // The lowest first, so that they pile up.
        landed.extend(self.falling_blocks.extract_if(.., holds));
        landed.sort_by(|a: &FallingBlock, b| a.pos.y.total_cmp(&b.pos.y));
        for (i, hurts, at) in hit {
            // Others may have killed it.
            if !self.animals.all[i].is_dead() {
                // That's no one's fault.
                self.hurt(i, hurts, Vec3::ZERO, None, at);
            }
        }
        for (id, hurts) in hit_players {
            self.as_player(id, |sim| sim.hit_player(hurts, CRUSHED));
        }
        for falling in landed {
            self.land_block(falling);
        }
    }

    fn land_block(&mut self, falling: FallingBlock) {
        let mut p = falling.pos.floor().as_ivec3();
        // Out of others that just landed.
        let bears = |b: Block| b.bearing().is_some() && b != Block::Snow;
        while p.y < HEIGHT - 1 && (p.y < 0 || self.world.at(p).is_some_and(bears)) {
            p.y += 1;
        }
        let gives_way = |b: Block| b.can_be_crushed() || b.is_water() || b == Block::Snow;
        let room = self.world.at(p).is_some_and(gives_way);
        self.crash(falling.block, p);
        match falling.block.rubble().filter(|&b| room && !self.is_occupied(p, b)) {
            Some(rubble) => {
                self.world.set(p, rubble);
                self.chill(p);
            }
            None => {
                let at = p.as_vec3() + 0.5;
                for (item, batch) in falling.gives {
                    self.drop_item(item, batch, at);
                }
            }
        }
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
    fn ground_bears_what_is_light_easily() {
        let mut world = made::world(1, 2);
        let ground = world.prepare(8, 8).floor().as_ivec3() - IVec3::Y;
        world.set(ground, Block::Dirt);
        assert!(world.bears_easily(ground, 10.0) && !world.bears_easily(ground, 100.0));
        let bridge = ground + IVec3::Y * 4;
        world.set(bridge, Block::Planks);
        assert!(world.bears_easily(bridge, 0.01) && !world.bears_easily(bridge, 1.0));
        world.set(ground, Block::Water);
        world.set(ground + IVec3::Y, Block::ThickIce);
        assert!(world.bears_easily(ground + IVec3::Y, 10.0), "it floats");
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
