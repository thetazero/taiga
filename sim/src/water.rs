//! Water: near the player, it really moves.
//!
//! In each column, every open space from a floor up to whatever is over it is a `Pool`, which holds some depth of water.
//! Those side by side are linked where both are open, and water speeds up through a link by how much higher it stands
//! at one end, as it does in pipes. So it runs downhill, fills hollows, spills over their lowest edge, and comes up at
//! the far end of a tunnel. What falls gets to the bottom at once.
//!
//! Springs give a fixed amount, and big lakes take any, without changing. So do rivers where they leave what's near the
//! player. Where they come in, they bring what the springs farther up give.
//!
//! Water from hot springs takes its heat along. It mixes with what's there, and loses it to the air or to the ice on it.
//!
//! The rest of the world sees blocks of water, and how full the topmost is. Ice counts as water, so that this flows on
//! under it. It stays where it froze, also if the water under it sinks, or stands a bit higher.

use crate::chunk::{ChunkPos, HEIGHT, SIZE, all_columns, in_chunk};
use crate::generate::WATER_LEVEL;
use crate::hash::HashSet;
use crate::heat::{WATER_MASS, loses};
use crate::places::Places;
use crate::rivers::{Run, Tier};
use crate::torus::near;
use crate::{Block, Flat, Point, TICK, World};
use glam::{IVec2, IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// How far from the player it moves, in chunks.
const NEAR: i32 = 6;
/// Ticks between steps, and how long that is.
const STEP_TICKS: u32 = 3;
const STEP: f32 = STEP_TICKS as f32 * TICK;
/// Steps between changing blocks, and between looking for chunks that have come near.
const SHOW_STEPS: u32 = 4;
const LOOK_STEPS: u32 = 10;
/// And between looking at what rivers do farther off.
const COURSE_STEPS: u32 = 20;
/// And between looking at it from afar.
const SURVEY_STEPS: u32 = 60;
/// How many blocks of water a second a part is: what a small spring gives.
pub const PART: f32 = 0.5;
/// How fast it speeds up, in blocks per second squared, and what holds it back: the more, the shallower it is.
const GRAVITY: f32 = 9.0;
const DRAG: f32 = 0.03;
const THICK: f32 = 0.01;
/// What does too where it goes uphill on its momentum, so that waves die down.
const CALMS: f32 = 0.6;
/// The more, the slower it has to be for that.
const CALM_AT: f32 = 20.0;
/// How much water resists gathering in one place and leaving another, as it does in waves, in square blocks per second.
/// So those a few blocks long are gone in about a second, but rivers aren't held back. With more than about 3, rivers
/// would waver.
const RESISTS: f32 = 2.0;
/// Past this, deep water doesn't move any faster for being deeper, in blocks.
const DEEP: f32 = 6.0;
/// How much higher water that fills a space to the ceiling stands, for each block more that's pressed into it.
/// With more, deep water would get faster than a step can follow.
const PRESSURE: f32 = 2.0;
/// How deep it has to be to run on over dry ground, and to be seen, in blocks. What's already seen is for longer.
const FILM: f32 = 0.03;
const SEEN: f32 = 0.06;
const STILL_SEEN: f32 = 0.03;
/// How far over ice water has to stand to flood it, in blocks.
pub(crate) const FLOODS: f32 = 0.75;
/// What isn't deep enough to be seen, and stands still, soaks in this fast, in blocks per second.
const SOAKS: f32 = 0.004;
/// How fast water leaves through a crack that it stands a block high in, in blocks of it per second. That's faster than
/// springs give, so lakes don't rise.
const DRAINS: f32 = 3.0;
/// How full the topmost block is of water that nothing has happened to.
pub const FULL: f32 = 0.875;
/// And about how full that of a river is, once it flows.
const USUAL: f32 = 0.5;
/// From how fast on it's white, and where it's all white, in blocks per second.
const WHITE: (f32, f32) = (1.1, 2.6);
/// How much warmer than other water it has to be for that to matter, in degrees.
const LUKEWARM: f32 = 0.02;
/// A pool that isn't one.
const NONE: u32 = u32::MAX;

const SIDES: [IVec2; 4] = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y];

impl Block {
    /// Whether it's dry, but water could get in.
    pub(crate) fn is_floodable(self) -> bool {
        !self.is_water() && !self.is_solid()
    }

    /// Water, frozen or not.
    pub fn is_wet(self) -> bool {
        self.is_water() || self.is_ice()
    }

    /// Any ice, even if it's thin.
    pub(crate) fn is_frozen(self) -> bool {
        self.is_ice() || self == Block::ThinIce
    }

    /// Whether water goes through it.
    pub(crate) fn lets_water_by(self) -> bool {
        !self.is_solid() || self.is_ice()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    /// Its water comes and goes.
    Free,
    /// It's a big lake.
    Lake,
    /// It's past what's near, where water only leaves to.
    Edge,
}

pub(crate) struct Pool {
    column: IVec2,
    pub(crate) kind: Kind,
    /// The y of its lowest cell, and of what's over its highest.
    floor: i32,
    ceiling: i32,
    /// How deep it is. If that's more than there's room for, it's under pressure.
    pub(crate) water: f32,
    /// How much warmer it is than water that's always been there, as in `Water`.
    warm: f32,
    links: Vec<u32>,
    /// How many of its cells are seen to have water in them, and how full the topmost is.
    cells: i32,
    fill: u8,
    /// The y of the ice on it.
    ice: Option<i32>,
    /// Whether there are pools beside it, for its water to get to.
    surrounded: bool,
    /// How fast it goes along x and z, how much goes through, and how white it is, 0 to 1. Evened out over time.
    velocity: Vec2,
    pub(crate) through: f32,
    white: f32,
    /// What leaves it, in this step.
    leaves: f32,
    /// How fast water comes in from all sides, less how fast it leaves, in blocks per second.
    gathers: f32,
}

impl Pool {
    fn room(&self) -> f32 {
        (self.ceiling - self.floor) as f32
    }

    /// How high the water stands.
    pub(crate) fn level(&self) -> f32 {
        let (floor, room) = (self.floor as f32, self.room());
        if self.water > room { floor + room + (self.water - room) * PRESSURE } else { floor + self.water }
    }

