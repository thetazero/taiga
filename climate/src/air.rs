//! The air over the whole world, simulated on a coarse grid that wraps around like the world does. All weather is from this:
//! `weather.rs` tells what it's like in a place.
//!
//! - **Wind** follows from how the air spins, as it does where air neither piles up nor thins out. The spin is carried along
//!   by the wind that it makes, and rubs off on the ground.
//! - **Jets** blow along the world where the north meets the south. There are two, as that's on both sides of the cold north,
//!   and they blow opposite ways, so that all in all the air doesn't go around the world.
//! - **Lows** start to spin at random, mostly in the jets, and more in winter. Wind is the strongest around them.
//! - **Warmth** is carried along too, and the ground slowly makes it what's usual at that latitude again. So wind from the
//!   north is cold.
//! - **Wetness** is carried along as well. Air rises in lows, and where warm air slides onto cold, which makes clouds.
//!
//! Air soon forgets how it once was: whatever it's like at first, after `BEFORE` days it only depends on the seed and the
//! time, unless something changed it since. `skies.rs` in `taiga-sim` keeps it for a world, as only the server simulates it.

use crate::seasons::YEAR;
use crate::weather::storminess;
use glam::{IVec2, Mat2, Vec2, Vec4};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex, OnceLock};
use taiga_matter::DAY;
use taiga_matter::grid::grid;
use taiga_matter::latitude::{latitude, latitude_warmth};
use taiga_matter::noise::hash01;
use taiga_matter::torus::{AROUND, closest};

/// How many cells there are around the world, along x and z. A power of 2.
pub const CELLS: usize = 64;
/// How wide one is, in blocks.
pub const CELL: f32 = AROUND as f32 / CELLS as f32;
/// How many steps there are in a day, and how many seconds each is.
const STEPS: usize = 12;
pub const STEP: f32 = DAY as f32 / STEPS as f32;
const DAYS: usize = (YEAR / DAY) as usize;
pub const STEPS_A_YEAR: usize = DAYS * STEPS;
/// After how many days air has forgotten how it was. What's left is less than can be told from none.
const BEFORE: usize = 6;

/// How fast wind of 1 goes, in blocks per second. All weather moves with it.
pub const SPEED: f32 = 6.0;
/// How fast the jets are, in blocks per second, at the ground, and how much faster up where clouds are. All that's in the air
/// is taken along by what's up there, so storms come from far away before they've blown themselves out.
const JET: f32 = 2.3;
const ALOFT: f32 = 3.5;
/// After how many seconds spin is down to about a third, and how far warmth and wetness are from usual.
const RUBS: f32 = 0.6 * DAY as f32;
const WARMS: f32 = 0.3 * DAY as f32;
const DRIES: f32 = 0.25 * DAY as f32;

/// How wet air is that doesn't rise or sink, at the middle latitude, and how much wetter in the far south, over the sea, and in
/// the far north, where it has to snow all year for the ground to stay white; and how much wetter it gets where it spins by 1
/// per second, and where wind brings air that's 1 degree warmer per second.
const USUAL_WET: f32 = -0.05;
const SEA_WET: f32 = 0.06;
const NORTH_WET: f32 = 0.2;
const RISES: f32 = 110.0;
const SLIDES: f32 = 30.0;

/// How often new lows and highs start, in seconds, how many at a time in the whole world, and how long they grow.
const EVERY: f64 = DAY / 6.0;
const STARTING: i32 = 30;
const GROWS: f64 = 0.7 * DAY;
/// How far from their middle they reach, at least and at most, in blocks.
const REACH: [f32; 2] = [900.0, 1600.0];
/// How fast the weakest and the strongest lows would spin if nothing slowed them down, per second. Most are weak.
const LOWS: [f32; 2] = [0.005, 0.028];
/// How many of them are highs, which spin the other way, and how fast.
const HIGHS: f32 = 0.3;
const HIGH: f32 = -0.006;

/// How far around a place the air is bent, in blocks: there it's about 60% of what it is in the middle.
pub const BENDS: f32 = 600.0;

