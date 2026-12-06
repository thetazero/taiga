//! Snow: when it falls, and where it ends up. How much lies on open, level ground is one number for
//! the whole world, `World::snow_cover`, in layers; chunks catch up with it one after another.

use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::noise::{hash01, noise};
use crate::{Block, DAY, World};
use glam::IVec3;
use std::collections::{HashMap, HashSet, VecDeque};

/// Layers per second, when it snows as hard as it can.
const SNOW_RATE: f32 = 0.6 * 24.0 / DAY as f32;
/// Layers that melt per second, per degree above freezing.
const MELT_RATE: f32 = 0.04 * 24.0 / DAY as f32;
/// The most that lies on open ground, in layers. Drifts get deeper.
const MAX_COVER: f32 = 12.0;
/// How far a chunk may lag behind the cover, in layers.
const LAG: f32 = 0.5;
const CHUNKS_PER_TICK: usize = 4;

/// Which way the wind blows.
const WIND: IVec3 = IVec3::X;
/// How much deeper snow gets 1, 2 and 3 blocks from a wall that stops the wind, and from any other.
const WINDWARD: [f32; 3] = [2.6, 2.0, 1.4];
const SHELTERED: [f32; 3] = [1.4, 1.15, 1.0];
/// Layers by which a drift gets higher than its wall, and how many blocks of wall make a difference.
const OVER_WALL: f32 = 2.0;
const WALL: i32 = 4;
/// The most layers on a tree's branches.
const ON_BRANCHES: i32 = 2;
/// How far snow blows in under trees.
const BLOWS_IN: i32 = 4;
/// Layers that a plank roof carries one block from what holds it up.
const ROOF_STRENGTH: f32 = 12.0;
/// The most layers by which snow that slid off a roof is higher than that next to it.
const STEEPEST: i32 = 5;
const MAX_SPAN: i32 = 6;

/// How far a fire melts snow, in blocks; within how far it melts all of it; and how many more layers
/// it leaves with each block from there.
const FIRE_MELTS: f32 = 5.5;
const FIRE_CLEARS: f32 = 2.5;
const FIRE_LEAVES: f32 = 4.0;
/// How far its heat gets, around corners, in blocks.
const FIRE_PATH: i32 = 9;
/// A fire melts a layer from each column in this many turns.
const FIRE_TURNS: u32 = 16;

const AROUND: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

/// A winter that's over.
#[derive(Clone, Copy)]
pub(crate) struct Winter {
    /// The age of grass when the last of the snow melted. It doesn't grow until then.
    pub thawed: f64,
    /// The deepest cover there was.
    pub deepest: f32,
}

/// How high each column reaches, in a chunk and `BLOWS_IN` around it: the highest y that isn't air.
pub(crate) struct Heights {
    origin: IVec3,
    heights: Vec<i32>,
}

impl Heights {
    const WIDTH: i32 = SIZE + 2 * BLOWS_IN;

    pub(crate) fn new(world: &World, pos: ChunkPos) -> Self {
        let origin = IVec3::new(pos.x * SIZE - BLOWS_IN, 0, pos.z * SIZE - BLOWS_IN);
        let heights = (0..Self::WIDTH)
            .flat_map(|x| (0..Self::WIDTH).map(move |z| (x, z)))
            .map(|(x, z)| world.highest(origin.x + x, origin.z + z))
            .collect();
        Self { origin, heights }
    }

    fn at(&self, p: IVec3) -> i32 {
        let p = p - self.origin;
        self.heights[(p.x * Self::WIDTH + p.z) as usize]
    }
}

/// Whether snow falls through or past it, to the ground, where it may bury it.
fn lets_snow_by(block: Block) -> bool {
    // Birches and larches are bare by the time there's much of it.
    matches!(block, Block::Air | Block::Sticks) || block.is_shed() || block.is_tall_grass() || block.stands_in_snow()
}

impl World {
    /// Layers of snow around something that stands in it.
    pub fn buried(&self, p: IVec3) -> u8 {
        if !self.at(p).is_some_and(Block::stands_in_snow) {
            return 0;
        }
        let chunk = self.buried.get(&ChunkPos::of_block(p.x, p.z));
        chunk.and_then(|b| b.get(&p)).copied().unwrap_or(0)
    }