    /// Pour in some that's this much warmer than other water.
    fn pour(&mut self, water: f32, warm: f32) {
        self.warm = mixed((self.water, self.warm), (water, warm));
        self.water += water;
    }

    fn has(&self, y: i32) -> bool {
        (self.floor..self.ceiling).contains(&y)
    }
}

/// Between pools in columns that are side by side.
#[derive(Clone, Copy)]
struct Link {
    /// The second is farther along x or z. `NONE` if it's gone.
    ends: [u32; 2],
    along_x: bool,
    /// Where it's open, from the bottom to the top.
    bottom: f32,
    top: f32,
    /// How fast water goes from the first to the second, and how much does, in blocks per second.
    speed: f32,
    flow: f32,
}

/// How many blocks of water leave a second through a crack that it stands this high in.
fn drains(height: f32) -> f32 {
    DRAINS * height.clamp(0.0, DEEP).powf(1.5)
}

/// How warm some water is together with some more, by how much there is of each.
fn mixed((a, warm_a): (f32, f32), (b, warm_b): (f32, f32)) -> f32 {
    if a + b > 0.0 { (a * warm_a + b * warm_b) / (a + b) } else { 0.0 }
}

/// How much of its extra heat water still has after some seconds under the air, or under ice, if it's this deep.
fn cooled(depth: f32, iced: bool, seconds: f32) -> f32 {
    (-loses(iced) * seconds / (WATER_MASS * depth.max(SEEN))).exp()
}

/// The same once it has gone under the air of so many columns, if it's this many blocks of water per second.
pub(crate) fn kept(columns: f32, flow: f32) -> f32 {
    (-columns * loses(false) / (flow * WATER_MASS)).exp()
}

/// Where water comes from, and how much of it.
enum Source {
    /// Out of a spring, of some kind.
    Spring(IVec3, Tier),
    /// From rivers that come in, and how much warmer that is than other water.
    River(IVec3, f32, f32),
    /// Not where it comes from, but where it leaves through the rock.
    Crack(IVec3),
}

#[derive(Default)]
pub(crate) struct Flow {
    /// Those whose `floor` is `i32::MAX` are gone, and so are links whose ends are `NONE`.
    pub(crate) pools: Vec<Pool>,
    links: Vec<Link>,
    unused_pools: Vec<u32>,
    unused_links: Vec<u32>,
    columns: Places<IVec2, Vec<u32>>,
    pub(crate) near: HashSet<ChunkPos>,
    /// The chunks that the players are in.
    centers: Vec<ChunkPos>,
    sources: Vec<Source>,
    /// Where rivers are just past what's near, and whether they come in.
    crossings: Vec<(Flat, bool)>,
    steps: u32,
    /// Where something was changed that may let water by, or hold it, and whether water was put there.
    pub touched: Vec<(IVec3, bool)>,
    /// Where ice formed, or went away.
    pub(crate) frozen: Vec<IVec3>,
    /// Where land was, rather than snow or a tree.
    altered: Vec<IVec3>,
    /// Whether it's the water itself that's changing blocks.
    pub(crate) busy: bool,
    /// Chunks where it has, which `Land` is yet to be told about.
    unsurveyed: HashSet<ChunkPos>,
}

/// The water in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flowing {
    /// In blocks per second.
    pub velocity: Vec3,
    /// How much goes through, in blocks of water per second.
    pub amount: f32,
}

/// The water in a column, as it's seen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    pub x: i32,
    /// The topmost cell.
    pub y: i32,
    pub z: i32,
    pub velocity: Vec2,
    /// How white it is, 0 to 1.
    pub white: f32,
    /// How warm it is, in °C.
    pub temperature: f32,
}

/// How many blocks of water around the player are seen to flow, along x and z.
pub const SHOWN: usize = 256;
/// How fast water is told apart from water that's faster yet, in blocks per second, and in how many steps.
pub const FASTEST: f32 = 4.0;
pub const STEPS: f32 = 127.0;

impl Surface {
    /// As in `Rows`, as exact as it's drawn.
    pub(crate) fn row(&self) -> [i32; 7] {
        let speed = |v: f32| (v / FASTEST * STEPS).round().clamp(-STEPS, STEPS) as i32;
        let white = (self.white.clamp(0.0, 1.0) * STEPS).round() as i32;
        [self.x, self.z, self.y, speed(self.velocity.x), speed(self.velocity.y), white, self.temperature.round() as i32]
    }

    pub(crate) fn of_row([x, z, y, along_x, along_z, white, temperature]: [i32; 7]) -> Self {
        let velocity = Vec2::new(along_x as f32, along_z as f32) * FASTEST / STEPS;
        Self { x, y, z, velocity, white: white as f32 / STEPS, temperature: temperature as f32 }
    }
}

fn chunk_of(column: IVec2) -> ChunkPos {
    ChunkPos::of_block(column.x, column.y)
}

impl Flow {
    /// If it's the water that's changing a chunk, leave it for later to look at that from afar.
    pub(crate) fn put_off_survey(&mut self, pos: ChunkPos) -> bool {
        if self.busy {
            self.unsurveyed.insert(pos);
        }
        self.busy
    }

    pub(crate) fn pools_in(&self, column: IVec2) -> &[u32] {
        self.columns.get(&column).map_or(&[], |pools| pools)
    }

    pub(crate) fn pool_at(&self, p: IVec3) -> Option<u32> {
        self.pools_in(IVec2::new(p.x, p.z)).iter().copied().find(|&i| self.pools[i as usize].has(p.y))
    }

    /// How much warmer the water in a cell is than other water, if it's water that moves here.
    pub(crate) fn warm(&self, p: IVec3) -> Option<f32> {
        let pool = &self.pools[self.pool_at(p)? as usize];
        (pool.kind == Kind::Free).then_some(pool.warm)
    }

    fn add_pool(&mut self, pool: Pool) -> u32 {
        let column = pool.column;
        let i = match self.unused_pools.pop() {
            Some(i) => {
                self.pools[i as usize] = pool;
                i
            }
            None => {
                self.pools.push(pool);
                self.pools.len() as u32 - 1
            }
        };
        self.columns.entry(column).or_default().push(i);
        i
    }