/// The air in a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// In blocks per second, along x and z.
    pub wind: Vec2,
    /// How many degrees warmer it is than at the middle latitude, in the lowlands.
    pub warmth: f32,
    pub wet: f32,
}

/// The air in all cells at the start of a step: its wind along x and z, warmth and wetness, in `STEPS_OF`. So it's exactly the
/// same once it's been saved or told.
#[derive(Clone, PartialEq, Hash, Debug)]
pub struct Frame(Vec<Packed>);

pub type Packed = [i16; 4];

/// What 1 of each is in a `Frame`. The difference is too small to notice.
const STEPS_OF: Vec4 = Vec4::new(1000.0, 1000.0, 400.0, 8000.0);

/// What the air carries along, by cell: how fast it spins, per second, warmth and wetness.
#[derive(Clone, PartialEq, Debug)]
pub struct State(Vec<Vec4>);

/// Which step a time is in, since the start of the world.
pub fn step_at(time: f64) -> i64 {
    (time / f64::from(STEP)).floor() as i64
}

/// When that starts.
pub fn start_of(step: i64) -> f64 {
    step as f64 * f64::from(STEP)
}

impl Frame {
    /// Without any wind or clouds.
    pub fn blank() -> Self {
        Self(vec![[0; 4]; CELLS * CELLS])
    }

    fn of(air: &[Vec4]) -> Self {
        Self(air.iter().map(|v| (*v * STEPS_OF).round().to_array().map(|v| v as i16)).collect())
    }

    #[inline]
    fn cell(&self, i: usize) -> Vec4 {
        let [x, y, z, w] = self.0[i];
        Vec4::new(x.into(), y.into(), z.into(), w.into()) / STEPS_OF
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut all = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]));
        let cells = std::iter::from_fn(|| Some([all.next()?, all.next()?, all.next()?, all.next()?]));
        Some(Self(cells.collect())).filter(|frame| frame.0.len() == CELLS * CELLS)
    }

    /// The part of it from a corner as in `Near::around`.
    pub fn near(&self, step: i64, corner: IVec2) -> Near {
        Near { step, corner, cells: Near::cells(corner).map(|i| self.0[i]).collect() }
    }

    /// Know more of it. What isn't told stays as it was.
    pub fn learn(&mut self, near: &Near) {
        for (i, cell) in Near::cells(near.corner).zip(&near.cells) {
            self.0[i] = *cell;
        }
    }
}

/// A part of a `Frame`: all that's seen from a place in it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Near {
    pub step: i64,
    /// Its first cell, along x and z.
    corner: IVec2,
    cells: Vec<Packed>,
}

impl Near {
    /// How many cells of it there are along x and z. That's as far as clouds are seen, about 3 km, and what's around that
    /// for it to be smooth.
    const SIDE: i32 = 20;

    /// Whether it can be what another computer told.
    pub fn is_whole(&self) -> bool {
        let cells = 0..CELLS as i32;
        self.cells.len() == (Self::SIDE * Self::SIDE) as usize
            && cells.contains(&self.corner.x)
            && cells.contains(&self.corner.y)
    }

    /// The corner of what's around a place.
    pub fn around(x: f32, z: f32) -> IVec2 {
        let cell = |v: f32| (v / CELL).floor() as i32 - (Self::SIDE / 2 - 1);
        IVec2::new(cell(x), cell(z)).rem_euclid(IVec2::splat(CELLS as i32))
    }

    fn cells(corner: IVec2) -> impl Iterator<Item = usize> {
        let cell = |v: i32| v.rem_euclid(CELLS as i32) as usize;
        grid(0..Self::SIDE, 0..Self::SIDE).map(move |(z, x)| cell(corner.y + z) * CELLS + cell(corner.x + x))
    }
}

/// The air of the whole world at a time.
#[derive(Clone, Debug)]
pub struct Now {
    /// At the start of the step it is, and of the next, and how much of the way to that it is.
    frames: [Arc<Frame>; 2],
    part: f32,
}

impl Now {
    pub fn new(frames: [Arc<Frame>; 2], time: f64) -> Self {
        Self { frames, part: ((time - start_of(step_at(time))) / f64::from(STEP)) as f32 }
    }

