//! How much snow and ice there is now, all over the world, whether anything is loaded there or not. It's by the same rules as
//! in chunks, but coarse: near players, their blocks are what counts.
//!
//! It's kept up to date with only the weather since the last time, a row at a time, and always for whole minutes of that. So
//! it's the same whenever that's done.

use crate::background;
use crate::climate::YEAR;
use crate::generate::WATER_LEVEL;
use crate::heat::{Warms, Water, snow_on_ice};
use crate::ranks::Sorts;
use crate::skies::Skies;
use crate::snow::{MAX_COVER, PAST_STEP, SETTLE_RATE, rate, settled};
use crate::torus::{AROUND, settle};
use crate::{Point, Weather};
use glam::{IVec2, Vec2, Vec3, Vec4};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;

/// There's a spot every so many blocks, along x and z, and so many of them around the world.
pub const SPACING: i32 = 256;
pub const SPOTS: usize = (AROUND / SPACING) as usize;
const _: () = assert!(AROUND % SPACING == 0);
/// The heights that it's known at, and how deep the water is that ice is known for.
pub const LOWEST: f32 = WATER_LEVEL as f32 + 20.0;
pub const HEIGHTS: f32 = 40.0;
pub const DEPTHS: [i32; 3] = [1, 4, 8];
/// The one that the snow shown on ice is for.
const SHOWN_DEPTH: usize = 1;
/// After how many minutes it's saved again. What's missing is made up for when it's loaded.
const SAVED_EVERY: i64 = 10;

/// What there is at a spot.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    /// Layers of snow on open ground, from the lowest height up.
    snow: [f32; 4],
    /// Water of each of the depths, and the layers of snow on its ice.
    waters: [(Water, f32); 3],
}

impl Default for Spot {
    fn default() -> Self {
        Self { snow: [0.0; 4], waters: [(Water::default(), 0.0); 3] }
    }
}

/// How many numbers it's saved as.
const NUMBERS: usize = 16;

impl Spot {
    fn pass(&mut self, weather: &Weather, at: IVec2) {
        let seconds = PAST_STEP as f32;
        let column = weather.column(at.x as f32, at.y as f32);
        for (i, snow) in self.snow.iter_mut().enumerate() {
            *snow = settled(*snow, &column.at(LOWEST + i as f32 * HEIGHTS), seconds);
        }
        let here = column.at(WATER_LEVEL as f32);
        for ((water, snow), depth) in self.waters.iter_mut().zip(DEPTHS) {
            water.pass(here.temperature, here.sun, true, depth, 1.0, *snow, seconds);
            *snow = snow_on_ice(water, *snow, 1.0 - SETTLE_RATE * seconds, rate(&here) * seconds);
        }
    }

    /// As it's told and drawn: snow from 0 up to 255 for `MAX_COVER`, from the lowest height up. Then how thick the ice is on
    /// water of each depth, up to 255 for a block, and the snow on it.
    fn shown(&self) -> Shown {
        let part = |v: f32| (v * 255.0).round() as u8;
        let [a, b, c, d] = self.snow.map(|snow| part(snow / MAX_COVER));
        let [i, j, k] = self.waters.map(|(water, _)| part(water.ice));
        [a, b, c, d, i, j, k, part(self.waters[SHOWN_DEPTH].1 / MAX_COVER)]
    }

    fn numbers(&self) -> [f32; NUMBERS] {
        let mut all = [0.0; NUMBERS];
        all[..4].copy_from_slice(&self.snow);
        for (to, (water, snow)) in all[4..].chunks_exact_mut(4).zip(&self.waters) {
            to.copy_from_slice(&[water.top, water.bottom, water.ice, *snow]);
        }
        all
    }

    fn of_numbers(all: [f32; NUMBERS]) -> Self {
        let water =
            |i: usize| (Water { top: all[i], bottom: all[i + 1], ice: all[i + 2], ..Water::default() }, all[i + 3]);
        Self { snow: [all[0], all[1], all[2], all[3]], waters: [water(4), water(8), water(12)] }
    }
}

pub(crate) type Shown = [u8; 8];

/// The snow and ice at the spots of the whole world, as it's drawn, by row, from z of 0. A row is shared until it changes.
/// Empty as long as it isn't known.
#[derive(Clone, Default, PartialEq)]
pub struct Cover(Vec<Arc<Vec<Shown>>>);