    /// Link a pool to those beside it.
    fn link(&mut self, i: u32) {
        let (column, floor, ceiling) = {
            let pool = &self.pools[i as usize];
            (pool.column, pool.floor, pool.ceiling)
        };
        for side in SIDES {
            for other in self.pools_in(column + side).to_vec() {
                let there = &self.pools[other as usize];
                let (bottom, top) = (floor.max(there.floor), ceiling.min(there.ceiling));
                let both_fixed = there.kind != Kind::Free && self.pools[i as usize].kind != Kind::Free;
                if top <= bottom || both_fixed {
                    continue;
                }
                let ends = if side.x + side.y > 0 { [i, other] } else { [other, i] };
                let (bottom, top) = (bottom as f32, top as f32);
                let link = Link { ends, along_x: side.x != 0, bottom, top, speed: 0.0, flow: 0.0 };
                let id = match self.unused_links.pop() {
                    Some(id) => {
                        self.links[id as usize] = link;
                        id
                    }
                    None => {
                        self.links.push(link);
                        self.links.len() as u32 - 1
                    }
                };
                self.pools[i as usize].links.push(id);
                self.pools[other as usize].links.push(id);
            }
        }
    }

    /// Take away the pools of a column. Those beside it lose what's next to them.
    fn remove(&mut self, column: IVec2) -> Vec<Pool> {
        let mut removed = Vec::new();
        for i in self.columns.remove(&column).unwrap_or_default() {
            for id in std::mem::take(&mut self.pools[i as usize].links) {
                let link = &mut self.links[id as usize];
                let other = if link.ends[0] == i { link.ends[1] } else { link.ends[0] };
                link.ends = [NONE; 2];
                (link.speed, link.flow) = (0.0, 0.0);
                self.unused_links.push(id);
                let other = &mut self.pools[other as usize];
                other.links.retain(|&l| l != id);
                other.surrounded = false;
            }
            let gone = Pool {
                column,
                kind: Kind::Edge,
                floor: i32::MAX,
                ceiling: i32::MAX,
                water: 0.0,
                warm: 0.0,
                links: Vec::new(),
                cells: 0,
                fill: 0,
                ice: None,
                surrounded: true,
                velocity: Vec2::ZERO,
                through: 0.0,
                white: 0.0,
                leaves: 0.0,
                gathers: 0.0,
            };
            removed.push(std::mem::replace(&mut self.pools[i as usize], gone));
            self.unused_pools.push(i);
        }
        removed
    }

    /// Move water for a step.
    fn step(&mut self) {
        let Self { pools, links, .. } = self;
        for link in links.iter().filter(|l| l.ends[0] != NONE) {
            pools[link.ends[0] as usize].gathers -= link.speed;
            pools[link.ends[1] as usize].gathers += link.speed;
        }
        // Others take any, without rising.
        for pool in pools.iter_mut().filter(|p| p.kind != Kind::Free) {
            pool.gathers = 0.0;
        }
        for link in links.iter_mut().filter(|l| l.ends[0] != NONE) {
            let [a, b] = link.ends.map(|i| &pools[i as usize]);
            let levels = [a.level(), b.level()].map(|level| level.max(link.bottom));
            link.flow = 0.0;
            if levels == [link.bottom; 2] {
                link.speed = 0.0;
                continue;
            }
            let speed = link.speed + STEP * GRAVITY * (levels[0] - levels[1]);
            let (from, to, level) = if speed > 0.0 { (a, b, levels[0]) } else { (b, a, levels[1]) };
            let mut depth = level.min(link.top) - link.bottom;
            // It clings to the ground.
            if to.kind == Kind::Free && to.water < FILM {
                depth = depth.min(from.water - FILM);
            }
            if depth <= 0.0 || from.kind == Kind::Edge {
                link.speed = 0.0;
                continue;
            }
            let uphill = speed * (levels[0] - levels[1]) < 0.0;
            // A big lake stands still, so no wave comes out of it.
            if uphill && from.kind == Kind::Lake {
                link.speed = 0.0;
                continue;
            }
            // Where it's as calm as in a pond: it rushes on over bumps in a river.
            let calms = CALMS * (1.0 - CALM_AT * speed * speed / (GRAVITY * depth)).max(0.0);
            let thick = if uphill { calms + THICK } else { THICK };
            let speed = speed / (1.0 + STEP * (thick + DRAG * speed.abs() / depth));
            // What this link itself adds is as of now, not of a step ago, or it'd overshoot.
            let free = [a, b].iter().filter(|p| p.kind == Kind::Free).count() as f32;
            let others = a.gathers - b.gathers + free * link.speed;
            let speed = (speed + STEP * RESISTS * others) / (1.0 + STEP * RESISTS * free);
            let depth = depth.min(DEEP);
            // As fast as waves go, like water that runs over an edge.
            let most = (GRAVITY * depth).sqrt();
            link.speed = speed.clamp(-most, most);
            link.flow = link.speed * depth;
            let from = link.ends[usize::from(link.speed <= 0.0)];
            pools[from as usize].leaves += link.flow.abs() * STEP;
        }
        for pool in pools.iter_mut() {
            // No more than there is.
            pool.leaves = match pool.kind {
                Kind::Free if pool.leaves > pool.water => pool.water / pool.leaves,
                _ => 1.0,
            };
        }
        for pool in pools.iter_mut() {
            pool.velocity *= 1.0 - EVENS;
            pool.through *= 1.0 - EVENS;
            pool.white *= 1.0 - EVENS;
        }
        for link in links.iter_mut().filter(|l| l.flow != 0.0) {
            let (from, to) = if link.flow > 0.0 { (link.ends[0], link.ends[1]) } else { (link.ends[1], link.ends[0]) };
            link.flow *= pools[from as usize].leaves;
            let flow = link.flow.abs();
            // How far down it falls.
            let falls = pools[from as usize].level() - pools[to as usize].level().max(link.bottom - 1.0);
            let white = ((falls - 0.3) * 1.5).clamp(0.0, 1.0) * (flow * 8.0).min(1.0);
            let warm = pools[from as usize].warm;
            for i in [from, to] {
                let pool = &mut pools[i as usize];
                if pool.kind == Kind::Free && i == from {
                    pool.water = (pool.water - flow * STEP).max(0.0);
                } else if pool.kind == Kind::Free {
                    pool.pour(flow * STEP, warm);
                }
                // What comes in on one side leaves on the other.
                let axis = if link.along_x { Vec2::X } else { Vec2::Y };
                pool.velocity += axis * link.flow / 2.0 / pool.water.clamp(SEEN, DEEP) * EVENS;
                pool.through += flow / 2.0 * EVENS;
                pool.white = pool.white.max(white * 0.9);
            }
        }
        for pool in pools.iter_mut() {
            (pool.leaves, pool.gathers) = (0.0, 0.0);
            if pool.kind == Kind::Free && pool.water < SEEN && pool.through < 0.004 {
                pool.water = (pool.water - SOAKS * STEP).max(0.0);
            }
            if pool.warm != 0.0 {
                pool.warm *= cooled(pool.water, pool.ice.is_some(), STEP);
                if pool.warm.abs() < LUKEWARM {
                    pool.warm = 0.0;
                }
            }
        }
    }