    pub fn at(&self, x: f32, z: f32) -> Air {
        // It goes along the jets between steps, rather than fade out here and in over there.
        let goes = aloft(z) * STEP;
        let seen = |i: usize| {
            let there = Vec2::new(x, z) + goes * (i as f32 - self.part);
            Spots::new(there / CELL).smooth(|cell| self.frames[i].cell(cell))
        };
        let [from, to] = [0, 1].map(seen);
        Air::of(from.lerp(to, self.part))
    }
}

impl Air {
    fn of(seen: Vec4) -> Self {
        let [x, y, z, w] = seen.to_array();
        Self { wind: Vec2::new(x, y), warmth: z, wet: w }
    }
}

/// How the air was in the past year and is at the start of `step` and the next, if nothing ever changed it. The oldest is
/// first. Also returns what those last two carry along.
pub fn past_year(seed: u32, step: i64) -> (Vec<Arc<Frame>>, [State; 2]) {
    // Tests play in the same new worlds again and again. In a released game, it'd only take memory.
    #[cfg(debug_assertions)]
    {
        static KNOWN: taiga_matter::by_seed::BySeed<(Vec<Arc<Frame>>, [State; 2]), (u32, i64)> =
            taiga_matter::by_seed::BySeed::new(4);
        KNOWN.get((seed, step), || find_past_year(seed, step))
    }
    #[cfg(not(debug_assertions))]
    find_past_year(seed, step)
}

fn find_past_year(seed: u32, step: i64) -> (Vec<Arc<Frame>>, [State; 2]) {
    let first = step - STEPS_A_YEAR as i64;
    let mut state = State::still();
    for step in first - (BEFORE * STEPS) as i64..first {
        state = state.next(seed, step);
    }
    let mut frames = Vec::with_capacity(STEPS_A_YEAR + 2);
    for step in first..step {
        let (frame, next) = state.frame_and_next(seed, step);
        frames.push(Arc::new(frame));
        state = next;
    }
    let next = state.next(seed, step);
    frames.extend([&state, &next].map(|state| Arc::new(state.frame())));
    (frames, [state, next])
}

/// A day, by its steps, and the end of the last.
struct Day {
    frames: Vec<Arc<Frame>>,
    end: State,
}

#[derive(Default)]
struct Year([OnceLock<Arc<Day>>; DAYS]);

/// How many years are remembered of worlds that nobody plays in. Tests look at many.
const REMEMBERED: usize = 32;
/// By seed and number, the ones used last at the end.
static YEARS: Mutex<Vec<((u32, i64), Arc<Year>)>> = Mutex::new(Vec::new());

/// How the air is at the start of the step that a time is in, and of the next, in a world where nothing ever changed it. It's
/// quick to look at any time, as each year is simulated by itself.
pub fn usual(seed: u32, time: f64) -> [Arc<Frame>; 2] {
    let step = step_at(time);
    let number = step.div_euclid(STEPS_A_YEAR as i64);
    let step = step.rem_euclid(STEPS_A_YEAR as i64) as usize;
    let day = year(seed, number).day(seed, number, step / STEPS);
    [0, 1].map(|i| day.frames[step % STEPS + i].clone())
}

fn year(seed: u32, number: i64) -> Arc<Year> {
    let mut years = YEARS.lock().unwrap_or_else(|e| e.into_inner());
    let key = (seed, number);
    if years.last().is_none_or(|last| last.0 != key) {
        let found = years.iter().position(|y| y.0 == key).map(|i| years.remove(i).1);
        if years.len() >= REMEMBERED {
            years.remove(0);
        }
        years.push((key, found.unwrap_or_default()));
    }
    years[years.len() - 1].1.clone()
}

impl Year {
    fn day(&self, seed: u32, number: i64, day: usize) -> Arc<Day> {
        let start = |day: i64| (number * DAYS as i64 + day) * STEPS as i64;
        let make = || {
            let state = match day {
                0 => (start(-(BEFORE as i64))..start(0)).fold(State::still(), |state, step| state.next(seed, step)),
                _ => self.day(seed, number, day - 1).end.clone(),
            };
            Arc::new(Day::new(seed, start(day as i64), state))
        };
        self.0[day].get_or_init(make).clone()
    }
}