impl Cover {
    /// What it's like in a world where nothing ever changed the weather.
    pub fn usual(seed: u32, time: f64) -> Self {
        let (until, wanted) = (due(0, time), Arc::new(()));
        let rows = fill(&year(&Skies::Usual(seed), until), until, &Arc::downgrade(&wanted));
        Self(rows.into_iter().map(|row| row.shown).collect())
    }

    /// The same, but everywhere like it is in one place, which is much quicker to find out. For tests.
    pub fn all_like(seed: u32, time: f64, p: Vec2) -> Self {
        let mut spot = Spot::default();
        year(&Skies::Usual(seed), due(0, time)).iter().for_each(|weather| spot.pass(weather, p.as_ivec2()));
        Self(vec![Arc::new(vec![spot.shown(); SPOTS]); SPOTS])
    }

    pub fn is_known(&self) -> bool {
        !self.0.is_empty()
    }

    /// Whether all of it is as it was in another.
    pub fn is_same(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// At a spot, counted from the middle of the world.
    pub fn spot(&self, spot: IVec2) -> Shown {
        let IVec2 { x, y } = spot.rem_euclid(IVec2::splat(SPOTS as i32));
        self.0.get(y as usize).map_or(Shown::default(), |row| row[x as usize])
    }

    /// Between the four spots around a place: the snow at each height, or the ice.
    fn mixed(&self, p: Vec2, ice: bool) -> Vec4 {
        let p = p / SPACING as f32;
        let (corner, part) = (p.floor(), p - p.floor());
        let at = |x: i32, z: i32| {
            let [a, b, c, d, i, j, k, l] = self.spot(corner.as_ivec2() + IVec2::new(x, z));
            Vec4::from((if ice { [i, j, k, l] } else { [a, b, c, d] }).map(f32::from)) / 255.0
        };
        let row = |z: i32| at(0, z).lerp(at(1, z), part.x);
        row(0).lerp(row(1), part.y)
    }

    /// Layers of snow on open ground.
    pub fn snow(&self, p: Vec3) -> f32 {
        let heights = self.mixed(Vec2::new(p.x, p.z), false);
        let up = ((p.y - LOWEST) / HEIGHTS).clamp(0.0, 3.0);
        let low = up.min(2.0) as usize;
        MAX_COVER * (heights[low] + (heights[low + 1] - heights[low]) * (up - low as f32))
    }

    /// How thick the ice is on water like each of `DEPTHS`, in blocks, and the layers of snow on it.
    pub fn ice(&self, p: Vec2) -> Vec4 {
        self.mixed(p, true) * Vec4::new(1.0, 1.0, 1.0, MAX_COVER)
    }

    /// Learn what a server told of it.
    pub(crate) fn learn(&mut self, rows: Vec<RowNews>) {
        if self.0.is_empty() && !rows.is_empty() {
            self.0 = vec![Arc::new(vec![Shown::default(); SPOTS]); SPOTS];
        }
        for (z, row) in rows {
            self.0[z] = row;
        }
    }
}

/// A row that was told, from all of its bytes.
pub(crate) fn row_from_bytes(bytes: &[u8]) -> Option<Vec<Shown>> {
    let row: Vec<Shown> = bytes.chunks_exact(8).filter_map(|spot| spot.try_into().ok()).collect();
    (row.len() == SPOTS && bytes.len() == SPOTS * 8).then_some(row)
}

/// A row that changed: its number, and what's in it now.
pub(crate) type RowNews = (usize, Arc<Vec<Shown>>);

/// Which rows a client was told.
#[derive(Default)]
pub(crate) struct CoverTold(Vec<Option<Arc<Vec<Shown>>>>);

impl CoverTold {
    /// Whether the client has all of it, if there's any.
    pub fn has_all(&self, cover: &Cover) -> bool {
        self.0.len() == cover.0.len()
    }

    /// Up to so many rows that are new, the nearest to the player first. If they have none yet, it's all of them: what's
    /// missing would look bare.
    pub fn news(&mut self, cover: &Cover, at: Point, most: usize) -> Vec<RowNews> {
        let most = if self.0.is_empty() { usize::MAX } else { most };
        self.0.resize(cover.0.len(), None);
        let is_new = |z: &usize| !self.0[*z].as_ref().is_some_and(|told| Arc::ptr_eq(told, &cover.0[*z]));
        let mut new: Vec<_> = (0..cover.0.len()).filter(is_new).collect();
        if new.len() > most {
            let here = (at.raw().z / SPACING as f32).round() as i32;
            let off = |z: usize| {
                let off = (z as i32 - here).rem_euclid(SPOTS as i32);
                off.min(SPOTS as i32 - off)
            };
            new.sort_by_rank(|z| off(*z));
            new.truncate(most);
        }
        for &z in &new {
            self.0[z] = Some(cover.0[z].clone());
        }
        new.into_iter().map(|z| (z, cover.0[z].clone())).collect()
    }
}

/// The spots along a z.
#[derive(Clone)]
struct Row {
    /// How many minutes of the world it knows the weather of.
    until: i64,
    spots: Vec<Spot>,
    shown: Arc<Vec<Shown>>,
}

impl Row {
    fn new(until: i64, spots: Vec<Spot>) -> Self {
        let shown = Arc::new(spots.iter().map(Spot::shown).collect());
        Self { until, spots, shown }
    }