    /// All of those in a chunk.
    pub fn buried_in(&self, pos: ChunkPos) -> HashMap<IVec3, u8> {
        self.buried.get(&pos).cloned().unwrap_or_default()
    }

    /// Set how many layers lie around something.
    pub(crate) fn bury(&mut self, p: IVec3, layers: u8) {
        let pos = ChunkPos::of_block(p.x, p.z);
        if layers > 0 {
            self.buried.entry(pos).or_default().insert(p, layers);
        } else if let Some(chunk) = self.buried.get_mut(&pos) {
            chunk.remove(&p);
        }
    }

    /// The snow in a cell, whether or not something stands in it: layers, and whether they're packed.
    pub fn snow_at(&self, p: IVec3) -> Option<(u8, bool)> {
        let buried = self.buried(p);
        if buried > 0 { Some((buried, false)) } else { self.at(p)?.lying_snow() }
    }

    fn set_layers(&mut self, p: IVec3, layers: u8, packed: bool) {
        if self.at(p).is_some_and(Block::stands_in_snow) {
            self.bury(p, layers);
        } else {
            self.set_snow(p, Block::of_snow(layers, packed));
        }
    }

    /// What's left in a cell when what stands in it is taken away.
    pub(crate) fn left_without(&self, p: IVec3) -> Block {
        Block::of_snow(self.buried(p), false)
    }

    /// Loose snow on top of something that can't carry it, like a door that was opened, falls past it.
    pub(crate) fn sink(&mut self, x: i32, z: i32) {
        let top = IVec3::new(x, self.highest(x, z), z);
        let under = self.under_snow(top);
        let lying: Vec<_> = (under.y + 1..=top.y).map(|y| IVec3::new(x, y, z)).collect();
        // What's been built of snow stays.
        let loose = lying.iter().all(|&p| self.snow_at(p).is_some_and(|(_, packed)| !packed));
        if lying.is_empty() || !loose || !self.at(under).is_some_and(Block::stands_in_snow) {
            return;
        }
        let layers = self.snow_on(under);
        for p in lying {
            self.set_layers(p, 0, false);
        }
        self.pile(IVec3::new(x, self.highest(x, z), z), layers);
    }

    /// The highest y in a column that isn't air, or anything else that snow falls past or buries.
    fn highest(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.chunk(ChunkPos::of_block(x, z)) else { return 0 };
        let (in_x, in_z) = (x.rem_euclid(SIZE), z.rem_euclid(SIZE));
        let stops = |y: i32| {
            let block = chunk.get(in_x, y, in_z);
            !lets_snow_by(block) || (block.stands_in_snow() && self.buried(IVec3::new(x, y, z)) > 0)
        };
        (0..HEIGHT).rev().find(|&y| stops(y)).unwrap_or(0)
    }

    /// What the snow in a column lies on, if `top` is the top of the snow.
    fn under_snow(&self, mut top: IVec3) -> IVec3 {
        for _ in 0..6 {
            if self.snow_at(top).is_none() {
                break;
            }
            top.y -= 1;
        }
        top
    }

    /// Layers of snow lying on a block.
    fn snow_on(&self, p: IVec3) -> i32 {
        (1..8).map_while(|dy| self.snow_at(p + IVec3::Y * dy)).map(|(layers, _)| i32::from(layers)).sum()
    }

    /// Whether the player put this block here.
    pub(crate) fn is_placed(&self, p: IVec3) -> bool {
        let changes = self.changes.get(&ChunkPos::of_block(p.x, p.z));
        changes.and_then(|c| c.get(&p)).is_some_and(|b| b.is_solid() && !b.is_snow())
    }