impl Day {
    fn new(seed: u32, start: i64, mut state: State) -> Self {
        let mut frames = Vec::with_capacity(STEPS + 1);
        for step in start..start + STEPS as i64 {
            let (frame, next) = state.frame_and_next(seed, step);
            frames.push(Arc::new(frame));
            state = next;
        }
        frames.push(Arc::new(state.frame()));
        Self { frames, end: state }
    }
}

/// The middle of a row of cells, along z.
fn row(z: usize) -> f32 {
    z as f32 * CELL
}

/// How far a latitude is into a jet: 1 in the middle of the one where everyone starts, and -1 in that of the other.
fn jet(z: f32) -> f32 {
    (z / AROUND as f32 * TAU).cos()
}

/// How much faster air goes up where clouds are, along x and z, than at the ground.
pub fn aloft(z: f32) -> Vec2 {
    Vec2::X * ALOFT * jet(z)
}

fn usual_wet(z: f32) -> f32 {
    let latitude = latitude(z);
    // Not much until it's far north.
    USUAL_WET + if latitude > 0.0 { SEA_WET * latitude } else { NORTH_WET * latitude * latitude }
}

impl State {
    /// Air that only has what's usual everywhere.
    fn still() -> Self {
        Self(
            (0..CELLS * CELLS)
                .map(|i| Vec4::new(0.0, latitude_warmth(row(i / CELLS)), usual_wet(row(i / CELLS)), 0.0))
                .collect(),
        )
    }

    /// The wind that spinning makes: around what spins, less the farther away. Whatever way around the world that is.
    fn winds(&self) -> Vec<Vec2> {
        let mut waves: Vec<_> = self.0.iter().map(|cell| Vec2::new(cell.x, 0.0)).collect();
        transform(&mut waves, 1.0);
        let number = |i: usize| (if i > CELLS / 2 { i as f32 - CELLS as f32 } else { i as f32 }) * TAU / AROUND as f32;
        for (i, wave) in waves.iter_mut().enumerate() {
            let way = Vec2::new(number(i % CELLS), number(i / CELLS));
            // What all of it spins by together can't be on a world without edges.
            *wave = if i == 0 { Vec2::ZERO } else { -way.rotate(*wave) / way.length_squared() };
        }
        transform(&mut waves, -1.0);
        waves.iter_mut().for_each(|wind| *wind /= (CELLS * CELLS) as f32);
        waves
    }

    fn seen(&self) -> Vec<Vec4> {
        self.seen_in(&self.winds())
    }

    fn seen_in(&self, winds: &[Vec2]) -> Vec<Vec4> {
        let cells = self.0.iter().zip(winds);
        cells.map(|(cell, wind)| Vec4::new(wind.x, wind.y, cell.y, cell.z)).collect()
    }

