//! Snow: where it falls, and where it ends up. In the chunks that are loaded, it falls by the weather there, and melts
//! by how warm it is where it lies. Those that weren't loaded catch up once they are, because the past year's weather is still known.

use crate::FLAT_SIDES;
use crate::block::Table;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, all_columns, in_chunk};
use crate::climate::{CLOUDS, Local, YEAR, under_clouds};
use crate::hash::HashSet;
use crate::heat::Heat;
use crate::noise::{noise_over, place_hash01};
use crate::places::{PlaceSet, Places};
use crate::ranks::Sorts;
use crate::skies::Skies;
use crate::slides::Slopes;
use crate::turns::TURN;
use crate::{Block, DAY, Point, TICK, TICK_RATE, Weather, World, sun};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use std::sync::LazyLock;

/// Layers per second, when it snows as hard as it can.
const SNOW_RATE: f32 = 0.6 * 24.0 / DAY as f32;
/// Layers that melt per second, per degree above freezing.
const MELT_RATE: f32 = 0.04 * 24.0 / DAY as f32;
/// How much of the snow settles per second. The deeper it is, the more, so it only gets as deep as what falls
/// makes up for.
pub(crate) const SETTLE_RATE: f32 = 0.4 / DAY as f32;
/// The most that lies on open ground, in layers. It hardly ever gets there. Drifts get deeper.
pub const MAX_COVER: f32 = 16.0;
/// Seconds between the times that past weather is looked at.
pub(crate) const PAST_STEP: f64 = 60.0;
/// How deep snow that slid down can get, in blocks, and more layers than lie anywhere.
pub(crate) const DEEPEST: i32 = 24;
const ALL_LAYERS: f32 = (DEEPEST * 8) as f32;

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

/// Whether anything in a chunk is, as far as can be told by the kinds of blocks.
pub(crate) fn has_work(chunk: &Chunk) -> bool {
    static WORK: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(crate::block::is_work));
    chunk.filled().any(|(_, b)| WORK[b as usize])
}

/// Layers of snow that fall per second on open ground, or melt if it's negative.
pub(crate) fn rate(here: &Local) -> f32 {
    let warmth = here.temperature + sun::feels_like(here.sun * sun::SNOW_TAKES);
    here.snowfall * SNOW_RATE - warmth.max(0.0) * MELT_RATE
}

/// Layers of snow on open ground after some seconds of this weather.
pub(crate) fn settled(cover: f32, here: &Local, seconds: f32) -> f32 {
    (cover * (1.0 - SETTLE_RATE * seconds) + rate(here) * seconds).clamp(0.0, MAX_COVER)
}

/// How many more layers lie where a share of those that fall blows in, or fewer, if it's negative. `keep` is how much of those
/// `lying` there doesn't settle, and `patch` is as in `World::patch_inside`.
fn more_inside(falls: f32, share: f32, keep: f32, lying: i32, patch: f32) -> i32 {
    let room = ((MAX_COVER * share).ceil() as i32 - lying).max(0);
    let more = falls * share - (1.0 - keep) * lying as f32 + patch;
    (more.floor() as i32).min(room)
}

/// The weather up to some time, for as long as it still matters to snow.
pub struct Past {
    /// Oldest first.
    pub(crate) weather: Vec<Weather>,
    /// Seconds between them.
    pub(crate) step: f32,
}

/// A time that snow lay on open ground. Both times are in seconds before now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Lay {
    pub began: f64,
    /// If it has.
    pub melted: Option<f64>,
    /// How many layers there were at most.
    pub most: f32,
}

/// What to do to snow: how much of it to keep, then how many layers to add, or melt if it's negative.
#[derive(Clone, Copy)]
struct Spell {
    keep: f32,
    change: f32,
    /// How many seconds ago it ended.
    ended: f64,
}

/// What snow as deep as it gets does. Each has its own spells: then it makes no difference that it's only known after all of
/// one whether it got too deep.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Melt,
    /// It settles more than falls.
    Settle,
    Grow,
}

impl Does {
    /// `change` is as in `Past::changes`.
    fn of(change: f32, keep: f32) -> Self {
        match change {
            _ if change < 0.0 => Self::Melt,
            _ if change < MAX_COVER * (1.0 - keep) => Self::Settle,
            _ => Self::Grow,
        }
    }
}

impl Past {
    /// That of a world where nothing ever changed it. For tests.
    pub fn new(seed: u32, time: f64) -> Self {
        Self::of(&Skies::Usual(seed), time)
    }

    /// The last year, even if the world is younger. Hardly any older snow is left, however much there was.
    pub(crate) fn of(skies: &Skies, time: f64) -> Self {
        Self::since(skies, time - YEAR, time)
    }

    pub(crate) fn since(skies: &Skies, from: f64, time: f64) -> Self {
        let from = from.max(time - YEAR);
        let steps = ((time - from) / PAST_STEP).ceil().max(0.0);
        let step = if steps > 0.0 { (time - from) / steps } else { 0.0 };
        let weather = (0..steps as u32).map(|i| skies.weather(from + (f64::from(i) + 0.5) * step)).collect();
        Self { weather, step: step as f32 }
    }

    /// How many layers fell, or melted if it's negative, in each step.
    fn changes(&self, p: Vec3) -> impl Iterator<Item = f32> {
        self.weather.iter().map(move |w| rate(&w.at(p)) * self.step)
    }

    /// Which way the wind blew while it snowed, on average. The more it turned, the shorter that is, down from 1.
    fn blew(&self, p: Vec3) -> Vec2 {
        let snowed = self.weather.iter().map(|w| w.at(p)).map(|here| (here.way * here.snowfall, here.snowfall));
        let (way, all) = snowed.fold((Vec2::ZERO, 0.0), |sum, here| (sum.0 + here.0, sum.1 + here.1));
        if all > 0.0 { way / all } else { Vec2::ZERO }
    }

    /// How much of the snow doesn't settle in a step.
    pub(crate) fn keep(&self) -> f32 {
        1.0 - SETTLE_RATE * self.step
    }

    /// Layers of snow on open ground by now, if there were none at first.
    pub fn cover(&self, p: Vec3) -> f32 {
        self.covers(p, 0.0).last().unwrap_or(0.0)
    }

    /// The same after each step, if there were so many at first.
    pub(crate) fn covers(&self, p: Vec3, first: f32) -> impl Iterator<Item = f32> {
        let keep = self.keep();
        self.changes(p).scan(first, move |cover, change| {
            *cover = (*cover * keep + change).clamp(0.0, MAX_COVER);
            Some(*cover)
        })
    }

    /// How many seconds ago open ground last had no snow, if there was none at first.
    pub(crate) fn bare_ago(&self, p: Vec3) -> f64 {
        let bare = self.covers(p, 0.0).map(|cover| cover == 0.0);
        let last = bare.enumerate().filter(|(_, is_bare)| *is_bare).last().map_or(0, |(i, _)| i + 1);
        (self.weather.len() - last) as f64 * f64::from(self.step)
    }

    /// The times that snow lay on open ground, the last of which may be now. Only since it last covered all of the ground and
    /// melted, as nothing that it took before that matters.
    pub(crate) fn lay(&self, p: Vec3) -> Vec<Lay> {
        let ago = |i: usize| (self.weather.len() - i) as f64 * f64::from(self.step);
        let (mut all, mut lies) = (Vec::new(), None::<Lay>);
        for (i, cover) in self.covers(p, 0.0).enumerate() {
            if cover > 0.0 {
                let lay = lies.get_or_insert(Lay { began: ago(i), melted: None, most: 0.0 });
                lay.most = lay.most.max(cover);
            } else if let Some(lay) = lies.take() {
                if lay.most >= 1.0 {
                    all.clear();
                }
                all.push(Lay { melted: Some(ago(i + 1)), ..lay });
            }
        }
        all.extend(lies);
        all
    }

