//! Snow: where it falls, and where it ends up. It falls and melts in the chunks that are loaded, by the
//! weather there. Those that weren't loaded catch up once they are, because weather follows from the time.

use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::climate::{Local, YEAR};
use crate::hash::{HashMap, HashSet};
use crate::heat::Room;
use crate::noise::{hash, hash01, noise_over};
use crate::{Block, DAY, TICK, TICK_RATE, Weather, World};
use glam::{IVec3, Vec3};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Layers per second, when it snows as hard as it can.
const SNOW_RATE: f32 = 0.6 * 24.0 / DAY as f32;
/// Layers that melt per second, per degree above freezing.
const MELT_RATE: f32 = 0.04 * 24.0 / DAY as f32;
/// How much of the snow settles per second. The deeper it is, the more, so it only gets as deep as what falls
/// makes up for.
const SETTLE_RATE: f32 = 0.4 / DAY as f32;
/// The most that lies on open ground, in layers. It hardly ever gets there. Drifts get deeper.
pub const MAX_COVER: f32 = 16.0;
/// Ticks between a chunk's turns to get snow, or for it to melt there. They're not all at once.
const TURN: u32 = 30 * TICK_RATE as u32;
/// Chunks in a square this wide have their turns within `GROUP_TURN` ticks, and what changed is logged after
/// that. So most of them are drawn anew once, rather than each time that one next to them changes.
const GROUP: i32 = 4;
const GROUP_TURN: u32 = 20;
const _: () = assert!(TURN.is_multiple_of(GROUP_TURN) && (GROUP * GROUP) as u32 <= GROUP_TURN);
/// Seconds between the times that past weather is looked at.
const PAST_STEP: f64 = 60.0;
/// More layers than lie anywhere, even in drifts.
const ALL_LAYERS: f32 = 40.0;
/// How many chunks catch up at a time, unless the first ones take too long.
const CATCH_UP: usize = 2;
const CATCH_UP_TIME: Duration = Duration::from_millis(3);

/// Which way the wind blows.
const WIND: IVec3 = IVec3::X;
/// How much deeper snow gets 1, 2 and 3 blocks from a wall that stops the wind, and from any other.
const WINDWARD: [f32; 3] = [2.6, 2.0, 1.4];
const SHELTERED: [f32; 3] = [1.4, 1.15, 1.0];
/// Layers by which a drift gets higher than its wall, and how many blocks of wall make a difference.
const OVER_WALL: f32 = 2.0;
const WALL: i32 = 4;
/// The most layers on a tree's branches.
const ON_BRANCHES: f32 = 2.0;
/// And on what was built but is only a block wide, like the top of a wall or a post: wind blows the rest off.
const ON_NARROW: f32 = 3.0;
/// How far snow blows in under trees.
const BLOWS_IN: i32 = 4;
/// How much of it blows in under a roof, 1, 2 and 3 blocks from the open.
const UNDER_ROOFS: [f32; 3] = [0.7, 0.45, 0.2];
/// How far from an opening that goes in at least that far there are no drifts, as wind blows in and out.
const WINDSWEPT: i32 = 3;
/// The most layers by which snow that slid off a roof is higher than that next to it.
pub(crate) const STEEPEST: i32 = 5;

/// How far a fire melts snow, in blocks; within how far it melts all of it; and how many more layers
/// it leaves with each block from there.
const FIRE_MELTS: f32 = 5.5;
const FIRE_CLEARS: f32 = 2.5;
const FIRE_LEAVES: f32 = 4.0;
/// How far its heat gets, around corners, in blocks.
const FIRE_PATH: i32 = 9;
/// A fire melts a layer from each column in this many turns.
const FIRE_TURNS: u32 = 16;

/// Layers of snow that fall per second on open ground, or melt if it's negative.
pub(crate) fn rate(here: &Local) -> f32 {
    here.snowfall * SNOW_RATE - here.temperature.max(0.0) * MELT_RATE
}

/// Layers of snow on open ground after some seconds of this weather.
pub(crate) fn settled(cover: f32, here: &Local, seconds: f32) -> f32 {
    (cover * (1.0 - SETTLE_RATE * seconds) + rate(here) * seconds).clamp(0.0, MAX_COVER)
}

/// The weather up to some time, for as long as it still matters to snow.
pub struct Past {
    /// Oldest first.
    pub(crate) weather: Vec<Weather>,
    /// Seconds between them.
    pub(crate) step: f32,
}

/// What to do to snow: how much of it to keep, then how many layers to add, or melt if it's negative.
#[derive(Clone, Copy)]
struct Spell {
    keep: f32,
    change: f32,
}

impl Past {
    /// The last year, even if the world is younger. Hardly any older snow is left, however much there was.
    pub fn new(seed: u32, time: f64) -> Self {
        Self::since(seed, time - YEAR, time)
    }

    pub(crate) fn since(seed: u32, from: f64, time: f64) -> Self {
        let from = from.max(time - YEAR);
        let steps = ((time - from) / PAST_STEP).ceil().max(0.0);
        let step = if steps > 0.0 { (time - from) / steps } else { 0.0 };
        let weather = (0..steps as u32).map(|i| Weather::new(seed, from + (f64::from(i) + 0.5) * step)).collect();
        Self { weather, step: step as f32 }
    }

    /// How many layers fell, or melted if it's negative, in each step.
    fn changes(&self, p: Vec3) -> impl Iterator<Item = f32> {
        self.weather.iter().map(move |w| rate(&w.at(p)) * self.step)
    }

    /// How much of the snow doesn't settle in a step.
    pub(crate) fn keep(&self) -> f32 {
        1.0 - SETTLE_RATE * self.step
    }