    /// Snow falls, or melts, at a temperature.
    pub(crate) fn change_snow(&mut self, snowfall: f32, temperature: f32, dt: f32) {
        let melts = if snowfall > 0.0 { 0.0 } else { temperature.max(0.0) * MELT_RATE };
        self.snow_cover = (self.snow_cover + (snowfall * SNOW_RATE - melts) * dt).clamp(0.0, MAX_COVER);
        self.deepest_snow = self.deepest_snow.max(self.snow_cover);
        if self.snow_cover == 0.0 {
            if self.has_snow() {
                self.last_winter = Some(Winter { thawed: self.grass_age, deepest: self.deepest_snow });
            }
            self.deepest_snow = 0.0;
        }
    }

    /// Whether snow has fallen that hasn't all melted yet.
    pub(crate) fn has_snow(&self) -> bool {
        self.deepest_snow >= LAG
    }

    /// Whether a chunk has had none of this winter's snow yet.
    fn missed_winter(&self, pos: ChunkPos) -> bool {
        self.has_snow() && self.snowed.get(&pos).is_none_or(|&cover| cover == 0.0)
    }

    fn snow_lag(&self, pos: ChunkPos) -> f32 {
        self.snow_cover - self.snowed.get(&pos).copied().unwrap_or(0.0)
    }

    /// Whether a chunk has the snow it should have.
    pub fn is_snowed(&self, pos: ChunkPos) -> bool {
        !self.missed_winter(pos) && self.snow_lag(pos).abs() < LAG * 1.5
    }

    /// Whether all the chunks around one are loaded.
    pub(crate) fn is_surrounded(&self, pos: ChunkPos) -> bool {
        (-1..=1).all(|x| (-1..=1).all(|z| self.chunks.contains_key(&ChunkPos::new(pos.x + x, pos.z + z))))
    }

    /// Let chunks catch up with the cover, the nearest first.
    pub(crate) fn settle_snow(&mut self, center: ChunkPos) {
        let late = |pos: &ChunkPos| {
            let lag = self.snow_lag(*pos);
            let late = lag.abs() >= LAG || (lag < 0.0 && self.snow_cover == 0.0) || self.missed_winter(*pos);
            // It falls on the grass that's there.
            late && self.is_grown(*pos)
        };
        let mut late: Vec<_> = self.chunks.keys().copied().filter(late).collect();
        late.sort_unstable_by_key(|pos| pos.distance_squared(center));
        let now: Vec<_> = late.into_iter().filter(|pos| self.is_surrounded(*pos)).take(CHUNKS_PER_TICK).collect();
        for pos in now {
            // Whatever was buried stays so, even if the snow isn't as deep anymore.
            if self.missed_winter(pos) && self.deepest_snow > self.snow_cover {
                self.settle(pos, self.deepest_snow);
            }
            self.settle(pos, self.snow_cover);
        }
    }