    pub fn frame(&self) -> Frame {
        Frame::of(&self.seen())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|v| v.truncate().to_array()).flat_map(f32::to_le_bytes).collect()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut all = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let cells = std::iter::from_fn(|| Some(Vec4::new(all.next()?, all.next()?, all.next()?, 0.0)));
        Some(Self(cells.collect())).filter(|state| state.0.len() == CELLS * CELLS)
    }

    /// Have the air at a place, and less so around it, become what `to` makes of it, or a share of the way there. It's like
    /// that for as far as it goes along the jets in a step, both ways, so that it's also there between steps: see `Now::at`.
    pub fn bend(&mut self, at: Vec2, to: impl FnOnce(Air) -> Air, share: f32) {
        let spots = Spots::new(at / CELL);
        let seen_at = |cells: &[Vec4]| Air::of(spots.smooth(|i| cells[i]));
        let is = seen_at(&self.seen());
        let to = to(is);
        // How far each cell is from there, whatever way around the world.
        let off = |i: usize| {
            let cell = Vec2::new((i % CELLS) as f32, (i / CELLS) as f32) * CELL;
            Vec2::new(closest(cell.x, at.x), closest(cell.y, at.y)) - at
        };
        // And how much it's bent.
        let goes = aloft(at.y).x.abs() * STEP;
        let bends = |off: Vec2| {
            let past = Vec2::new((off.x.abs() - goes).max(0.0), off.y);
            (-past.length_squared() / (2.0 * BENDS * BENDS)).exp()
        };
        // How much of that is seen there, as it's smoothed.
        let whole = spots.smooth(|i| Vec4::splat(bends(off(i)))).x;
        let near: Vec<f32> = (0..CELLS * CELLS).map(|i| bends(off(i)) / whole).collect();
        let becomes = |i: usize| {
            let cell = Vec2::new(self.0[i].y, self.0[i].z);
            cell.lerp(Vec2::new(to.warmth, to.wet), near[i].min(1.0))
        };
        // What's still missing there, as those around it aren't bent as much.
        let seen = spots.smooth(|i| becomes(i).extend(0.0).extend(0.0));
        let missing = Vec2::new(to.warmth - seen.x, to.wet - seen.y);
        let blows = to.wind - is.wind;
        // Air that streams along x or z in the middle, and back around both sides, spins like this.
        const STEPS: f32 = 60.0;
        let streams = [Vec2::X, Vec2::Y].map(|way| {
            let stream = |off: Vec2| off.dot(way.perp()) * bends(off);
            let spins = |i: usize| {
                let off = off(i);
                let around = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y].map(|to| stream(off + to * STEPS));
                (around.iter().sum::<f32>() - 4.0 * stream(off)) / (STEPS * STEPS)
            };
            Self((0..CELLS * CELLS).map(|i| Vec4::new(spins(i), 0.0, 0.0, 0.0)).collect())
        });
        // How much it takes of each for it to blow that way.
        let [x, z] = streams.each_ref().map(|stream| seen_at(&stream.seen()).wind);
        let much = Mat2::from_cols(x, z).inverse() * blows;
        let spins = |i: usize| streams[0].0[i].x * much.x + streams[1].0[i].x * much.y;
        let bent: Vec<Vec4> = (0..CELLS * CELLS)
            .map(|i| {
                let becomes = becomes(i) + missing * near[i];
                Vec4::new(self.0[i].x + spins(i), becomes.x, becomes.y, 0.0)
            })
            .collect();
        for (cell, bent) in self.0.iter_mut().zip(bent) {
            *cell += (bent - *cell) * share;
        }
    }

    /// What becomes of it in a step.
    pub fn next(&self, seed: u32, step: i64) -> Self {
        self.next_in(&self.winds(), seed, step)
    }

    /// Both what it's like and what becomes of it, as its winds take most of the time.
    fn frame_and_next(&self, seed: u32, step: i64) -> (Frame, Self) {
        let winds = self.winds();
        (Frame::of(&self.seen_in(&winds)), self.next_in(&winds, seed, step))
    }

    fn next_in(&self, winds: &[Vec2], seed: u32, step: i64) -> Self {
        let starting = starting(seed, start_of(step));
        let mut cells = Vec::with_capacity(CELLS * CELLS);
        for z in 0..CELLS {
            let (at, [north, south]) = (row(z), [-CELL, CELL].map(|by| row(z) + by));
            let warmer = (latitude_warmth(south) - latitude_warmth(north)) / (2.0 * CELL);
            let jet = JET * (jet(south) - jet(north)) / (2.0 * CELL);
            let usual = Vec4::new(jet, latitude_warmth(at), usual_wet(at), 0.0);
            for x in 0..CELLS {
                let i = z * CELLS + x;
                // What's here now came from there.
                let from = Vec2::new(x as f32, z as f32) - (winds[i] + aloft(at)) * STEP / CELL;
                let carried = Spots::new(from).sharp(|i| self.0[i]);
                let rises = RISES * carried.x - SLIDES * winds[i].y * warmer;
                let usual = usual + Vec4::new(starting[i], 0.0, rises, 0.0);
                cells.push(carried + (usual - carried) * Vec4::new(STEP / RUBS, STEP / WARMS, STEP / DRIES, 0.0));
            }
        }
        Self(cells)
    }
}