    /// Layers of snow on open ground by now, if there were none at first.
    pub fn cover(&self, p: Vec3) -> f32 {
        let keep = self.keep();
        self.changes(p).fold(0.0, |cover, change| (cover * keep + change).clamp(0.0, MAX_COVER))
    }

    /// What to do, in turn, to snow that was there at first.
    fn spells(&self, p: Vec3) -> Vec<Spell> {
        let keep = self.keep();
        let mut spells: Vec<Spell> = Vec::new();
        for change in self.changes(p) {
            match spells.last_mut().filter(|last| last.change * change >= 0.0) {
                Some(last) => {
                    last.keep *= keep;
                    last.change = (last.change * keep + change).clamp(-ALL_LAYERS, MAX_COVER);
                }
                None => spells.push(Spell { keep, change }),
            }
            // It all melted, so nothing before that matters.
            if spells.last().is_some_and(|last| last.change == -ALL_LAYERS) {
                spells.drain(..spells.len() - 1);
            }
        }
        spells
    }
}

/// How high the step of what has one is, in layers: where those in their cell begin.
const LOWER_STEP: u8 = 4;

const AROUND: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

/// How high each column reaches, in a chunk and `MARGIN` around it: the highest y that isn't air.
struct Heights {
    origin: IVec3,
    heights: Vec<i32>,
}

impl Heights {
    const MARGIN: i32 = BLOWS_IN + UNDER_ROOFS.len() as i32;
    const WIDTH: i32 = SIZE + 2 * Self::MARGIN;

    fn new(world: &World, pos: ChunkPos) -> Self {
        let origin = IVec3::new(pos.x * SIZE - Self::MARGIN, 0, pos.z * SIZE - Self::MARGIN);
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
    (matches!(block, Block::Air | Block::Sticks) || block.is_shed() || block.is_tall_grass() || block.stands_in_snow())
        && !block.has_step()
}

/// Ground under a roof, near enough to the open for snow to blow in.
struct Inside {
    floor: IVec3,
    /// How much of the snow gets there.
    share: f32,
    /// Whether there's a closed door in between, so that none does. What's there still melts.
    shut: bool,
}

impl World {
    /// How many layers high the snow is around something that stands in it.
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

    /// Set how many layers high the snow is around something.
    pub(crate) fn bury(&mut self, p: IVec3, layers: u8) {
        let layers = match layers {
            // The first is on the step, and so is the last.
            1..LOWER_STEP if self.has_step(p) => LOWER_STEP + 1,
            LOWER_STEP if self.has_step(p) => 0,
            layers => layers,
        };
        let pos = ChunkPos::of_block(p.x, p.z);
        if layers > 0 {
            self.buried.entry(pos).or_default().insert(p, layers);
        } else if let Some(chunk) = self.buried.get_mut(&pos) {
            chunk.remove(&p);
        }
        self.unsettle(p);
    }

    /// Whether snow can lie on top of a cell.
    fn carries_snow(&self, p: IVec3) -> bool {
        match (self.snow_at(p), self.at(p)) {
            (Some((layers, _)), _) => layers == 8,
            (None, Some(block)) => block.is_ice() || (block.is_solid() && !block.stands_in_snow()),
            (None, None) => true,
        }
    }

    /// Whether there's snow in a cell with nothing right under it. Full blocks of it may hang on to others, as
    /// over a tunnel, and fall like anything that's built.
    fn floats(&self, p: IVec3) -> bool {
        let lies = self.snow_at(p).is_some() && !self.has_step(p);
        let full = self.at(p).is_some_and(|b| b.snow().is_some_and(|s| s.0 == 8));
        lies && !full && !self.carries_snow(p - IVec3::Y)
    }

    /// A cell changed, so the snow in it or on it may have to fall.
    pub(crate) fn unsettle(&mut self, p: IVec3) {
        for p in [p, p + IVec3::Y] {
            if self.floats(p) {
                self.unsettled.insert(p);
            }
        }
    }

    /// Have the snow fall that has nothing under it.
    pub(crate) fn settle_snow(&mut self) {
        // What falls may be under more of it.
        for _ in 0..HEIGHT {
            if self.unsettled.is_empty() {
                break;
            }
            let mut cells: Vec<_> = std::mem::take(&mut self.unsettled).into_iter().collect();
            cells.sort_unstable_by_key(|p| (p.y, p.x, p.z));
            for p in cells {
                if self.floats(p) {
                    self.drop_layers(p);
                }
            }
        }
    }

    /// Have the snow in a cell fall.
    fn drop_layers(&mut self, p: IVec3) {
        let Some((layers, _)) = self.snow_at(p) else { return };
        let on_snow = self.snow_at(p - IVec3::Y).is_some();
        if self.buried(p) > 0 {
            self.bury(p, 0);
        } else {
            self.set_snow(p, Block::Air);
        }
        self.log_change(p, true);
        if on_snow {
            // It just sinks.
            self.pile(p - IVec3::Y, i32::from(layers));
            self.log_change(p - IVec3::Y, true);
        } else {
            self.pile_below(p, i32::from(layers));
        }
    }

    /// The same in all of a chunk, as in worlds where some was left floating.
    fn settle_chunk(&mut self, pos: ChunkPos) {
        let Some(chunk) = self.chunks.get(&pos).cloned() else { return };
        let mut lying: Vec<IVec3> = self.buried_in(pos).into_keys().collect();
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            let column = chunk.column(x, z).iter().enumerate().filter(|(_, b)| b.lying_snow().is_some());
            lying.extend(column.map(|(y, _)| IVec3::new(pos.x * SIZE + x, y as i32, pos.z * SIZE + z)));
        }
        lying.retain(|&p| self.floats(p));
        self.unsettled.extend(lying);
        self.settle_snow();
    }