    /// Change a chunk's snow to what it is at a cover of `after`.
    fn settle(&mut self, pos: ChunkPos, after: f32) {
        let before = self.snowed.insert(pos, after).unwrap_or(0.0);
        let touched = self.changes.contains_key(&pos);
        if touched {
            for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
                self.sink(pos.x * SIZE + x, pos.z * SIZE + z);
            }
        }
        let heights = Heights::new(self, pos);
        for x in pos.x * SIZE..(pos.x + 1) * SIZE {
            for z in pos.z * SIZE..(pos.z + 1) * SIZE {
                let top = IVec3::new(x, heights.at(IVec3::new(x, 0, z)), z);
                let uneven = self.unevenness(x, z);
                let added = |factor: f32, most: i32| {
                    let depth = |cover: f32| ((cover * factor + uneven) as i32).min(most);
                    depth(after) - depth(before)
                };
                let under = self.under_snow(top);
                let Some(block) = self.at(under) else { continue };
                if block.is_leaves() && !self.is_placed(under) {
                    self.pile(top, added(0.35, ON_BRANCHES));
                    let mut ground = under;
                    while ground.y > 0
                        && self.snow_at(ground).is_none()
                        && self.at(ground).is_some_and(|b| lets_snow_by(b) || b.is_leaves())
                    {
                        ground.y -= 1;
                    }
                    let factor = self.blown_in(ground, &heights);
                    if self.at(ground).is_some_and(Block::is_log) {
                        self.pile(ground, added(factor.min(0.35), ON_BRANCHES));
                    } else if factor > 0.0 {
                        self.pile(ground, added(factor, i32::MAX));
                    }
                } else if block == Block::RockSalt || (block.is_log() && !self.is_placed(under)) {
                    // Hardly any stays on salt, dead trees and fallen logs.
                    self.pile(top, added(0.35, ON_BRANCHES));
                } else if block.is_solid() {
                    let depth = |cover: f32| (self.drift(under, cover) + uneven) as i32;
                    let layers = depth(after) - depth(before);
                    if layers > 0 && touched && self.is_placed(under) {
                        for _ in 0..layers {
                            let mut to = self.slide(under);
                            if to != under {
                                to = self.spread(to);
                            }
                            let top = IVec3::new(to.x, self.highest(to.x, to.z), to.z);
                            self.pile(top, 1);
                            if ChunkPos::of_block(to.x, to.z) != pos {
                                self.log_change(to, false);
                            }
                        }
                    } else {
                        self.pile(top, layers);
                    }
                }
            }
        }
        if touched {
            self.collapse_roofs(pos);
        }
        if after == 0.0 {
            // There's room for grass again.
            self.grown.insert(pos, f64::NEG_INFINITY);
        }
        // One for all of it: the middle, as chunks around it needn't be drawn anew.
        self.log_change(IVec3::new(pos.x * SIZE + SIZE / 2, 0, pos.z * SIZE + SIZE / 2), false);
    }

    /// What's added to the depth of snow in a column, in layers, so that they spread in patches.
    fn unevenness(&self, x: i32, z: i32) -> f32 {
        (0.5 + 0.5 * noise(self.seed() ^ 0x1CE, x as f32 / 6.0, z as f32 / 6.0)).clamp(0.0, 0.99)
    }

    /// Whether any snow lies on ground without a roof, at a cover.
    pub(crate) fn snow_reaches(&self, ground: IVec3, cover: f32, heights: &Heights) -> bool {
        let under_trees = heights.at(ground) > ground.y;
        let factor = if under_trees { self.blown_in(ground, heights) } else { 1.0 };
        factor > 0.0 && cover * factor + self.unevenness(ground.x, ground.z) >= 1.0
    }

    /// How deep snow gets on a block, in layers, with walls around it. Drifts hardly get higher than
    /// what they're against.
    fn drift(&self, under: IVec3, cover: f32) -> f32 {
        let wall = |p: IVec3| {
            self.at(p).is_some_and(|b| {
                let tree = b.is_leaves() || b.is_log();
                // An open gate too: drifts don't depend on whether it's open when they're added to, or melt.
                (b.is_solid() && !b.is_snow() && (!tree || self.is_placed(p))) || b == Block::OpenGate
            })
        };
        let fenced = |p: IVec3| self.at(p + IVec3::Y).is_some_and(Block::in_fence);
        if fenced(under) {
            // Between what's on either side, so that there's no ridge or trench along a fence.
            let beside = AROUND.map(|side| under + side).into_iter().filter(|&p| !fenced(p));
            let drifts: Vec<_> = beside.map(|p| self.drift(p, cover)).collect();
            return if drifts.is_empty() { cover } else { drifts.iter().sum::<f32>() / drifts.len() as f32 };
        }
        let mut deepest = cover;
        for side in AROUND {
            let factors = if side == WIND { WINDWARD } else { SHELTERED };
            for (i, factor) in factors.into_iter().enumerate() {
                let p = under + side * (i as i32 + 1);
                if wall(p + IVec3::Y) {
                    if wall(p + IVec3::Y * 2) || fenced(p) {
                        let height = (1..=WALL).take_while(|&y| wall(p + IVec3::Y * y)).count();
                        deepest = deepest.max((cover * factor).min(height as f32 * 8.0 + OVER_WALL));
                    }
                    break;
                }
            }
        }
        deepest
    }

    /// How much of the snow gets to ground under trees, from the side.
    fn blown_in(&self, ground: IVec3, heights: &Heights) -> f32 {
        let mut most = 0.0f32;
        for side in AROUND {
            for i in 1..=BLOWS_IN {
                let p = ground + side * i + IVec3::Y * 2;
                if heights.at(p) < p.y {
                    most = most.max(0.95 - 0.15 * i as f32);
                    break;
                }
                if self.at(p).is_none_or(|b| b.is_solid() && !b.is_leaves()) {
                    break;
                }
            }
        }
        most
    }

    /// Where a layer that falls on a roof block ends up: steep roofs shed it.
    fn slide(&self, mut p: IVec3) -> IVec3 {
        let base = |p: IVec3| self.under_snow(IVec3::new(p.x, self.highest(p.x, p.z), p.z));
        for _ in 0..24 {
            // A bit sticks.
            if !self.is_placed(p) || self.snow_on(p) == 0 {
                break;
            }
            let around = AROUND.map(|side| base(p + side));
            let step = |n: &IVec3, up: i32| self.is_placed(*n) && (1..=2).contains(&((n.y - p.y) * up));
            let next = around.iter().find(|n| step(n, -1)).or_else(|| {
                // The eaves: below a slope, and over the edge.
                let below_slope = around.iter().any(|n| step(n, 1));
                around.iter().filter(|n| below_slope && n.y < p.y).min_by_key(|n| n.y)
            });
            let Some(&next) = next else { break };
            p = next;
        }
        p
    }

    /// Where a layer that slid down here ends up: it spreads, rather than make a tower.
    fn spread(&self, mut p: IVec3) -> IVec3 {
        let column = |p: IVec3| {
            let top = IVec3::new(p.x, self.highest(p.x, p.z), p.z);
            let under = self.under_snow(top);
            (under.y * 8 + self.snow_on(under), under)
        };
        for _ in 0..12 {
            let (lowest, next) = AROUND.map(|side| column(p + side)).into_iter().min_by_key(|c| c.0).expect("four");
            if lowest > column(p).0 - STEEPEST || self.at(next).is_none_or(|b| !b.is_solid()) {
                break;
            }
            p = next;
        }
        p
    }

    /// Add layers on top of a block, or of the snow there, or take them away.
    pub(crate) fn pile(&mut self, mut top: IVec3, layers: i32) {
        for _ in 0..layers.abs() {
            let Some(block) = self.at(top) else { return };
            if let Some(n) = block.snowy_grass() {
                self.set_snow(top, Block::of_snowy_grass(if layers < 0 { n - 1 } else { n + 1 }));
                top.y -= i32::from(layers < 0 && n == 1);
                continue;
            }
            match self.snow_at(top) {
                // What's been built of snow stays.
                Some((8, true)) if layers < 0 => return,
                Some((n, packed)) if layers < 0 => {
                    self.set_layers(top, n - 1, packed);
                    top.y -= i32::from(n == 1);
                }
                _ if layers < 0 => return,
                // Fresh snow hides a trail.
                Some((n, _)) if n < 8 => {
                    self.set_layers(top, n + 1, false);
                    if self.at(top + IVec3::Y) == Some(Block::Sticks) {
                        self.set_snow(top + IVec3::Y, Block::Air);
                    }
                }
                snow => {
                    top.y += 1;
                    let carries = block.is_solid() || snow.is_some();
                    let Some(was) = self.at(top).filter(|&b| carries && lets_snow_by(b) && !b.is_leaves()) else {
                        return;
                    };
                    if was.stands_in_snow() {
                        self.bury(top, 1);
                        continue;
                    }
                    self.set_snow(top, was.snowed_on());
                    // The top of grass that's left standing won't grow again, so it's saved along with the snow.
                    let above = top + IVec3::Y;
                    if let Some(grass) = self.at(above).filter(|b| b.is_grass_top()) {
                        self.set_snow(above, grass);
                    }
                }
            }
        }
    }

    /// A fire melts some of the snow near it, where its heat gets through the air. Snow only melts from the
    /// top, so a closed snow cave stays. Columns take turns.
    pub(crate) fn melt_near(&mut self, fire: IVec3, turn: u32) {
        let mut seen = HashSet::from([fire]);
        let mut queue = VecDeque::from([(fire, 0)]);
        let mut tops = HashSet::new();
        while let Some((p, distance)) = queue.pop_front() {
            let top = if self.snow_at(p).is_some() { p } else { p - IVec3::Y };
            if self.snow_at(top + IVec3::Y).is_none() {
                tops.insert(top);
            }
            if distance == FIRE_PATH {
                continue;
            }
            for next in AROUND.into_iter().chain([IVec3::Y, IVec3::NEG_Y]).map(|side| p + side) {
                let near = next.as_vec3().distance(fire.as_vec3()) <= FIRE_MELTS + 1.0;
                let open = |b: Block| !b.is_opaque();
                if near && self.at(next).is_some_and(open) && seen.insert(next) {
                    queue.push_back((next, distance + 1));
                }
            }
        }
        for top in tops {
            let its_turn = (hash01(self.seed() ^ 0xF1, top.x, top.z) * FIRE_TURNS as f32) as u32;
            // What's been built of snow stays.
            if its_turn != turn % FIRE_TURNS || self.snow_at(top).is_none_or(|snow| snow == (8, true)) {
                continue;
            }
            let under = self.under_snow(top);
            let distance = (under + IVec3::Y).as_vec3().distance(fire.as_vec3());
            let leaves = ((distance - FIRE_CLEARS) * FIRE_LEAVES).max(0.0).ceil() as i32;
            if distance <= FIRE_MELTS && self.snow_on(under) > leaves {
                self.keep_changes(ChunkPos::of_block(top.x, top.z));
                let before = self.at(top);
                self.pile(top, -1);
                let relit = before.zip(self.at(top)).is_some_and(|(before, now)| before.lit_differently(now));
                self.log_change(top, relit);
            }
        }
    }

    /// How close a block is to giving way under snow; it does at 1.
    pub fn roof_strain(&self, p: IVec3) -> f32 {
        let load = self.snow_on(p);
        let held_up = |p: IVec3| self.at(p - IVec3::Y).is_none_or(Block::is_solid);
        if load == 0 || held_up(p) || !self.is_placed(p) {
            return 0.0;
        }
        let strength = match self.at(p) {
            Some(b) if b.is_log() => 1.5,
            Some(Block::Planks | Block::Stone) => 1.0,
            _ => 0.7,
        };
        // How far it is along the roof to something that holds it up.
        let mut seen = HashSet::from([p]);
        let mut queue = VecDeque::from([(p, 0)]);
        let mut span = MAX_SPAN;
        while let Some((q, distance)) = queue.pop_front() {
            if distance >= MAX_SPAN {
                break;
            }
            if held_up(q) {
                span = distance;
                break;
            }
            for next in AROUND.map(|side| q + side) {
                if self.at(next).is_some_and(|b| b.is_solid() && !b.is_snow()) && seen.insert(next) {
                    queue.push_back((next, distance + 1));
                }
            }
        }
        (load * span) as f32 / (ROOF_STRENGTH * strength)
    }

    fn collapse_roofs(&mut self, pos: ChunkPos) {
        let inside = |p: &&IVec3| ChunkPos::of_block(p.x, p.z) == pos;
        let placed: Vec<_> = self.changes[&pos].keys().filter(inside).copied().collect();
        // Decided before any fall, so that the order makes no difference.
        let failing: Vec<_> = placed.into_iter().filter(|&p| self.roof_strain(p) >= 1.0).collect();
        for p in failing {
            let load = self.snow_on(p);
            let mut above = p + IVec3::Y;
            while self.snow_at(above).is_some() {
                if self.at(above).is_some_and(Block::is_snow) {
                    self.set(above, Block::Air);
                } else {
                    self.bury(above, 0);
                }
                above.y += 1;
            }
            self.set(p, Block::Air);
            let mut floor = p - IVec3::Y;
            while floor.y > 0 && self.snow_at(floor).is_none() && self.at(floor).is_some_and(lets_snow_by) {
                floor.y -= 1;
            }
            self.pile(floor, load);
        }
    }
}