/// How fast lows and highs that are starting make air spin in each cell.
fn starting(seed: u32, time: f64) -> Vec<f32> {
    let mut spins = vec![0.0f32; CELLS * CELLS];
    let last = (time / EVERY).floor() as i64;
    let first = ((time - GROWS) / EVERY).ceil() as i64;
    for (group, i) in (first..=last).flat_map(|group| (0..STARTING).map(move |i| (group, i))) {
        let random = |salt: u32| hash01(seed ^ 0x5401 ^ salt << 8, group as i32, i);
        let at = Vec2::new(random(1), random(2)) * AROUND as f32;
        let jet = jet(at.y);
        // Where warm and cold air are close to each other.
        if random(3) > jet.abs() {
            continue;
        }
        let started = group as f64 * EVERY;
        let age = (time - started) as f32;
        let grows = (age / GROWS as f32 * TAU / 2.0).sin().powi(2);
        let strong = random(4).powi(3);
        let spin = if random(5) < HIGHS { HIGH } else { LOWS[0] + (LOWS[1] - LOWS[0]) * strong } * storminess(started);
        let reach = REACH[0] + (REACH[1] - REACH[0]) * random(6);
        let middle = at + (Vec2::X * JET * jet + aloft(at.y)) * age;
        // The same around both sides of the world.
        let along = |middle: f32| -> [f32; CELLS] {
            std::array::from_fn(|i| {
                let off = closest(i as f32 * CELL, middle) - middle;
                (-off * off / (2.0 * reach * reach)).exp()
            })
        };
        let (xs, zs) = (along(middle.x), along(middle.y));
        for (row, z) in spins.chunks_exact_mut(CELLS).zip(zs).filter(|(_, z)| *z > 1e-3) {
            row.iter_mut().zip(xs).for_each(|(cell, x)| *cell += spin * grows * z * x);
        }
    }
    spins
}

/// The cells around a place, and how far it is between them.
struct Spots {
    xs: [usize; 4],
    zs: [usize; 4],
    part: Vec2,
}

impl Spots {
    /// `at` is in cells.
    fn new(at: Vec2) -> Self {
        let corner = at.floor();
        let around = |v: f32| std::array::from_fn(|i| (v as i32 + i as i32 - 1).rem_euclid(CELLS as i32) as usize);
        Self { xs: around(corner.x), zs: around(corner.y), part: at - corner }
    }

    fn sum(&self, cells: impl Fn(usize) -> Vec4, weights: impl Fn(f32) -> [f32; 4]) -> Vec4 {
        let (xs, zs) = (weights(self.part.x), weights(self.part.y));
        // The weather is looked up all the time. As loops, this is far faster in debug builds.
        let mut sum = Vec4::ZERO;
        for (z, by_z) in self.zs.into_iter().zip(zs) {
            let mut row = Vec4::ZERO;
            for (x, by_x) in self.xs.into_iter().zip(xs) {
                row += cells(z * CELLS + x) * by_x;
            }
            sum += row * by_z;
        }
        sum
    }

    /// With no edges where one cell meets the next.
    fn smooth(&self, cells: impl Fn(usize) -> Vec4) -> Vec4 {
        self.sum(cells, |t| {
            let (s, t2, t3) = (1.0 - t, t * t, t * t * t);
            [s * s * s, 3.0 * t3 - 6.0 * t2 + 4.0, -3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0, t3].map(|w| w / 6.0)
        })
    }

    /// The same as the cells have, where one is. This doesn't blur what's carried along.
    fn sharp(&self, cells: impl Fn(usize) -> Vec4) -> Vec4 {
        self.sum(cells, |t| {
            let (t2, t3) = (t * t, t * t * t);
            [-t3 + 2.0 * t2 - t, 3.0 * t3 - 5.0 * t2 + 2.0, -3.0 * t3 + 4.0 * t2 + t, t3 - t2].map(|w| w / 2.0)
        })
    }
}

/// Turn numbers by place into the waves around the world that add up to them, or back with a `way` of -1. Each is a complex
/// number, and they're the sum of all rather than the average.
fn transform(cells: &mut [Vec2], way: f32) {
    let turn = |cells: &mut [Vec2]| {
        cells.chunks_exact_mut(CELLS).for_each(|row| transform_row(row, way));
        for z in 0..CELLS {
            (0..z).for_each(|x| cells.swap(z * CELLS + x, x * CELLS + z));
        }
    };
    turn(cells);
    turn(cells);
}