    /// The snow in a cell, whether or not something stands in it: layers, and whether they're packed.
    pub fn snow_at(&self, p: IVec3) -> Option<(u8, bool)> {
        let buried = self.buried(p);
        if buried > 0 { Some((buried, false)) } else { self.at(p)?.lying_snow() }
    }

    fn has_step(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(Block::has_step)
    }

    /// The same, without counting the step of what has one.
    pub(crate) fn layers_at(&self, p: IVec3) -> Option<(u8, bool)> {
        let (layers, packed) = self.snow_at(p)?;
        Some((if self.has_step(p) { layers.saturating_sub(LOWER_STEP) } else { layers }, packed))
    }

    /// The loose snow under someone's feet, and how many layers it is.
    pub(crate) fn snow_underfoot(&self, feet: Vec3) -> Option<(IVec3, u8)> {
        [feet, feet - Vec3::Y * 0.1].into_iter().find_map(|p| {
            let p = p.floor().as_ivec3();
            let (layers, packed) = self.layers_at(p)?;
            (!packed).then_some((p, layers))
        })
    }

    /// Pack loose snow that was walked on by someone who sinks this many layers deeper than usual.
    pub(crate) fn pack_snow(&mut self, p: IVec3, sinks: u8) {
        if let Some((layers, false)) = self.at(p).and_then(Block::snow)
            && !self.at(p + IVec3::Y).is_some_and(Block::is_snow)
        {
            self.set(p, Block::of_snow(crate::block::trodden(layers, sinks), true));
        }
    }

    /// Press loose snow down by a layer.
    pub(crate) fn press_snow(&mut self, p: IVec3) {
        let buried = self.buried(p);
        if buried > 0 {
            self.keep_changes(ChunkPos::of_block(p.x, p.z));
            self.bury(p, buried - 1);
            self.log_change(p, false);
        } else if let Some((layers, false)) = self.at(p).and_then(Block::lying_snow) {
            self.set(p, Block::of_snow(layers - 1, false));
        }
    }

    /// The snow that's in a cell along with what it lies on, as on a step, isn't on top of what's below.
    fn covering(&self, p: IVec3) -> Option<(u8, bool)> {
        self.snow_at(p).filter(|_| !self.has_step(p))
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
        Block::of_snow(self.layers_at(p).filter(|_| self.buried(p) > 0).map_or(0, |s| s.0), false)
    }

    /// Loose snow on top of something that can't carry it, like a door that was opened, falls past it.
    pub(crate) fn sink(&mut self, x: i32, z: i32) {
        let top = IVec3::new(x, self.highest(x, z), z);
        let under = self.under_snow(top);
        let lying: Vec<_> = (under.y + 1..=top.y).map(|y| IVec3::new(x, y, z)).collect();
        // What's been built of snow stays.
        let loose = lying.iter().all(|&p| self.snow_at(p).is_some_and(|(_, packed)| !packed));
        let full = self.has_step(under) && self.buried(under) == 8;
        if lying.is_empty() || !loose || full || !self.at(under).is_some_and(Block::stands_in_snow) {
            return;
        }
        let layers = self.snow_above(under);
        for p in lying {
            self.set_layers(p, 0, false);
        }
        self.pile(IVec3::new(x, self.highest(x, z), z), layers);
    }

    /// The highest y in a column that isn't air, or anything else that snow falls past or buries.
    fn highest(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.chunk(ChunkPos::of_block(x, z)) else { return 0 };
        let stops = |(y, &block): (usize, &Block)| {
            // Most of it is air.
            block != Block::Air
                && (!lets_snow_by(block) || (block.stands_in_snow() && self.buried(IVec3::new(x, y as i32, z)) > 0))
        };
        let mut down = chunk.column(x.rem_euclid(SIZE), z.rem_euclid(SIZE)).iter().enumerate().rev();
        down.find(|&at| stops(at)).map_or(0, |(y, _)| y as i32)
    }

    /// What the snow in a column lies on, if `top` is the top of the snow.
    fn under_snow(&self, mut top: IVec3) -> IVec3 {
        for _ in 0..6 {
            if self.covering(top).is_none() {
                break;
            }
            top.y -= 1;
        }
        top
    }

    /// Layers of snow lying on a block.
    pub(crate) fn snow_on(&self, p: IVec3) -> i32 {
        let on_step = self.layers_at(p).filter(|_| self.has_step(p)).map_or(0, |s| s.0);
        i32::from(on_step) + self.snow_above(p)
    }

    /// Those that are in the cells above it.
    fn snow_above(&self, p: IVec3) -> i32 {
        (1..8).map_while(|dy| self.covering(p + IVec3::Y * dy)).map(|(layers, _)| i32::from(layers)).sum()
    }

    /// Whether the player put this block here.
    pub(crate) fn is_placed(&self, p: IVec3) -> bool {
        let changes = self.changes.get(&ChunkPos::of_block(p.x, p.z));
        changes.and_then(|c| c.get(&p)).is_some_and(|&b| b.is_solid() && !b.is_snow() && !self.has_grown(p, b))
    }

    /// Whether all the chunks around one are loaded.
    pub(crate) fn is_surrounded(&self, pos: ChunkPos) -> bool {
        (-1..=1).all(|x| (-1..=1).all(|z| self.chunks.contains_key(&ChunkPos::new(pos.x + x, pos.z + z))))
    }

    /// The time in ticks. It goes on where it was when a world is loaded, or else the same columns would get more each time.
    fn snow_tick(&self) -> u32 {
        (self.time * f64::from(TICK_RATE)).round() as u32
    }

