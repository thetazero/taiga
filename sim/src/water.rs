//! Water: in loaded chunks, it really moves.
//!
//! In each column, every open space from a floor up to whatever is over it is a `Pool`, which holds some depth of water.
//! Those side by side are linked where both are open, and water speeds up through a link by how much higher it stands
//! at one end, as it does in pipes. So it runs downhill, fills hollows, spills over their lowest edge, and comes up at
//! the far end of a tunnel. What falls gets to the bottom at once.
//!
//! Springs give a fixed amount, and big lakes take any, without changing.
//!
//! Past the edge of where it moves, water is frozen in place: it stands as high as it did, and as much goes over the
//! border at each of its cells, in or out. Where water on this side gets over half a block higher or lower, more goes over to
//! where it's lower. That changes nothing on the other side, so it never fills up or runs out.
//!
//! Water from hot springs takes its heat along, and is only warm where that really flowed. It mixes with what's there, and
//! loses it to the air or to the ice on it.
//!
//! The rest of the world sees blocks of water, and how full the topmost is. Ice stays where it froze, also if the water
//! under it sinks, or stands a bit higher. What's frozen is gone from the water of its pool until it melts. Ice that floats
//! holds the rest up by as much as it took, so freezing doesn't change how high water stands, nor how it flows.

use crate::chunk::{ChunkPos, HEIGHT, SIZE, all_columns, in_chunk};
use crate::currents::{self, Crossing, beside, column_at};
use crate::generate::WATER_LEVEL;
use crate::hash::{HashMap, HashSet};
use crate::heat::{WATER_MASS, Water, loses};
use crate::places::Places;
use crate::ranks::Sorts;
use crate::rivers::{STANDS, Tier};
use crate::torus::near;
use crate::{Block, Point, TICK, World};
use glam::{IVec2, IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
pub(crate) use taiga_chunks::currents::SIDES;
pub use taiga_matter::water::*;

/// Ticks between steps, and how long that is.
const STEP_TICKS: u32 = 3;
const STEP: f32 = STEP_TICKS as f32 * TICK;
/// Steps between changing blocks, and between looking at it from afar, and at what goes over borders.
const SHOW_STEPS: u32 = 4;
const SURVEY_STEPS: u32 = 60;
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
/// From how fast on it's white, and where it's all white, in blocks per second.
const WHITE: (f32, f32) = (1.1, 2.6);
/// How much warmer than other water it has to be for that to matter, in degrees.
const LUKEWARM: f32 = 0.02;
/// How many chunks water starts to move in at a time.
const AT_ONCE: usize = 6;
/// Those this close to a player all do at once, in chunks, or water there would run off to where it's still paused.
const CLOSE: i32 = 4;
/// A pool that isn't one.
const NONE: u32 = u32::MAX;

/// What's this close to the top of the ice around a block is on it.
const ON_ICE: f32 = 0.05;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    /// Its water comes and goes.
    Free,
    /// It's a big lake.
    Lake,
    /// It's past what's near, and frozen in place.
    Edge,
}

pub(crate) struct Pool {
    column: IVec2,
    pub(crate) kind: Kind,
    /// The y of its lowest cell, and of what's over its highest.
    floor: i32,
    ceiling: i32,
    /// How much isn't frozen, in blocks. If that's more than there's room for, it's under pressure.
    pub(crate) water: f32,
    /// How much is, and how high up the water stood when it froze.
    pub(crate) frozen: f32,
    froze_at: f32,
    /// What was last noted of it as `Water::holds`.
    noted: f32,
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

    /// How far the water is under its ice.
    fn gap(&self) -> f32 {
        self.ice.map_or(0.0, |_| self.froze_at - self.floor as f32 - self.frozen - self.water)
    }

    /// How deep the water stands, with the ice that floats in it.
    fn depth(&self) -> f32 {
        self.water + held_up(self.frozen, self.gap())
    }

    /// How high the water stands.
    pub(crate) fn level(&self) -> f32 {
        let (floor, room, depth) = (self.floor as f32, self.room(), self.depth());
        if depth > room { floor + room + (depth - room) * PRESSURE } else { floor + depth }
    }

    /// Where there's water, frozen or not, from the bottom to the top. Ice may be left over water that has sunk.
    fn filled(&self) -> Vec<(f32, f32)> {
        let (floor, ceiling) = (self.floor as f32, self.ceiling as f32);
        let under = self.froze_at - self.frozen;
        if self.ice.is_some() && floor + self.water < under {
            return vec![(floor, floor + self.water), (under, self.froze_at.min(ceiling))];
        }
        vec![(floor, (floor + self.water + self.frozen).min(ceiling))]
    }

    /// Have the ice on it be this thick, by what freezes or melts. Returns how thick it gets: there has to be water for it.
    fn freeze(&mut self, thick: f32) -> f32 {
        let touches = self.ice.is_none_or(|y| y < self.floor + self.cells);
        let deep = if self.ice.is_some() { self.froze_at - self.floor as f32 } else { self.depth() };
        let thick = freezes(self.frozen, thick, if touches { self.water } else { 0.0 }, deep);
        if thick < self.frozen {
            self.pour(self.frozen - thick, 0.0);
        } else {
            self.water -= thick - self.frozen;
        }
        self.frozen = thick;
        thick
    }

