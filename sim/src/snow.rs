//! Snow: where it falls, and where it ends up. In the chunks that are loaded, it falls by the weather there, and melts
//! by how warm it is where it lies. Those that weren't loaded catch up once they are, because weather follows from the time.

use crate::block::Table;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::climate::{CLOUDS, Local, YEAR, under_clouds};
use crate::hash::HashSet;
use crate::heat::Heat;
use crate::noise::{hash, noise_over, place_hash01};
use crate::places::{PlaceSet, Places};
use crate::players::chunks_from;
use crate::slides::{STEEP, Slopes};
use crate::torus::wrap_cell;
use crate::{Block, DAY, Point, TICK, TICK_RATE, Weather, World, sun};
use glam::{IVec3, Vec3, Vec3Swizzles};
use std::sync::LazyLock;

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
/// How deep snow that slid down can get, in blocks, and more layers than lie anywhere.
pub(crate) const DEEPEST: i32 = 24;
const ALL_LAYERS: f32 = (DEEPEST * 8) as f32;
/// How many chunks catch up at a time.
const CATCH_UP: usize = 2;

/// Which way the wind blows.
const WIND: IVec3 = IVec3::X;
/// How much deeper snow gets 1, 2 and 3 blocks from a wall that stops the wind, and from any other.
const WINDWARD: [f32; 3] = [2.6, 2.0, 1.4];
const SHELTERED: [f32; 3] = [1.4, 1.15, 1.0];
/// Layers by which a drift gets higher than its wall, and how many blocks of wall make a difference.
const OVER_WALL: f32 = 2.0;
const WALL: i32 = 4;
/// The most layers on rock salt.
const ON_SALT: f32 = 2.0;
/// How much of it blows in under a roof or a tree, 1, 2 and 3 blocks from the open.
const UNDER_ROOFS: [f32; 3] = [0.7, 0.45, 0.2];
/// How far from an opening that goes in at least that far there are no drifts, as wind blows in and out.
const WINDSWEPT: i32 = 3;
/// Snow slides on if it's this many layers higher than that next to it.
pub(crate) const STEEPEST: i32 = 5;

/// Layers of snow that fall per second on open ground, or melt if it's negative.
pub(crate) fn rate(here: &Local) -> f32 {
    let warmth = here.temperature + sun::feels_like(here.sun * sun::SNOW_TAKES);
    here.snowfall * SNOW_RATE - warmth.max(0.0) * MELT_RATE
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
    /// How many seconds ago it ended.
    ended: f64,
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
        for (i, change) in self.changes(p).enumerate() {
            let ended = (self.weather.len() - 1 - i) as f64 * f64::from(self.step);
            match spells.last_mut().filter(|last| last.change * change >= 0.0) {
                Some(last) => {
                    last.keep *= keep;
                    last.change = (last.change * keep + change).clamp(-ALL_LAYERS, MAX_COVER);
                    last.ended = ended;
                }
                None => spells.push(Spell { keep, change, ended }),
            }
            // It all melted in the open, so nothing that fell before that matters.
            if spells.last().is_some_and(|last| last.change == -ALL_LAYERS) {
                spells.drain(..spells.len() - 1);
            }
        }
        spells
    }
}

/// How many layers melt in a place, if there are that many.
type Melt<'a> = &'a dyn Fn(&World, IVec3) -> f32;

/// How high the step of what has one is, in layers: where those in their cell begin.
const LOWER_STEP: u8 = 4;

pub(crate) const AROUND: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

/// How high each column reaches, in a chunk and `MARGIN` around it: the highest y that isn't air.
struct Heights {
    origin: IVec3,
    heights: Vec<i32>,
}

impl Heights {
    /// As far as `openings` looks.
    const MARGIN: i32 = 3 * UNDER_ROOFS.len() as i32;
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

/// How deep the snow is, and how high the ground under it, both in layers, in a chunk and a block around it.
struct Depths {
    origin: IVec3,
    /// Nothing where it can't be told yet.
    columns: Vec<Option<(i32, i32)>>,
}

impl Depths {
    const WIDTH: i32 = SIZE + 2;