    /// Some minutes go by.
    fn pass(&mut self, z: usize, minutes: &[Weather]) {
        self.until += minutes.len() as i64;
        for weather in minutes {
            for (x, spot) in self.spots.iter_mut().enumerate() {
                spot.pass(weather, place(x, z));
            }
        }
        // Mostly, there's nothing to be told.
        if self.spots.iter().zip(&*self.shown).any(|(spot, shown)| spot.shown() != *shown) {
            self.shown = Arc::new(self.spots.iter().map(Spot::shown).collect());
        }
    }
}

/// Where a spot is.
fn place(x: usize, z: usize) -> IVec2 {
    IVec2::new(settle(x as i32 * SPACING), settle(z as i32 * SPACING))
}

/// How many minutes a row is to know at a time. They take turns, so that a tick never has to do much.
fn due(z: usize, time: f64) -> i64 {
    (time / PAST_STEP - z as f64 / SPOTS as f64).floor() as i64
}

/// The weather in the middle of some minutes.
fn minutes(skies: &Skies, minutes: std::ops::Range<i64>) -> Vec<Weather> {
    minutes.map(|minute| skies.weather((minute as f64 + 0.5) * PAST_STEP)).collect()
}

/// How many minutes there are in a year.
const YEAR_LONG: i64 = (YEAR / PAST_STEP) as i64;

/// All of the weather that matters, up to so many minutes of the world. Older snow hardly does.
fn year(skies: &Skies, until: i64) -> Vec<Weather> {
    // The first of it is from a bit less than a year ago, as that's all there is.
    minutes(skies, until - YEAR_LONG + 2..until)
}

/// What came of that all over the world, unless nobody wants it any more.
fn fill(weather: &[Weather], until: i64, wanted: &Weak<()>) -> Vec<Row> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut rows = Vec::new();
        loop {
            let z = next.fetch_add(1, Ordering::Relaxed);
            if z >= SPOTS || wanted.strong_count() == 0 {
                return rows;
            }
            let mut row = Row::new(until - weather.len() as i64, vec![Spot::default(); SPOTS]);
            row.pass(z, weather);
            rows.push((z, row));
        }
    };
    let mut rows: Vec<_> = std::thread::scope(|scope| {
        let count = std::thread::available_parallelism().map_or(1, |n| n.get());
        let threads: Vec<_> = (0..count).map(|_| background::spawn_in(scope, work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("it can be worked out")).collect()
    });
    rows.sort_by_rank(|(z, _)| *z);
    rows.into_iter().map(|(_, row)| row).collect()
}

/// It's worked out from scratch if it's this many minutes behind.
const TOO_FAR: i64 = 60;
/// How many minutes a row catches up with in a tick, at most.
const AT_ONCE: i64 = 8;

/// What a server keeps to know the cover.
#[derive(Default)]
pub(crate) struct Kept {
    /// By z. Empty until it's first known.
    rows: Vec<Row>,
    filling: Option<Filling>,
    /// How many minutes it knew the weather of when it was last saved.
    saved: Option<i64>,
}

/// It's being worked out in the background. That's given up once this is dropped.
struct Filling {
    thread: JoinHandle<Vec<Row>>,
    _wanted: Arc<()>,
}

impl Filling {
    fn new(skies: &Skies, time: f64) -> Self {
        let until = due(SPOTS - 1, time);
        let (weather, wanted) = (year(skies, until), Arc::new(()));
        let still = Arc::downgrade(&wanted);
        let work = move || fill(&weather, until, &still);
        #[cfg(debug_assertions)]
        let work = remembered(skies, until, work, wanted.clone());
        Self { thread: background::lead("snow cover", work), _wanted: wanted }
    }
}