    /// Snow falls and melts.
    pub(crate) fn change_snow(&mut self, weather: &Weather) {
        let tick = self.snow_tick();
        if tick.is_multiple_of(GROUP_TURN) {
            for (pos, (blocks, buried)) in std::mem::take(&mut self.before_snow) {
                self.log_changes_since(pos, &blocks, &buried);
            }
        }
        let seed = self.seed();
        let turn = |p: &ChunkPos| {
            let group = hash(seed, p.x.div_euclid(GROUP), p.z.div_euclid(GROUP)) % (TURN / GROUP_TURN);
            group * GROUP_TURN + (p.x.rem_euclid(GROUP) * GROUP + p.z.rem_euclid(GROUP)) as u32
        };
        let now: Vec<_> = self
            .chunks
            .keys()
            .copied()
            .filter(|p| turn(p) == tick % TURN)
            .filter(|p| self.caught_up.contains(p))
            .collect();
        for pos in now {
            if !self.is_surrounded(pos) {
                self.fall_behind(pos);
                continue;
            }
            let seconds = TURN as f32 * TICK;
            let over_water = Vec3::new(
                (pos.x * SIZE + SIZE / 2) as f32,
                self.chunks[&pos].highest_level() as f32,
                (pos.z * SIZE + SIZE / 2) as f32,
            );
            self.change_ice(pos, weather.outdoors(over_water), seconds);
            let change = self.by_height(pos, |p| rate(&weather.at(p)) * seconds);
            self.before_snow.insert(pos, (self.chunks[&pos].clone(), self.buried_in(pos)));
            self.snow_on_chunk(pos, |p| change(p.y), 1.0 - SETTLE_RATE * seconds, tick / TURN);
        }
    }

    /// The top of the middle of a chunk.
    fn middle(&self, pos: ChunkPos) -> Vec3 {
        let (x, z) = (pos.x * SIZE + SIZE / 2, pos.z * SIZE + SIZE / 2);
        IVec3::new(x, self.highest(x, z), z).as_vec3()
    }

    /// Something that depends on how high it is in a chunk. It's only worked out every few blocks of height.
    fn by_height(&self, pos: ChunkPos, of: impl Fn(Vec3) -> f32) -> Box<dyn Fn(i32) -> f32> {
        const EVERY: i32 = 8;
        let (x, z) = (pos.x * SIZE, pos.z * SIZE);
        let heights = (0..SIZE * SIZE).map(|i| self.highest(x + i % SIZE, z + i / SIZE));
        let (low, high) = heights.fold((i32::MAX, 0), |(low, high), y| (low.min(y), high.max(y)));
        let at = |i: i32| of(IVec3::new(x + SIZE / 2, low + i * EVERY, z + SIZE / 2).as_vec3());
        let values: Vec<f32> = (0..=(high - low) / EVERY + 1).map(at).collect();
        Box::new(move |y| {
            let up = ((y - low) as f32 / EVERY as f32).clamp(0.0, (values.len() - 1) as f32);
            let i = (up as usize).min(values.len() - 2);
            values[i] + (values[i + 1] - values[i]) * (up - i as f32)
        })
    }

