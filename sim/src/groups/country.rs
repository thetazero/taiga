//! What the world is like for groups of animals: where they can go, what grows there, and how cold it is.

use super::kinds::{FOODS, Food, Goes, KINDS, named};
use crate::DAY;
use crate::chunk::ChunkPos;
use crate::climate::{Weather, YEAR};
use crate::generate::{Glimpse, WATER_LEVEL};
use crate::ways::{CHUNKS, Ways};

/// How wide the squares are that food is counted by, in chunks, and how many there are around the world.
pub const SQUARE: i32 = 4;
pub const SQUARES: i32 = CHUNKS / SQUARE;

/// How many days of summer it takes for what was eaten bare to grow back.
const GROWS_BACK: f32 = 8.0;
/// How much of what's low is within reach under snow.
const UNDER_SNOW: f32 = 0.35;
/// How cold it is when it snows and nothing grows, and how much warmer for things to grow as well as they can, in °C.
/// It's the average of a day: afternoons are warmer.
const FROZEN: f32 = -9.0;
const WARMER: f32 = 10.0;
/// How many days of summer a year has, about, and how many square meters a square.
const SUMMER: f32 = 13.0;
const METERS: f32 = ((SQUARE * crate::chunk::SIZE) * (SQUARE * crate::chunk::SIZE)) as f32;
/// How big water is that counts as a sea, in chunks.
const SEA: usize = 5000;

/// The warmest day of the year.
const WARMEST: f32 = 20.0;
/// Width of the parts of the world that groups are looked up by, in chunks.
pub const PART: i32 = 20;
pub const PARTS: i32 = CHUNKS / PART;

/// Where something is, in chunks from the middle of the world.
pub type Spot = (i32, i32);

fn chunk((x, z): Spot) -> ChunkPos {
    ChunkPos { x, z }
}

pub fn square_of((x, z): Spot) -> usize {
    let part = |v: i32| v.rem_euclid(CHUNKS) / SQUARE;
    (part(z) * SQUARES + part(x)) as usize
}

/// Where a chunk is among all of them.
fn at((x, z): Spot) -> usize {
    (z.rem_euclid(CHUNKS) * CHUNKS + x.rem_euclid(CHUNKS)) as usize
}

/// Which chunks are in a sea: water that goes on for long.
fn seas(ways: &Ways) -> Vec<bool> {
    let (mut sea, mut seen) = (vec![false; (CHUNKS * CHUNKS) as usize], vec![false; (CHUNKS * CHUNKS) as usize]);
    for start in (0..CHUNKS).flat_map(|z| (0..CHUNKS).map(move |x| (x, z))) {
        let mut body = Vec::from_iter((ways.can_swim(chunk(start)) && !seen[at(start)]).then_some(start));
        seen[at(start)] = true;
        let mut next = 0;
        while let Some(&(x, z)) = body.get(next) {
            next += 1;
            for c in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                if ways.can_swim(chunk(c)) && !std::mem::replace(&mut seen[at(c)], true) {
                    body.push(c);
                }
            }
        }
        if body.len() >= SEA {
            body.iter().for_each(|&c| sea[at(c)] = true);
        }
    }
    sea
}

/// How much of a food there is where it grows best, when none was eaten, in kcal.
fn full(food: Food) -> f32 {
    Food::ALL[food as usize].2 * METERS * GROWS_BACK / SUMMER
}

/// The squares within so many chunks, nearest first, as how many chunks away they are.
pub fn around(far: f32) -> &'static [Spot] {
    static AROUND: std::sync::LazyLock<Vec<Spot>> = std::sync::LazyLock::new(|| {
        let mut all: Vec<Spot> = (-30..=30).flat_map(|x| (-30..=30).map(move |z| (x * SQUARE, z * SQUARE))).collect();
        all.sort_by_key(|(x, z)| x * x + z * z);
        all
    });
    let far = far.max(0.0);
    &AROUND[..AROUND.partition_point(|(x, z)| ((x * x + z * z) as f32) <= far * far)]
}

pub struct Country {
    pub ways: Ways,
    /// How well each food grows in each square, 0 to 1.
    pub(super) fits: Vec<[f32; FOODS]>,
    /// How much food each kind can find in the square that's best for it, in kcal.
    best: Vec<f32>,
    /// How much of each food there is in each square, in kcal, and when that was looked at, in days.
    left: Vec<[f32; FOODS]>,
    grown: Vec<f32>,
    /// How warm it is through the year where the player starts, by day.
    year: Vec<f32>,
    /// How much warmer than that it is in each row of chunks.
    rows: Vec<f32>,
    /// How many days of summer there were by the start of each day of the year, and by the end of it, for each row of squares.
    summers: Vec<Vec<f32>>,
}