/// Most tests that play in a world start the same new one, and its map takes over a second of work. This one is never given up,
/// as others may wait for it. A released game does without.
#[cfg(debug_assertions)]
fn remembered(
    skies: &Skies,
    until: i64,
    work: impl FnOnce() -> Vec<Row> + Send + 'static,
    wanted: Arc<()>,
) -> Box<dyn FnOnce() -> Vec<Row> + Send> {
    use crate::by_seed::BySeed;
    use std::hash::{DefaultHasher, Hash, Hasher};
    static KNOWN: BySeed<Vec<Row>, (i64, u64)> = BySeed::new(4);
    let mut air = DefaultHasher::new();
    skies.kept().expect("only a server's is kept up").frames().for_each(|frame| frame.hash(&mut air));
    Box::new(move || {
        let _wanted = wanted;
        KNOWN.get((until, air.finish()), work)
    })
}

impl Kept {
    /// Some more of it catches up with the weather. `cover` is what it's told and drawn by.
    pub fn keep_up(&mut self, skies: &Skies, time: f64, cover: &mut Cover) {
        if self.filling.as_ref().is_some_and(|filling| filling.thread.is_finished()) {
            self.finish(cover);
        }
        let behind = |(z, row): (usize, &Row)| due(z, time) - row.until;
        let Some((z, most)) = self.rows.iter().enumerate().map(|row| (row.0, behind(row))).max_by_key(|row| row.1)
        else {
            self.filling.get_or_insert_with(|| Filling::new(skies, time));
            return;
        };
        // Or someone set the time back.
        if most > TOO_FAR || self.rows.iter().enumerate().any(|row| behind(row) < -1) {
            self.filling.get_or_insert_with(|| Filling::new(skies, time));
        } else if most > 0 {
            let row = &mut self.rows[z];
            row.pass(z, &minutes(skies, row.until..row.until + most.min(AT_ONCE)));
            cover.0[z] = row.shown.clone();
        }
    }

    /// Have all of it be known by now.
    pub fn catch_up(&mut self, skies: &Skies, time: f64, cover: &mut Cover) {
        self.finish(cover);
        // One that's a minute ahead stays that way, as in `keep_up`.
        let is_off = |(z, row): (usize, &Row)| !(-1..=0).contains(&(due(z, time) - row.until));
        while self.rows.is_empty() || self.rows.iter().enumerate().any(is_off) {
            self.keep_up(skies, time, cover);
            self.finish(cover);
        }
    }

    /// Wait for what's worked out in the background, if anything is.
    fn finish(&mut self, cover: &mut Cover) {
        if let Some(filling) = self.filling.take() {
            self.rows = filling.thread.join().expect("it can be worked out");
            self.saved = None;
            *cover = self.cover();
        }
    }

    pub fn cover(&self) -> Cover {
        Cover(self.rows.iter().map(|row| row.shown.clone()).collect())
    }

    /// What's to be saved, if that was long enough ago: up to when each row knows the weather, and its numbers.
    pub fn take_unsaved(&mut self, everything: bool) -> Option<(Vec<i64>, Vec<f32>)> {
        let until = self.rows.first()?.until;
        if !everything && self.saved.is_some_and(|saved| (saved..saved + SAVED_EVERY).contains(&until)) {
            return None;
        }
        self.saved = Some(until);
        Some(self.numbers())
    }

    pub fn numbers(&self) -> (Vec<i64>, Vec<f32>) {
        let numbers = self.rows.iter().flat_map(|row| &row.spots).flat_map(Spot::numbers);
        (self.rows.iter().map(|row| row.until).collect(), numbers.collect())
    }