    /// `top` is how high a column reaches. What's `around` the chunk only counts if it gets its snow along with it.
    fn new(world: &World, pos: ChunkPos, top: impl Fn(IVec3) -> i32, around: bool) -> Self {
        let origin = IVec3::new(pos.x * SIZE - 1, 0, pos.z * SIZE - 1);
        let column = |i: i32| {
            let p = origin + IVec3::new(i / Self::WIDTH, 0, i % Self::WIDTH);
            let counts = around || ChunkPos::of_block(p.x, p.z) == pos;
            counts.then(|| {
                let under = world.under_snow(p.with_y(top(p)));
                (world.snow_on(under), world.ground_layers(under))
            })
        };
        Self { origin, columns: (0..Self::WIDTH * Self::WIDTH).map(column).collect() }
    }

    fn at(&self, p: IVec3) -> Option<(i32, i32)> {
        let p = p - self.origin;
        self.columns[(p.x * Self::WIDTH + p.z) as usize]
    }

    /// How much the snow in a column sticks out of what's beside it: from -1, if it's deeper on all sides, to 1, if it's
    /// less deep on all of them. On an even slope, like that of a drift, it's 0. Only ground that's about as high counts.
    fn sticks_out(&self, p: IVec3) -> f32 {
        let Some((snow, ground)) = self.at(p) else { return 0.0 };
        let over = |side: IVec3| {
            let (other, level) = self.at(p + side)?;
            ((ground - level).abs() < STEEP).then(|| (snow - other).signum())
        };
        let across = |side: IVec3| Some(over(side)? + over(-side)?);
        [IVec3::X, IVec3::Z].into_iter().filter_map(across).sum::<i32>() as f32 / 4.0
    }
}

/// When snow falls or melts on a chunk.
enum When {
    Now,
    /// While it wasn't loaded. None slides yet.
    Before,
    /// Now, along with all the others, with how deep it was before it fell on any of them.
    Everywhere(Depths),
}

/// How many more layers there are once some fell and some settled. Wind takes from what sticks out and fills hollows, so
/// that snow gets even again. As much is taken as is filled, so there's as much of it overall.
fn evened(falls: f32, settles: f32, sticks_out: f32) -> f32 {
    falls * (1.0 - sticks_out) - settles * (1.0 + sticks_out)
}

/// Whether snow falls through or past it, to the ground, where it may bury it.
#[inline]
pub(crate) fn lets_snow_by(block: Block) -> bool {
    // It's asked all the time.
    static LETS: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(find_lets_snow_by));
    LETS[block as usize]
}

fn find_lets_snow_by(block: Block) -> bool {
    // Birches and larches are bare by the time there's much of it.
    (matches!(block, Block::Air | Block::Sticks) || block.is_shed() || block.is_tall_grass() || block.stands_in_snow())
        && !block.has_step()
}

/// Something that depends on how high it is in a chunk. It's only worked out every few blocks of height.
struct ByHeight {
    low: i32,
    values: Vec<f32>,
}

impl ByHeight {
    const EVERY: i32 = 8;

    fn at(&self, y: i32) -> f32 {
        let Self { low, values } = self;
        let up = ((y - low) as f32 / Self::EVERY as f32).clamp(0.0, (values.len() - 1) as f32);
        let i = (up as usize).min(values.len() - 2);
        values[i] + (values[i + 1] - values[i]) * (up - i as f32)
    }

    fn is_any(&self) -> bool {
        self.values.iter().any(|&v| v != 0.0)
    }
}

/// `heights` are those of `World::heights`.
fn by_height(pos: ChunkPos, (low, high): (i32, i32), of: impl Fn(Vec3) -> f32) -> ByHeight {
    let (x, z) = (pos.x * SIZE + SIZE / 2, pos.z * SIZE + SIZE / 2);
    let at = |i: i32| of(IVec3::new(x, low + i * ByHeight::EVERY, z).as_vec3());
    ByHeight { low, values: (0..=(high - low) / ByHeight::EVERY + 1).map(at).collect() }
}