impl Country {
    /// `lies` is what the land is like in the middle of each square, in rows from the north, starting at the origin.
    pub fn new(ways: Ways, lies: &[Glimpse]) -> Self {
        let sea = seas(&ways);
        let all = 0..(SQUARES * SQUARES) as usize;
        let fits: Vec<_> = all
            .map(|i| {
                let (x, z) = (i as i32 % SQUARES * SQUARE, i as i32 / SQUARES * SQUARE);
                let chunks = || (0..SQUARE).flat_map(|dx| (0..SQUARE).map(move |dz| (x + dx, z + dz)));
                let share = |n: usize| n as f32 / (SQUARE * SQUARE) as f32;
                let land = share(chunks().filter(|&(x, z)| ways.can_walk(ChunkPos { x, z })).count());
                let water = share(chunks().filter(|&(x, z)| ways.can_swim(ChunkPos { x, z })).count());
                let fresh = share(chunks().filter(|&c| ways.can_swim(chunk(c)) && !sea[at(c)]).count());
                let lie = &lies[i];
                let bare = if lie.top.is_grassy() { 1.0 } else { 0.25 };
                let woods = lie.wooded.clamp(0.0, 1.0);
                // There's hardly anything high up.
                let low = 1.0 - ((lie.height - WATER_LEVEL as f32 - 60.0) / 60.0).clamp(0.0, 0.95);
                let land = land * low;
                let shore = if land > 0.0 { fresh.min(0.25) } else { 0.0 };
                Food::ALL.map(|(food, ..)| match food {
                    Food::Grass | Food::SmallSeeds => land * bare * (1.0 - 0.6 * woods),
                    Food::Twigs => land * (0.1 + 0.9 * woods),
                    Food::Bark => shore * (0.2 + 0.8 * woods),
                    Food::Buds | Food::Nuts | Food::Acorns | Food::Caterpillars => land * woods,
                    Food::Berries => land * bare * (0.3 + 0.7 * woods),
                    Food::Honey | Food::Seeds | Food::Worms | Food::Insects | Food::Roots => land * bare,
                    Food::Flies => (0.5 * land + fresh).min(1.0),
                    Food::WaterPlants | Food::WaterLife => fresh,
                    Food::SeaLife => water - fresh,
                })
            })
            .collect();
        Self::of(ways, fits)
    }

    /// Where each food grows this well in each square.
    pub(super) fn of(ways: Ways, fits: Vec<[f32; FOODS]>) -> Self {
        let day = |d: usize| Weather::new(0, d as f64 * DAY + DAY * 9.0 / 24.0).typical(0.0).temperature;
        let year: Vec<_> = (0..(YEAR / DAY) as usize).map(day).collect();
        let (left, grown) = (vec![[0.0; FOODS]; fits.len()], vec![-1000.0; fits.len()]);
        let mut country =
            Self { ways, fits, best: Vec::new(), left, grown, year, rows: Vec::new(), summers: Vec::new() };
        let row = |z: i32| crate::climate::latitude_warmth((z * crate::chunk::SIZE) as f32);
        country.rows = (0..CHUNKS).map(row).collect();
        let summers = |z: i32| {
            let grew = |d: usize| country.growing((0, z * SQUARE), d as f32);
            let days = (0..country.year.len()).scan(0.0, |all, d| {
                *all += grew(d);
                Some(*all)
            });
            std::iter::once(0.0).chain(days).collect()
        };
        country.summers = (0..SQUARES).map(summers).collect();
        let feeds =
            |fits: &[f32; FOODS], k: &super::Life| k.eats.iter().map(|&f| fits[f as usize] * full(f)).sum::<f32>();
        let best = |k| country.fits.iter().map(|fits| feeds(fits, k)).fold(1.0, f32::max);
        country.best = KINDS.iter().map(best).collect();
        country
    }

    /// Everything that `of` needs, and back.
    pub(super) fn to_bytes(&self) -> Vec<u8> {
        let fits = self.fits.iter().flatten().flat_map(|f| f.to_le_bytes());
        fits.chain(self.ways.numbers().into_iter().flat_map(u64::to_le_bytes)).collect()
    }

    pub(super) fn from_bytes(bytes: &[u8]) -> Self {
        let (fits, ways) = bytes.split_at((SQUARES * SQUARES) as usize * FOODS * 4);
        let fits: Vec<_> = fits.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let ways: Vec<_> = ways.as_chunks().0.iter().map(|b| u64::from_le_bytes(*b)).collect();
        Self::of(Ways::of_numbers(&ways), fits.as_chunks().0.to_vec())
    }

    /// How many days of summer there are in a year.
    fn summer(&self, spot: Spot) -> f32 {
        self.summers[(spot.1.rem_euclid(CHUNKS) / SQUARE) as usize][self.year.len()]
    }