    /// Whether it makes no difference any more how much snow there was at first, on open ground.
    fn forgets(&self, p: Vec3) -> bool {
        let after = |first| self.covers(p, first).last().unwrap_or(first);
        after(MAX_COVER) - after(0.0) < 0.5
    }

    /// What to do, in turn, to snow that was there at first.
    fn spells(&self, p: Vec3) -> Vec<Spell> {
        let keep = self.keep();
        let mut spells: Vec<Spell> = Vec::new();
        let mut doing = Does::Settle;
        for (i, change) in self.changes(p).enumerate() {
            let ended = (self.weather.len() - 1 - i) as f64 * f64::from(self.step);
            let does = Does::of(change, keep);
            let goes_on = std::mem::replace(&mut doing, does) == does;
            match spells.last_mut().filter(|_| goes_on) {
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

/// Where snow blows in under roofs in a chunk.
#[derive(Default)]
struct Openings {
    insides: Vec<Inside>,
    windswept: PlaceSet<IVec3>,
    /// The cells that it blows in by, and whether snow filled them. Once that changes for any, so may all of this.
    over: Vec<(IVec3, bool)>,
}

/// What snow in a chunk goes by that's the same however much of it there is, so that it's only looked for once while a lot
/// falls and melts. Columns are as in `all_columns`.
struct Lie {
    openings: Openings,
    /// How much less than a whole layer each column needs to get its next one, on turn 0.
    patches: Vec<f32>,
    /// How high each reaches, with its snow.
    tops: Vec<i32>,
    /// What `drift` finds there, and at which ground. The wind has to blow the same way all along.
    drifts: Vec<Option<(IVec3, (f32, f32))>>,
    is_built_on: bool,
}

/// How much less than a whole layer it takes on some turn, from how much on turn 0: see `World::snow_patch`.
fn on_turn(patch: f32, turn: u32) -> f32 {
    (patch + turn as f32 * 0.618_034).rem_euclid(1.0)
}

/// Whether a spell was over by when open ground was last bare. Both are in seconds ago, and only known to about a step.
fn ended_by_bare(ended: f64, bare_ago: f64) -> bool {
    ended > bare_ago - PAST_STEP
}

/// The layers that fall in one of the parts that some snow falls in, each of `step` at most.
fn part_of_snow(all: f32, i: u32, step: f32) -> f32 {
    (all - i as f32 * step).clamp(0.0, step)
}

/// How many layers melt in a place, if there are that many.
type Melt<'a> = &'a dyn Fn(&World, IVec3) -> f32;

/// How high the step of what has one is, in layers: where those in their cell begin.
const LOWER_STEP: u8 = 4;

/// How high each column reaches, in a chunk and `MARGIN` around it: see `World::highest`.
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

/// Whether snow falls through or past it, to the ground, where it may bury it.
#[inline]
pub(crate) fn lets_snow_by(block: Block) -> bool {
    // It's asked all the time.
    static LETS: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(find_lets_snow_by));
    LETS[block as usize]
}

fn find_lets_snow_by(block: Block) -> bool {
    (matches!(block, Block::Air | Block::Sticks) || block.is_twigs() || block.is_tall_grass() || block.stands_in_snow())
        && !block.has_step()
}

/// Whether snow that gets to a block through the one above falls on. It does past leaves right under twigs or other leaves, as
/// there's no room for it to lie on them.
fn falls_past(block: Block, above: Option<Block>) -> bool {
    lets_snow_by(block) || (block.is_leaves() && above.is_some_and(Block::is_leaves))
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
        self.at(p).map_or(0, |block| self.buried_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    fn buried_with(&self, p: IVec3, block: Block) -> u8 {
        if !block.stands_in_snow() {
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
            _ if self.at(p).is_some_and(|block| self.keeps_snow_out(p, block)) => 0,
            // The first is on the step, and so is the last.
            1..LOWER_STEP if self.has_step(p) => LOWER_STEP + 1,
            LOWER_STEP if self.has_step(p) => 0,
            layers => layers,
        };
        let pos = ChunkPos::of_block(p.x, p.z);
        if layers > 0 {
            self.buried.or_default(pos).insert(p, layers);
            *self.stirred.entry(pos).or_default() += 1;
        } else if let Some(chunk) = self.buried.get_mut(&pos)
            && chunk.remove(&p).is_some()
        {
            *self.stirred.entry(pos).or_default() += 1;
        }
        self.unsettle(p);
    }

    /// Whether what stands in a cell is in water or ice, so that no snow can lie around it.
    fn keeps_snow_out(&self, p: IVec3, block: Block) -> bool {
        block.stands_in_snow() && self.is_soaked_with(p, block)
    }

    /// Whether snow that gets there melts, as it's water. On ice, it lies on top.
    fn melts_snow(&self, p: IVec3, block: Block) -> bool {
        self.keeps_snow_out(p, block) && !self.is_iced_with(p, block)
    }

    /// Whether snow can lie on top of a cell.
    fn carries_snow(&self, p: IVec3) -> bool {
        match (self.snow_at(p), self.at(p)) {
            (Some((layers, _)), _) => layers == 8,
            (None, Some(block)) if self.is_iced_with(p, block) => true,
            (None, Some(block)) => block.is_ice() || block.bears_snow(),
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
            cells.sort_by_rank(|p| (p.y, p.x, p.z));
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

    pub(crate) fn is_built_on(&self, pos: ChunkPos) -> bool {
        self.chunk(pos).is_some_and(|chunk| has_work(chunk))
    }

    /// The same in all of a chunk, as in worlds where some was left floating.
    fn settle_chunk(&mut self, pos: ChunkPos) {
        let Some(chunk) = self.chunks.get(&pos).cloned() else { return };
        let mut lying: Vec<IVec3> = self.buried_in(pos).into_keys().collect();
        for (x, z) in all_columns() {
            let column = chunk.under_sky(x, z).iter().enumerate().filter(|(_, b)| b.lying_snow().is_some());
            lying.extend(column.map(|(y, _)| IVec3::new(pos.x * SIZE + x, y as i32, pos.z * SIZE + z)));
        }
        lying.retain(|&p| self.floats(p));
        self.unsettled.extend(lying);
        self.settle_snow();
    }

    /// The snow in a cell, whether or not something stands in it: layers, and whether they're packed.
    pub fn snow_at(&self, p: IVec3) -> Option<(u8, bool)> {
        self.snow_with(p, self.at(p)?)
    }

    /// The same, for the block that's there.
    #[inline]
    fn snow_with(&self, p: IVec3, block: Block) -> Option<(u8, bool)> {
        let buried = self.buried_with(p, block);
        if buried > 0 { Some((buried, false)) } else { block.lying_snow() }
    }

    /// Whether a point is under the top of loose snow.
    pub fn is_in_loose_snow(&self, at: Point) -> bool {
        let p = at.floor().as_ivec3();
        self.snow_at(p).is_some_and(|(layers, packed)| !packed && at.y - at.y.floor() < f32::from(layers) / 8.0)
    }

    /// The first cell from here up that isn't full of loose snow. What's seen of someone in the snow is lit as it is there.
    pub fn over_loose_snow(&self, p: IVec3) -> IVec3 {
        (0..).map(|up| p + IVec3::Y * up).find(|&p| !self.is_full_of_loose_snow(p)).unwrap_or(p)
    }

    /// Whether whoever wades through the loose snow in a cell can be all the way down in it.
    pub(crate) fn is_full_of_loose_snow(&self, p: IVec3) -> bool {
        self.floats_at(p, 0).is_some_and(|height| height >= 1.0)
    }

    /// Whether snow lies on a step in a cell, and not on top of the ice around that.
    pub(crate) fn has_step(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| self.has_step_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    fn has_step_with(&self, p: IVec3, block: Block) -> bool {
        // Whatever has one stands in snow, and that's quicker to tell.
        block.stands_in_snow() && block.has_step() && !self.is_iced_with(p, block)
    }

    /// The same as `snow_at`, without counting the step of what has one.
    pub(crate) fn layers_at(&self, p: IVec3) -> Option<(u8, bool)> {
        let block = self.at(p)?;
        let (layers, packed) = self.snow_with(p, block)?;
        Some((if self.has_step_with(p, block) { layers.saturating_sub(LOWER_STEP) } else { layers }, packed))
    }

    /// The loose snow under someone's feet, and how many layers it is.
    pub(crate) fn snow_underfoot(&self, feet: Point) -> Option<(IVec3, u8)> {
        [feet, feet + Vec3::NEG_Y * 0.1].into_iter().find_map(|p| {
            let p = p.floor().as_ivec3();
            let (layers, packed) = self.layers_at(p)?;
            (!packed).then_some((p, layers))
        })
    }

    /// Press loose snow down by a layer.
    pub(crate) fn press_snow(&mut self, p: IVec3) {
        let buried = self.buried(p);
        if buried > 0 {
            self.bury(p, buried - 1);
            self.log_change(p, false);
        } else if let Some((layers, false)) = self.at(p).and_then(Block::lying_snow) {
            self.set(p, Block::of_snow(layers - 1));
        }
    }

    /// The snow that's in a cell along with what it lies on, as on a step, isn't on top of what's below.
    pub(crate) fn covering(&self, p: IVec3) -> Option<(u8, bool)> {
        let block = self.at(p)?;
        self.snow_with(p, block).filter(|_| !self.has_step_with(p, block))
    }

    pub(crate) fn set_layers(&mut self, p: IVec3, layers: u8) {
        if self.at(p).is_some_and(Block::stands_in_snow) {
            self.bury(p, layers);
        } else {
            self.set_snow(p, Block::of_snow(layers));
        }
    }

    /// What's left in a cell when what stands in it is taken away.
    pub(crate) fn left_without(&self, p: IVec3) -> Block {
        Block::of_snow(self.layers_at(p).filter(|_| self.buried(p) > 0).map_or(0, |s| s.0))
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
            self.set_layers(p, 0);
        }
        self.pile(IVec3::new(x, self.highest(x, z), z), layers);
    }

    /// The highest y in a column that isn't air, or anything else that snow falls past or buries.
    pub(crate) fn highest(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.chunk(ChunkPos::of_block(x, z)) else { return 0 };
        let column = chunk.under_sky(x, z);
        let stops = |(y, &block): (usize, &Block)| {
            let p = IVec3::new(x, y as i32, z);
            // Most of it is air.
            block != Block::Air
                && (!falls_past(block, column.get(y + 1).copied())
                    || (block.stands_in_snow() && (self.buried(p) > 0 || self.keeps_snow_out(p, block))))
        };
        let mut down = column.iter().enumerate().rev();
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
        (-1..=1).all(|x| (-1..=1).all(|z| self.chunks.is_loaded(&ChunkPos::new(pos.x + x, pos.z + z))))
    }

    /// The time in ticks. It goes on where it was when a world is loaded, or else the same columns would get more each time.
    pub(crate) fn snow_tick(&self) -> u32 {
        (self.time * f64::from(TICK_RATE)).round() as u32
    }

    /// Snow that fell or melted in the last turns is known to have changed.
    pub(crate) fn log_snow(&mut self) {
        for (pos, (blocks, buried)) in std::mem::take(&mut self.before_snow) {
            self.log_changes_since(pos, &blocks, &buried);
        }
    }

    /// Keep what a chunk is like before its snow changes, for `log_snow`. If it changed already since that, this is too late.
    pub(crate) fn note_before_snow(&mut self, pos: ChunkPos) {
        if !self.before_snow.contains_key(&pos) {
            self.before_snow.insert(pos, (self.chunks[&pos].clone(), self.buried_in(pos)));
        }
    }

    /// Snow falls and melts in a chunk for some seconds, which is its turn for the so manieth time.
    pub(crate) fn pass_snow(&mut self, pos: ChunkPos, weather: &Weather, heat: &Heat, seconds: f32, turn: u32) {
        let heights = self.heights(pos);
        let falls = by_height(pos, heights, |p| weather.at(under_clouds(p)).snowfall * SNOW_RATE * seconds);
        if !falls.is_any() && !self.has_snow(pos) {
            return;
        }
        let outdoors = by_height(pos, heights, |p| weather.outdoors(p));
        let sunny = by_height(pos, heights, |p| sun::feels_like(weather.at(p).sun * sun::SNOW_TAKES));
        let melts = |world: &Self, p: IVec3| {
            let sun = sunny.at(p.y);
            let sun = if sun > 0.0 && !world.has_roof(p) { sun } else { 0.0 };
            let warmth = heat.temperature_by(world, || outdoors.at(p.y), p) + heat.radiation_on_snow(world, p) + sun;
            warmth.max(0.0) * MELT_RATE * seconds
        };
        self.note_before_snow(pos);
        let (keep, way) = (1.0 - SETTLE_RATE * seconds, weather.at(self.middle(pos)).way);
        self.snow_on_chunk(pos, |p| falls.at(p.y), Some(&melts), keep, way, turn, true);
    }

    /// The top of the middle of a chunk.
    pub(crate) fn middle(&self, pos: ChunkPos) -> Point {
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
        let beside = FLAT_SIDES.map(|side| ChunkPos::new(pos.x + side.x, pos.z + side.z));
        self.has_own_if_ever(pos) && beside.iter().all(|&p| self.has_own_if_ever(p))
    }

    /// Whether it has its own, or won't get it, as not all around it will be loaded.
    fn has_own_if_ever(&self, pos: ChunkPos) -> bool {
        let loads = |p: ChunkPos| self.is_near(p) || self.chunks.is_loaded(&p);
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
            // Something may be built or dug there before it has caught up.
            self.windswept.remove(&pos);
        }
    }

    /// Loaded chunks that don't have the snow they should, but can get it now.
    pub(crate) fn behind(&self) -> impl Iterator<Item = ChunkPos> {
        let can = |pos: &ChunkPos| !self.is_snowed(*pos) && self.is_surrounded(*pos);
        self.chunks.loaded().copied().filter(can)
    }

    /// Whether a chunk's snow is as if there had never been any, after so long: that's a lot quicker than to go through all
    /// that fell and melted. Not where somebody built.
    pub(crate) fn has_new_snow(&self, pos: ChunkPos, from: Option<f64>) -> bool {
        let middle = under_clouds(self.middle(pos).raw());
        from.is_none_or(|from| !self.is_built_on(pos) && self.past_since(from).forgets(middle))
    }

    /// How much less than a whole layer a column needs to get its next one, 0 to 1. That's in patches, which move by the golden
    /// ratio so that every column gets as much.
    pub(crate) fn snow_patch(&self, x: i32, z: i32, turn: u32) -> f32 {
        on_turn(self.first_patch(x, z), turn)
    }

    fn first_patch(&self, x: i32, z: i32) -> f32 {
        noise_over(self.seed() ^ 0x1CE, x as f32, z as f32, 6.0)
    }

    /// How much of the snow that falls gets to the ground in each column of a chunk, 0 to 1, by where that is: all in the open,
    /// and some near it under a roof or a tree. Where it isn't, none does.
    pub(crate) fn snow_reaches(&self, pos: ChunkPos) -> Places<IVec3, f32> {
        let insides = self.openings(pos, &Heights::new(self, pos)).insides;
        let open = pos.columns().map(|(x, z)| (IVec3::new(x, self.highest(x, z), z), 1.0));
        open.chain(insides.into_iter().map(|inside| (inside.floor, inside.share))).collect()
    }

    /// What lay in a chunk melts as it has since some time, up to when open ground was last bare, so that nothing that came up
    /// after that is under old snow. `anew` is as in `has_new_snow`.
    pub(crate) fn melt_old_snow(&mut self, pos: ChunkPos, past: &Past, from: Option<f64>, anew: bool) {
        let Some(from) = from else { return };
        if anew && !self.has_snow(pos) {
            return;
        }
        if anew {
            let thaw = past.ground(self.ground_height(pos), false).thaw(self.time - from, 0.0);
            let melts = |world: &Self, p: IVec3| world.depth(p).map_or(ALL_LAYERS, |depth| thaw(depth) * MELT_RATE);
            self.snow_on_chunk(pos, |_| 0.0, Some(&melts), 1.0, Vec2::ZERO, 0, false);
        } else {
            self.pass_spells(pos, past, from, true);
        }
    }

    /// Snow that fell in a chunk since some time, or in all of the past, is there, once `melt_old_snow` is done.
    pub(crate) fn catch_up_snow(&mut self, pos: ChunkPos, past: &Past, from: Option<f64>, anew: bool) {
        if let Some(from) = from.filter(|_| !anew) {
            return self.pass_spells(pos, past, from, false);
        }
        let step = self.snow_step(pos);
        let cover = by_height(pos, self.heights(pos), |p| past.cover(under_clouds(p)));
        let most = (0..HEIGHT).map(|y| cover.at(y)).fold(0.0, f32::max);
        let on_ice = self.snow_on_ice(pos, past);
        let all = |p: IVec3| on_ice.get(&p).copied().unwrap_or_else(|| cover.at(p.y));
        let way = past.blew(under_clouds(self.middle(pos).raw()));
        let times = (most / step).ceil() as u32;
        if times == 0 || !self.is_surrounded(pos) {
            return;
        }
        let mut lie = self.lie(pos);
        for i in 0..times {
            self.snow_once(pos, &mut lie, |p| part_of_snow(all(p), i, step), None, 1.0, way, i, false);
        }
    }

    /// How many layers fall on a chunk at a time when it catches up: as much as anywhere else, and then what's left, so that
    /// chunks' edges don't show. Roofs shed it layer by layer, but that's slow.
    fn snow_step(&self, pos: ChunkPos) -> f32 {
        if self.is_built_on(pos) { 1.0 } else { 3.0 }
    }

    /// The snow in a chunk goes through what the weather did since some time: only until open ground was last bare, or only
    /// after that.
    fn pass_spells(&mut self, pos: ChunkPos, past: &Past, from: f64, until_bare: bool) {
        // It isn't its turn yet.
        if self.time - from < f64::from(TURN as f32 * TICK) {
            return;
        }
        let step = self.snow_step(pos);
        let middle = under_clouds(self.middle(pos).raw());
        let ground = past.ground(self.ground_height(pos), false);
        let since = self.past_since(from);
        let (spells, way) = (since.spells(middle), since.blew(middle));
        let bare_ago = past.bare_ago(middle);
        // Turns that differ, so that it isn't always the same columns that get more.
        let mut turn = self.snow_tick() / TURN;
        let mut began = self.time - from;
        let mut lie = None;
        for Spell { keep, change, ended } in spells {
            let times = (change / step).ceil().max(1.0) as u32;
            // As in most of summer.
            let is_nothing = change <= 0.0 && !self.has_snow(pos);
            if ended_by_bare(ended, bare_ago) == until_bare && !is_nothing {
                // Nothing heated it meanwhile, but underground it was as warm as the ground.
                let thaw = ground.thaw(began, ended);
                let melts =
                    |world: &Self, p: IVec3| world.depth(p).map_or((-change).max(0.0), |depth| thaw(depth) * MELT_RATE);
                for i in 0..times {
                    let falls = part_of_snow(change, i, step);
                    let (melts, keep) = if i == 0 { (Some(&melts as Melt), keep) } else { (None, 1.0) };
                    if lie.is_none() && !self.is_surrounded(pos) {
                        return;
                    }
                    let lie = lie.get_or_insert_with(|| self.lie(pos));
                    self.snow_once(pos, lie, |_| falls, melts, keep, way, turn + i, false);
                }
            }
            turn += times;
            began = ended;
        }
    }

    /// Add this many layers of snow everywhere under the clouds that's loaded, or melt them if it's negative.
    pub fn add_snow(&mut self, layers: f32) {
        let steps = layers.abs().ceil() as u32;
        let chunks: Vec<_> = self.chunks.loaded().copied().collect();
        let before: Vec<_> = chunks.iter().map(|&pos| (self.chunks[&pos].clone(), self.buried_in(pos))).collect();
        // Everywhere at once, or else it would slide to where it's yet to fall.
        for (i, &pos) in (0..steps).flat_map(|i| chunks.iter().map(move |pos| (i, pos))) {
            let layers = layers / steps as f32;
            self.snow_on_chunk(pos, |_| layers.max(0.0), Some(&|_, _| (-layers).max(0.0)), 1.0, Vec2::X, i, true);
        }
        for (pos, (blocks, buried)) in chunks.into_iter().zip(before) {
            self.log_changes_since(pos, &blocks, &buried);
        }
    }

    /// Keep some of a chunk's snow, add layers that depend on the ground they're on, and melt some. If it's only part of
    /// one, then only some columns get it, and others on the next turn. It only slides if it falls `now`. `way` is which way
    /// the wind blows, as in `Past::blew`.
    fn snow_on_chunk(
        &mut self,
        pos: ChunkPos,
        falls: impl Fn(IVec3) -> f32,
        melt: Option<Melt>,
        keep: f32,
        way: Vec2,
        turn: u32,
        now: bool,
    ) {
        if self.is_surrounded(pos) {
            let mut lie = self.lie(pos);
            self.snow_once(pos, &mut lie, falls, melt, keep, way, turn, now);
        }
    }

    /// What snow in a chunk goes by, once what lies there is where it can lie. What's around it has to be loaded.
    fn lie(&mut self, pos: ChunkPos) -> Lie {
        self.settle_chunk(pos);
        for (x, z) in pos.columns() {
            self.sink(x, z);
        }
        let heights = Heights::new(self, pos);
        let openings = self.openings(pos, &heights);
        self.windswept.insert(pos, openings.windswept.clone());
        Lie {
            openings,
            patches: pos.columns().map(|(x, z)| self.first_patch(x, z)).collect(),
            tops: pos.columns().map(|(x, z)| heights.at(IVec3::new(x, 0, z))).collect(),
            drifts: vec![None; (SIZE * SIZE) as usize],
            is_built_on: self.is_built_on(pos),
        }
    }

    /// The same as `snow_on_chunk`, one time of a few in a row.
    fn snow_once(
        &mut self,
        pos: ChunkPos,
        lie: &mut Lie,
        falls: impl Fn(IVec3) -> f32,
        melt: Option<Melt>,
        keep: f32,
        way: Vec2,
        turn: u32,
        now: bool,
    ) {
        // What fell or melted the last time may have left some that nothing holds, as a roof of snow.
        let falls_in = !self.unsettled.is_empty();
        if falls_in || lie.openings.over.iter().any(|&(p, shut)| self.is_snowed_shut(p) != shut) {
            *lie = self.lie(pos);
        }
        // None lands over the clouds.
        let gets_snow = |ground: IVec3| (ground.y + 1) as f32 <= CLOUDS.start;
        let falls = |ground: IVec3| if gets_snow(ground) { falls(ground) } else { 0.0 };
        let mut fell = Vec::new();
        for (column, (x, z)) in pos.columns().enumerate() {
            let top = IVec3::new(x, lie.tops[column], z);
            let share = on_turn(lie.patches[column], turn);
            let under = self.under_snow(top);
            let Some(block) = self.at(under) else { continue };
            // How many more layers there are: fewer, if it's negative.
            let more = |amount: f32| (amount - (1.0 - keep) * self.snow_on(under) as f32 + share).floor() as i32;
            let amount = falls(under);
            let lies = if self.snow_at(top).is_some() { top } else { top + IVec3::Y };
            let left = amount - melt.map_or(0.0, |melt| melt(self, lies));
            if left < 0.0 {
                let layers = more(left).min(0);
                if layers < 0 {
                    self.pile(top, layers);
                    lie.tops[column] = self.highest(x, z);
                }
                continue;
            }
            // Not deeper than it gets.
            let layers = |factor: f32, most: f32| {
                let room = (most.ceil() as i32 - self.snow_on(under)).max(0);
                more(amount * factor).min(room)
            };
            if block.is_spring() || self.melts_snow(under, block) {
                // It melts.
            } else if block == Block::RockSalt {
                // Hardly any stays on salt.
                let on_top = layers(0.35, ON_SALT);
                self.pile(top, on_top);
                lie.tops[column] = self.highest(x, z);
            } else if block.is_solid() || self.is_iced_with(under, block) {
                let open = lie.openings.windswept.contains(&under);
                let known = lie.drifts[column].filter(|&(at, _)| at == under).map(|(_, drift)| drift);
                let (factor, most) =
                    if open { (1.0, MAX_COVER) } else { known.unwrap_or_else(|| self.drift(under, way)) };
                lie.drifts[column] = (!open).then_some((under, (factor, most)));
                let drifts = layers(factor, most);
                // A drift that's as high as it gets still keeps up with the snow around it.
                let lower = FLAT_SIDES.iter().any(|&side| self.snow_on(under + side) > self.snow_on(under));
                let keeps_up = layers(1.0, MAX_COVER);
                let layers = if lower { drifts.max(keeps_up) } else { drifts };
                if now && layers > 0 {
                    fell.push((under, layers));
                } else if layers != 0 {
                    self.pile(top, layers);
                    lie.tops[column] = self.highest(x, z);
                }
            }
        }
        if !fell.is_empty() {
            let mut slopes = Slopes::default();
            fell.into_iter().for_each(|(under, layers)| slopes.fall(self, under, layers));
            self.put_slid(slopes);
        }
        self.snow_inside(&lie.openings.insides, falls, keep, turn);
        if let Some(melt) = melt {
            self.melt_covered(pos, melt, turn);
        }
        if lie.is_built_on {
            // What melted may have held something up.
            self.disturbed.insert(pos);
        }
    }

    /// Log what's different in a chunk: once, and once for each of its edges and corners where something is,
    /// which the chunks there show too.
    pub(crate) fn log_changes_since(&mut self, pos: ChunkPos, blocks: &Chunk, buried: &Places<IVec3, u8>) {
        let origin = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let Some(chunk) = self.chunks.get(&pos) else { return };
        let columns = all_columns();
        let mut changed: HashSet<_> = columns.filter(|&(x, z)| !chunk.has_same_column(blocks, x, z)).collect();
        let buried_now = self.buried_in(pos);
        for p in buried.keys().chain(buried_now.keys()) {
            if buried.get(p) != buried_now.get(p) {
                changed.insert(in_chunk(p.x, p.z));
            }
        }
        let part = |v: i32| if v == 0 || v == SIZE - 1 { v } else { SIZE / 2 };
        let parts: HashSet<_> = changed.into_iter().map(|(x, z)| (part(x), part(z))).collect();
        for (x, z) in parts {
            self.log_change(origin + IVec3::new(x, 0, z), false);
        }
    }

    /// The ground in a chunk that the wind keeps open: see `openings`. It isn't known before what's around it is
    /// loaded.
    pub(crate) fn find_windswept(&self, pos: ChunkPos) -> Option<PlaceSet<IVec3>> {
        self.is_surrounded(pos).then(|| self.openings(pos, &Heights::new(self, pos)).windswept)
    }

    /// Where snow blows in under roofs in and around a chunk, and the ground in front of openings where it
    /// doesn't drift. It's all the same whether they're caves, houses or holes that were dug.
    fn openings(&self, pos: ChunkPos, heights: &Heights) -> Openings {
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let is_near = |p: IVec3, margin: i32| {
            let p = p - corner;
            (-margin..SIZE + margin).contains(&p.x) && (-margin..SIZE + margin).contains(&p.z)
        };
        // Openings that start up to as many blocks from the chunk as `UNDER_ROOFS` has matter, and go in that far. So does
        // all that's open that far from the end of those, or else what's right beside it would seem to be deep inside.
        let (margin, width) = (Heights::MARGIN, Heights::WIDTH);
        let outside = |i: i32| {
            let p = corner + IVec3::new(i / width - margin, 0, i % width - margin);
            self.under_snow(IVec3::new(p.x, heights.at(p), p.z))
        };
        let grounds: Vec<IVec3> = (0..width * width).map(outside).collect();
        let nth = |p: IVec3| {
            let p = p - corner + margin;
            let inside = (0..width).contains(&p.x) && (0..width).contains(&p.z);
            inside.then_some((p.x * width + p.z) as usize)
        };
        let ground = |p: IVec3| nth(p).map(|i| grounds[i]);
        // Nowhere beside a floor is there anything under a roof if the ground there is no more than a step up, which is so
        // nearly everywhere. Doors that snow lies on are the exception, as wind gets to them but not past.
        let is_door = |p: IVec3| self.at(p).is_some_and(Block::is_door);
        let doors: Vec<_> = grounds.iter().map(|&g| is_door(g) || self.covering(g).is_some()).collect();
        let may_be_roofed =
            |floor: IVec3, side: IVec3| nth(floor + side).is_some_and(|i| grounds[i].y > floor.y + 1 || doors[i]);

        struct Step {
            floor: IVec3,
            from: IVec3,
            shut: bool,
        }
        let starts = grounds.iter().filter(|&&ground| self.is_firm(ground));
        let mut edge: Vec<_> = starts.map(|&floor| Step { floor, from: floor, shut: false }).collect();
        // In order, so that it's the same every time.
        edge.sort_by_rank(|s| (s.floor.x, s.floor.z));
        let mut seen = PlaceSet::default();
        let mut found = Openings::default();
        for (i, share) in UNDER_ROOFS.into_iter().enumerate() {
            let mut next = Vec::new();
            for step in edge {
                for side in FLAT_SIDES.into_iter().filter(|&side| may_be_roofed(step.floor, side)) {
                    let over = step.floor + side + IVec3::Y * 2;
                    found.over.push((over, self.is_snowed_shut(over)));
                    let Some((floor, door)) = self.floor_beside(step.floor, side) else { continue };
                    let roofed = ground(floor).is_some_and(|ground| floor.y < ground.y);
                    // Hardly any stays where it's steep, as on the tips of branches, so none blows in from there.
                    if !roofed || (i == 0 && self.is_steep(step.floor)) || !seen.insert(floor) {
                        continue;
                    }
                    let shut = step.shut || door;
                    if is_near(floor, 0) {
                        found.insides.push(Inside { floor, share, shut });
                    }
                    if i + 1 == UNDER_ROOFS.len() && !shut {
                        let around = || -WINDSWEPT..=WINDSWEPT;
                        for (dx, dz) in around().flat_map(|dx| around().map(move |dz| (dx, dz))) {
                            let ground = ground(step.from + IVec3::new(dx, 0, dz));
                            // Not on top of the roof.
                            found.windswept.extend(ground.filter(|g| (g.y - step.from.y).abs() <= 2));
                        }
                    }
                    next.push(Step { floor, shut, ..step });
                }
            }
            edge = next;
        }
        found
    }

    /// Whether snow fills a cell, so that none blows in there.
    fn is_snowed_shut(&self, p: IVec3) -> bool {
        self.at(p).and_then(Block::snow).is_some_and(|(layers, _)| layers == 8)
    }

    /// The floor that wind gets to from over the one beside it, at most a block higher or lower, and whether
    /// there's a closed door on it.
    pub(crate) fn floor_beside(&self, floor: IVec3, side: IVec3) -> Option<(IVec3, bool)> {
        let mut p = floor + side + IVec3::Y * 2;
        let mut door = false;
        // Snow that's up to here closes it, but not what lies below.
        if self.is_snowed_shut(p) {
            return None;
        }
        while p.y >= floor.y - 1 {
            let block = self.at(p)?;
            if self.is_iced_with(p, block) {
                break;
            }
            door |= block.is_door() && !block.is_open_door();
            let built = block == Block::PackedSnow;
            if !(lets_snow_by(block) || block.is_door() || (self.covering(p).is_some() && !built)) {
                break;
            }
            p.y -= 1;
        }
        let found = (floor.y - 1..=floor.y + 1).contains(&p.y) && {
            let block = self.at(p)?;
            block.is_solid() || self.is_iced_with(p, block)
        };
        found.then_some((p, door))
    }

    /// Snow that blows in under roofs, and settles there, as in `snow_on_chunk`.
    fn snow_inside(&mut self, insides: &[Inside], falls: impl Fn(IVec3) -> f32, keep: f32, turn: u32) {
        for &Inside { floor, share, shut } in insides {
            // What blew in before the door was closed still settles.
            let falls = if shut { 0.0 } else { falls(floor) };
            let lying = self.snow_on(floor);
            // Not by how much there is, as not all of the cells under the top have to be full.
            let cells = (1..8).take_while(|&dy| self.covering(floor + IVec3::Y * dy).is_some()).count();
            let top = floor + IVec3::Y * cells as i32;
            self.pile(top, more_inside(falls, share, keep, lying, self.patch_inside(floor, turn)));
        }
    }

    /// Which columns get part of a layer first, where snow isn't in the open, 0 to 1.
    fn patch_inside(&self, p: IVec3, turn: u32) -> f32 {
        on_turn(place_hash01(self.seed() ^ 0x1CF, p.x, p.z), turn)
    }

    /// Melt the snow in a chunk that's under something, from the top of each pile of it. Returns whether there was any.
    fn melt_covered(&mut self, pos: ChunkPos, melt: Melt, turn: u32) -> bool {
        let mut tops = Vec::new();
        for (x, z) in pos.columns() {
            let under = self.under_snow(IVec3::new(x, self.highest(x, z), z));
            let column = self.chunks[&pos].column(x, z);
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
    fn drift(&self, under: IVec3, way: Vec2) -> (f32, f32) {
        let wall = |p: IVec3| {
            self.at(p).is_some_and(|b| {
                // An open gate too: drifts don't depend on whether it's open when they're added to, or melt.
                (b.is_solid() && !b.is_snow() && !b.is_dug_out() && !b.is_twigs()) || b.in_spruce() == Block::OpenGate
            })
        };
        // The wind goes around what's only a block wide.
        let wide = |p: IVec3, side: IVec3| [side.zyx(), -side.zyx()].iter().any(|&aside| wall(p + aside));
        let fenced = |p: IVec3| self.at(p + IVec3::Y).is_some_and(Block::in_fence);
        if fenced(under) {
            // Between what's on either side, so that there's no ridge or trench along a fence.
            let beside = FLAT_SIDES.map(|side| under + side).into_iter().filter(|&p| !fenced(p));
            let drifts: Vec<_> = beside.map(|p| self.drift(p, way)).collect();
            let average = |of: fn(&(f32, f32)) -> f32| drifts.iter().map(of).sum::<f32>() / drifts.len() as f32;
            return if drifts.is_empty() { (1.0, MAX_COVER) } else { (average(|d| d.0), average(|d| d.1)) };
        }
        let mut most = (1.0, MAX_COVER);
        for side in FLAT_SIDES {
            let windward = side.as_vec3().xz().dot(way).max(0.0);
            for (i, (least, most_here)) in SHELTERED.into_iter().zip(WINDWARD).enumerate() {
                let factor = least + (most_here - least) * windward;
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
            let Some(block) = self.at(top).filter(|&block| !self.melts_snow(top, block)) else { return };
            if let Some(n) = block.snowy_grass() {
                self.set_snow(top, Block::of_snowy_grass(if layers < 0 { n - 1 } else { n + 1 }));
                top.y -= i32::from(layers < 0 && n == 1);
                continue;
            }
            match self.snow_at(top) {
                // What's been built of snow stays.
                Some((_, true)) if layers < 0 => return,
                Some((n, _)) if layers < 0 => {
                    self.set_layers(top, n - 1);
                    top.y -= i32::from(n == 1);
                }
                _ if layers < 0 => return,
                Some((n, _)) if n < 8 => {
                    self.set_layers(top, n + 1);
                    let above = top + IVec3::Y;
                    if let Some(lying) = self.at(above).filter(|b| b.lies_on_snow()) {
                        self.set_snow(above, Block::Air);
                        // Rocks, and what was put there, are still in it, for when it melts.
                        if lying.is_worth_having() {
                            self.set_snow(top, lying);
                            self.bury(top, n + 1);
                        }
                    }
                }
                None if block.has_step() && !self.is_iced_with(top, block) => self.bury(top, 1),
                snow => {
                    top.y += 1;
                    let carries = block.is_solid() || snow.is_some() || self.is_iced_with(top - IVec3::Y, block);
                    let Some(was) = self.at(top).filter(|&b| carries && lets_snow_by(b) && !b.is_leaves()) else {
                        return;
                    };
                    if was.stands_in_snow() {
                        self.bury(top, 1);
                        continue;
                    }
                    self.set_snow(top, was.snowed_on());
                    // The top of tall grass is left standing.
                    let above = top + IVec3::Y;
                    if let Some(grass) = self.at(above).filter(|b| b.is_grass_top()) {
                        self.set_snow(above, grass);
                    }
                }
            }
        }
    }

    /// Whether snow that gets to a cell from above falls on.
    pub(crate) fn lets_fall_past(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| falls_past(block, self.at(p + IVec3::Y)) && !self.keeps_snow_out(p, block))
    }

    /// What's below a cell, past what snow falls past.
    pub(crate) fn floor_below(&self, p: IVec3) -> IVec3 {
        let mut floor = p - IVec3::Y;
        while floor.y > 0 && self.snow_at(floor).is_none() && self.lets_fall_past(floor) {
            floor.y -= 1;
        }
        floor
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

    /// Whether another layer of snow fits on a floor, or in it if that's snow.
    fn has_room_on(&self, floor: IVec3) -> bool {
        self.snow_at(floor).is_some_and(|(layers, _)| layers < 8)
            || self.has_step(floor)
            || self.lets_snow_in(floor + IVec3::Y)
    }

    /// Add layers to whatever is below a cell. They spread, rather than make a tower.
    pub(crate) fn pile_below(&mut self, p: IVec3, layers: i32) {
        // In layers.
        let height = |world: &Self, floor: IVec3| floor.y * 8 + world.snow_at(floor).map_or(8, |s| i32::from(s.0));
        for _ in 0..layers {
            let mut floor = self.floor_below(p);
            for _ in 0..12 {
                let over = floor + IVec3::Y;
                if !self.has_room_on(floor) {
                    // As on a trunk, under leaves. It gets out between those around it.
                    let around = FLAT_SIDES.map(|side| self.floor_below(over + side + IVec3::Y));
                    let next = around.into_iter().min_by_key(|&next| (!self.has_room_on(next), height(self, next)));
                    floor = next.unwrap_or(floor);
                    continue;
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn someone_in_loose_snow_is_lit_as_over_it() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let deep = IVec3::new(3, made::GROUND + 20, 3);
        for (up, block) in [(0, Block::Snow), (1, Block::Snow), (2, Block::Snow3)] {
            world.set(deep + IVec3::Y * up, block);
        }
        assert_eq!(world.over_loose_snow(deep), deep + IVec3::Y * 2);
        assert_eq!(world.over_loose_snow(deep + IVec3::Y * 3), deep + IVec3::Y * 3);
    }

    /// Whatever there was at first, also if it got as deep as it can, and settled after that.
    #[test]
    fn spells_come_to_what_the_weather_does_step_by_step() {
        let p = Vec3::new(37.0, 60.0, 21.0);
        for (seed, day) in (0..4).flat_map(|seed| [7.0, 11.0, 14.0, 18.0].map(|day| (seed, day))) {
            let past = Past::since(&Skies::Usual(seed), day * DAY, (day + 2.0) * DAY);
            for first in [0.0, 8.0, MAX_COVER] {
                let all = past.changes(p).fold(first, |c, change| (c * past.keep() + change).clamp(0.0, MAX_COVER));
                let spells = past.spells(p).into_iter();
                let by_spells = spells.fold(first, |c, s| (c * s.keep + s.change).clamp(0.0, MAX_COVER));
                assert!((all - by_spells).abs() < 0.1, "{seed} {day} {first}: {all} {by_spells}");
            }
        }
    }

    #[test]
    fn only_snow_since_it_last_covered_everything_and_melted_matters() {
        let past = Past::new(1, YEAR);
        let all: Vec<_> = (0..20).map(|z| past.lay(Vec3::new(0.0, 70.0, z as f32 * 500.0))).collect();
        assert!(all.iter().any(|lay| !lay.is_empty()));
        for lay in all {
            assert!(lay.is_sorted_by(|a, b| a.melted.is_some_and(|melted| melted >= b.began)));
            assert!(lay.iter().skip(1).all(|lay| lay.melted.is_none() || lay.most < 1.0));
        }
    }

    #[test]
    fn snow_from_long_ago_makes_no_difference() {
        let p = Vec3::new(37.0, 60.0, 21.0);
        let forgets = |from: f64, to: f64| Past::since(&Skies::Usual(1), from * DAY, to * DAY).forgets(p);
        let winter = crate::climate::AUTUMN / DAY + 5.0;
        assert!(!forgets(winter, winter + 0.1) && !forgets(winter, winter));
        assert!(forgets(winter, winter + YEAR / DAY));
    }

    /// A chunk with a roof of something on posts, over a floor that's a step up, so that snow fills what's open.
    fn with_low_roof(roof: Block) -> (World, ChunkPos) {
        let mut world = made::world(1, 2);
        let p = world.prepare(0, 0).floor().as_ivec3();
        let pos = ChunkPos::of_block(p.x, p.z);
        let corner = IVec3::new(pos.x * SIZE + 4, world.highest(pos.x * SIZE + 7, pos.z * SIZE + 7), pos.z * SIZE + 4);
        for (x, z) in (-2..9).flat_map(|x| (-2..9).map(move |z| (x, z))) {
            let (is_under, is_post) = ((0..7).contains(&x) && (0..7).contains(&z), x % 6 == 0 && z % 6 == 0);
            for y in -8..=8 {
                let block = match y {
                    ..=0 => Block::Stone,
                    4 if is_under => roof,
                    1..4 if is_under && (y == 1 || is_post) => Block::Stone,
                    _ => Block::Air,
                };
                world.set(corner + IVec3::new(x, y, z), block);
            }
        }
        (world, pos)
    }

    /// Let layers fall in the open, or melt, in some turns, with what snow goes by looked for once, and every time. Returns
    /// whether it's the same after each, and whether any opening was filled.
    fn both_ways(roof: Block, falls: &[f32]) -> (bool, bool) {
        let ((mut once, pos), (mut every, _)) = (with_low_roof(roof), with_low_roof(roof));
        let cells = || pos.columns().flat_map(|(x, z)| (0..HEIGHT).map(move |y| IVec3::new(x, y, z)));
        let mut lie = once.lie(pos);
        let (mut same, mut filled) = (true, false);
        for (turn, &falls) in (0..).zip(falls) {
            let melts = |_: &World, _: IVec3| (-falls).max(0.0);
            once.snow_once(pos, &mut lie, |_| falls.max(0.0), Some(&melts), 1.0, Vec2::X, turn, false);
            every.snow_on_chunk(pos, |_| falls.max(0.0), Some(&melts), 1.0, Vec2::X, turn, false);
            same &= cells().all(|p| once.at(p) == every.at(p) && once.buried(p) == every.buried(p));
            filled |= lie.openings.over.iter().any(|o| o.1);
        }
        (same, filled)
    }

    #[test]
    fn it_piles_up_the_same_looked_for_once_or_every_time() {
        assert_eq!(both_ways(Block::Stone, &[3.0; 20]), (true, true));
    }

    #[test]
    fn it_piles_up_the_same_once_a_roof_of_snow_fell_in() {
        let melts_then_falls = [[-2.0; 6], [3.0; 6]].concat();
        assert!(both_ways(Block::of_snow(8), &melts_then_falls).0);
    }

    /// Layers under a roof after some turns, in which as many fall in the open.
    fn inside_after(turns: u32, falls: f32, share: f32, keep: f32, lying: i32) -> i32 {
        (0..turns).fold(lying, |lying, turn| lying + more_inside(falls, share, keep, lying, on_turn(0.0, turn)))
    }

    #[test]
    fn snow_under_roofs_settles_when_none_falls() {
        // As much as in the open, which keeps 0.99^100 = 37% of it.
        let left = inside_after(100, 0.0, UNDER_ROOFS[0], 0.99, 12);
        assert!((3..=6).contains(&left), "{left}");
        assert_eq!(inside_after(100, 0.0, UNDER_ROOFS[0], 0.99, 0), 0);
    }

    #[test]
    fn snow_under_roofs_gets_as_deep_as_what_blows_in_makes_up_for() {
        // 0.1 layers fall in the open, and 1% settles, so 10 layers lie there.
        for share in UNDER_ROOFS {
            for first in [0, 10] {
                let layers = inside_after(1000, 0.1, share, 0.99, first);
                assert!((layers as f32 - 10.0 * share).abs() <= 1.5, "{share} {first}: {layers}");
            }
        }
    }

    #[test]
    fn snow_under_roofs_only_gets_so_deep_but_what_is_deeper_stays() {
        let most = (MAX_COVER * UNDER_ROOFS[2]).ceil() as i32;
        assert_eq!(more_inside(50.0, UNDER_ROOFS[2], 1.0, 0, 0.5), most);
        assert_eq!(more_inside(50.0, UNDER_ROOFS[2], 1.0, most + 3, 0.5), 0);
    }

    #[test]
    fn all_that_changed_since_snow_was_last_logged_is_also_at_edges() {
        let mut world = made::world(1, 2);
        let p = world.prepare(0, 0).floor().as_ivec3();
        let pos = ChunkPos::of_block(p.x, p.z);
        let known = world.log().len();
        // As when snow slides there before it's the chunk's turn.
        world.note_before_snow(pos);
        world.bury(p, 2);
        world.note_before_snow(pos);
        world.log_snow();
        assert_eq!(world.log().len(), known + 1);
        // At the edge of a chunk, it changes how the next one looks too.
        let edge = p.with_x(pos.x * SIZE + SIZE - 1);
        world.note_before_snow(pos);
        world.bury(edge, 2);
        world.log_snow();
        assert_eq!(world.log()[known + 1..].iter().map(|c| c.at.x).collect::<Vec<_>>(), [edge.x]);
        // Not if nothing changes.
        world.note_before_snow(pos);
        world.log_snow();
        assert_eq!(world.log().len(), known + 2);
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

    #[test]
    fn every_column_gets_as_much_whichever_turn_it_starts_with() {
        for (start, patch) in [0, 7, 1000].into_iter().flat_map(|start| (0..10).map(move |p| (start, p as f32 / 10.0)))
        {
            let layers: f32 = (start..start + 100).map(|turn| (0.3 + on_turn(patch, turn)).floor()).sum();
            assert!((layers - 30.0).abs() <= 2.0, "{start} {patch}: {layers}");
        }
    }

    /// Or else the same columns would get more each time.
    #[test]
    fn turns_go_on_where_they_were_in_a_world_that_is_loaded() {
        let mut sim = made::sim(1, 1);
        sim.time = 3.0 * DAY;
        let mut loaded = made::load(&sim.save(), 1).unwrap();
        [&mut sim, &mut loaded].into_iter().for_each(|sim| sim.tick(&crate::Input::default()));
        assert!(sim.world.snow_tick() > TURN);
        assert_eq!(loaded.world.snow_tick(), sim.world.snow_tick());
    }

    #[test]
    fn snow_covers_short_grass_first_and_ends_all_that_it_was_a_block_deep_around() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let ground = IVec3::Y * (made::GROUND + 20);
        world.set(ground, Block::Grass);
        for stage in 1..=crate::grass::STAGES {
            let (grass, top) = Block::of_grass(stage);
            world.set(ground + IVec3::Y, grass);
            world.set(ground + IVec3::Y * 2, top);
            let mut after = |layers: i32| {
                world.pile_on(ground, layers);
                [1, 2].map(|y| world.at(ground + IVec3::Y * y).unwrap())
            };
            let thin = if stage >= 3 { Block::SnowyGrass3 } else { Block::Snow3 };
            assert_eq!(after(3), [thin, top], "{stage}");
            assert_eq!(after(5), [Block::Snow, top], "{stage}");
            assert_eq!(after(-4), [Block::of_snow(4), Block::Air], "{stage}: what was buried stays so");
            assert_eq!(after(8), [Block::Snow, Block::of_snow(4)], "{stage}");
            assert_eq!(after(-12), [Block::Air; 2], "{stage}");
        }
    }

    /// What's built on loose snow has nothing under it once that melts, but deep down it's too cold for that.
    #[test]
    fn what_is_built_on_snow_comes_down_when_it_melts() {
        let mut world = made::world(1, 2);
        world.time = YEAR + DAY / 2.0;
        let p = world.prepare(0, 0).floor().as_ivec3();
        let (built, deep) = (p + IVec3::Y, p - IVec3::Y * 20);
        world.set(p, Block::Snow);
        world.set(built, Block::Planks);
        world.set(deep, Block::of_snow(5));
        world.set(deep + IVec3::Y, Block::Air);
        let pos = ChunkPos::of_block(p.x, p.z);
        let falls = |world: &World| world.failing(pos).floating.contains(&built);
        let mut pass = |time: f64| {
            world.disturbed.clear();
            world.pass_snow(pos, &Weather::new(1, time), &Heat::default(), 600.0, 0);
            (world.disturbed.contains(&pos), falls(&world), world.snow_on(deep - IVec3::Y))
        };
        assert_eq!(pass(crate::climate::WINTER + DAY), (true, false, 5));
        assert_eq!(pass(YEAR + DAY / 2.0), (true, true, 5));
    }

    /// However much there was, and however little. Also where somebody built, where it goes through all that fell and melted.
    #[test]
    fn snow_is_the_same_a_year_later_and_none_lies_over_the_clouds() {
        let after = |layers: f32, is_built_on: bool| {
            let mut world = made::world(1, 2);
            world.time = crate::climate::WINTER;
            let p = world.prepare(8, 8).floor().as_ivec3();
            let pos = ChunkPos::of_block(p.x, p.z);
            let block = if is_built_on { Block::Planks } else { Block::Stone };
            // One roof is just under the clouds, and one is over where they start.
            let clouds = CLOUDS.start as i32;
            let roof = |x: i32, y: i32| (0..16).map(move |i| IVec3::new(x + i % 4, y, i / 4 + 1));
            let roofs = [(1, clouds - 1), (9, clouds)].map(|(x, y)| roof(x, y).collect::<Vec<_>>());
            roofs.iter().flatten().for_each(|&p| world.set(p, block));
            assert_eq!(world.is_built_on(pos), is_built_on);
            world.add_snow(layers);
            world.fall_behind(pos);
            world.time += YEAR + 3.0 * DAY;
            world.catch_up(&[pos]);
            let on = |roof: &[IVec3]| roof.iter().map(|&p| world.snow_on(p)).sum::<i32>();
            assert!(on(&roofs[0]) > 0 && on(&roofs[1]) == 0, "{} {}", on(&roofs[0]), on(&roofs[1]));
            world.snow_on(p - IVec3::Y)
        };
        for is_built_on in [false, true] {
            let (none, lots) = (after(0.0, is_built_on), after(14.0, is_built_on));
            assert!(none.abs_diff(lots) <= 2 && none > 2, "{none} {lots}, built on: {is_built_on}");
        }
    }
}