    /// Whether there's water that's not a big lake's close to a cell.
    fn is_by_water(&self, p: IVec3) -> bool {
        let around = (-3..=3).flat_map(|x| (-3..=3).map(move |z| IVec2::new(p.x + x, p.z + z)));
        let mut pools = around.flat_map(|c| self.pools_in(c)).map(|&i| &self.pools[i as usize]);
        pools.any(|pool| pool.kind == Kind::Free && pool.water > FILM)
    }

    fn white(pool: &Pool) -> f32 {
        let fast = (pool.velocity.length() - WHITE.0) / (WHITE.1 - WHITE.0);
        pool.white.max(fast).clamp(0.0, 1.0)
    }
}

/// How much of what's evened out over time is that of the last step.
const EVENS: f32 = 0.08;

/// What's in any of these ranges, each once.
fn merged(mut ranges: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (from, to) in ranges {
        match merged.last_mut().filter(|last| last.1 >= from) {
            Some(last) => last.1 = last.1.max(to),
            None => merged.push((from, to)),
        }
    }
    merged
}

/// Whether it's one run of a river, which may be known from different ways around the world.
fn is_same_run(a: &Run, b: &Run) -> bool {
    let same = |a: Vec2, b: Vec2| Flat::from(a).distance(b) < 0.1;
    same(a.from, b.from) && same(a.to, b.to)
}

impl World {
    /// Note that a block was changed.
    pub(crate) fn touch_water(&mut self, p: IVec3, before: Option<Block>, after: Block) {
        let Some(before) = before.filter(|_| !self.flow.busy) else { return };
        let poured = after.is_wet() && !before.is_wet();
        if poured || before.lets_water_by() != after.lets_water_by() {
            self.flow.touched.push((p, poured));
        }
        let passing = |b: Block| b.is_snow() || b.is_leaves();
        if before.lets_water_by() != after.lets_water_by() && !passing(before) && !passing(after) {
            self.flow.altered.push(p);
        }
        if !after.is_wet() {
            self.set_fill(p, None);
        }
    }

    /// How full a cell of water is, 0 to 1.
    pub fn fill(&self, p: IVec3) -> f32 {
        if self.at(p + IVec3::Y).is_some_and(Block::is_wet) {
            return 1.0;
        }
        let fills = self.fills.get(&ChunkPos::of_block(p.x, p.z));
        fills.and_then(|f| f.get(&p)).map_or(FULL, |&fill| f32::from(fill) / 16.0)
    }