    /// How much of a food grows in the whole world in a year, in kcal, if it's all eaten as it grows.
    pub fn grows(&self, food: Food) -> f32 {
        let rows = self.fits.chunks(SQUARES as usize).zip(&self.summers);
        let days = rows.map(|(row, days)| row.iter().map(|f| f[food as usize]).sum::<f32>() * days[self.year.len()]);
        days.sum::<f32>() * full(food) / GROWS_BACK
    }

    /// How many there were from the start of the world until some day.
    fn summer_until(&self, spot: Spot, day: f32) -> f32 {
        let row = &self.summers[(spot.1.rem_euclid(CHUNKS) / SQUARE) as usize];
        let days = self.year.len() as f32;
        let (years, day) = (day.div_euclid(days), day.rem_euclid(days));
        let i = (day as usize).min(self.year.len() - 1);
        years * row[self.year.len()] + row[i] + (row[i + 1] - row[i]) * (day - i as f32)
    }

    /// How well a kind can live somewhere, 0 to 1.
    pub fn suits(&self, kind: usize, spot: Spot) -> f32 {
        let life = &KINDS[kind];
        if (life.melts && self.warmth(spot, WARMEST) > 0.0) || !self.lives(spot, life.goes) {
            return 0.0;
        }
        if life.lair {
            return 1.0;
        }
        if life.eats.is_empty() {
            // Hunters live where what they hunt can.
            return life.hunts.iter().map(|prey| self.suits(named(prey), spot)).fold(0.0, f32::max);
        }
        let fits = self.fits[square_of(spot)];
        let feeds = life.eats.iter().map(|&f| fits[f as usize] * full(f)).sum::<f32>() / self.best[kind];
        feeds * self.summer(spot) / self.year.len() as f32
    }

    /// How warm it usually is somewhere on a day, in °C.
    pub fn warmth(&self, spot: Spot, day: f32) -> f32 {
        let here = self.rows[spot.1.rem_euclid(CHUNKS) as usize];
        self.year[day.rem_euclid(self.year.len() as f32) as usize % self.year.len()] + here
    }

    /// How well things grow, 0 to 1.
    pub fn growing(&self, spot: Spot, day: f32) -> f32 {
        ((self.warmth(spot, day) - FROZEN) / WARMER).clamp(0.0, 1.0)
    }

    /// How much of each food is within reach in a square.
    fn reach(&mut self, spot: Spot, day: f32) -> [f32; FOODS] {
        let i = square_of(spot);
        if day - self.grown[i] > 0.2 {
            let grew = self.summer_until(spot, day) - self.summer_until(spot, self.grown[i]);
            for ((left, fits), (food, ..)) in self.left[i].iter_mut().zip(self.fits[i]).zip(Food::ALL) {
                *left = (*left + fits * full(food) / GROWS_BACK * grew).min(fits * full(food));
            }
            self.grown[i] = day;
        }
        let snowed = self.growing(spot, day) == 0.0;
        Food::ALL.map(|(food, ..)| {
            let under = if snowed && food.is_low() { 1.0 - UNDER_SNOW } else { 0.0 };
            (self.left[i][food as usize] - self.fits[i][food as usize] * full(food) * under).max(0.0)
        })
    }

    /// How much a kind can find to eat in a square, and how dense that is, next to the best that there is for it, 0 to 1.
    pub fn food(&mut self, spot: Spot, kind: usize, day: f32) -> (f32, f32) {
        let there = self.reach(spot, day);
        let all: f32 = KINDS[kind].eats.iter().map(|&f| there[f as usize]).sum();
        (all, (all / self.best[kind]).min(1.0))
    }

    /// Eat this much of what a kind can find, or all of it, and tell how much of each food that was. Returns how much in all.
    pub fn eat(&mut self, spot: Spot, kind: usize, day: f32, most: f32, mut ate: impl FnMut(Food, f32)) -> f32 {
        let (all, there) = (self.food(spot, kind, day).0, self.reach(spot, day));
        let share = (most / all.max(f32::MIN_POSITIVE)).min(1.0);
        for &food in KINDS[kind].eats {
            let eaten = there[food as usize] * share;
            self.left[square_of(spot)][food as usize] -= eaten;
            ate(food, eaten);
        }
        all * share
    }

    pub fn goes(&self, spot: Spot, goes: Goes) -> bool {
        match goes {
            Goes::Walks => self.ways.can_walk(chunk(spot)),
            Goes::Swims | Goes::Shores => self.ways.can_swim(chunk(spot)),
            Goes::Flies => true,
        }
    }

    /// Whether it can stay there.
    pub fn lives(&self, spot: Spot, goes: Goes) -> bool {
        match goes {
            Goes::Flies => self.ways.can_walk(chunk(spot)),
            _ => self.goes(spot, goes),
        }
    }
}