    /// Whether a chunk has the snow it should have, or won't get it, as not all around it will be loaded.
    pub fn is_snowed_if_ever(&self, pos: ChunkPos) -> bool {
        let loads = |p: ChunkPos| {
            let near = self.center.is_some_and(|c| p.distance_squared(c) <= self.load_radius().pow(2));
            near || self.chunks.contains_key(&p)
        };
        let around = || (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
        self.is_snowed(pos) || !around().all(loads)
    }

    /// Whether a chunk has the snow it should have, give or take.
    pub fn is_snowed(&self, pos: ChunkPos) -> bool {
        self.caught_up.contains(&pos)
    }

    /// From now on, a chunk doesn't get the snow it should.
    pub(crate) fn fall_behind(&mut self, pos: ChunkPos) {
        if self.caught_up.remove(&pos) {
            self.snowed.insert(pos, self.time);
        }
    }

    /// When a chunk last had the snow it should have, if ever.
    pub(crate) fn snowed(&self, pos: ChunkPos) -> Option<f64> {
        if self.is_snowed(pos) { Some(self.time) } else { self.snowed.get(&pos).copied() }
    }

    /// Loaded chunks that don't have the snow they should, but can get it now.
    pub(crate) fn behind(&self) -> impl Iterator<Item = ChunkPos> {
        let can = |pos: &ChunkPos| !self.is_snowed(*pos) && self.is_grown(*pos) && self.is_surrounded(*pos);
        self.chunks.keys().copied().filter(can)
    }

    /// Let chunks catch up with the snow that fell and melted while they weren't loaded, the nearest first.
    pub(crate) fn catch_up_near(&mut self, center: ChunkPos) {
        let mut behind: Vec<_> = self.behind().collect();
        behind.sort_unstable_by_key(|pos| pos.distance_squared(center));
        let start = Instant::now();
        for pos in behind.into_iter().take(CATCH_UP) {
            self.catch_up(&[pos]);
            if start.elapsed() > CATCH_UP_TIME {
                break;
            }
        }
    }

    pub(crate) fn catch_up(&mut self, chunks: &[ChunkPos]) {
        if chunks.is_empty() {
            return;
        }
        let past = Past::new(self.seed(), self.time);
        for &pos in chunks {
            self.caught_up.insert(pos);
            // Before it snows on them.
            self.tend(pos);
            let before = (self.chunks[&pos].clone(), self.buried_in(pos));
            // As much at a time as anywhere else, and then what's left, so that chunks' edges don't show.
            // Roofs shed it layer by layer, but that's slow.
            let step = if self.changes.contains_key(&pos) { 1.0 } else { 3.0 };
            let part = |all: f32, i: u32| (all - i as f32 * step).clamp(0.0, step);
            let from = self.snowed.remove(&pos);
            // First, so that snow falls on it.
            self.catch_up_ice(pos, &past, from);
            match from {
                None => {
                    let cover = self.by_height(pos, |p| past.cover(p));
                    let most = (0..HEIGHT).map(&cover).fold(0.0, f32::max);
                    let on_ice = self.snow_on_ice(pos, &past);
                    let all = |p: IVec3| on_ice.get(&p).copied().unwrap_or_else(|| cover(p.y));
                    for i in 0..(most / step).ceil() as u32 {
                        self.snow_on_chunk(pos, |p| part(all(p), i), 1.0, i);
                    }
                }
                // It isn't its turn yet.
                Some(from) if self.time - from < f64::from(TURN as f32 * TICK) => {}
                Some(from) => {
                    let spells = Past::since(self.seed(), from, self.time).spells(self.middle(pos));
                    // Turns that differ, so that it isn't always the same columns that get more.
                    let mut turn = self.snow_tick() / TURN;
                    for Spell { keep, change } in spells {
                        for i in 0..(change / step).ceil().max(1.0) as u32 {
                            let amount = if change < 0.0 { change } else { part(change, i) };
                            self.snow_on_chunk(pos, |_| amount, if i == 0 { keep } else { 1.0 }, turn);
                            turn += 1;
                        }
                    }
                }
            }
            self.log_changes_since(pos, &before.0, &before.1);
        }
    }

    /// Add this many layers of snow everywhere that's loaded, or melt them if it's negative.
    pub fn add_snow(&mut self, layers: f32) {
        let steps = layers.abs().ceil() as u32;
        for pos in self.chunks.keys().copied().collect::<Vec<_>>() {
            let before = (self.chunks[&pos].clone(), self.buried_in(pos));
            for i in 0..steps {
                self.snow_on_chunk(pos, |_| layers / steps as f32, 1.0, i);
            }
            self.log_changes_since(pos, &before.0, &before.1);
        }
    }

    /// Keep some of a chunk's snow, and add layers that depend on the ground they're on, or melt them if it's
    /// negative. If it's only part of one, then only some columns get it, and others on the next turn.
    fn snow_on_chunk(&mut self, pos: ChunkPos, change: impl Fn(IVec3) -> f32, keep: f32, turn: u32) {
        // It falls on the grass that's there.
        if !self.is_grown(pos) || !self.is_surrounded(pos) {
            return;
        }
        let touched = self.changes.contains_key(&pos);
        if touched {
            self.settle_chunk(pos);
            for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
                self.sink(pos.x * SIZE + x, pos.z * SIZE + z);
            }
        }
        let heights = Heights::new(self, pos);
        let (insides, windswept) = self.openings(pos, &heights);
        let mut melts = false;
        // What's been seen to, by what the snow lies on.
        let mut done: HashSet<IVec3> = insides.iter().map(|inside| inside.floor).collect();
        for x in pos.x * SIZE..(pos.x + 1) * SIZE {
            for z in pos.z * SIZE..(pos.z + 1) * SIZE {
                let top = IVec3::new(x, heights.at(IVec3::new(x, 0, z)), z);
                // Patches, which move by the golden ratio so that every column gets as much.
                let patch = noise_over(self.seed() ^ 0x1CE, x as f32, z as f32, 6.0);
                let share = (patch + turn as f32 * 0.618_034).rem_euclid(1.0);
                let under = self.under_snow(top);
                let Some(block) = self.at(under) else { continue };
                let branches = block.is_leaves() && !self.is_placed(under);
                // Under a tree.
                let ground = if branches { self.under_branches(under) } else { under };
                let amount = change(ground);
                done.extend([under, self.under_snow(ground)]);
                // How many more layers there are on something: fewer, if it's negative.
                let layers = |factor: f32, under: IVec3| {
                    (amount * factor - (1.0 - keep) * self.snow_on(under) as f32 + share).floor() as i32
                };
                if amount < 0.0 {
                    melts = true;
                    let on_top = layers(1.0, under).min(0);
                    let below = layers(1.0, self.under_snow(ground)).min(0);
                    self.pile(top, on_top);
                    if branches {
                        self.pile(ground, below);
                    }
                    continue;
                }
                // Not deeper than it gets.
                let room = |under: IVec3, most: f32| (most.ceil() as i32 - self.snow_on(under)).max(0);
                let hardly = |under: IVec3| layers(0.35, under).min(room(under, ON_BRANCHES));
                if branches {
                    let on_top = hardly(under);
                    let floor = self.under_snow(ground);
                    let factor = self.blown_in(ground, &heights);
                    let wet = [floor, floor + IVec3::Y].iter().any(|&p| self.at(p).is_some_and(Block::is_water));
                    let below = if wet {
                        0
                    } else if self.at(floor).is_some_and(Block::is_log) {
                        if factor > 0.0 { hardly(floor) } else { 0 }
                    } else {
                        layers(factor, floor).min(room(floor, MAX_COVER * factor))
                    };
                    self.fall(top, on_top);
                    self.fall(ground, below);
                } else if block.is_spring() {
                    // It melts.
                } else if block == Block::RockSalt || (block.is_log() && !self.is_placed(under)) {
                    // Hardly any stays on salt, dead trees and fallen logs.
                    let on_top = hardly(under);
                    self.fall(top, on_top);
                } else if block.is_solid() {
                    let open = windswept.contains(&under);
                    let (factor, most) = if open { (1.0, MAX_COVER) } else { self.drift(under) };
                    let drifts = layers(factor, under).min(room(under, most));
                    // A drift that's as high as it gets still keeps up with the snow around it.
                    let lower = AROUND.iter().any(|&side| self.snow_on(under + side) > self.snow_on(under));
                    let keeps_up = layers(1.0, under).min(room(under, MAX_COVER));
                    let layers = if lower { drifts.max(keeps_up) } else { drifts };
                    let narrow = layers > 0 && touched && self.is_placed(under) && self.is_narrow(under);
                    let layers = if narrow { layers.min(room(under, ON_NARROW)) } else { layers };
                    if layers > 0 && touched && self.is_placed(under) {
                        for _ in 0..layers {
                            let mut to = self.slide(under);
                            if to != under {
                                to = self.spread(to);
                            }
                            let top = IVec3::new(to.x, self.highest(to.x, to.z), to.z);
                            self.fall(top, 1);
                            if ChunkPos::of_block(to.x, to.z) != pos {
                                self.log_change(to, false);
                            }
                        }
                    } else {
                        self.fall(top, layers);
                    }
                }
            }
        }
        melts |= self.snow_inside(&insides, &change, keep, turn);
        if touched {
            melts |= self.melt_covered(pos, &done, &change, turn);
        }
        if touched {
            // It's heavy.
            self.disturbed.insert(pos);
        }
        if melts {
            // There may be room for grass again.
            self.grown.insert(pos, f64::NEG_INFINITY);
        }
    }