/// What's under a roof or a tree, near enough to the open for snow to blow in.
struct Inside {
    floor: IVec3,
    /// How much of the snow gets there.
    share: f32,
    /// Whether there's a closed door in between, so that none does.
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
    pub fn buried_in(&self, pos: ChunkPos) -> Places<IVec3, u8> {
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
            self.buried.or_default(pos).insert(p, layers);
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
    pub(crate) fn snow_underfoot(&self, feet: Point) -> Option<(IVec3, u8)> {
        [feet, feet + Vec3::NEG_Y * 0.1].into_iter().find_map(|p| {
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
    pub(crate) fn covering(&self, p: IVec3) -> Option<(u8, bool)> {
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
    pub(crate) fn highest(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.chunk(ChunkPos::of_block(x, z)) else { return 0 };
        let stops = |(y, &block): (usize, &Block)| {
            // Most of it is air.
            block != Block::Air
                && (!lets_snow_by(block) || (block.stands_in_snow() && self.buried(IVec3::new(x, y as i32, z)) > 0))
        };
        let mut down = chunk.under_sky(x.rem_euclid(SIZE), z.rem_euclid(SIZE)).iter().enumerate().rev();
        down.find(|&at| stops(at)).map_or(0, |(y, _)| y as i32)
    }

    /// What the snow in a column lies on, if `top` is the top of the snow.
    pub(crate) fn under_snow(&self, mut top: IVec3) -> IVec3 {
        for _ in 0..DEEPEST {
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
    pub(crate) fn snow_above(&self, p: IVec3) -> i32 {
        (1..=DEEPEST).map_while(|dy| self.covering(p + IVec3::Y * dy)).map(|(layers, _)| i32::from(layers)).sum()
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
    pub(crate) fn change_snow(&mut self, weather: &Weather, heat: &Heat) {
        let tick = self.snow_tick();
        if tick.is_multiple_of(GROUP_TURN) {
            for (pos, (blocks, buried)) in std::mem::take(&mut self.before_snow) {
                self.log_changes_since(pos, &blocks, &buried);
            }
        }
        let seed = self.seed();
        let turn = |p: &ChunkPos| {
            let group = hash(seed, wrap_cell(p.x.div_euclid(GROUP), GROUP), wrap_cell(p.z.div_euclid(GROUP), GROUP))
                % (TURN / GROUP_TURN);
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
            self.change_ice(pos, &weather.at(over_water), heat, seconds);
            self.change_ground(pos);
            let heights = self.heights(pos);
            let falls = by_height(pos, heights, |p| weather.at(under_clouds(p)).snowfall * SNOW_RATE * seconds);
            if !falls.is_any() && !self.has_snow(pos) {
                continue;
            }
            let outdoors = by_height(pos, heights, |p| weather.outdoors(p));
            let sunny = by_height(pos, heights, |p| sun::feels_like(weather.at(p).sun * sun::SNOW_TAKES));
            let melts = |world: &Self, p: IVec3| {
                let sun = sunny.at(p.y);
                let sun = if sun > 0.0 { sun * world.open_to_sun(p) } else { 0.0 };
                let warmth =
                    heat.temperature_by(world, || outdoors.at(p.y), p) + heat.radiation_on_snow(world, p) + sun;
                warmth.max(0.0) * MELT_RATE * seconds
            };
            self.before_snow.insert(pos, (self.chunks[&pos].clone(), self.buried_in(pos)));
            self.snow_on_chunk(
                pos,
                |p| falls.at(p.y),
                Some(&melts),
                1.0 - SETTLE_RATE * seconds,
                tick / TURN,
                When::Now,
            );
        }
    }

    /// The top of the middle of a chunk.
    fn middle(&self, pos: ChunkPos) -> Point {
        let (x, z) = (pos.x * SIZE + SIZE / 2, pos.z * SIZE + SIZE / 2);
        IVec3::new(x, self.highest(x, z), z).as_vec3().into()
    }

    /// The lowest and the highest that columns of a chunk reach.
    fn heights(&self, pos: ChunkPos) -> (i32, i32) {
        let heights = (0..SIZE * SIZE).map(|i| self.highest(pos.x * SIZE + i % SIZE, pos.z * SIZE + i / SIZE));
        heights.fold((i32::MAX, 0), |(low, high), y| (low.min(y), high.max(y)))
    }

    /// Whether there's any snow in a chunk.
    fn has_snow(&self, pos: ChunkPos) -> bool {
        static IS_SNOW: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(|b| b.lying_snow().is_some()));
        let is_snow = &*IS_SNOW;
        self.buried.get(&pos).is_some_and(|buried| !buried.is_empty())
            || self.chunks.get(&pos).is_some_and(|c| c.columns().flatten().any(|&b| is_snow[b as usize]))
    }

    /// Whether a chunk has the snow it should have, and what slides there from those beside it, or won't get it.
    pub fn is_snowed_if_ever(&self, pos: ChunkPos) -> bool {
        let beside = AROUND.map(|side| ChunkPos::new(pos.x + side.x, pos.z + side.z));
        self.has_own_if_ever(pos) && beside.iter().all(|&p| self.has_own_if_ever(p))
    }

    /// Whether it has its own, or won't get it, as not all around it will be loaded.
    fn has_own_if_ever(&self, pos: ChunkPos) -> bool {
        let loads = |p: ChunkPos| self.is_near(p) || self.chunks.contains_key(&p);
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
            self.turnover += 1;
            self.snowed.insert(pos, self.time);
        }
    }

    /// Loaded chunks that don't have the snow they should, but can get it now.
    pub(crate) fn behind(&self) -> impl Iterator<Item = ChunkPos> {
        let can = |pos: &ChunkPos| !self.is_snowed(*pos) && self.is_grown(*pos) && self.is_surrounded(*pos);
        self.chunks.keys().copied().filter(can)
    }

    /// Let chunks catch up with the snow that fell and melted while they weren't loaded, the nearest first.
    pub(crate) fn catch_up_near(&mut self, centers: &[ChunkPos]) {
        let mut behind: Vec<_> = self.behind().collect();
        behind.sort_unstable_by_key(|pos| chunks_from(centers, *pos));
        behind.truncate(CATCH_UP);
        self.catch_up(&behind);
    }

    pub(crate) fn catch_up(&mut self, chunks: &[ChunkPos]) {
        if chunks.is_empty() {
            return;
        }
        self.turnover += 1;
        let past = Past::new(self.seed(), self.time);
        for &pos in chunks {
            self.caught_up.insert(pos);
            // Before it snows on them.
            self.tend(pos);
            let before = (self.chunks[&pos].clone(), self.buried_in(pos));
            // As much at a time as anywhere else, and then what's left, so that chunks' edges don't show.
            // Roofs shed it layer by layer, but that's slow.
            let step = if self.changed.contains_key(&pos) { 1.0 } else { 3.0 };
            let part = |all: f32, i: u32| (all - i as f32 * step).clamp(0.0, step);
            let from = self.snowed.remove(&pos);
            // First, so that snow falls on it.
            self.catch_up_ice(pos, &past, from);
            self.catch_up_ground(pos, &past);
            match from {
                None => {
                    let cover = by_height(pos, self.heights(pos), |p| past.cover(under_clouds(p)));
                    let most = (0..HEIGHT).map(|y| cover.at(y)).fold(0.0, f32::max);
                    let on_ice = self.snow_on_ice(pos, &past);
                    let all = |p: IVec3| on_ice.get(&p).copied().unwrap_or_else(|| cover.at(p.y));
                    for i in 0..(most / step).ceil() as u32 {
                        self.snow_on_chunk(pos, |p| part(all(p), i), None, 1.0, i, When::Before);
                    }
                }
                // It isn't its turn yet.
                Some(from) if self.time - from < f64::from(TURN as f32 * TICK) => {}
                Some(from) => {
                    let middle = under_clouds(self.middle(pos).raw());
                    let spells = Past::since(self.seed(), from, self.time).spells(middle);
                    // Turns that differ, so that it isn't always the same columns that get more.
                    let mut turn = self.snow_tick() / TURN;
                    let ground = past.ground(self.ground_height(pos), false);
                    let mut began = self.time - from;
                    for Spell { keep, change, ended } in spells {
                        // Nothing heated it meanwhile, but underground it was as warm as the ground.
                        let thaw = ground.thaw(began, ended);
                        let melts = |world: &Self, p: IVec3| {
                            world.depth(p).map_or((-change).max(0.0), |depth| thaw(depth) * MELT_RATE)
                        };
                        for i in 0..(change / step).ceil().max(1.0) as u32 {
                            let falls = part(change, i);
                            let (melts, keep) = if i == 0 { (Some(&melts as Melt), keep) } else { (None, 1.0) };
                            self.snow_on_chunk(pos, |_| falls, melts, keep, turn, When::Before);
                            turn += 1;
                        }
                        began = ended;
                    }
                }
            }
            self.log_changes_since(pos, &before.0, &before.1);
        }
        self.unslid.extend(chunks);
        self.shed_snow();
    }

    /// Add this many layers of snow everywhere under the clouds that's loaded, or melt them if it's negative.
    pub fn add_snow(&mut self, layers: f32) {
        let steps = layers.abs().ceil() as u32;
        let mut chunks: Vec<_> = self.chunks.keys().copied().collect();
        chunks.sort_unstable_by_key(|pos| (pos.x, pos.z));
        let before: Vec<_> = chunks.iter().map(|&pos| (self.chunks[&pos].clone(), self.buried_in(pos))).collect();
        // Everywhere at once, or else it would slide to where it's yet to fall.
        let layers = layers / steps as f32;
        for i in 0..steps {
            // Or else a chunk's edge would be evened out with one that has more only as it got its layer first.
            let depths: Vec<_> =
                chunks.iter().map(|&pos| Depths::new(self, pos, |p| self.highest(p.x, p.z), true)).collect();
            for (&pos, depths) in chunks.iter().zip(depths) {
                let melt = |_: &Self, _| (-layers).max(0.0);
                self.snow_on_chunk(pos, |_| layers.max(0.0), Some(&melt), 1.0, i, When::Everywhere(depths));
            }
        }
        for (pos, (blocks, buried)) in chunks.into_iter().zip(before) {
            self.log_changes_since(pos, &blocks, &buried);
        }
    }

    /// Keep some of a chunk's snow, add layers that depend on the ground they're on, and melt some. If it's only part of
    /// one, then only some columns get it, and others on the next turn.
    fn snow_on_chunk(
        &mut self,
        pos: ChunkPos,
        falls: impl Fn(IVec3) -> f32,
        melt: Option<Melt>,
        keep: f32,
        turn: u32,
        when: When,
    ) {
        // It falls on the grass that's there.
        if !self.is_grown(pos) || !self.is_surrounded(pos) {
            return;
        }
        if self.changed.contains_key(&pos) {
            self.settle_chunk(pos);
            for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
                self.sink(pos.x * SIZE + x, pos.z * SIZE + z);
            }
        }
        // None lands over the clouds.
        let gets_snow = |ground: IVec3| (ground.y + 1) as f32 <= CLOUDS.start;
        let falls = |ground: IVec3| if gets_snow(ground) { falls(ground) } else { 0.0 };
        let heights = Heights::new(self, pos);
        let (insides, windswept) = self.openings(pos, &heights);
        let now = !matches!(when, When::Before);
        let depths = match when {
            When::Everywhere(depths) => depths,
            When::Now | When::Before => Depths::new(self, pos, |p| heights.at(p), now),
        };
        let mut melts = false;
        let mut fell = Vec::new();
        for x in pos.x * SIZE..(pos.x + 1) * SIZE {
            for z in pos.z * SIZE..(pos.z + 1) * SIZE {
                let top = IVec3::new(x, heights.at(IVec3::new(x, 0, z)), z);
                // Patches, which move by the golden ratio so that every column gets as much.
                let patch = noise_over(self.seed() ^ 0x1CE, x as f32, z as f32, 6.0);
                let share = (patch + turn as f32 * 0.618_034).rem_euclid(1.0);
                let under = self.under_snow(top);
                let Some(block) = self.at(under) else { continue };
                let sticks_out = depths.sticks_out(top);
                // How many more layers there are: fewer, if it's negative.
                let more = |falls: f32, melts: f32| {
                    let settles = (1.0 - keep) * self.snow_on(under) as f32;
                    (evened(falls, settles, sticks_out) - melts + share).floor() as i32
                };
                let amount = falls(under);
                let lies = if self.snow_at(top).is_some() { top } else { top + IVec3::Y };
                let melted = melt.map_or(0.0, |melt| melt(self, lies));
                if amount < melted {
                    melts = true;
                    let layers = more(amount, melted).min(0);
                    self.pile(top, layers);
                    continue;
                }
                // Not deeper than it gets.
                let layers = |factor: f32, most: f32| {
                    let room = (most.ceil() as i32 - self.snow_on(under)).max(0);
                    more(amount * factor, 0.0).min(room)
                };
                if block.is_spring() {
                    // It melts.
                } else if block == Block::RockSalt {
                    // Hardly any stays on salt.
                    let on_top = layers(0.35, ON_SALT);
                    self.pile(top, on_top);
                } else if block.is_solid() {
                    let open = windswept.contains(&under);
                    let (factor, most) = if open { (1.0, MAX_COVER) } else { self.drift(under) };
                    let drifts = layers(factor, most);
                    // A drift that's as high as it gets still keeps up with the snow around it.
                    let lower = AROUND.iter().any(|&side| self.snow_on(under + side) > self.snow_on(under));
                    let keeps_up = layers(1.0, MAX_COVER);
                    let layers = if lower { drifts.max(keeps_up) } else { drifts };
                    if now && layers > 0 {
                        fell.push((under, layers));
                    } else {
                        self.pile(top, layers);
                    }
                }
            }
        }
        self.windswept.insert(pos, windswept);
        if !fell.is_empty() {
            let mut slopes = Slopes::default();
            fell.into_iter().for_each(|(under, layers)| slopes.fall(self, under, layers));
            self.put_slid(slopes);
        }
        self.snow_inside(&insides, falls, keep, turn);
        if let Some(melt) = melt {
            melts |= self.melt_covered(pos, melt, turn);
        }
        if self.changed.contains_key(&pos) {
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
    pub(crate) fn log_changes_since(&mut self, pos: ChunkPos, blocks: &Chunk, buried: &Places<IVec3, u8>) {
        let origin = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let Some(chunk) = self.chunks.get(&pos) else { return };
        let columns = (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z)));
        let mut changed: HashSet<_> = columns.filter(|&(x, z)| !chunk.has_same_column(blocks, x, z)).collect();
        let buried_now = self.buried_in(pos);
        for p in buried.keys().chain(buried_now.keys()) {
            if buried.get(p) != buried_now.get(p) {
                changed.insert((p.x.rem_euclid(SIZE), p.z.rem_euclid(SIZE)));
            }
        }
        let part = |v: i32| if v == 0 || v == SIZE - 1 { v } else { SIZE / 2 };
        let parts: HashSet<_> = changed.into_iter().map(|(x, z)| (part(x), part(z))).collect();
        for (x, z) in parts {
            self.log_change(origin + IVec3::new(x, 0, z), false);
        }
    }

    /// Where snow blows in under roofs in and around a chunk, and the ground in front of openings where it
    /// doesn't drift. It's all the same whether they're caves, houses or holes that were dug.
    fn openings(&self, pos: ChunkPos, heights: &Heights) -> (Vec<Inside>, PlaceSet<IVec3>) {
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let is_near = |p: IVec3, margin: i32| {
            let p = p - corner;
            (-margin..SIZE + margin).contains(&p.x) && (-margin..SIZE + margin).contains(&p.z)
        };
        // Openings that start up to `reach` from the chunk matter, and go in that far. So does all that's open that far from
        // the end of those, or else what's right beside it would seem to be deep inside.
        let (margin, width) = (Heights::MARGIN, Heights::WIDTH);
        let outside = |i: i32| {
            let p = corner + IVec3::new(i / width - margin, 0, i % width - margin);
            self.under_snow(IVec3::new(p.x, heights.at(p), p.z))
        };
        let grounds: Vec<IVec3> = (0..width * width).map(outside).collect();
        let ground = |p: IVec3| {
            let p = p - corner + margin;
            let inside = (0..width).contains(&p.x) && (0..width).contains(&p.z);
            inside.then(|| grounds[(p.x * width + p.z) as usize])
        };
        // Nowhere beside a floor is there anything under a roof if the ground there is no more than a step up, which is so
        // nearly everywhere. Doors that snow lies on are the exception, as wind gets to them but not past.
        let may_be_roofed = |floor: IVec3, side: IVec3| {
            let is_door = |p: IVec3| self.at(p).is_some_and(Block::is_door);
            ground(floor + side).is_some_and(|g| g.y > floor.y + 1 || is_door(g) || self.covering(g).is_some())
        };

        struct Step {
            floor: IVec3,
            from: IVec3,
            shut: bool,
        }
        let starts = grounds.iter().filter(|&&ground| self.at(ground).is_some_and(Block::is_solid));
        let mut edge: Vec<_> = starts.map(|&floor| Step { floor, from: floor, shut: false }).collect();
        // In order, so that it's the same every time.
        edge.sort_unstable_by_key(|s| (s.floor.x, s.floor.z));
        let mut seen = PlaceSet::default();
        let (mut insides, mut windswept) = (Vec::new(), PlaceSet::default());
        for (i, share) in UNDER_ROOFS.into_iter().enumerate() {
            let mut next = Vec::new();
            for step in edge {
                for side in AROUND.into_iter().filter(|&side| may_be_roofed(step.floor, side)) {
                    let Some((floor, door)) = self.floor_beside(step.floor, side) else { continue };
                    let roofed = ground(floor).is_some_and(|ground| floor.y < ground.y);
                    // Hardly any stays where it's steep, as on the tips of branches, so none blows in from there.
                    if !roofed || (i == 0 && self.is_steep(step.floor)) || !seen.insert(floor) {
                        continue;
                    }
                    let shut = step.shut || door;
                    if is_near(floor, 0) {
                        insides.push(Inside { floor, share, shut });
                    }
                    if i + 1 == UNDER_ROOFS.len() && !shut {
                        let around = || -WINDSWEPT..=WINDSWEPT;
                        for (dx, dz) in around().flat_map(|dx| around().map(move |dz| (dx, dz))) {
                            let ground = ground(step.from + IVec3::new(dx, 0, dz));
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

    /// Snow that blows in under roofs, as in `snow_on_chunk`.
    fn snow_inside(&mut self, insides: &[Inside], falls: impl Fn(IVec3) -> f32, keep: f32, turn: u32) {
        for &Inside { floor, share, .. } in insides.iter().filter(|i| !i.shut) {
            let lying = self.snow_on(floor);
            // Not by how much there is, as not all of the cells under the top have to be full.
            let cells = (1..8).take_while(|&dy| self.covering(floor + IVec3::Y * dy).is_some()).count();
            let top = floor + IVec3::Y * cells as i32;
            let patch = self.patch_inside(floor, turn);
            let layers = (falls(floor) * share - (1.0 - keep) * lying as f32 + patch).floor() as i32;
            self.pile(top, layers.min((MAX_COVER * share).ceil() as i32 - lying).max(0));
        }
    }

    /// Which columns get part of a layer first, where snow isn't in the open, 0 to 1.
    fn patch_inside(&self, p: IVec3, turn: u32) -> f32 {
        (place_hash01(self.seed() ^ 0x1CF, p.x, p.z) + turn as f32 * 0.618_034).rem_euclid(1.0)
    }

    /// Melt the snow in a chunk that's under something, from the top of each pile of it. Returns whether there was any.
    fn melt_covered(&mut self, pos: ChunkPos, melt: Melt, turn: u32) -> bool {
        let mut tops = Vec::new();
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (pos.x * SIZE + x, pos.z * SIZE + z))) {
            let under = self.under_snow(IVec3::new(x, self.highest(x, z), z));
            let column = self.chunks[&pos].column(x.rem_euclid(SIZE), z.rem_euclid(SIZE));
            let below = column.iter().enumerate().take(under.y.max(0) as usize);
            // Most of it is ground.
            let may_hold = below.filter(|(_, b)| b.lying_snow().is_some() || b.stands_in_snow());
            let cells = may_hold.map(|(y, _)| IVec3::new(x, y as i32, z));
            tops.extend(cells.filter(|&p| self.snow_at(p).is_some() && self.covering(p + IVec3::Y).is_none()));
        }
        for &top in &tops {
            let layers = (self.patch_inside(top, turn) - melt(self, top)).floor() as i32;
            let before = self.at(top);
            self.pile(top, layers.min(0));
            if before.zip(self.at(top)).is_some_and(|(before, now)| before.lit_differently(now)) {
                self.log_change(top, true);
            }
        }
        !tops.is_empty()
    }

    /// How much more snow gets to a block than to open ground, with walls around it, and how deep that gets,
    /// in layers. Drifts hardly get higher than what they're against.
    fn drift(&self, under: IVec3) -> (f32, f32) {
        let wall = |p: IVec3| {
            self.at(p).is_some_and(|b| {
                // An open gate too: drifts don't depend on whether it's open when they're added to, or melt.
                (b.is_solid() && !b.is_snow() && !b.is_dug_out() && !b.is_shed() && b != Block::Lodge)
                    || b == Block::OpenGate
            })
        };
        // The wind goes around what's only a block wide.
        let wide = |p: IVec3, side: IVec3| [side.zyx(), -side.zyx()].iter().any(|&aside| wall(p + aside));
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
                    if wide(p + IVec3::Y, side) && (wall(p + IVec3::Y * 2) || fenced(p)) {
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

    /// Add layers on top of the snow on a block.
    pub(crate) fn pile_on(&mut self, under: IVec3, layers: i32) {
        let cells = (1..=DEEPEST).take_while(|&y| self.covering(under + IVec3::Y * y).is_some()).count();
        self.pile(under + IVec3::Y * cells as i32, layers);
    }

    /// Whether snow can lie in a cell.
    pub(crate) fn lets_snow_in(&self, p: IVec3) -> bool {
        self.snow_at(p).is_some() || self.at(p).is_some_and(|b| lets_snow_by(b) && !b.is_leaves())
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

    /// What's below a cell, past what snow falls past.
    pub(crate) fn floor_below(&self, p: IVec3) -> IVec3 {
        let mut floor = p - IVec3::Y;
        while floor.y > 0 && self.snow_at(floor).is_none() && self.at(floor).is_some_and(lets_snow_by) {
            floor.y -= 1;
        }
        floor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    /// Depths around the middle, all on level ground but for what's given.
    fn sticks_out(deep: i32, sides: [(i32, i32); 4]) -> f32 {
        let mut columns = vec![Some((0, 0)); (Depths::WIDTH * Depths::WIDTH) as usize];
        let at = |p: IVec3| (p.x * Depths::WIDTH + p.z) as usize;
        let p = IVec3::new(5, 0, 5);
        columns[at(p)] = Some((deep, 0));
        AROUND.iter().zip(sides).for_each(|(&side, column)| columns[at(p + side)] = Some(column));
        Depths { origin: IVec3::ZERO, columns }.sticks_out(p)
    }

    #[test]
    fn pits_fill_and_bumps_go_but_drifts_stay() {
        assert_eq!(sticks_out(5, [(5, 0); 4]), 0.0);
        assert_eq!(sticks_out(3, [(5, 0); 4]), -1.0);
        assert_eq!(sticks_out(7, [(5, 0); 4]), 1.0);
        // The slope of a drift, and beside a wall or a cliff.
        assert_eq!(sticks_out(5, [(9, 0), (2, 0), (5, 0), (5, 0)]), 0.0);
        assert_eq!(sticks_out(5, [(0, 2 * 8), (2, 0), (5, 0), (5, 0)]), 0.0);
        assert_eq!(sticks_out(5, [(0, -2 * 8), (2, 0), (5, 0), (5, 0)]), 0.0);
        // A step of one block.
        assert_eq!(sticks_out(5, [(6, 8), (6, -8), (5, 0), (5, 0)]), -0.5);
    }

    #[test]
    fn evening_out_takes_as_much_as_it_fills() {
        for (falls, settles) in [(0.3, 0.0), (0.0, 0.1), (0.3, 0.1)] {
            let [pit, level, bump] = [-1.0, 0.0, 1.0].map(|out| evened(falls, settles, out));
            assert!(pit > level && level > bump);
            assert!((pit + bump - 2.0 * level).abs() < 1e-6);
            assert_eq!(level, falls - settles);
        }
        // Without any new snow, a pit isn't filled, but doesn't get deeper.
        assert_eq!(evened(0.0, 0.1, -1.0), 0.0);
    }

    #[test]
    fn a_chunk_has_snow_as_long_as_any_lies_in_it() {
        let mut world = made::world(1, 2);
        let p = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        let pos = ChunkPos::of_block(p.x, p.z);
        assert!(!world.has_snow(pos));
        for snow in [Block::Snow1, Block::PackedSnow, Block::SnowyGrass3] {
            world.set(p, snow);
            assert!(world.has_snow(pos), "{snow:?}");
            world.set(p, Block::Air);
            assert!(!world.has_snow(pos), "{snow:?}");
        }
        world.bury(p, 2);
        assert!(world.has_snow(pos));
    }
}