    /// Put so much ice on it, or take it away if that's less than 0.
    fn put_ice(&mut self, thick: f32) {
        let all = (self.water + self.frozen + thick).max(0.0);
        self.frozen = (self.frozen + thick).clamp(0.0, all);
        self.water = all - self.frozen;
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
    /// How much does, evened out over time.
    usual: f32,
    /// How much did when the water at one of its ends was frozen in place, if it is.
    held: f32,
}

/// Whether water moves in this tick. It's not in those with a `Job`, like heat, or both would make that one slow.
pub(crate) fn moves_in(tick: u32) -> bool {
    tick % STEP_TICKS == 1
}

/// How much of its speed is that of waves, rather than how it always flows there. Beds are ragged, so a bit of any river goes
/// uphill, and shouldn't be held back like a wave. Some is always, or eddies would never end.
fn unusual(speed: f32, usual: f32) -> f32 {
    const AT_LEAST: f32 = 0.05;
    if speed == 0.0 { 1.0 } else { ((speed - usual) / speed).abs().clamp(AT_LEAST, 1.0) }
}

/// How fast water goes from one pool to the other when it starts to move there, if both have a current, and how much does.
fn starts(pools: [&Pool; 2], along_x: bool, (bottom, top): (f32, f32)) -> (f32, f32) {
    let [a, b] = pools.map(|p| (if along_x { p.velocity.x } else { p.velocity.y }) * p.depth().clamp(SEEN, DEEP));
    let depth = (pools[0].level().max(pools[1].level()).min(top) - bottom).min(DEEP);
    if a * b <= 0.0 || depth <= FILM {
        return (0.0, 0.0);
    }
    let most = (GRAVITY * depth).sqrt();
    let speed = ((a + b) / 2.0 / depth).clamp(-most, most);
    (speed, speed * depth)
}

/// How much goes from the first end of a link to the second if the water at one of them is frozen in place, given how much did
/// then, how high it stands at both, and whether there's any where it's frozen.
fn past_edge(held: f32, levels: [f32; 2], is_wet: bool) -> f32 {
    /// How much higher or lower than what's frozen water may get before that matters, in blocks. Rivers always change a bit,
    /// and new ones settle.
    const SLACK: f32 = 0.5;
    let apart = levels[0] - levels[1];
    let slack = if is_wet { SLACK } else { 0.0 };
    held + spills((apart.abs() - slack).clamp(0.0, DEEP)) * apart.signum()
}

/// How much higher water stands for the ice in it, if that's so far over the water: all of that if it floats. As water
/// sinks away from ice that stays, that gets less no faster than under pressure, or it'd slosh.
fn held_up(frozen: f32, gap: f32) -> f32 {
    (frozen - gap.max(0.0) * (PRESSURE - 1.0)).max(0.0)
}

/// How thick ice gets that would be `thick` by the cold, if there's so much water for it, and that was so deep when the ice
/// formed.
fn freezes(before: f32, thick: f32, water: f32, deep: f32) -> f32 {
    if thick <= before { thick } else { thick.min(before + water).min(deep.max(before)) }
}

/// What came of a change to the ice on a column of water: how that is now, and how much of the ice melted.
#[must_use]
pub(crate) struct Traded {
    pub(crate) water: Water,
    pub(crate) melted: f32,
}

/// How warm some water is together with some more, by how much there is of each.
fn mixed((a, warm_a): (f32, f32), (b, warm_b): (f32, f32)) -> f32 {
    if a + b > 0.0 { (a * warm_a + b * warm_b) / (a + b) } else { 0.0 }
}

/// How much of its extra heat water still has after some seconds under the air, or under ice, if it's this deep.
fn cooled(depth: f32, iced: bool, seconds: f32) -> f32 {
    (-loses(iced) * seconds / (WATER_MASS * depth.max(SEEN))).exp()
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
    /// What `World::turnover` was when that was last looked at.
    turnover: Option<u64>,
    /// Where they are, and of which kinds.
    springs: Vec<(IVec3, Tier)>,
    steps: u32,
    /// Where something was changed that may let water by, or hold it, and whether water was put there.
    pub touched: Vec<(IVec3, bool)>,
    /// How high up in each column cells were left without the water they had, since then.
    dried: Places<IVec2, Vec<i32>>,
    /// Where ice formed, or went away.
    pub(crate) frozen: Vec<IVec3>,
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

/// Keep only some of these. Returns where each is now, or `NONE`.
fn without_gaps<T>(all: &mut Vec<T>, stays: impl Fn(&T) -> bool) -> Vec<u32> {
    let mut count = 0;
    let places = all.iter().map(|one| {
        let place = if stays(one) { count } else { NONE };
        count += u32::from(place != NONE);
        place
    });
    let places = places.collect();
    all.retain(stays);
    places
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

    /// Whether one was left for later.
    pub(crate) fn is_unsurveyed(&self, pos: &ChunkPos) -> bool {
        self.unsurveyed.contains(pos)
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
                let along_x = side.x != 0;
                let (speed, usual) = starts([&self.pools[i as usize], there], along_x, (bottom, top));
                let link = Link { ends, along_x, bottom, top, speed, flow: 0.0, usual, held: 0.0 };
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
                (link.speed, link.flow, link.usual) = (0.0, 0.0, 0.0);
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
                frozen: 0.0,
                froze_at: 0.0,
                noted: 0.0,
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

    /// Take away the pools of a dry column. It gets some again once there's water beside it.
    fn forget(&mut self, column: IVec2) {
        self.remove(column);
        for side in SIDES.map(|s| column + s) {
            for &i in self.columns.get(&side).into_iter().flatten() {
                self.pools[i as usize].surrounded = false;
            }
        }
    }

    /// Once most pools or links are gone, take out their places, as each step goes over all of them. The others stay in order.
    fn close_gaps(&mut self) {
        let is_sparse = |gone: &[u32], all: usize| gone.len() * 2 > all;
        if !is_sparse(&self.unused_pools, self.pools.len()) && !is_sparse(&self.unused_links, self.links.len()) {
            return;
        }
        let pools = without_gaps(&mut self.pools, |p| p.floor != i32::MAX);
        let links = without_gaps(&mut self.links, |l| l.ends[0] != NONE);
        self.unused_pools.clear();
        self.unused_links.clear();
        self.links.iter_mut().flat_map(|l| &mut l.ends).for_each(|i| *i = pools[*i as usize]);
        self.pools.iter_mut().flat_map(|p| &mut p.links).for_each(|i| *i = links[*i as usize]);
        self.columns.values_mut().flatten().for_each(|i| *i = pools[*i as usize]);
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
            if let Some(edge) = [a, b].iter().position(|p| p.kind == Kind::Edge) {
                let flow = past_edge(link.held, levels, levels[edge] > link.bottom);
                let from = usize::from(flow < 0.0);
                link.flow = flow;
                link.speed = flow / (levels[from] - link.bottom).clamp(SEEN, DEEP);
                pools[link.ends[from] as usize].leaves += flow.abs() * STEP;
                continue;
            }
            link.flow = 0.0;
            if levels == [link.bottom; 2] {
                link.speed = 0.0;
                continue;
            }
            let speed = link.speed + STEP * GRAVITY * (levels[0] - levels[1]);
            let (from, to, level) = if speed > 0.0 { (a, b, levels[0]) } else { (b, a, levels[1]) };
            let mut depth = level.min(link.top) - link.bottom;
            // It clings to the ground.
            if to.kind == Kind::Free && to.depth() < FILM {
                depth = depth.min(from.depth() - FILM);
            }
            if depth <= 0.0 {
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
            let calms = if uphill { calms * unusual(speed, link.usual / depth.min(DEEP)) } else { 0.0 };
            let speed = speed / (1.0 + STEP * (calms + THICK + DRAG * speed.abs() / depth));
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
        for link in links.iter_mut() {
            link.usual *= 1.0 - STEADIES;
            if link.flow == 0.0 {
                continue;
            }
            let (from, to) = if link.flow > 0.0 { (link.ends[0], link.ends[1]) } else { (link.ends[1], link.ends[0]) };
            link.flow *= pools[from as usize].leaves;
            link.usual += link.flow * STEADIES;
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
                pool.velocity += axis * link.flow / 2.0 / pool.depth().clamp(SEEN, DEEP) * EVENS;
                pool.through += flow / 2.0 * EVENS;
                pool.white = pool.white.max(white * 0.9);
            }
        }
        for pool in pools.iter_mut() {
            (pool.leaves, pool.gathers) = (0.0, 0.0);
            if pool.kind == Kind::Free && pool.water < SEEN && pool.through < 0.004 && pool.depth() < SEEN {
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

    fn white(pool: &Pool) -> f32 {
        let fast = (pool.velocity.length() - WHITE.0) / (WHITE.1 - WHITE.0);
        pool.white.max(fast).clamp(0.0, 1.0)
    }
}

/// How much of what's evened out over time is that of the last step.
const EVENS: f32 = 0.08;
/// The same for how much goes over borders, which has to be right for as long as a chunk is paused.
const STEADIES: f32 = 0.02;
/// What's less isn't noted, in blocks per second.
const TRICKLE: f32 = 0.002;

/// What's in any of these ranges, each once.
fn merged(mut ranges: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    ranges.sort_by_rank(|a| a.0);
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (from, to) in ranges {
        match merged.last_mut().filter(|last| last.1 >= from) {
            Some(last) => last.1 = last.1.max(to),
            None => merged.push((from, to)),
        }
    }
    merged
}

/// What's left of these ranges without some cells.
fn without(mut ranges: Vec<(f32, f32)>, cells: &[i32]) -> Vec<(f32, f32)> {
    for &y in cells {
        let (floor, ceiling) = (y as f32, y as f32 + 1.0);
        let around = |(from, to): (f32, f32)| [(from, to.min(floor)), (from.max(ceiling), to)];
        ranges = ranges.into_iter().flat_map(around).filter(|(from, to)| from < to).collect();
    }
    ranges
}

impl World {
    /// Whether there's water in a cell along with a block. That's so if it's known how full it is.
    pub fn is_soaked(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| self.is_soaked_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    pub(crate) fn is_soaked_with(&self, p: IVec3, block: Block) -> bool {
        block.holds_water() && self.has_fill(p)
    }

    /// Whether there's water in a cell, even if there's thin ice on it, with a block in it or not.
    pub fn has_water(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| self.has_water_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    pub(crate) fn has_water_with(&self, p: IVec3, block: Block) -> bool {
        block.is_water() || (self.is_soaked_with(p, block) && !self.is_iced_with(p, block))
    }

    /// What there is around the block that's in a cell, if that's in water: that, or some kind of ice.
    pub(crate) fn around(&self, p: IVec3, block: Block) -> Option<Block> {
        // That's asked for every block around every body, so what's quick to tell comes first.
        if !block.holds_water() {
            return None;
        }
        self.fills.get(&ChunkPos::of_block(p.x, p.z))?.get(&p).map(|&fill| around_block(fill))
    }

    /// Whether there's ice around a block that carries what's on it.
    #[inline]
    pub(crate) fn is_iced_with(&self, p: IVec3, block: Block) -> bool {
        self.around(p, block).is_some_and(Block::is_ice)
    }

    /// Whether there's something solid in a cell, or ice around a block that isn't, as a ladder.
    pub(crate) fn is_firm(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| block.is_solid() || self.is_iced_with(p, block))
    }

    /// The ice in a cell that something with its bottom this high up is in, rather than on top of.
    pub(crate) fn ice_against(&self, p: IVec3, bottom: f32) -> Option<Block> {
        let is_on_it = || bottom > p.y as f32 + FULL - ON_ICE && self.at(p).is_some_and(|b| self.is_iced_with(p, b));
        self.ice_in(p).filter(|_| !is_on_it())
    }

    /// Whether something with its bottom this high up is over the ice around a block, as on top of the block, and not on it.
    pub(crate) fn is_over_ice(&self, p: IVec3, bottom: f32) -> bool {
        bottom > p.y as f32 + FULL + ON_ICE && self.at(p).is_some_and(|block| self.is_iced_with(p, block))
    }

    /// Whether the block in a cell bears what's over that by itself, whatever is around it, as upper slabs do.
    pub(crate) fn bears_over_water(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|b| b.holds_water() && b.bears_snow())
    }

    /// The ice in a cell, even if it's thin, with a block in it or not.
    pub(crate) fn ice_in(&self, p: IVec3) -> Option<Block> {
        let block = self.at(p)?;
        Some(self.around(p, block).unwrap_or(block)).filter(|b| b.is_frozen())
    }

    /// Have the water around a block freeze or thaw. A chunk isn't saved because of that.
    pub(crate) fn freeze_around(&mut self, p: IVec3, ice: Block) {
        let pos = ChunkPos::of_block(p.x, p.z);
        if let Some(fill) = self.fills.get_mut(&pos).and_then(|fills| fills.get_mut(&p)) {
            *fill = kept(sixteenths(*fill), ice);
            self.flow.frozen.push(p);
            *self.stirred.entry(pos).or_default() += 1;
            self.log_change(p, false);
        }
    }

    /// Whether something in a cell, at this height, is in the water there. With no block to stand on, it is, or soon will be.
    pub(crate) fn reaches_water(&self, p: IVec3, y: f32) -> bool {
        self.has_water(p) && (!self.is_soaked(p) || y < p.y as f32 + self.fill(p))
    }

    /// Whether there's water in a cell that's higher than this in it, frozen or not.
    pub(crate) fn is_flooded(&self, p: IVec3, up: f32) -> bool {
        self.is_wet_at(p) && self.fill(p) > up
    }

    /// Whether an animal here swims, and doesn't stand on something over the water.
    pub(crate) fn is_swimming(&self, pos: Point) -> bool {
        let at = pos + Vec3::Y * 0.3;
        self.reaches_water(at.floor().as_ivec3(), at.y)
    }

    /// There may be a block in it, and it may be frozen.
    pub(crate) fn is_wet_at(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| block.is_wet() || self.is_soaked_with(p, block))
    }

    /// Note that a block was changed.
    pub(crate) fn touch_water(&mut self, p: IVec3, before: Option<Block>, after: Block) {
        let Some(before) = before.filter(|_| !self.flow.busy) else { return };
        let around = self.around(p, before);
        let was_wet = before.is_wet() || around.is_some();
        let is_wet = after.is_wet() || (was_wet && after.holds_water());
        let poured = is_wet && !was_wet;
        if poured || before.lets_water_by() != after.lets_water_by() {
            self.flow.touched.push((p, poured));
        }
        let moves = self.flow.near.contains(&ChunkPos::of_block(p.x, p.z));
        if is_wet != was_wet
            && !moves
            && let Some(water) = self.water_at(p)
        {
            // It's as much as it looks like now.
            water.holds = 0.0;
        }
        let stays_iced = around.is_some() && after.holds_water();
        if around.unwrap_or(before).is_frozen() && !after.is_frozen() && !stays_iced {
            // The next one down is the topmost now, if there's any.
            self.flow.frozen.push(p);
            // Without one, all that was frozen is water, and makes way for what's there now.
            if after != Block::Water && self.ice_in(p - IVec3::Y).is_none() {
                if after.holds_water() {
                    self.trade_ice(p, Water { ice: 0.0, ..self.water_in(p) }, 0.0);
                } else if let Some(water) = self.water_at(p) {
                    // Its pool is made again.
                    water.ice = 0.0;
                }
            }
        }
        if poured && !moves {
            // Once it moves there, it's not to be taken for a river that nothing has happened to.
            self.set_fill(p, Some((FULL * 16.0) as u8));
        }
        if !is_wet {
            self.set_fill(p, None);
        } else if after.holds_water() && !self.has_fill(p) {
            self.set_fill(p, Some((FULL * 16.0) as u8));
        } else if around.is_some_and(Block::is_frozen) && !stays_iced {
            // The ice is a block of its own now.
            let fill = self.kept_in(p).map(sixteenths);
            self.set_fill(p, fill);
        }
    }

    fn kept_in(&self, p: IVec3) -> Option<u8> {
        self.fills.get(&ChunkPos::of_block(p.x, p.z))?.get(&p).copied()
    }

    /// Have water around a block that holds it, this many sixteenths of the cell, or none.
    pub(crate) fn soak(&mut self, p: IVec3, fill: Option<u8>) {
        self.set_fill(p, fill);
        if fill.is_some() {
            // Snow around it is gone.
            self.bury(p, 0);
        }
        // The block is the same, so nothing else tells what rests there.
        *self.stirred.entry(ChunkPos::of_block(p.x, p.z)).or_default() += 1;
        self.log_change(p, false);
    }

    /// Put a block somewhere, with as much water around it as this, or none, whatever was there.
    pub(crate) fn set_soaked(&mut self, p: IVec3, block: Block, fill: Option<u8>) {
        if block == Block::Air {
            return self.empty(p);
        }
        if fill.is_none() && !block.is_wet() {
            self.take_from_pool(p);
        }
        self.set(p, block);
        if block.holds_water() && (fill.is_some() || self.has_fill(p)) {
            self.soak(p, fill);
            self.flow.touched.push((p, fill.is_some()));
        }
    }

    /// Leave nothing in a cell, and no water either.
    pub fn empty(&mut self, p: IVec3) {
        self.take_from_pool(p);
        if self.is_soaked(p) {
            // That leaves the water.
            self.set(p, Block::Air);
        }
        self.set(p, Block::Air);
    }

    /// What there is in a cell once this is put there: without a block, the water or ice that was around the last one stays.
    pub(crate) fn left_by(&self, p: IVec3, block: Block) -> Block {
        let around = self.at(p).filter(|_| block == Block::Air).and_then(|there| self.around(p, there));
        around.unwrap_or(block)
    }

    /// Have the water of a cell gone, frozen or not, or it'd come back there.
    fn take_from_pool(&mut self, p: IVec3) {
        if self.is_wet_at(p) {
            self.flow.dried.entry(IVec2::new(p.x, p.z)).or_default().push(p.y);
            self.flow.touched.push((p, false));
        }
    }

    /// How many sixteenths of a cell the water around a block fills, if there is any.
    pub(crate) fn soaked_by(&self, p: IVec3) -> Option<u8> {
        self.kept_in(p).filter(|_| self.is_soaked(p)).map(sixteenths)
    }

    /// How full a cell of water is, 0 to 1.
    pub fn fill(&self, p: IVec3) -> f32 {
        if self.is_wet_at(p + IVec3::Y) {
            return 1.0;
        }
        self.kept_in(p).map_or(FULL, |fill| f32::from(sixteenths(fill)) / 16.0)
    }

    pub(crate) fn has_fill(&self, p: IVec3) -> bool {
        self.kept_in(p).is_some()
    }

    /// In sixteenths.
    pub(crate) fn set_fill(&mut self, p: IVec3, fill: Option<u8>) {
        let pos = ChunkPos::of_block(p.x, p.z);
        if let Some(fill) = fill {
            self.fills.or_default(pos).insert(p, fill);
            // Rivers get there from afar.
            self.chunks.note(pos);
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
        self.has_water(p) && at.y - at.y.floor() < self.fill(p)
    }

    /// How much of the way up from a point is in water, in blocks.
    pub(crate) fn water_between(&self, from: Vec3, up: f32) -> f32 {
        let (lo, hi) = (from.y, from.y + up);
        let cells = (lo.floor() as i32..=hi.floor() as i32).map(|y| from.floor().as_ivec3().with_y(y));
        let wet = cells.filter(|&p| self.has_water(p));
        wet.map(|p| (hi.min(p.y as f32 + self.fill(p)) - lo.max(p.y as f32)).max(0.0)).sum()
    }

    /// The y of the topmost water in a column, frozen or not, or if there's none, where it was.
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
        self.surfaces_in(|_| true)
    }

    /// The same, but only in some columns, as how warm it is takes a while to work out.
    pub(crate) fn surfaces_in(&self, is_in: impl Fn(IVec2) -> bool) -> impl Iterator<Item = Surface> {
        let pools = self.flow.pools.iter().filter(move |p| p.kind == Kind::Free && p.cells > 0 && is_in(p.column));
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
        if !moves_in(tick) {
            return;
        }
        let mut flow = std::mem::take(&mut self.flow);
        // What's changed meanwhile is by the water.
        self.flow.busy = true;
        if flow.turnover != Some(self.turnover) {
            self.come_near(&mut flow, centers);
        }
        // It may have been emptied again since, and even filled once more, which counts once.
        let mut counted = HashSet::default();
        let is_there = |(p, poured): (IVec3, bool)| (p, poured && self.is_wet_at(p) && counted.insert(p));
        let touched: Vec<_> = std::mem::take(&mut flow.touched).into_iter().map(is_there).collect();
        for (p, poured) in touched {
            self.change_column(&mut flow, p, poured);
        }
        flow.dried = Places::default();
        for p in std::mem::take(&mut flow.frozen) {
            if let Some(i) = flow.pool_at(p) {
                let pool = &mut flow.pools[i as usize];
                let is_ice = |y: &i32| self.ice_in(p.with_y(*y)).is_some();
                let ice = (pool.floor..pool.ceiling).rev().find(is_ice);
                if ice != pool.ice {
                    let stands = pool.floor as f32 + pool.depth();
                    pool.froze_at = ice.map_or(0.0, |y| stands.clamp(y as f32, y as f32 + 1.0));
                    pool.ice = ice;
                }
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
            flow.unsurveyed.drain().for_each(|pos| self.chunks.survey_later(pos));
            // So that it's saved.
            self.note_borders(&flow, |_| true);
        }
        // The same, but a few chunks at a time, as that looks at every column.
        let turn =
            |pos: &&ChunkPos| (pos.x * 7 + pos.z).rem_euclid(SURVEY_STEPS as i32) as u32 == flow.steps % SURVEY_STEPS;
        for &pos in flow.near.iter().filter(turn) {
            self.note_currents(&flow, pos);
        }
        self.flow = flow;
    }

    /// Catch up with which chunks are near.
    fn come_near(&mut self, flow: &mut Flow, centers: &[ChunkPos]) {
        flow.turnover = Some(self.turnover);
        let is_loaded = |pos: &ChunkPos| self.chunks.is_loaded(pos);
        let is_near = |pos: &&ChunkPos| (0..4).all(|side| is_loaded(&beside(**pos, side)));
        let mut near: HashSet<_> = self.chunks.loaded().filter(is_near).copied().collect();
        if near == flow.near {
            return;
        }
        // A few at a time. Until then, it's as if the others were still paused.
        let mut new: Vec<_> = near.difference(&flow.near).copied().collect();
        let far = |pos: &ChunkPos| centers.iter().map(|c| pos.distance_squared(*c)).min();
        new.sort_by_key(far);
        let close = new.iter().filter(|pos| far(pos).is_some_and(|far| far <= CLOSE * CLOSE)).count();
        for pos in new.into_iter().skip(close.max(AT_ONCE)) {
            near.remove(&pos);
            flow.turnover = None;
        }
        let gone: HashSet<_> = flow.near.difference(&near).copied().collect();
        self.note_borders(flow, |pos| gone.contains(&pos));
        gone.iter().for_each(|pos| self.note_currents(flow, *pos));
        let before = std::mem::replace(&mut flow.near, near);
        self.find_springs(flow);
        // Only by those that changed: going over all of the water takes long.
        let changed = gone.iter().chain(flow.near.difference(&before));
        let changed: HashSet<_> = changed.flat_map(|&pos| (0..4).map(move |s| beside(pos, s)).chain([pos])).collect();
        for pos in changed {
            let stays = flow.near.contains(&pos) && before.contains(&pos);
            for (x, z) in all_columns() {
                let column = IVec2::new(pos.x * SIZE + x, pos.z * SIZE + z);
                if !stays {
                    // What was past the edge may not be anymore.
                    flow.remove(column);
                    continue;
                }
                for i in flow.pools_in(column).to_vec() {
                    let pool = &mut flow.pools[i as usize];
                    pool.surrounded &= pool.kind != Kind::Free;
                }
            }
        }
        let new: Vec<_> = flow.near.iter().copied().filter(|pos| !before.contains(pos)).collect();
        for pos in new {
            let fills = self.fills.get(&pos).into_iter().flatten();
            let soaked: HashSet<_> = fills.filter(|f| self.is_soaked(*f.0)).map(|(p, _)| in_chunk(p.x, p.z)).collect();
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
                    || soaked.contains(&(x, z))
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
        self.open_borders(flow);
        flow.close_gaps();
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
        (0..=WATER_LEVEL)
            .rev()
            .map(|y| IVec3::new(column.x, y, column.y))
            .filter(|&p| open(p))
            .any(|p| SIDES.iter().any(|s| self.in_big_lake(column + *s) && self.is_wet_at(p + IVec3::new(s.x, 0, s.y))))
    }

    /// Note how much goes over the borders of some of the chunks where water moves, for when it doesn't.
    fn note_borders(&mut self, flow: &Flow, of: impl Fn(ChunkPos) -> bool) {
        let mut found: HashMap<(ChunkPos, usize), Vec<Crossing>> = HashMap::default();
        for &pos in &flow.near {
            // Each border is one of these for the chunk on one side of it.
            for side in [0, 2] {
                let other = beside(pos, side);
                // Only where it moves on both sides. Once one is frozen, that stays as it was.
                if (of(pos) || of(other)) && flow.near.contains(&other) {
                    found.insert((pos, side), Vec::new());
                }
            }
        }
        for link in flow.links.iter().filter(|l| l.ends[0] != NONE && l.usual.abs() > TRICKLE) {
            let [a, b] = link.ends.map(|i| flow.pools[i as usize].column);
            let from = [a, b].map(chunk_of);
            if from[0] == from[1] {
                continue;
            }
            let along = if link.along_x { a.y } else { a.x }.rem_euclid(SIZE);
            let side = if link.along_x { 0 } else { 2 };
            let crossing = Crossing { along, y: link.bottom as i32, flow: -link.usual };
            if let Some(found) = found.get_mut(&(from[0], side)) {
                found.push(crossing);
            }
        }
        for ((pos, side), mut crossings) in found {
            crossings.sort_by_rank(|c| (c.along, c.y));
            self.note_border(pos, side, crossings);
        }
    }

    /// The same for how it goes in one of them.
    fn note_currents(&mut self, flow: &Flow, pos: ChunkPos) {
        let of = |(x, z): (i32, i32)| {
            let pools = flow.pools_in(IVec2::new(pos.x * SIZE + x, pos.z * SIZE + z)).iter();
            let pools = pools.map(|&i| &flow.pools[i as usize]).filter(|p| p.kind == Kind::Free && p.cells > 0);
            let pool = pools.max_by_key(|p| p.floor)?;
            currents::current((x, z), pool.velocity * pool.depth().clamp(SEEN, DEEP))
        };
        let now = all_columns().filter_map(of).collect();
        if !self.currents.get(&pos).is_some_and(|known| currents::goes_about_as(known, &now)) {
            self.currents.insert(pos, now);
        }
    }

    fn find_springs(&self, flow: &mut Flow) {
        let all = flow.near.iter().flat_map(|&pos| self.land.springs(pos));
        flow.springs = all.filter_map(|(p, block)| Some((p, Tier::of_block(block)?))).collect();
    }

    fn spring(&mut self, flow: &mut Flow) {
        for (p, tier) in flow.springs.clone() {
            if !self.at(p).is_some_and(Block::is_spring) {
                continue;
            }
            // Out of its sides, or else its top.
            let sides = SIDES.map(|s| p + IVec3::new(s.x, 0, s.y));
            let mut to: Vec<_> = sides.iter().filter_map(|&side| self.pool_for(flow, side)).collect();
            if to.is_empty() {
                to.extend(self.pool_for(flow, p + IVec3::Y));
            }
            // Other water there may be warm itself, in summer.
            let others = self.water_in(p + IVec3::X).top;
            let warm = tier.heated_to().map_or(0.0, |t| (t - others).max(0.0));
            for &i in &to {
                let pool = &mut flow.pools[i as usize];
                if pool.kind == Kind::Free && pool.depth() < pool.room() {
                    pool.pour(tier.gives() as f32 * PART * STEP / to.len() as f32, warm);
                }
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
                let block = blocks[y as usize];
                let is_ice = block.is_ice() || self.is_iced_with(IVec3::new(column.x, y, column.y), block);
                on_ice = is_ice || (on_ice && block.is_snow());
                y += 1;
            }
            let wet = |y: &i32| {
                let block = blocks[*y as usize];
                block.is_wet() || self.is_soaked_with(IVec3::new(column.x, *y, column.y), block)
            };
            // Under ice, there may be air.
            let cells = (floor..y).take_while(wet).count() as i32;
            let top = (cells > 0).then_some(floor + cells - 1);
            let in_lake = chunk.is_lake(x, z) && top.is_some_and(|y| y <= WATER_LEVEL);
            let kind = match () {
                _ if !is_near => Kind::Edge,
                _ if in_lake => Kind::Lake,
                _ => Kind::Free,
            };
            let fill = top.map_or(0.0, |y| self.fill(IVec3::new(column.x, y, column.y)));
            // Rivers that nothing has happened to are as their beds were carved for.
            let is_usual = top.is_some_and(|y| !self.has_fill(IVec3::new(column.x, y, column.y)));
            // As it went when it last moved here.
            let goes = match (kind, old, top) {
                (Kind::Free, None, Some(_)) => {
                    self.currents.get(&pos).map_or(Vec2::ZERO, |c| currents::current_at(c, (x, z)))
                }
                _ => Vec2::ZERO,
            };
            let seen = (cells - 1).max(0) as f32 + if is_usual { STANDS } else { fill };
            let water = match (kind, old) {
                (Kind::Lake | Kind::Edge, _) if in_lake => (WATER_LEVEL - floor) as f32 + FULL,
                (Kind::Free, Some(old)) => {
                    let within = |&(from, to): &(f32, f32)| (to.min(y as f32) - from.max(floor as f32)).max(0.0);
                    let water: f32 = old.iter().map(within).sum();
                    lost -= water;
                    water
                }
                _ => seen,
            };
            let ice = (floor..y).rev().find(|&y| self.ice_in(IVec3::new(column.x, y, column.y)).is_some());
            // It's on the topmost water.
            let Water { ice: thick, holds, warm, .. } = self.water_in(IVec3::new(column.x, 0, column.y));
            let is_topmost = kind == Kind::Free
                && (thick, holds) != (0.0, 0.0)
                && (cells > 0 || ice.is_some())
                && !(y..HEIGHT).any(|y| wet(&y));
            let is_over = ice.is_some_and(|ice| ice >= floor + cells);
            let all = match old {
                None if is_topmost && holds > 0.0 => holds,
                // What's seen under ice that water has sunk away from is without that.
                None if is_topmost && is_over => water + thick,
                _ => water,
            };
            // It may have been too thin to see, or something took its place.
            let frozen = if is_topmost && ice.is_some() { thick.min(all) } else { 0.0 };
            let i = flow.add_pool(Pool {
                column,
                kind,
                floor,
                ceiling: y,
                water: all - frozen,
                frozen,
                froze_at: ice.map_or(0.0, |y| match old {
                    None => y as f32 + self.stood(IVec3::new(column.x, y, column.y)),
                    Some(_) => (floor as f32 + all).clamp(y as f32, y as f32 + 1.0),
                }),
                noted: if is_topmost { holds } else { 0.0 },
                warm: if kind == Kind::Lake { 0.0 } else { warm },
                links: Vec::new(),
                cells,
                fill: (fill * 16.0) as u8,
                ice,
                surrounded: false,
                velocity: goes / water.clamp(SEEN, DEEP),
                through: goes.length(),
                white: 0.0,
                leaves: 0.0,
                gathers: 0.0,
            });
            flow.link(i);
            for id in flow.pools[i as usize].links.clone() {
                let link = flow.links[id as usize];
                let ends = link.ends.map(|i| &flow.pools[i as usize]);
                let [from, to] = ends.map(|p| chunk_of(p.column));
                if from != to {
                    // What's evened out goes on from how it was. From 0, it'd be too low for a while.
                    let known = self.goes_over(ends[0].column, &link);
                    let link = &mut flow.links[id as usize];
                    (link.held, link.usual) = (known, known);
                }
            }
        }
        lost.max(0.0)
    }

    /// How much went through a link over a border when water last moved on both sides, given the column of its first end.
    fn goes_over(&self, column: IVec2, link: &Link) -> f32 {
        let side = if link.along_x { 0 } else { 2 };
        let along = if link.along_x { column.y } else { column.x }.rem_euclid(SIZE);
        let is_there = |c: &&Crossing| c.along == along && (link.bottom..link.top).contains(&(c.y as f32));
        let border = self.borders.get(&chunk_of(column)).map_or(&[][..], |b| &b[side]);
        -border.iter().filter(is_there).map(|c| c.flow).sum::<f32>()
    }

    /// Make room for rivers that come in where it's dry.
    fn open_borders(&self, flow: &mut Flow) {
        let mut open = Vec::new();
        for &pos in &flow.near {
            for side in (0..4).filter(|&side| !flow.near.contains(&beside(pos, side))) {
                let crossings = self.borders.get(&pos).map_or(&[][..], |b| &b[side]);
                let coming = crossings.iter().filter(|c| c.flow > 0.0).map(|c| column_at(pos, side, c.along));
                open.extend(coming.flat_map(|column| [column, column + SIDES[side]]));
            }
        }
        open.sort_by_rank(|c| (c.x, c.y));
        open.iter().for_each(|&column| self.add_column(flow, column));
    }

    /// Whether water could come from a column that may have no pools yet: from a lake, or from past the edge.
    fn may_bring_water(&self, flow: &Flow, column: IVec2) -> bool {
        self.in_big_lake(column) || !flow.near.contains(&chunk_of(column))
    }

    /// Whether there's no water in a column, nor right beside it. Only its pool knows that there's none under ice.
    fn is_dry_around(&self, flow: &Flow, column: IVec2) -> bool {
        let is_dry = |&i: &u32| {
            let pool = &flow.pools[i as usize];
            pool.kind == Kind::Free && pool.water <= 0.0 && pool.cells == 0 && pool.ice.is_none()
        };
        let mut all = SIDES.iter().map(|&s| column + s).chain([column]);
        all.all(|c| !self.may_bring_water(flow, c) && flow.pools_in(c).iter().all(is_dry))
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
            if !open || !beside.into_iter().any(|p| self.is_wet_at(p)) {
                return;
            }
        } else if !poured && self.is_dry_around(flow, column) {
            flow.forget(column);
            return;
        }
        let before = flow.remove(column);
        let warm = before.iter().map(|p| (p.water, p.warm)).reduce(|a, b| (a.0 + b.0, mixed(a, b)));
        let was: Vec<_> = before.iter().filter(|pool| pool.kind == Kind::Free).flat_map(Pool::filled).collect();
        // Only once: what's left comes down.
        let mut was = without(was, &flow.dried.remove(&column).unwrap_or_default());
        was.extend(poured.then_some((p.y as f32, p.y as f32 + FULL)).filter(|_| known));
        let was = merged(was);
        let lost = self.make_column(flow, column, known.then_some(&was));
        let here = flow.pools_in(column).to_vec();
        for &i in &here {
            let pool = &mut flow.pools[i as usize];
            if pool.kind != Kind::Free {
                continue;
            }
            pool.warm = warm.map_or(pool.warm, |w| w.1);
            // Ice that was there already froze where it did.
            if let Some(old) = before.iter().find(|old| old.ice.is_some() && old.ice == pool.ice) {
                pool.froze_at = old.froze_at;
            }
            // What was held up by what's gone comes down.
            let wet = |y: &i32| self.is_wet_at(IVec3::new(p.x, *y, p.z));
            let is_ice = |y: i32| self.ice_in(IVec3::new(p.x, y, p.z)).is_some();
            let cells = (pool.floor..pool.ceiling).take_while(wet).count() as i32;
            let hanging: Vec<i32> = (pool.floor + cells..pool.ceiling).filter(wet).filter(|&y| !is_ice(y)).collect();
            if !hanging.is_empty() {
                (pool.cells, pool.fill) = (cells, 0);
                for y in hanging {
                    self.dry(IVec3::new(p.x, y, p.z));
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
                    if self.at(p).is_some_and(Block::lets_water_by) && !self.is_wet_at(p) {
                        self.wet(p);
                    }
                }
            }
        }
        if here.iter().any(|&i| flow.pools[i as usize].kind == Kind::Free) {
            let is_wet = here.iter().any(|&i| flow.pools[i as usize].water > 0.0);
            for side in SIDES.map(|s| column + s) {
                // Dry columns don't add other dry ones, or they'd spread over all land where snow comes and goes.
                if is_wet || self.may_bring_water(flow, side) {
                    self.add_column(flow, side);
                }
            }
        }
        // What was there makes way.
        let beside = SIDES.iter().flat_map(|&s| flow.pools_in(column + s).to_vec());
        let is_wet = |i: &u32| {
            let pool = &flow.pools[*i as usize];
            pool.kind == Kind::Free && pool.depth() > FILM && pool.depth() < pool.room() && pool.level() > p.y as f32
        };
        let beside: Vec<_> = beside.filter(is_wet).collect();
        for &i in &beside {
            flow.pools[i as usize].water += lost / beside.len() as f32;
        }
    }

    /// Have the water in a column be like this, by its topmost cell, after so much ice was put on it, or was taken away if
    /// that's less than 0. Its ice is as thick as it'd be by the cold or the warmth: what freezes comes from the water there,
    /// and what melts goes back. Returns how it is then.
    ///
    /// All that changes ice does it by this. It's what keeps count of the water, also where that doesn't move now. The
    /// blocks are still to be changed: see `set_ice`.
    pub(crate) fn trade_ice(&mut self, p: IVec3, becomes: Water, put: f32) -> Traded {
        let was = self.water_in(p);
        let before = (was.ice + put).max(0.0);
        let mut water = Water { holds: was.holds, ..becomes };
        if let Some(pool) = self.free_pool(p) {
            pool.put_ice(put);
            // Also if it's as cold as before: ice from before freezing used up water may be thicker than there's water for.
            water.ice = pool.freeze(water.ice);
        } else if !self.in_big_lake(IVec2::new(p.x, p.z)) && (put != 0.0 || water.ice != was.ice) {
            // It'll be told apart from its ice once it moves: see `make_column`.
            let held = self.held(p, was);
            // The ice may hide some of it. In rivers that nothing has happened to, it doesn't.
            if put != 0.0 || self.has_fill(p) {
                // As 0 is for what isn't known.
                water.holds = (held + put).max(0.01);
            }
            water.ice = if self.under_hanging_ice(p).is_some() {
                water.ice.min(before)
            } else {
                freezes(before, water.ice, (held + put - before).max(0.0), self.deep(p))
            };
        }
        if let Some(there) = self.water_at(p) {
            *there = water;
        }
        Traded { water, melted: before - water.ice }
    }

    /// How deep water that doesn't move now looks, by its topmost cell.
    fn deep(&self, p: IVec3) -> f32 {
        let cells = (0..).take_while(|&y| self.is_wet_at(p - IVec3::Y * y)).count() as i32;
        (cells - 1).max(0) as f32 + self.stood(p)
    }

    /// How thick ice gets at most on a column of water, by its topmost cell, however cold it is: up to a block, if there's as
    /// much water.
    pub(crate) fn most_ice(&self, p: IVec3) -> f32 {
        if self.in_big_lake(IVec2::new(p.x, p.z)) { 1.0 } else { self.deep(p).min(1.0) }
    }

    /// How high water stands in the topmost cell with any, or stood when it froze. Nothing is kept of that for rivers that
    /// nothing has happened to.
    fn stood(&self, p: IVec3) -> f32 {
        if self.has_fill(p) { self.fill(p) } else { STANDS }
    }

    /// Note how much there is in a pool with ice, as `Water::holds`, once that has changed.
    fn note_held(&mut self, pool: &mut Pool) {
        let all = if pool.ice.is_some() { pool.water + pool.frozen } else { 0.0 };
        if (all - pool.noted).abs() < 0.04 && (all == 0.0) == (pool.noted == 0.0) {
            return;
        }
        pool.noted = (all * 16.0).round() / 16.0;
        if let Some(water) = self.water_at(IVec3::new(pool.column.x, 0, pool.column.y)) {
            water.holds = pool.noted;
        }
    }

    /// How much there is in a column of water that doesn't move now, frozen or not, by its topmost cell.
    fn held(&self, p: IVec3, water: Water) -> f32 {
        if water.holds > 0.0 { water.holds } else { self.deep(p) }
    }

    /// The pool that a cell is in, if its water comes and goes.
    fn free_pool(&mut self, p: IVec3) -> Option<&mut Pool> {
        let i = self.flow.pool_at(p)?;
        Some(&mut self.flow.pools[i as usize]).filter(|pool| pool.kind == Kind::Free)
    }

    /// The cell of air right under the ice whose top is in a cell, if water has sunk away from it.
    fn under_hanging_ice(&self, p: IVec3) -> Option<IVec3> {
        self.ice_in(p)?;
        let under = (1..).map(|y| p - IVec3::Y * y).find(|&p| self.ice_in(p).is_none())?;
        (self.at(under) == Some(Block::Air)).then_some(under)
    }

    /// Have what melted of the ice in a cell fall, if it hung over water that doesn't move now. In a pool it's there already.
    /// Call it once the ice is shown as it's now.
    pub(crate) fn drip(&mut self, p: IVec3, melted: f32) {
        if melted <= 0.0 || self.in_big_lake(IVec2::new(p.x, p.z)) || self.free_pool(p).is_some() {
            return;
        }
        let from = if self.is_wet_at(p) { self.under_hanging_ice(p) } else { Some(p - IVec3::Y) };
        if let Some(from) = from.filter(|&p| self.at(p) == Some(Block::Air)) {
            self.pour_down(from, melted);
        }
    }

    /// Let some water fall from a cell where it doesn't move now.
    fn pour_down(&mut self, mut p: IVec3, water: f32) {
        while p.y > 0 && self.at(p) == Some(Block::Air) {
            p.y -= 1;
        }
        let mut sixteenths = (water * 16.0).round();
        if sixteenths <= 0.0 {
            return;
        }
        if self.is_wet_at(p) {
            sixteenths += (self.fill(p) * 16.0).round();
        } else {
            p.y += 1;
        }
        let touched = self.flow.touched.len();
        while sixteenths > 0.0 && (self.is_wet_at(p) || self.at(p) == Some(Block::Air)) {
            self.wet(p);
            self.set_fill(p, Some(sixteenths.min(16.0) as u8));
            sixteenths -= 16.0;
            p.y += 1;
        }
        // It's as full as it looks once it moves, and not as if a whole block had been poured.
        self.flow.touched.truncate(touched);
    }

    /// Let water into a cell. It goes under ice, and washes away what doesn't hold it.
    pub(crate) fn wet(&mut self, p: IVec3) {
        match self.at(p) {
            Some(_) if self.ice_in(p).is_some() => {}
            Some(block) if block.holds_water() => self.soak(p, Some((FULL * 16.0) as u8)),
            Some(Block::Water) => {}
            _ => self.set(p, Block::Water),
        }
    }

    /// Take the water out of a cell, but for ice.
    fn dry(&mut self, p: IVec3) {
        // That's still as high as it froze.
        if self.ice_in(p).is_some() {
            return;
        }
        if self.is_soaked(p) {
            return self.soak(p, None);
        }
        self.set_fill(p, None);
        if self.at(p) == Some(Block::Water) {
            self.set(p, Block::Air);
        }
    }

    /// Change blocks to how much water there is.
    fn show(&mut self, pool: &mut Pool) {
        if pool.kind != Kind::Free {
            return;
        }
        let at = |y: i32| IVec3::new(pool.column.x, y, pool.column.y);
        let water = pool.depth().min(pool.room());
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
            // With a block in it, that's how it's known to be wet, and it's full once there's more on top.
            let was_top = at(pool.floor + pool.cells - 1);
            if pool.cells > 0 && !self.is_soaked(was_top) && self.ice_in(was_top).is_none() {
                self.set_fill(was_top, None);
            }
            for y in pool.floor + pool.cells..=top {
                self.wet(at(y));
            }
            for y in (top + 1..pool.floor + pool.cells).rev() {
                self.dry(at(y));
            }
            pool.cells = cells;
            pool.fill = 0;
        }
        // Ice doesn't move. There may be more of it than the topmost.
        let is_ice = || self.ice_in(at(top)).is_some();
        if cells > 0 && pool.ice != Some(top) && (fill * 16.0 - f32::from(pool.fill)).abs() > 0.8 && !is_ice() {
            pool.fill = (fill * 16.0).round().clamp(1.0, 16.0) as u8;
            self.set_fill(at(top), Some(pool.fill));
            if self.has_water(at(top)) {
                self.log_change(at(top), false);
            }
        }
        self.note_held(pool);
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

    #[test]
    fn only_waves_are_unusual() {
        assert!(unusual(0.5, 0.5) < 0.1 && unusual(-0.5, -0.5) < 0.1);
        assert_eq!((unusual(0.5, 0.0), unusual(0.5, -0.5), unusual(0.0, 0.5)), (1.0, 1.0, 1.0));
        assert!(unusual(0.5, 0.5) > 0.0, "eddies end");
    }

    #[test]
    fn ice_holds_water_up_until_that_has_sunk_away_from_it() {
        assert_eq!([-0.5, 0.0, 0.25, 0.5, 2.0].map(|gap| held_up(0.5, gap)), [0.5, 0.5, 0.25, 0.0, 0.0]);
    }

    #[test]
    fn ice_gets_as_thick_as_there_is_water_for() {
        assert_eq!(freezes(0.25, 0.5, 1.0, 2.0), 0.5);
        assert_eq!(freezes(0.25, 1.0, 0.25, 2.0), 0.5);
        // Water that keeps coming doesn't pile up as ice.
        assert_eq!(freezes(0.25, 1.0, 1.0, 0.75), 0.75);
        assert_eq!(freezes(1.5, 2.0, 1.0, 0.75), 1.5);
        assert_eq!(freezes(0.5, 0.25, 0.0, 0.0), 0.25);
    }

    use crate::torus::AROUND;
    use crate::{Input, Point, Sim, TICK_RATE, made};

    #[test]
    fn a_block_put_in_water_or_taken_out_leaves_it_there() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let (p, world) = (IVec3::Y * (made::GROUND + 20), &mut sim.world);
        world.set(p, Block::Fence);
        assert!(!world.has_water(p), "it's dry there");
        world.set(p, Block::Water);
        world.set_fill(p, Some(9));
        world.set(p, Block::Gate);
        assert!(world.has_water(p) && world.is_in_water(p.as_vec3() + 0.5) && !world.is_in_water(p.as_vec3() + 0.6));
        // What's opened is still in it, and what fills the cell isn't.
        world.set(p, Block::OpenGate);
        assert_eq!((world.has_water(p), world.fill(p)), (true, 9.0 / 16.0));
        world.set(p, Block::Air);
        assert_eq!((world.at(p), world.fill(p)), (Some(Block::Water), 9.0 / 16.0));
        world.set(p, Block::Slab);
        world.set(p, Block::Planks);
        world.set(p, Block::Air);
        assert_eq!(world.at(p), Some(Block::Air));
    }

    #[test]
    fn a_block_put_into_thin_ice_stays_as_the_water_rises() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (-1..=3).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
        }
        (1..=3).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        sim.world.set(p, Block::Water);
        let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        tick(&mut sim);
        sim.world.freeze(p, Block::ThinIce);
        tick(&mut sim);
        assert_eq!(sim.world.at(p), Some(Block::ThinIce));
        sim.world.set(p, Block::Fence);
        tick(&mut sim);
        // As if it came in from beside it.
        let i = sim.world.flow.pool_at(p).unwrap();
        sim.world.flow.pools[i as usize].water += 1.5;
        tick(&mut sim);
        assert_eq!(sim.world.at(p), Some(Block::Fence));
        assert!(sim.world.has_water(p) && sim.world.has_water(p + IVec3::Y));
    }

    #[test]
    fn what_stands_in_a_cell_is_in_its_water_only_if_that_is_as_high() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        let on_slab = p.y as f32 + 0.5;
        sim.world.set_soaked(p, Block::Slab, Some(1));
        assert!(!sim.world.reaches_water(p, on_slab) && sim.world.reaches_water(p, p.y as f32));
        sim.world.set_soaked(p, Block::Slab, Some(14));
        assert!(sim.world.reaches_water(p, on_slab));
    }

    #[test]
    fn a_trunk_that_got_thick_stays_as_water_rises() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (-1..=2).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
        }
        // A trunk and a column of water beside it, the lower half of both wet.
        let (trunk, beside) = ([p, p + IVec3::Y], [p + IVec3::X, p + IVec3::new(1, 1, 0)]);
        trunk.map(|p| sim.world.set(p, Block::ThinSpruceLog));
        beside.map(|p| sim.world.set(p, Block::Air));
        sim.world.set_soaked(trunk[0], Block::ThinSpruceLog, Some(14));
        sim.world.set(beside[0], Block::Water);
        let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        tick(&mut sim);
        trunk.map(|p| sim.world.grow_block(p, Block::SpruceLog));
        assert!(!sim.world.has_water(trunk[0]));
        sim.world.set(beside[1], Block::Water);
        tick(&mut sim);
        assert_eq!(trunk.map(|p| sim.world.at(p)), [Some(Block::SpruceLog); 2]);
        // One that's taken away leaves the water that was around it.
        sim.world.set_soaked(trunk[0], Block::ThinSpruceLog, Some(14));
        sim.world.grow_block(trunk[0], Block::Air);
        assert_eq!(sim.world.at(trunk[0]), Some(Block::Water));
    }