    /// As it was saved, if that's all of it.
    pub fn of_numbers(until: &[i64], numbers: &[f32]) -> Option<Self> {
        if until.len() != SPOTS || numbers.len() != SPOTS * SPOTS * NUMBERS {
            return None;
        }
        let spots = |row: &[f32]| {
            let each = row.chunks_exact(NUMBERS);
            each.map(|spot| Spot::of_numbers(spot.try_into().expect("it's as long as that"))).collect()
        };
        let rows = until.iter().zip(numbers.chunks_exact(SPOTS * NUMBERS));
        let rows = rows.map(|(until, row)| Row::new(*until, spots(row))).collect();
        Some(Self { rows, filling: None, saved: Some(until[0]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;
    use crate::climate::{AUTUMN, SPRING, WINTER};

    fn spots(weather: &[Weather], at: IVec2) -> Spot {
        let mut spot = Spot::default();
        weather.iter().for_each(|weather| spot.pass(weather, at));
        spot
    }

    #[test]
    fn the_north_is_white_in_winter_and_the_middle_is_bare_in_summer() {
        let cover = |time: f64, z: f32| Cover::all_like(1, time, Vec2::new(0.0, z));
        let north = cover(WINTER + 5.0 * 960.0, -7000.0);
        assert!(north.snow(Vec3::new(0.0, LOWEST, 0.0)) > 1.0 && north.ice(Vec2::ZERO).x > 0.2);
        let middle = cover(3.0 * 960.0, 0.0);
        assert_eq!((middle.snow(Vec3::new(0.0, LOWEST, 0.0)), middle.ice(Vec2::ZERO).x), (0.0, 0.0));
    }

    /// However many minutes at a time, and also after saving it in between.
    #[test]
    fn it_only_depends_on_the_weather() {
        let weather = minutes(&Skies::Usual(2), 9000..9040);
        let spot = vec![Spot::default(); SPOTS];
        let mut whole = Row::new(9000, spot.clone());
        whole.pass(3, &weather);
        let mut parts = Row::new(9000, spot);
        parts.pass(3, &weather[..13]);
        parts.spots = parts.spots.iter().map(|spot| Spot::of_numbers(spot.numbers())).collect();
        parts.pass(3, &weather[13..]);
        assert!(whole.until == 9040 && parts.until == 9040 && whole.spots == parts.spots);
        assert_eq!(whole.shown, Row::new(9040, whole.spots.clone()).shown);
        assert_eq!(whole.spots[7], spots(&weather, place(7, 3)));
    }

    /// Or there'd be an edge where chunks start.
    #[test]
    fn it_is_as_chunks_have_it() {
        for time in [AUTUMN + 2.5 * DAY, WINTER + 4.0 * DAY, SPRING + 1.0 * DAY + 480.0] {
            let time = (time / PAST_STEP).floor() * PAST_STEP;
            let past = crate::snow::Past::new(1, time);
            for z in [-9000.0, -2000.0, 0.0, 3000.0] {
                let cover = Cover::all_like(1, time, Vec2::new(700.0, z));
                for up in 0..4 {
                    let p = Vec3::new(700.0, LOWEST + up as f32 * HEIGHTS, z);
                    let (there, here) = (cover.snow(p), past.cover(p));
                    assert!((there - here).abs() < 0.05, "{there} isn't {here} at {p} at {time}");
                }
            }
        }
    }

    #[test]
    fn rows_take_turns_through_each_minute() {
        let all = |time: f64| (0..SPOTS).map(|z| due(z, time)).sum::<i64>();
        for i in 0..600 {
            let time = WINTER + f64::from(i) * 0.1;
            assert!((0..=1).contains(&(all(time + 0.1) - all(time))), "{time}");
        }
        assert_eq!(all(WINTER + PAST_STEP) - all(WINTER), SPOTS as i64);
    }

    #[test]
    fn clients_are_told_of_all_rows_and_then_of_those_that_changed_the_nearest_first() {
        let row = |v: u8| Arc::new(vec![[v; 8]; SPOTS]);
        let mut cover = Cover(vec![row(0); SPOTS]);
        let (mut told, mut seen) = (CoverTold::default(), Cover::default());
        let mut tell = |cover: &Cover, most: usize| {
            let news = told.news(cover, Point::from(Vec3::new(0.0, 0.0, -300.0)), most);
            let rows: Vec<_> = news.iter().map(|(z, _)| *z).collect();
            let news = news.into_iter().map(|(z, row)| (z, Arc::new(row_from_bytes(&row.concat()).unwrap())));
            seen.learn(news.collect());
            (rows, seen.clone())
        };
        // All of it at first, whatever else there is to tell.
        assert_eq!(tell(&cover, 3).0.len(), SPOTS);
        cover.0.iter_mut().for_each(|old| *old = row(1));
        let (mut near, _) = tell(&cover, 3);
        near.sort_unstable();
        assert_eq!(near, [0, SPOTS - 2, SPOTS - 1]);
        assert_eq!(tell(&cover, usize::MAX).0.len(), SPOTS - 3);
        cover.0[40] = row(255);
        let (rows, seen) = tell(&cover, usize::MAX);
        assert_eq!((rows, seen.spot(IVec2::new(5, 40))), (vec![40], [255; 8]));
        assert!(tell(&cover, usize::MAX).0.is_empty());
        assert!(row_from_bytes(&[0; 9]).is_none());
    }
}