    pub(crate) fn has_fill(&self, p: IVec3) -> bool {
        self.fills.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|f| f.contains_key(&p))
    }

    /// In sixteenths.
    pub(crate) fn set_fill(&mut self, p: IVec3, fill: Option<u8>) {
        let pos = ChunkPos::of_block(p.x, p.z);
        if let Some(fill) = fill {
            self.fills.or_default(pos).insert(p, fill);
        } else if let Some(fills) = self.fills.get_mut(&pos) {
            fills.remove(&p);
        }
    }

    /// How full the topmost cells of water are in a chunk and right around it, in sixteenths, unless that's as usual. They
    /// have coordinates next to those of the chunk.
    pub fn fills_around(&self, pos: ChunkPos) -> Places<IVec3, u8> {
        let is_by = |v: i32, chunk: i32| (chunk * SIZE - 1..=(chunk + 1) * SIZE).contains(&v);
        let corner = IVec3::new(pos.x, 0, pos.z) * SIZE;
        let chunks = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
        let fills = chunks.filter_map(|pos| self.fills.get(&pos)).flatten().map(|(&p, &fill)| (near(p, corner), fill));
        fills.filter(|(p, _)| is_by(p.x, pos.x) && is_by(p.z, pos.z)).collect()
    }

    /// Whether a point is in water.
    pub fn is_in_water(&self, at: impl Into<Point>) -> bool {
        let at = at.into();
        let p = at.floor().as_ivec3();
        self.at(p).is_some_and(Block::is_water) && at.y - at.y.floor() < self.fill(p)
    }

    /// How much of the way up from a point is in water, in blocks.
    pub(crate) fn water_between(&self, from: Vec3, up: f32) -> f32 {
        let (lo, hi) = (from.y, from.y + up);
        let cells = (lo.floor() as i32..=hi.floor() as i32).map(|y| from.floor().as_ivec3().with_y(y));
        let wet = cells.filter(|&p| self.at(p).is_some_and(Block::is_water));
        wet.map(|p| (hi.min(p.y as f32 + self.fill(p)) - lo.max(p.y as f32)).max(0.0)).sum()
    }

    /// The y of the topmost water in a column, frozen or not, or where there'd be some as generated.
    pub(crate) fn water_top(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.chunks.get(&ChunkPos::of_block(x, z)) else { return WATER_LEVEL };
        chunk.water_top(x, z)
    }

    /// What the water in a cell does, if it's near the player and not a big lake. Clients don't know, and ask
    /// `Question::Flowing`.
    pub fn flowing(&self, p: IVec3) -> Option<Flowing> {
        let pool = &self.flow.pools[self.flow.pool_at(p)? as usize];
        let wet = pool.kind == Kind::Free && p.y < pool.floor + pool.cells;
        wet.then(|| Flowing { velocity: Vec3::new(pool.velocity.x, 0.0, pool.velocity.y), amount: pool.through })
    }

    /// How fast the water at a point carries what's in it. None where there isn't any.
    pub(crate) fn current(&self, at: impl Into<Point>) -> Vec3 {
        let at = at.into();
        if !self.is_in_water(at) {
            return Vec3::ZERO;
        }
        self.flowing(at.floor().as_ivec3()).map_or(self.told_current, |f| f.velocity)
    }

    /// All the water that moves.
    pub fn surfaces(&self) -> impl Iterator<Item = Surface> {
        let pools = self.flow.pools.iter().filter(|p| p.kind == Kind::Free && p.cells > 0);
        pools.map(|p| {
            let at = IVec3::new(p.column.x, p.floor + p.cells - 1, p.column.y);
            Surface {
                x: at.x,
                y: at.y,
                z: at.z,
                velocity: p.velocity,
                white: Flow::white(p),
                temperature: if p.ice == Some(at.y) { 0.0 } else { self.water_in(at).top + p.warm },
            }
        })
    }

    /// Move the water near the player for a tick.
    pub(crate) fn tick_water(&mut self, centers: &[ChunkPos], tick: u32) {
        if !tick.is_multiple_of(STEP_TICKS) {
            return;
        }
        let mut flow = std::mem::take(&mut self.flow);
        // What's changed meanwhile is by the water.
        self.flow.busy = true;
        if flow.centers != centers || flow.steps.is_multiple_of(LOOK_STEPS) {
            self.come_near(&mut flow, centers);
        }
        for p in std::mem::take(&mut flow.altered) {
            if flow.is_by_water(p) {
                self.courses.alter(IVec2::new(p.x, p.z), self.time);
            }
        }
        for (p, poured) in std::mem::take(&mut flow.touched) {
            self.change_column(&mut flow, p, poured);
        }
        for p in std::mem::take(&mut flow.frozen) {
            if let Some(i) = flow.pool_at(p) {
                let pool = &mut flow.pools[i as usize];
                let is_ice = |y: &i32| self.at(p.with_y(*y)).is_some_and(Block::is_frozen);
                pool.ice = (pool.floor..pool.ceiling).rev().find(is_ice);
            }
        }
        self.spring(&mut flow);
        flow.step();
        self.surround(&mut flow);
        flow.steps = flow.steps.wrapping_add(1);
        if flow.steps.is_multiple_of(SHOW_STEPS) {
            for i in 0..flow.pools.len() {
                self.show(&mut flow.pools[i]);
            }
        }
        flow.unsurveyed.extend(&self.flow.unsurveyed);
        if flow.steps.is_multiple_of(SURVEY_STEPS) {
            self.unsurveyed.extend(flow.unsurveyed.drain());
        }
        let steps = flow.steps;
        self.flow = flow;
        if steps.is_multiple_of(COURSE_STEPS) && self.tick_courses() {
            let mut flow = std::mem::take(&mut self.flow);
            self.find_sources(&mut flow);
            self.flow = flow;
        }
    }

    /// Catch up with which chunks are near.
    fn come_near(&mut self, flow: &mut Flow, centers: &[ChunkPos]) {
        let around = |pos: ChunkPos| SIDES.map(|s| ChunkPos::new(pos.x + s.x, pos.z + s.y));
        let is_loaded = |pos: &ChunkPos| self.chunks.contains_key(pos);
        let mut near: HashSet<_> = centers.iter().flat_map(|center| center.within(NEAR)).collect();
        near.retain(|pos| is_loaded(pos) && around(*pos).iter().all(is_loaded));
        flow.centers = centers.to_vec();
        if near == flow.near {
            return;
        }
        let before = std::mem::replace(&mut flow.near, near);
        self.find_sources(flow);
        // Everything that's left, and what was past the edge, which may not be it anymore.
        let is_old = |c: &IVec2| !flow.near.contains(&chunk_of(*c)) || !before.contains(&chunk_of(*c));
        for column in flow.columns.keys().copied().filter(is_old).collect::<Vec<_>>() {
            for pool in flow.remove(column) {
                if pool.kind == Kind::Free && pool.cells > 0 {
                    self.courses.leave(IVec3::new(column.x, pool.floor, column.y), self.time);
                }
            }
        }
        for pool in flow.pools.iter_mut().filter(|p| p.kind == Kind::Free) {
            pool.surrounded = false;
        }
        let mut new: Vec<_> = flow.near.iter().copied().filter(|pos| !before.contains(pos)).collect();
        new.sort_by_key(|pos| (pos.x, pos.z));
        for pos in new {
            for (x, z) in all_columns() {
                let column = IVec2::new(pos.x * SIZE + x, pos.z * SIZE + z);
                let chunk = &self.chunks[&pos];
                if chunk.is_lake(x, z) {
                    // Only where something was dug out beside it.
                    for side in SIDES.map(|s| column + s) {
                        if self.is_open_to_lake(side) {
                            self.add_column(flow, side);
                            self.add_column(flow, column);
                        }
                    }
                } else if chunk.column(x, z).iter().any(|b| b.is_wet())
                    || (SIDES.iter().any(|&s| self.in_big_lake(column + s)) && self.is_open_to_lake(column))
                {
                    self.add_column(flow, column);
                    // Even into a dry one.
                    for side in SIDES.map(|s| column + s) {
                        if self.in_big_lake(side) {
                            self.add_column(flow, side);
                        }
                    }
                }
            }
        }
    }

    fn in_big_lake(&self, column: IVec2) -> bool {
        self.chunks.get(&chunk_of(column)).is_some_and(|c| c.is_lake(column.x, column.y))
    }

    /// Whether the water of a lake beside a column would get in.
    fn is_open_to_lake(&self, column: IVec2) -> bool {
        if self.in_big_lake(column) {
            return false;
        }
        let open = |p: IVec3| self.at(p).is_some_and(Block::lets_water_by);
        (0..=WATER_LEVEL).rev().map(|y| IVec3::new(column.x, y, column.y)).filter(|&p| open(p)).any(|p| {
            SIDES.iter().any(|s| {
                self.in_big_lake(column + *s) && self.at(p + IVec3::new(s.x, 0, s.y)).is_some_and(Block::is_wet)
            })
        })
    }

    /// Where water comes from, and where rivers cross into what's near, or out of it.
    pub(crate) fn find_sources(&self, flow: &mut Flow) {
        flow.sources.clear();
        flow.crossings.clear();
        let middle = |v: i32| v * SIZE + SIZE / 2;
        let is_near = |p: Vec2| flow.near.contains(&ChunkPos::of_block(p.x.floor() as i32, p.y.floor() as i32));
        for (p, block) in flow.near.iter().flat_map(|&pos| self.land.springs(pos)) {
            if let Some(tier) = Tier::of_block(block) {
                flow.sources.push(Source::Spring(p, tier));
            } else if block == Block::Crack {
                flow.sources.push(Source::Crack(p));
            }
        }
        let mut runs = Vec::new();
        for center in &flow.centers {
            for run in self.land.terrain.runs_near(middle(center.x), middle(center.z), (NEAR + 1) * SIZE) {
                // It may be near several players.
                if !runs.iter().any(|r| is_same_run(r, &run)) {
                    runs.push(run);
                }
            }
        }
        for run in runs {
            let flows = self.courses.flow(run.of[0], run.of[1]).unwrap_or(run.flow as f32);
            match (is_near(run.from), is_near(run.to)) {
                (false, true) if flows > 0.0 => {
                    let to = run.to.floor().as_ivec2();
                    let at = IVec3::new(to.x, self.land.level(to.x, to.y), to.y);
                    let from = run.from.floor().as_ivec2();
                    flow.sources.push(Source::River(at, flows * PART, self.warm_beyond(from)));
                    flow.crossings.push((run.from.into(), true));
                }
                (true, false) => flow.crossings.push((run.to.into(), false)),
                _ => {}
            }
        }
        for (from, to, flows) in self.courses.crossings(is_near) {
            let middle = |p: IVec3| Vec2::new(p.x as f32 + 0.5, p.z as f32 + 0.5);
            if is_near(middle(to)) {
                flow.sources.push(Source::River(to, flows * PART, self.warm_beyond(IVec2::new(from.x, from.z))));
                flow.crossings.push((middle(from).into(), true));
            } else {
                flow.crossings.push((middle(to).into(), false));
            }
        }
        // In the same order each time.
        flow.sources.sort_by_key(|s| match s {
            Source::Spring(p, _) | Source::River(p, ..) | Source::Crack(p) => (p.x, p.z, p.y),
        });
    }

    /// How much warmer the water in a column is than other water, if it isn't moved here, or only will be.
    pub(crate) fn warm_beyond(&self, column: IVec2) -> f32 {
        let pos = chunk_of(column);
        if self.waters.get(&pos).is_some_and(|w| !w.is_empty()) {
            return self.water_in(IVec3::new(column.x, 0, column.y)).warm;
        }
        self.land.warm_in(column.into(), 1).first().copied().unwrap_or(0.0)
    }

    fn spring(&mut self, flow: &mut Flow) {
        for source in std::mem::take(&mut flow.sources) {
            let (to, gives, warm) = match source {
                // Out of its sides, or else its top.
                Source::Spring(p, tier) if self.at(p).is_some_and(Block::is_spring) => {
                    let sides = SIDES.map(|s| p + IVec3::new(s.x, 0, s.y));
                    let mut to: Vec<_> = sides.iter().filter_map(|&side| self.pool_for(flow, side)).collect();
                    if to.is_empty() {
                        to.extend(self.pool_for(flow, p + IVec3::Y));
                    }
                    // Other water there may be warm itself, in summer.
                    let others = self.water_in(p + IVec3::X).top;
                    let warm = tier.heated_to().map_or(0.0, |t| (t - others).max(0.0));
                    (to, tier.gives() as f32 * PART, warm)
                }
                Source::Spring(..) => (Vec::new(), 0.0, 0.0),
                Source::River(p, gives, warm) => (self.pool_for(flow, p).into_iter().collect(), gives, warm),
                Source::Crack(p) => {
                    self.drain(flow, p);
                    (Vec::new(), 0.0, 0.0)
                }
            };
            for &i in &to {
                let pool = &mut flow.pools[i as usize];
                if pool.kind == Kind::Free && pool.water < pool.room() {
                    pool.pour(gives * STEP / to.len() as f32, warm);
                }
            }
            flow.sources.push(source);
        }
    }

    /// Water that stands over the bottom of a crack leaves through it.
    fn drain(&self, flow: &mut Flow, p: IVec3) {
        if self.at(p) != Some(Block::Crack) {
            return;
        }
        let sides = SIDES.map(|s| p + IVec3::new(s.x, 0, s.y)).into_iter().chain([p + IVec3::Y]);
        for i in sides.filter_map(|side| flow.pool_at(side)).collect::<Vec<_>>() {
            let pool = &mut flow.pools[i as usize];
            if pool.kind == Kind::Free {
                pool.water -= (drains(pool.level() - p.y as f32) * STEP).min(pool.water);
            }
        }
    }

    /// The pool that a cell is in, even if there was none yet.
    fn pool_for(&self, flow: &mut Flow, p: IVec3) -> Option<u32> {
        self.at(p).filter(|b| b.lets_water_by())?;
        self.add_column(flow, IVec2::new(p.x, p.z));
        flow.pool_at(p)
    }

    /// Give the water in pools somewhere to go.
    fn surround(&self, flow: &mut Flow) {
        for i in 0..flow.pools.len() {
            let pool = &mut flow.pools[i];
            if pool.surrounded || pool.kind != Kind::Free || pool.water <= FILM {
                continue;
            }
            pool.surrounded = true;
            let column = pool.column;
            for side in SIDES {
                self.add_column(flow, column + side);
            }
        }
    }

    /// Put pools in a column, unless there are some.
    fn add_column(&self, flow: &mut Flow, column: IVec2) {
        if !flow.columns.contains_key(&column) {
            self.make_column(flow, column, None);
        }
    }

    /// Put pools in a column, with the water that was in those it had, or else as its blocks are. Returns how much of it
    /// there was no room for.
    fn make_column(&self, flow: &mut Flow, column: IVec2, old: Option<&[(f32, f32)]>) -> f32 {
        let pos = chunk_of(column);
        let Some(chunk) = self.chunks.get(&pos) else { return 0.0 };
        let is_near = flow.near.contains(&pos);
        if !is_near && self.comes_in(flow, column) {
            return 0.0;
        }
        let (x, z) = in_chunk(column.x, column.y);
        let blocks = chunk.whole_column(x, z);
        // So that it's known not to have any.
        flow.columns.entry(column).or_default();
        let mut lost: f32 = old.iter().flat_map(|o| o.iter()).map(|(from, to)| to - from).sum();
        let mut y = 0;
        while y < HEIGHT {
            if !blocks[y as usize].lets_water_by() {
                y += 1;
                continue;
            }
            let floor = y;
            // Snow on ice doesn't keep it from getting under that.
            let mut on_ice = false;
            while y < HEIGHT && (blocks[y as usize].lets_water_by() || (on_ice && blocks[y as usize].is_snow())) {
                on_ice = blocks[y as usize].is_ice() || (on_ice && blocks[y as usize].is_snow());
                y += 1;
            }
            let wet = |y: &i32| blocks[*y as usize].is_wet();
            // Under ice, there may be air.
            let cells = (floor..y).take_while(wet).count() as i32;
            let top = (cells > 0).then_some(floor + cells - 1);
            let kind = match () {
                _ if !is_near => Kind::Edge,
                _ if chunk.is_lake(x, z) && top.is_some_and(|y| y <= WATER_LEVEL) => Kind::Lake,
                _ => Kind::Free,
            };
            let fill = top.map_or(0.0, |y| self.fill(IVec3::new(column.x, y, column.y)));
            // Rivers that nothing has happened to are about this full.
            let is_usual = top.is_some_and(|y| !self.has_fill(IVec3::new(column.x, y, column.y)));
            let seen = (cells - 1).max(0) as f32 + if is_usual { USUAL } else { fill };
            // Past the edge, a pond takes only what's too much for it.
            let pond = self.courses.in_pond(column).filter(|_| kind == Kind::Edge);
            let water = match (kind, old) {
                _ if pond.is_some() => seen.max(pond.unwrap_or_default() - floor as f32).min((y - floor) as f32),
                (Kind::Lake, _) => (WATER_LEVEL - floor) as f32 + FULL,
                (Kind::Free, Some(old)) => {
                    let within = |&(from, to): &(f32, f32)| (to.min(y as f32) - from.max(floor as f32)).max(0.0);
                    let water: f32 = old.iter().map(within).sum();
                    lost -= water;
                    water
                }
                _ => seen,
            };
            let i = flow.add_pool(Pool {
                column,
                kind,
                floor,
                ceiling: y,
                water,
                warm: if kind == Kind::Lake { 0.0 } else { self.warm_beyond(column) },
                links: Vec::new(),
                cells,
                fill: (fill * 16.0) as u8,
                ice: (floor..y).rev().find(|&y| blocks[y as usize].is_frozen()),
                surrounded: false,
                velocity: Vec2::ZERO,
                through: 0.0,
                white: 0.0,
                leaves: 0.0,
                gathers: 0.0,
            });
            flow.link(i);
        }
        lost.max(0.0)
    }

    /// Whether a river comes in by a column that's past the edge.
    fn comes_in(&self, flow: &Flow, column: IVec2) -> bool {
        let at = column.as_vec2();
        // Where one only just leaves and comes back, it has to be able to leave.
        let order =
            |a: &&(Flat, bool), b: &&(Flat, bool)| a.0.distance(at).total_cmp(&b.0.distance(at)).then(a.1.cmp(&b.1));
        let nearest = flow.crossings.iter().min_by(order);
        nearest.is_some_and(|&(p, comes_in)| comes_in && p.distance(at) < 24.0)
    }

    /// Catch up with a block that was changed.
    fn change_column(&mut self, flow: &mut Flow, p: IVec3, poured: bool) {
        let column = IVec2::new(p.x, p.z);
        if !flow.near.contains(&chunk_of(column)) {
            return;
        }
        let known = flow.columns.contains_key(&column);
        if !known {
            let beside = SIDES.map(|s| p + IVec3::new(s.x, 0, s.y)).into_iter().chain([p + IVec3::Y, p]);
            let open = self.at(p).is_some_and(Block::lets_water_by);
            if !open || !beside.into_iter().any(|p| self.at(p).is_some_and(Block::is_wet)) {
                return;
            }
        }
        let before = flow.remove(column);
        let warm = before.iter().map(|p| (p.water, p.warm)).reduce(|a, b| (a.0 + b.0, mixed(a, b)));
        let was: Vec<_> = before
            .iter()
            .filter(|pool| pool.kind == Kind::Free)
            .map(|pool| (pool.floor as f32, pool.level().min(pool.ceiling as f32)))
            .chain(poured.then_some((p.y as f32, p.y as f32 + FULL)).filter(|_| known))
            .collect();
        let was = merged(was);
        let lost = self.make_column(flow, column, known.then_some(&was));
        let here = flow.pools_in(column).to_vec();
        for &i in &here {
            let pool = &mut flow.pools[i as usize];
            if pool.kind != Kind::Free {
                continue;
            }
            pool.warm = warm.map_or(pool.warm, |w| w.1);
            // What was held up by what's gone comes down.
            let wet = |y: &i32| self.at(IVec3::new(p.x, *y, p.z)).is_some_and(Block::is_wet);
            let is_ice = |y: i32| self.at(IVec3::new(p.x, y, p.z)).is_some_and(Block::is_frozen);
            let cells = (pool.floor..pool.ceiling).take_while(wet).count() as i32;
            let hanging: Vec<i32> = (pool.floor + cells..pool.ceiling).filter(wet).filter(|&y| !is_ice(y)).collect();
            if !hanging.is_empty() {
                (pool.cells, pool.fill) = (cells, 0);
                for y in hanging {
                    self.set_fill(IVec3::new(p.x, y, p.z), None);
                    self.set(IVec3::new(p.x, y, p.z), Block::Air);
                }
                self.show(pool);
            }
        }
        for &i in &here {
            let pool = &flow.pools[i as usize];
            if pool.kind == Kind::Lake {
                // It fills what's dug out of its bottom.
                for y in pool.floor..pool.ceiling.min(WATER_LEVEL + 1) {
                    let p = IVec3::new(p.x, y, p.z);
                    if self.at(p).is_some_and(|b| b.is_floodable()) {
                        self.wet(p);
                    }
                }
            }
        }
        for side in SIDES {
            // There may not be pools in a lake yet.
            if here.iter().any(|&i| flow.pools[i as usize].kind == Kind::Free) {
                self.add_column(flow, column + side);
            }
        }
        // What was there makes way.
        let beside = SIDES.iter().flat_map(|&s| flow.pools_in(column + s).to_vec());
        let is_wet = |i: &u32| {
            let pool = &flow.pools[*i as usize];
            pool.kind == Kind::Free && pool.water > FILM && pool.water < pool.room() && pool.level() > p.y as f32
        };
        let beside: Vec<_> = beside.filter(is_wet).collect();
        for &i in &beside {
            flow.pools[i as usize].water += lost / beside.len() as f32;
        }
    }

    /// Let water into a cell. It goes through an open door, gate or trapdoor, and under ice, and washes anything else away.
    fn wet(&mut self, p: IVec3) {
        let stays = |b: Block| b.is_opened() || b == Block::Water || b.is_frozen();
        if !self.at(p).is_some_and(stays) {
            self.set(p, Block::Water);
        }
    }

    /// Change blocks to how much water there is.
    fn show(&mut self, pool: &mut Pool) {
        if pool.kind != Kind::Free {
            return;
        }
        let at = |y: i32| IVec3::new(pool.column.x, y, pool.column.y);
        let water = pool.water.min(pool.room());
        let full = water.floor() as i32;
        let part = water - full as f32;
        let mut cells = full + i32::from(part >= if pool.cells > full { STILL_SEEN } else { SEEN });
        let fill = if cells == full { 1.0 } else { part };
        if let Some(ice) = pool.ice {
            let under = ice + 1 - pool.floor;
            if water >= under as f32 + FLOODS {
                self.freeze(at(ice), Block::Water);
                pool.ice = None;
            } else {
                cells = cells.min(under);
            }
        }
        let top = pool.floor + cells - 1;
        if cells != pool.cells {
            if pool.cells > 0 {
                self.set_fill(at(pool.floor + pool.cells - 1), None);
            }
            for y in pool.floor + pool.cells..=top {
                self.wet(at(y));
            }
            for y in (top + 1..pool.floor + pool.cells).rev() {
                if self.at(at(y)) == Some(Block::Water) {
                    self.set(at(y), Block::Air);
                }
            }
            pool.cells = cells;
            pool.fill = 0;
        }
        // Ice doesn't move.
        if cells > 0 && pool.ice != Some(top) && (fill * 16.0 - f32::from(pool.fill)).abs() > 0.8 {
            pool.fill = (fill * 16.0).round().clamp(1.0, 16.0) as u8;
            self.set_fill(at(top), Some(pool.fill));
            if self.at(at(top)).is_some_and(Block::is_water) {
                self.log_change(at(top), false);
            }
        }
    }

    /// Whether there's no water in a cell, if it's not ice.
    pub(crate) fn is_over_water(&self, p: IVec3) -> bool {
        let pool = self.flow.pool_at(p).map(|i| &self.flow.pools[i as usize]).filter(|pool| pool.kind == Kind::Free);
        match pool {
            Some(pool) => p.y >= pool.floor + pool.cells,
            None => self.at(p - IVec3::Y) == Some(Block::Air),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use crate::torus::AROUND;

    #[test]
    fn warm_water_mixes_and_cools_slower_the_more_there_is() {
        assert_eq!(mixed((3.0, 0.0), (1.0, 40.0)), 10.0);
        assert_eq!(mixed((0.0, 5.0), (1.0, 40.0)), 40.0);
        assert!(cooled(2.0, false, 60.0) > cooled(1.0, false, 60.0));
        assert!(cooled(1.0, true, 60.0) < cooled(1.0, false, 60.0), "it melts the ice on it");
        // A block deep, it's under the air for a second where a block of it goes by each second.
        assert!((kept(100.0, 1.0) - cooled(1.0, false, 100.0)).abs() < 1e-4);
        assert!(kept(100.0, 4.0) > kept(100.0, 1.0));
    }

    #[test]
    fn the_higher_water_stands_the_more_leaves_through_a_crack() {
        assert_eq!(drains(-1.0), 0.0);
        assert!(drains(0.2) < drains(0.5));
        assert!(drains(1.0) > 4.0 * PART, "as much as comes out of a spring");
    }

    #[test]
    fn fills_are_next_to_the_chunk_they_are_asked_for() {
        let mut sim = made::sim(1, 2);
        let p = IVec3::new(35, 60, 35);
        sim.world.set_fill(p, Some(7));
        for lap in [-AROUND, 0, AROUND] {
            let by = IVec3::new(lap, 0, 0);
            let fills = sim.world.fills_around(ChunkPos::of_block(p.x + lap, p.z));
            assert_eq!(fills.iter().map(|(&p, &fill)| (p, fill)).collect::<Vec<_>>(), [(p + by, 7)]);
        }
    }

    #[test]
    fn rivers_come_in_by_crossings_from_any_way_around() {
        let sim = made::sim(1, 1);
        let crossings = vec![(Flat::new(16_005.0, 3.0), true), (Flat::new(16_040.0, 3.0), false)];
        let flow = Flow { crossings, ..Flow::default() };
        for lap in [0, -AROUND] {
            let comes_in = |x: i32| sim.world.comes_in(&flow, IVec2::new(x + lap, 3));
            assert_eq!([16_000, 16_035, 15_900].map(comes_in), [true, false, false]);
        }
    }

    #[test]
    fn a_run_is_the_same_from_another_way_around() {
        let run = |x: f32| {
            let [from, to] = [Vec2::new(x, 10.3), Vec2::new(x + 8.0, 12.6)];
            Run { from, to, of: [from, to], flow: 1 }
        };
        assert!(is_same_run(&run(16010.3), &run(16010.3 - AROUND as f32)));
        assert!(!is_same_run(&run(16010.3), &run(16018.3)));
    }
}