    #[test]
    fn what_is_put_dry_into_moving_water_stays_dry() {
        for (block, is_icy) in [(Block::Fence, false), (Block::Air, false), (Block::Fence, true), (Block::Air, true)] {
            let mut sim = made::sim(1, 1);
            sim.world.prepare(0, 0);
            let p = IVec3::Y * (made::GROUND + 20);
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                (-1..=2).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
            }
            let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
            let cells = [p, p + IVec3::Y];
            cells.map(|p| sim.world.set(p, Block::Air));
            cells.map(|p| sim.world.set(p, Block::Water));
            tick(&mut sim);
            assert!(cells.iter().all(|&p| sim.world.has_water(p)));
            if is_icy {
                sim.world.freeze(cells[1], Block::Ice);
                tick(&mut sim);
            }
            cells.map(|p| sim.world.set_soaked(p, block, None));
            tick(&mut sim);
            assert!(cells.iter().all(|&p| !sim.world.is_wet_at(p)), "{block:?}, {is_icy}");
            let left = sim.world.flow.pool_at(p).map_or(0.0, |i| sim.world.flow.pools[i as usize].water);
            assert!(left < 0.01, "{block:?}, {is_icy}: {left}");
        }
    }

    #[test]
    fn gaps_are_closed_once_most_pools_are_gone() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        // A trench full of water.
        let trench = IVec3::new(2, made::GROUND + 20, 8);
        for (x, z) in (-1..=12).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (-1..=0).for_each(|y| sim.world.set(trench + IVec3::new(x, y, z), Block::Stone));
        }
        for x in 0..=11 {
            sim.world.set(trench + IVec3::X * x, Block::Air);
            sim.world.set(trench + IVec3::X * x, Block::Water);
        }
        (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        let flow = &mut sim.world.flow;
        // The first of them come before those that are left.
        let left = [9, 10, 11].map(|x| IVec2::new(trench.x + x, trench.z));
        let gone: Vec<_> = flow.columns.keys().copied().filter(|column| !left.contains(column)).collect();
        gone.iter().for_each(|&column| drop(flow.remove(column)));
        // Each pool by its column and floor, with its water and what it's linked to.
        let all = |flow: &Flow| {
            let place = |i: u32| (flow.pools[i as usize].column, flow.pools[i as usize].floor);
            let pools = left.iter().flat_map(|&column| flow.pools_in(column));
            let ends = |i: u32| flow.pools[i as usize].links.iter().map(|&l| flow.links[l as usize].ends.map(place));
            pools.map(|&i| (place(i), flow.pools[i as usize].water, ends(i).collect::<Vec<_>>())).collect::<Vec<_>>()
        };
        let before = all(flow);
        assert!(before.iter().any(|(_, water, links)| *water > 0.0 && !links.is_empty()));
        flow.close_gaps();
        assert_eq!(all(flow), before);
        assert_eq!(flow.pools.len(), before.len());
        assert!(flow.links.iter().all(|l| l.ends[0] != NONE));
        assert!(flow.unused_pools.is_empty() && flow.unused_links.is_empty());
    }

    #[test]
    fn only_columns_with_water_or_beside_it_are_kept_as_land_changes() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        // A pit full of water at one end of a slab of stone.
        let pit = IVec3::new(4, made::GROUND + 20, 8);
        for (x, z) in (-1..=8).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (-1..=0).for_each(|y| sim.world.set(pit + IVec3::new(x, y, z), Block::Stone));
        }
        let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        [Block::Air, Block::Water].into_iter().for_each(|block| sim.world.set(pit, block));
        tick(&mut sim);
        let is_known = |sim: &Sim, x: i32| sim.world.flow.columns.contains_key(&IVec2::new(pit.x + x, pit.z));
        // As when snow comes and goes.
        for block in [Block::Stone, Block::Air, Block::Stone, Block::Air] {
            for x in 1..=6 {
                sim.world.set(pit + IVec3::new(x, 1, 0), block);
                tick(&mut sim);
            }
        }
        assert!(sim.world.has_water(pit) && is_known(&sim, 1));
        assert!((2..=8).all(|x| !is_known(&sim, x)));
        // Water still gets to where it wasn't, once it can, and what it left is let go of.
        (1..=3).rev().for_each(|x| sim.world.set(pit + IVec3::X * x, Block::Air));
        (0..5).for_each(|_| tick(&mut sim));
        assert!((0..=3).all(|x| sim.world.has_water(pit + IVec3::X * x)));
        assert!(is_known(&sim, 4));
        (0..=3).for_each(|x| sim.world.empty(pit + IVec3::X * x));
        tick(&mut sim);
        (0..=3).for_each(|x| sim.world.set(pit + IVec3::X * x, Block::Stone));
        tick(&mut sim);
        assert!((0..=3).all(|x| !is_known(&sim, x)));
    }

    #[test]
    fn a_lake_fills_what_is_dug_beside_it_where_water_was_before() {
        let mut sim = made::sim(1, 1);
        // The shore of a lake.
        let (x, z) = (made::LAKES / 2 - made::LAKE as i32, made::LAKES / 2);
        sim.world.prepare(x, z);
        let pos = ChunkPos::of_block(x, z);
        let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[pos], i));
        tick(&mut sim);
        let columns = all_columns().map(|(x, z)| IVec2::new(pos.x * SIZE + x, pos.z * SIZE + z));
        let is_shore = |&c: &IVec2| !sim.world.in_big_lake(c) && sim.world.in_big_lake(c + IVec2::X);
        let shore = columns.into_iter().find(is_shore).unwrap();
        // Water was on it, so it's known, but the lake beside it isn't.
        let mut flow = std::mem::take(&mut sim.world.flow);
        SIDES.iter().for_each(|&side| drop(flow.remove(shore + side)));
        sim.world.add_column(&mut flow, shore);
        sim.world.flow = flow;
        let dug = IVec3::new(shore.x, WATER_LEVEL, shore.y);
        assert!(!sim.world.has_water(dug));
        sim.world.set(dug, Block::Air);
        tick(&mut sim);
        assert!(sim.world.has_water(dug));
    }

    #[test]
    fn ice_that_water_ran_off_from_stays_dry_as_snow_comes_and_goes() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let pit = IVec3::new(8, made::GROUND + 20, 8);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (-1..=0).for_each(|y| sim.world.set(pit + IVec3::new(x, y, z), Block::Stone));
        }
        let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        [Block::Air, Block::Water].into_iter().for_each(|block| sim.world.set(pit, block));
        tick(&mut sim);
        sim.world.freeze(pit, Block::Ice);
        tick(&mut sim);
        let pool = sim.world.flow.pool_at(pit).unwrap();
        sim.world.flow.pools[pool as usize].water = 0.0;
        tick(&mut sim);
        for block in [Block::Stone, Block::Air] {
            sim.world.set(pit + IVec3::Y, block);
            tick(&mut sim);
        }
        assert_eq!(sim.world.at(pit), Some(Block::Ice));
        assert!(sim.world.is_over_water(pit));
    }

    #[test]
    fn ice_stays_where_it_froze_as_the_water_under_it_runs_off_until_it_melts() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let top = IVec3::new(8, made::GROUND + 30, 8);
        // A shaft with water at its top, and a floor under that.
        let (floor, bottom) = (top - IVec3::Y * 3, top - IVec3::Y * 9);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (bottom.y..=top.y).for_each(|y| sim.world.set(IVec3::new(top.x + x, y, top.z + z), Block::Stone));
        }
        (floor.y + 1..=top.y).for_each(|y| sim.world.set(top.with_y(y), Block::Air));
        (floor.y + 1..=top.y).for_each(|y| sim.world.set(top.with_y(y), Block::Water));
        let tick = |sim: &mut Sim| (0..600).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        tick(&mut sim);
        sim.world.freeze(top, Block::Ice);
        (bottom.y + 1..=floor.y).for_each(|y| sim.world.set(top.with_y(y), Block::Air));
        tick(&mut sim);
        let under = top - IVec3::Y;
        assert_eq!([top, under].map(|p| sim.world.at(p)), [Some(Block::Ice), Some(Block::Air)], "the water sank");
        sim.world.freeze(top, Block::Water);
        tick(&mut sim);
        assert_eq!([top, under].map(|p| sim.world.at(p)), [Some(Block::Air); 2], "it leaves no water in the air");
        assert!(sim.world.has_water(bottom + IVec3::Y));
    }

    #[test]
    fn ice_around_a_block_stays_when_the_water_sinks_to_it() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (-1..=2).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
        }
        let cells = [p, p + IVec3::Y];
        cells.map(|p| sim.world.set(p, Block::Air));
        cells.map(|p| sim.world.set(p, Block::Water));
        sim.world.set(p, Block::Fence);
        (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        cells.map(|p| sim.world.freeze(p, Block::Ice));
        let i = sim.world.flow.pool_at(p).unwrap() as usize;
        let mut flow = std::mem::take(&mut sim.world.flow);
        let pool = &mut flow.pools[i];
        (pool.ice, pool.water) = (Some(p.y + 1), 0.5);
        sim.world.show(pool);
        assert_eq!((pool.cells, sim.world.ice_in(p)), (1, Some(Block::Ice)));
    }

    #[test]
    fn a_dry_room_put_into_a_pond_stays_dry_and_leaves_the_water_over_it() {
        const DEEP: i32 = 9;
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (-1..=DEEP).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
        }
        let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
        (0..DEEP).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        (0..DEEP).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Water));
        tick(&mut sim);
        let room = [Block::Planks, Block::PineChair, Block::Air, Block::Planks];
        (0..).zip(room).for_each(|(y, block)| sim.world.set_soaked(p + IVec3::Y * y, block, None));
        tick(&mut sim);
        let wet = (0..DEEP).map(|y| sim.world.is_wet_at(p + IVec3::Y * y));
        assert_eq!(wet.collect::<Vec<_>>(), (0..DEEP).map(|y| y > 3).collect::<Vec<_>>());
    }

    #[test]
    fn dry_cells_in_a_pond_take_only_their_own_water_away() {
        for block in [Block::Fence, Block::Air] {
            let mut sim = made::sim(1, 1);
            sim.world.prepare(0, 0);
            let p = IVec3::Y * (made::GROUND + 20);
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                (-1..=9).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
            }
            let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
            (0..9).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
            (0..9).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Water));
            tick(&mut sim);
            let water = |sim: &Sim| sim.world.flow.pool_at(p).map_or(0.0, |i| sim.world.flow.pools[i as usize].water);
            let before = water(&sim);
            (0..2).for_each(|y| sim.world.set_soaked(p + IVec3::Y * y, block, None));
            tick(&mut sim);
            assert!((before - water(&sim) - 2.0).abs() < 0.05, "{block:?}: {before}, {}", water(&sim));
            // What's poured on it and taken away again at once doesn't count.
            let (left, over) = (water(&sim), p + IVec3::Y * 8);
            sim.world.set_soaked(over, Block::Water, None);
            sim.world.set_soaked(over, block, None);
            tick(&mut sim);
            assert!((left - water(&sim)).abs() < 0.05, "{block:?}: {left}, {}", water(&sim));
        }
    }

    #[test]
    fn water_poured_again_before_it_moves_counts_once() {
        let pours = |times: usize| {
            let mut sim = made::sim(1, 1);
            sim.world.prepare(0, 0);
            let p = IVec3::Y * (made::GROUND + 20);
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                (-1..=5).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
            }
            let tick = |sim: &mut Sim| (0..60).for_each(|i| sim.world.tick_water(&[ChunkPos::new(0, 0)], i));
            (0..5).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
            (0..2).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Water));
            tick(&mut sim);
            for _ in 0..times {
                sim.world.empty(p + IVec3::Y * 3);
                sim.world.set(p + IVec3::Y * 3, Block::Water);
            }
            tick(&mut sim);
            sim.world.flow.pool_at(p).map_or(0.0, |i| sim.world.flow.pools[i as usize].water)
        };
        let (none, once, thrice) = (pours(0), pours(1), pours(3));
        assert!(once > none + 0.5 && (once - thrice).abs() < 0.05, "{none}, {once}, {thrice}");
    }

    #[test]
    fn cells_are_left_out_of_what_was_full() {
        assert_eq!(without(vec![(2.0, 6.5)], &[3, 4]), [(2.0, 3.0), (5.0, 6.5)]);
        assert_eq!(without(vec![(2.0, 6.5)], &[2, 6]), [(3.0, 6.0)]);
        assert_eq!(without(vec![(2.0, 2.5)], &[2]), []);
    }

    #[test]
    fn no_snow_lies_around_what_stands_in_water() {
        let mut sim = made::sim(1, 1);
        sim.world.prepare(0, 0);
        let (p, world) = (IVec3::Y * (made::GROUND + 20), &mut sim.world);
        for block in [Block::Fence, Block::Slab, Block::Stairs] {
            world.set(p - IVec3::Y, Block::Stone);
            world.set(p, block);
            world.bury(p, 6);
            assert_eq!(world.buried(p), 6);
            world.wet(p);
            world.pile(p, 3);
            world.pile(p - IVec3::Y, 3);
            world.bury(p, 3);
            world.pile(world.floor_below(p + IVec3::Y * 3), 2);
            assert_eq!((world.buried(p), world.at(p + IVec3::Y)), (0, Some(Block::Air)), "{block:?}");
            world.dry(p);
            world.pile(world.floor_below(p + IVec3::Y * 3), 2);
            assert!(world.snow_at(p).is_some(), "{block:?}");
        }
    }

    #[test]
    fn warm_water_mixes_and_cools_slower_the_more_there_is() {
        assert_eq!(mixed((3.0, 0.0), (1.0, 40.0)), 10.0);
        assert_eq!(mixed((0.0, 5.0), (1.0, 40.0)), 40.0);
        assert!(cooled(2.0, false, 60.0) > cooled(1.0, false, 60.0));
        assert!(cooled(1.0, true, 60.0) < cooled(1.0, false, 60.0), "it melts the ice on it");
    }

    #[test]
    fn water_past_the_edge_is_frozen_in_place() {
        // As much goes over as did, in or out, though rivers always change a bit.
        for held in [2.0, -2.0, 0.0] {
            assert_eq!(past_edge(held, [50.0, 50.0], true), held);
            assert_eq!(past_edge(held, [50.0, 50.3], true), held);
        }
        // Behind a dam on this side it rises until no more comes in, and then goes back.
        let behind_dam = [50.5, 51.0, 51.5, 53.0].map(|level| past_edge(1.5, [50.0, level], true));
        assert!(behind_dam.is_sorted_by(|a, b| a > b), "{behind_dam:?}");
        assert!(behind_dam[0] == 1.5 && behind_dam[3] < -3.0, "{behind_dam:?}");
        // It all runs off where there's none.
        assert!(past_edge(0.0, [50.2, 50.0], false) > 0.0);
    }

    /// How much comes into a chunk down a river, as is known once a player who was there for long has left upstream.
    #[test]
    fn a_river_goes_on_as_it_was_when_a_player_left_upstream() {
        let mut sim = made::sim(1, 4);
        sim.animals.spawning = false;
        let tick = |sim: &mut Sim, z: i32, seconds: u32| {
            for _ in 0..seconds * TICK_RATE as u32 {
                (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
                sim.player.pos = Point::from(IVec3::new(made::river_x(z), 80, z).as_vec3());
                sim.tick(&Input::default());
            }
        };
        let row = -64;
        let below = ChunkPos::of_block(made::river_x(row), row - 1);
        let comes = |sim: &Sim| -> f32 {
            // The river winds, so it may be in either of two.
            let chunks = [-1, 0, 1].map(|x| ChunkPos::new(below.x + x, below.z));
            chunks.iter().filter_map(|pos| sim.world.borders.get(pos)).flat_map(|b| &b[2]).map(|c| c.flow).sum()
        };
        let leave = |sim: &mut Sim| {
            sim.world.prepare(made::river_x(20), 20);
            tick(sim, 20, 5);
            assert!(!sim.world.flow.near.contains(&below), "it's frozen by now");
            comes(sim)
        };
        // Until it's near again.
        let come_back = |sim: &mut Sim| {
            sim.world.prepare(made::river_x(-30), -30);
            while !sim.world.flow.near.contains(&below) {
                tick(sim, -30, 1);
            }
        };
        sim.world.prepare(made::river_x(-30), -30);
        tick(&mut sim, -30, 45);
        let before = leave(&mut sim);
        // Also if they only run by, and it doesn't fade if they do often. One of those times, a wave may just be passing.
        for (visits, seconds) in [(1, 1), (6, 5)] {
            let mut after = 0.0;
            for _ in 0..visits {
                come_back(&mut sim);
                tick(&mut sim, -30, seconds);
                after = leave(&mut sim);
            }
            let same = before > 1.0 && (after / before - 1.0).abs() < 0.1;
            assert!(same, "after {visits} times {seconds} s: {after} of {before}");
        }
        // They dam it right above there.
        come_back(&mut sim);
        for (x, y) in (180..=220).flat_map(|x| (45..=64).map(move |y| (x, y))) {
            sim.world.set(IVec3::new(x, y, row + 1), Block::Stone);
        }
        tick(&mut sim, -30, 10);
        let after = leave(&mut sim);
        assert!(after < 0.1 * before, "dammed: {after} of {before}");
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
}