/// A fast Fourier transform.
fn transform_row(row: &mut [Vec2], way: f32) {
    static TURNS: OnceLock<[Vec2; CELLS / 2]> = OnceLock::new();
    let turns = TURNS.get_or_init(|| std::array::from_fn(|i| Vec2::from_angle(-TAU * i as f32 / CELLS as f32)));
    for i in 0..CELLS {
        let to = i.reverse_bits() >> (usize::BITS - CELLS.trailing_zeros());
        if i < to {
            row.swap(i, to);
        }
    }
    let mut half = 1;
    while half < CELLS {
        for part in row.chunks_exact_mut(2 * half) {
            let (near, far) = part.split_at_mut(half);
            for (i, (a, b)) in near.iter_mut().zip(far).enumerate() {
                let turn = turns[i * CELLS / (2 * half)];
                let turned = Vec2::new(turn.x, turn.y * way).rotate(*b);
                (*a, *b) = (*a + turned, *a - turned);
            }
        }
        half *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seasons::WINTER;

    /// Places all over the world.
    fn places() -> impl Iterator<Item = Vec2> {
        (0..400).map(|i| Vec2::new((i % 20) as f32, (i / 20) as f32) * 1600.0 - 16_000.0)
    }

    fn at(seed: u32, time: f64, p: Vec2) -> Air {
        Now::new(usual(seed, time), time).at(p.x, p.y)
    }

    #[test]
    fn a_low_has_wind_around_it() {
        let mut state = State::still();
        let middle = CELLS / 2 * CELLS + CELLS / 2;
        state.0[middle].x = 0.01;
        let winds = state.winds();
        // Seen from above, with north up, it goes to the left.
        let [east, north, west, south] =
            [1, -(CELLS as i32), -1, CELLS as i32].map(|by| winds[(middle as i32 + by) as usize]);
        assert!(north.x < -0.1 && west.y > 0.1 && south.x > 0.1 && east.y < -0.1, "{north} {west} {south} {east}");
        assert!(winds[0].length() < 0.2 * east.length());
        let all = winds.iter().sum::<Vec2>() / winds.len() as f32;
        assert!(all.length() < 1e-4, "it doesn't go around the world: {all}");
    }

    #[test]
    fn it_is_the_same_all_the_way_around() {
        let around = AROUND as f32;
        for p in places() {
            let [here, east, south] = [Vec2::ZERO, Vec2::X, Vec2::Y].map(|by| at(1, WINTER, p + by * around));
            for other in [east, south] {
                assert!((here.wind - other.wind).length() < 1e-2 && (here.warmth - other.warmth).abs() < 1e-2);
                assert!((here.wet - other.wet).abs() < 1e-3);
            }
        }
    }

    /// Each year is simulated by itself here, so it has to have become what it would have been.
    #[test]
    fn nothing_jumps_at_new_year() {
        for year in [0.0, 1.0] {
            for p in places() {
                let [before, after] = [-0.001, 0.001].map(|by| at(2, year * YEAR + by, p));
                assert!((before.wind - after.wind).length() < 0.02, "{p} {before:?} {after:?}");
                assert!((before.warmth - after.warmth).abs() < 0.05 && (before.wet - after.wet).abs() < 0.005);
            }
        }
    }

    #[test]
    fn it_blows_from_everywhere_but_mostly_along_the_jets() {
        // Out of 100, how often it blows toward the east, south, west and north.
        let ways = |z: f32| {
            let mut ways = [0; 4];
            for i in 0..4000 {
                let wind = at(3, f64::from(i / 10) * YEAR / 400.0, Vec2::new((i % 10) as f32 * 3200.0, z)).wind;
                ways[(wind.to_angle() / TAU * 4.0).round().rem_euclid(4.0) as usize] += 1;
            }
            ways.map(|n| n / 40)
        };
        let (here, far) = (ways(0.0), ways(AROUND as f32 / 2.0));
        assert!(here[0] > 35 && far[2] > 35 && here.iter().chain(&far).all(|&n| n >= 3), "{here:?} {far:?}");
    }

    /// What it's like in a jet was like that farther up it a while ago, rather than in the same place.
    #[test]
    fn weather_comes_with_the_jets() {
        let (mut upwind, mut here, ago) = (0.0, 0.0, 400.0);
        for (i, z) in (0..1000).flat_map(|i| [0.0, AROUND as f32 / 2.0].map(|z| (i, z))) {
            let (time, p) = (f64::from(i / 10) * YEAR / 100.0, Vec2::new((i % 10) as f32 * 3200.0, z));
            let now = at(4, time, p);
            let was = |p: Vec2| (at(4, time - f64::from(ago), p).wet - now.wet).abs();
            upwind += was(p - (Vec2::X * JET * jet(z) + aloft(z)) * ago);
            here += was(p);
        }
        assert!(upwind < 0.8 * here, "{upwind} {here}");
    }

    /// How different air is at the most, anywhere.
    fn off(a: &Frame, b: &Frame) -> Vec4 {
        (0..CELLS * CELLS).map(|i| (a.cell(i) - b.cell(i)).abs()).fold(Vec4::ZERO, Vec4::max)
    }

    #[test]
    fn it_forgets_how_it_was() {
        let to = (BEFORE * STEPS) as i64;
        let before = (-to..0).fold(State::still(), |state, step| state.next(5, step));
        let [old, new] = [before, State::still()].map(|state| (0..to).fold(state, |state, step| state.next(5, step)));
        let off = off(&old.frame(), &new.frame());
        assert!(off.cmplt(Vec4::new(0.02, 0.02, 0.02, 0.002)).all(), "{off}");
    }

    #[test]
    fn it_can_be_bent_in_a_place() {
        let mut state = (0..STEPS as i64).fold(State::still(), |state, step| state.next(6, step));
        // Across the edge of the grid, and between cells.
        let p = Vec2::new(-130.0, 220.0);
        let at = |state: &State, p: Vec2| Now::new([0, 1].map(|_| Arc::new(state.frame())), 0.0).at(p.x, p.y);
        let far = Vec2::new(9000.0, -4000.0);
        let (was, was_far) = (at(&state, p), at(&state, far));
        let to = Air { wind: Vec2::new(-5.0, 6.0), warmth: -20.0, wet: 0.5 };
        // Halfway first.
        state.bend(p, |_| to, 0.5);
        let half = at(&state, p);
        assert!((half.warmth - (was.warmth + to.warmth) / 2.0).abs() < 0.05, "{half:?}");
        state.bend(p, |_| to, 1.0);
        let is = at(&state, p);
        assert!((is.wind - to.wind).length() < 0.05, "{is:?}");
        assert!((is.warmth - to.warmth).abs() < 0.05 && (is.wet - to.wet).abs() < 0.005, "{is:?}");
        // It's not the whole world that's different.
        let is = at(&state, far);
        assert!((is.wind - was_far.wind).length() < 0.05 && (is.wet - was_far.wet).abs() < 0.005, "{is:?} {was_far:?}");
    }

    #[test]
    fn what_is_told_is_all_that_is_seen_from_a_place() {
        let frames = usual(7, WINTER);
        let now = Now::new(frames.clone(), WINTER + 50.0);
        for p in places() {
            let told = frames.clone().map(|frame| {
                let mut told = Frame::blank();
                told.learn(&frame.near(0, Near::around(p.x, p.y)));
                Arc::new(told)
            });
            let told = Now::new(told, WINTER + 50.0);
            for way in [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y, Vec2::ONE, Vec2::NEG_ONE] {
                let there = p + way * 2900.0;
                assert_eq!(told.at(there.x, there.y), now.at(there.x, there.y));
            }
        }
    }

    #[test]
    fn frames_come_back_from_bytes() {
        let state = State::still().next(8, 0);
        assert_eq!(Frame::from_bytes(&state.frame().to_bytes()), Some(state.frame()));
        assert_eq!(State::from_bytes(&state.to_bytes()), Some(state));
        assert_eq!((Frame::from_bytes(&[1, 2, 3]), State::from_bytes(&[])), (None, None));
    }
}