    /// Log what's different in a chunk: once, and once for each of its edges and corners where something is,
    /// which the chunks there show too.
    fn log_changes_since(&mut self, pos: ChunkPos, blocks: &Chunk, buried: &HashMap<IVec3, u8>) {
        let origin = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let Some(chunk) = self.chunks.get(&pos) else { return };
        let columns = (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z)));
        let mut changed: HashSet<_> = columns.filter(|&(x, z)| chunk.column(x, z) != blocks.column(x, z)).collect();
        let buried_now = self.buried_in(pos);
        for p in buried.keys().chain(buried_now.keys()) {
            if buried.get(p) != buried_now.get(p) {
                changed.insert((p.x - origin.x, p.z - origin.z));
            }
        }
        let part = |v: i32| if v == 0 || v == SIZE - 1 { v } else { SIZE / 2 };
        let parts: HashSet<_> = changed.into_iter().map(|(x, z)| (part(x), part(z))).collect();
        for (x, z) in parts {
            self.log_change(origin + IVec3::new(x, 0, z), false);
        }
    }

    /// The ground under a tree's branches, or the snow on it.
    fn under_branches(&self, mut p: IVec3) -> IVec3 {
        while p.y > 0 && self.snow_at(p).is_none() && self.at(p).is_some_and(|b| lets_snow_by(b) || b.is_leaves()) {
            p.y -= 1;
        }
        p
    }

    /// Where snow blows in under roofs in and around a chunk, and the ground in front of openings where it
    /// doesn't drift. It's all the same whether they're caves, houses or holes that were dug.
    fn openings(&self, pos: ChunkPos, heights: &Heights) -> (Vec<Inside>, HashSet<IVec3>) {
        let reach = UNDER_ROOFS.len() as i32;
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let is_near = |p: IVec3, margin: i32| {
            let p = p - corner;
            (-margin..SIZE + margin).contains(&p.x) && (-margin..SIZE + margin).contains(&p.z)
        };
        // What's under the sky, but for trees, and how much of the snow gets there.
        let outside = |x: i32, z: i32| {
            let top = IVec3::new(x, heights.at(IVec3::new(x, 0, z)), z);
            let under = self.under_snow(top);
            let branches = self.at(under).is_some_and(Block::is_leaves) && !self.is_placed(under);
            if !branches {
                return (under, 1.0);
            }
            let ground = self.under_branches(under);
            let share = if is_near(ground, reach) { self.blown_in(ground, heights) } else { 0.0 };
            (self.under_snow(ground), share)
        };
        let (margin, width) = (2 * reach, SIZE + 4 * reach);
        let grounds: Vec<(IVec3, f32)> =
            (0..width * width).map(|i| outside(corner.x - margin + i / width, corner.z - margin + i % width)).collect();
        let ground = |p: IVec3| {
            let p = p - corner + margin;
            let inside = (0..width).contains(&p.x) && (0..width).contains(&p.z);
            inside.then(|| grounds[(p.x * width + p.z) as usize])
        };

        struct Step {
            floor: IVec3,
            from: IVec3,
            share: f32,
            shut: bool,
        }
        let starts = grounds.iter().filter(|(ground, _)| is_near(*ground, reach));
        let starts = starts.filter(|(ground, _)| self.at(*ground).is_some_and(Block::is_solid));
        let mut edge: Vec<_> = starts.map(|&(floor, share)| Step { floor, from: floor, share, shut: false }).collect();
        // In order, so that it's the same every time.
        edge.sort_unstable_by_key(|s| (s.floor.x, s.floor.z));
        let mut seen = HashSet::default();
        let (mut insides, mut windswept) = (Vec::new(), HashSet::default());
        for (i, share) in UNDER_ROOFS.into_iter().enumerate() {
            let mut next = Vec::new();
            for step in edge {
                for side in AROUND {
                    let Some((floor, door)) = self.floor_beside(step.floor, side) else { continue };
                    let roofed = ground(floor).is_some_and(|(ground, _)| floor.y < ground.y);
                    if !roofed || !seen.insert(floor) {
                        continue;
                    }
                    let shut = step.shut || door;
                    if is_near(floor, 0) {
                        insides.push(Inside { floor, share: share * step.share, shut });
                    }
                    if i + 1 == UNDER_ROOFS.len() && !shut {
                        let around = || -WINDSWEPT..=WINDSWEPT;
                        for (dx, dz) in around().flat_map(|dx| around().map(move |dz| (dx, dz))) {
                            let ground = ground(step.from + IVec3::new(dx, 0, dz)).map(|g| g.0);
                            // Not on top of the roof.
                            windswept.extend(ground.filter(|g| (g.y - step.from.y).abs() <= 2));
                        }
                    }
                    next.push(Step { floor, shut, ..step });
                }
            }
            edge = next;
        }
        (insides, windswept)
    }

    /// The floor that wind gets to from over the one beside it, at most a block higher or lower, and whether
    /// there's a closed door on it.
    fn floor_beside(&self, floor: IVec3, side: IVec3) -> Option<(IVec3, bool)> {
        let mut p = floor + side + IVec3::Y * 2;
        let mut door = false;
        // Snow that's up to here closes it, but not what lies below.
        if self.at(p)?.snow().is_some_and(|(layers, _)| layers == 8) {
            return None;
        }
        while p.y >= floor.y - 1 {
            let block = self.at(p)?;
            door |= block.is_door() && !block.is_open_door();
            let built = block == Block::PackedSnow;
            if !(lets_snow_by(block) || block.is_door() || (self.covering(p).is_some() && !built)) {
                break;
            }
            p.y -= 1;
        }
        let found = (floor.y - 1..=floor.y + 1).contains(&p.y) && self.at(p)?.is_solid();
        found.then_some((p, door))
    }

    /// Snow that blows in under roofs, as in `snow_on_chunk`. Returns whether any may have melted.
    fn snow_inside(&mut self, insides: &[Inside], change: impl Fn(IVec3) -> f32, keep: f32, turn: u32) -> bool {
        let mut melts = false;
        for &Inside { floor, share, shut } in insides {
            let lying = self.snow_on(floor);
            // Not by how much there is, as not all of the cells under the top have to be full.
            let cells = (1..8).take_while(|&dy| self.covering(floor + IVec3::Y * dy).is_some()).count();
            let top = floor + IVec3::Y * cells as i32;
            let amount = change(floor);
            let patch = hash01(self.seed() ^ 0x1CF, floor.x, floor.z) + turn as f32 * 0.618_034;
            let share = if amount < 0.0 { 1.0 } else { share };
            let layers = (amount * share - (1.0 - keep) * lying as f32 + patch.rem_euclid(1.0)).floor() as i32;
            if amount < 0.0 {
                melts |= lying > 0;
                self.pile(top, layers.min(0));
            } else if !shut {
                self.fall(top, layers.min((MAX_COVER * share).ceil() as i32 - lying).max(0));
            }
        }
        melts
    }

    /// Snow that was built over, or is deep inside, melts as well once it does outdoors: but for what's `done`, by what
    /// it lies on. What's been built of snow stays. Returns whether any may have melted.
    fn melt_covered(&mut self, pos: ChunkPos, done: &HashSet<IVec3>, change: impl Fn(IVec3) -> f32, turn: u32) -> bool {
        let Some(chunk) = self.chunks.get(&pos).cloned() else { return false };
        let mut tops = Vec::new();
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            let snowy = |b: &Block| b.lying_snow().is_some() || b.stands_in_snow();
            for (y, _) in chunk.column(x, z).iter().enumerate().filter(|(_, b)| snowy(b)) {
                let p = IVec3::new(pos.x * SIZE + x, y as i32, pos.z * SIZE + z);
                let is_top = self.snow_at(p).is_some() && self.covering(p + IVec3::Y).is_none();
                if is_top && !done.contains(&self.under_snow(p)) {
                    tops.push(p);
                }
            }
        }
        let mut melts = false;
        for top in tops {
            let amount = change(top);
            if amount < 0.0 {
                melts = true;
                let patch = hash01(self.seed() ^ 0x1CF, top.x, top.z) + turn as f32 * 0.618_034;
                self.pile(top, (amount + patch.rem_euclid(1.0)).floor() as i32);
            }
        }
        melts
    }

    /// How much more snow gets to a block than to open ground, with walls around it, and how deep that gets,
    /// in layers. Drifts hardly get higher than what they're against.
    fn drift(&self, under: IVec3) -> (f32, f32) {
        let wall = |p: IVec3| {
            self.at(p).is_some_and(|b| {
                let tree = b.is_leaves() || b.is_log();
                // An open gate too: drifts don't depend on whether it's open when they're added to, or melt.
                (b.is_solid() && !b.is_snow() && !b.is_dug_out() && b != Block::Lodge && (!tree || self.is_placed(p)))
                    || b == Block::OpenGate
            })
        };
        let fenced = |p: IVec3| self.at(p + IVec3::Y).is_some_and(Block::in_fence);
        if fenced(under) {
            // Between what's on either side, so that there's no ridge or trench along a fence.
            let beside = AROUND.map(|side| under + side).into_iter().filter(|&p| !fenced(p));
            let drifts: Vec<_> = beside.map(|p| self.drift(p)).collect();
            let average = |of: fn(&(f32, f32)) -> f32| drifts.iter().map(of).sum::<f32>() / drifts.len() as f32;
            return if drifts.is_empty() { (1.0, MAX_COVER) } else { (average(|d| d.0), average(|d| d.1)) };
        }
        let mut most = (1.0, MAX_COVER);
        for side in AROUND {
            let factors = if side == WIND { WINDWARD } else { SHELTERED };
            for (i, factor) in factors.into_iter().enumerate() {
                let p = under + side * (i as i32 + 1);
                if wall(p + IVec3::Y) {
                    let high = p + IVec3::Y * 2;
                    // The wind just blows around a post.
                    let along = IVec3::new(side.z, 0, side.x);
                    let wide = wall(high + along) || wall(high - along);
                    if (wall(high) && wide) || fenced(p) {
                        let height = (1..=WALL).take_while(|&y| wall(p + IVec3::Y * y)).count();
                        if factor > most.0 {
                            most = (factor, (MAX_COVER * factor).min(height as f32 * 8.0 + OVER_WALL));
                        }
                    }
                    break;
                }
            }
        }
        most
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
            // In half blocks. Where each is only a slab higher than the last, it isn't steep.
            let height = |p: IVec3| 2 * p.y - i32::from(self.at(p) == Some(Block::Slab));
            let step = |n: &IVec3, up: i32| self.is_placed(*n) && (2..=4).contains(&((height(*n) - height(p)) * up));
            let next = around.iter().find(|n| step(n, -1)).or_else(|| {
                // The eaves: below a slope, and over the edge.
                let below_slope = around.iter().any(|n| step(n, 1));
                around.iter().filter(|n| below_slope && height(**n) < height(p) - 1).min_by_key(|n| n.y)
            });
            let Some(&next) = next else { break };
            p = next;
        }
        p
    }

    /// How high a column is with the snow on it, in layers, and what that lies on.
    fn surface_of(&self, p: IVec3) -> (i32, IVec3) {
        let under = self.under_snow(p.with_y(self.highest(p.x, p.z)));
        let lower = if self.at(under) == Some(Block::Slab) { i32::from(LOWER_STEP) } else { 0 };
        (under.y * 8 - lower + self.snow_on(under), under)
    }

    /// Whether something under the sky is only a block wide: not part of a square of two by two blocks about as high.
    fn is_narrow(&self, under: IVec3) -> bool {
        let top = self.surface_of(under).0 - self.snow_on(under);
        let is_high = |side: IVec3| self.surface_of(under + side).0 > top - STEEPEST;
        let in_square = |x: IVec3, z: IVec3| is_high(x) && is_high(z) && is_high(x + z);
        ![IVec3::X, IVec3::NEG_X].into_iter().any(|x| in_square(x, IVec3::Z) || in_square(x, IVec3::NEG_Z))
    }

    /// Where a layer that slid down here ends up: it spreads, rather than make a tower.
    fn spread(&self, mut p: IVec3) -> IVec3 {
        for _ in 0..12 {
            let around = AROUND.map(|side| self.surface_of(p + side));
            let (lowest, next) = around.into_iter().min_by_key(|c| c.0).expect("four");
            if lowest > self.surface_of(p).0 - STEEPEST || self.at(next).is_none_or(|b| !b.is_solid()) {
                break;
            }
            p = next;
        }
        p
    }

    /// The same as `pile`, for snow that falls: where it's kept melted, it melts as it lands.
    fn fall(&mut self, top: IVec3, layers: i32) {
        let under = self.under_snow(top);
        let most = self.thawed.get(&under).map_or(i32::MAX, |&most| (most - self.snow_on(under)).max(0));
        self.pile(top, layers.min(most));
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
                None if block.has_step() => self.bury(top, 1),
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
        let mut seen = HashSet::from_iter([fire]);
        let mut queue = VecDeque::from([(fire, 0)]);
        let mut tops = HashSet::default();
        while let Some((p, distance)) = queue.pop_front() {
            let top = if self.snow_at(p).is_some() { p } else { p - IVec3::Y };
            if self.covering(top + IVec3::Y).is_none() {
                tops.insert(top);
            }
            if distance == FIRE_PATH {
                continue;
            }
            for next in AROUND.into_iter().chain([IVec3::Y, IVec3::NEG_Y]).map(|side| p + side) {
                let near = next.as_vec3().distance(fire.as_vec3()) <= FIRE_MELTS + 1.0;
                let open = |b: Block| !b.is_opaque() && !b.is_cut();
                if near && self.at(next).is_some_and(open) && seen.insert(next) {
                    queue.push_back((next, distance + 1));
                }
            }
        }
        for top in tops {
            let under = self.under_snow(top);
            let distance = (under + IVec3::Y).as_vec3().distance(fire.as_vec3());
            if distance > FIRE_MELTS || !self.at(under).is_some_and(|b| b.is_solid() || b.is_ice()) {
                continue;
            }
            let leaves = ((distance - FIRE_CLEARS) * FIRE_LEAVES).max(0.0).ceil() as i32;
            let most = self.thawed.entry(under).or_insert(leaves);
            *most = leaves.min(*most);
            let its_turn = (hash01(self.seed() ^ 0xF1, top.x, top.z) * FIRE_TURNS as f32) as u32;
            if its_turn == turn % FIRE_TURNS && self.snow_on(under) > leaves {
                self.thaw(top);
            }
        }
    }

    /// The air in a room melts the snow on its floor, as fast as it would outdoors.
    pub(crate) fn melt_in_room(&mut self, room: &Room, tick: u32, seconds: f32) {
        if room.temperature <= 0.0 {
            return;
        }
        for &p in &room.cells {
            let top = if self.snow_at(p).is_some() { p } else { p - IVec3::Y };
            let under = self.under_snow(top);
            if self.covering(top + IVec3::Y).is_some() || !self.at(under).is_some_and(|b| b.is_solid() || b.is_ice()) {
                continue;
            }
            self.thawed.insert(under, 0);
            if hash01(tick, top.x, top.z) < room.temperature * MELT_RATE * seconds {
                self.thaw(top);
            }
        }
    }

    /// Melt a layer, but not of what's been built of snow.
    fn thaw(&mut self, top: IVec3) {
        if self.snow_at(top).is_none_or(|snow| snow == (8, true)) {
            return;
        }
        self.keep_changes(ChunkPos::of_block(top.x, top.z));
        let before = self.at(top);
        self.pile(top, -1);
        let relit = before.zip(self.at(top)).is_some_and(|(before, now)| before.lit_differently(now));
        self.log_change(top, relit);
    }

    /// What's below a cell, past what snow falls past.
    pub(crate) fn floor_below(&self, p: IVec3) -> IVec3 {
        let mut floor = p - IVec3::Y;
        while floor.y > 0 && self.snow_at(floor).is_none() && self.at(floor).is_some_and(lets_snow_by) {
            floor.y -= 1;
        }
        floor
    }
}
