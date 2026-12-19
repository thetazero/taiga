//! What the world is like for groups of animals: where they can go, what grows there, and how cold it is.

use super::kinds::{Goes, Grows, KINDS};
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
/// How much of what grows on land is within reach under snow. Trees and water aren't covered.
const UNDER_SNOW: f32 = 0.35;
/// How cold it is when it snows and nothing grows, and how much warmer for things to grow as well as they can, in °C.
/// It's the average of a day: afternoons are warmer.
const FROZEN: f32 = -9.0;
const WARMER: f32 = 10.0;
/// How many ways there are for things to grow: see `Grows`.
const WAYS: usize = 5;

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

pub struct Country {
    pub ways: Ways,
    /// How much of each square is for each of `Grows`, 0 to 1.
    pub(super) fits: Vec<[f32; WAYS]>,
    /// How much of what each kind eats grows in a day of summer in the best square, in kcal.
    grows: Vec<f32>,
    /// How much of it there is in each square, by kind, and when that was looked at, in days.
    left: Vec<f32>,
    grown: Vec<f32>,
    /// How warm it is through the year where the player starts, by day.
    year: Vec<f32>,
}

impl Country {
    /// `lies` is what the land is like in the middle of each square, in rows from the north, starting at the origin.
    pub fn new(ways: Ways, lies: &[Glimpse]) -> Self {
        let all = 0..(SQUARES * SQUARES) as usize;
        let fits: Vec<_> = all
            .map(|i| {
                let (x, z) = (i as i32 % SQUARES * SQUARE, i as i32 / SQUARES * SQUARE);
                let chunks = || (0..SQUARE).flat_map(|dx| (0..SQUARE).map(move |dz| (x + dx, z + dz)));
                let share = |n: usize| n as f32 / (SQUARE * SQUARE) as f32;
                let land = share(chunks().filter(|&(x, z)| ways.can_walk(ChunkPos { x, z })).count());
                let water = share(chunks().filter(|&(x, z)| ways.can_swim(ChunkPos { x, z })).count());
                let lie = &lies[i];
                let bare = if lie.top.is_grassy() { 1.0 } else { 0.25 };
                let woods = lie.wooded.clamp(0.0, 1.0);
                // There's hardly anything high up.
                let low = 1.0 - ((lie.height - WATER_LEVEL as f32 - 60.0) / 60.0).clamp(0.0, 0.95);
                let land = land * low;
                [land * bare * (1.0 - 0.6 * woods), land * woods, land * bare, water, water.min(0.25) * (0.2 + woods)]
            })
            .collect();
        Self::of(ways, fits)
    }

    /// Where so much of each square is for each of `Grows`.
    pub(super) fn of(ways: Ways, fits: Vec<[f32; WAYS]>) -> Self {
        let day = |d: usize| Weather::new(0, d as f64 * DAY + DAY * 9.0 / 24.0).typical(0.0).temperature;
        let year: Vec<_> = (0..(YEAR / DAY) as usize).map(day).collect();
        let every = fits.len() * KINDS.len();
        let grown = vec![-1000.0; every];
        let mut country = Self { ways, fits, grows: Vec::new(), left: vec![0.0; every], grown, year };
        // What grows in the best square, in days of summer in all of the world and all the year.
        let mut summers = [0.0; WAYS];
        for (i, fits) in country.fits.iter().enumerate() {
            let summer = country.summer((0, i as i32 / SQUARES * SQUARE));
            (0..WAYS).for_each(|w| summers[w] += fits[w] * summer);
        }
        let need = |k: &super::Life| k.many as f32 * k.burns() * country.year.len() as f32;
        let grows = |k: &super::Life| k.eats.map_or(0.0, |on| k.feeds * need(k) / summers[on as usize].max(1.0));
        country.grows = KINDS.iter().map(grows).collect();
        country
    }

    /// Everything that `of` needs, and back.
    pub(super) fn to_bytes(&self) -> Vec<u8> {
        let fits = self.fits.iter().flatten().flat_map(|f| f.to_le_bytes());
        fits.chain(self.ways.numbers().into_iter().flat_map(u64::to_le_bytes)).collect()
    }

    pub(super) fn from_bytes(bytes: &[u8]) -> Self {
        let (fits, ways) = bytes.split_at((SQUARES * SQUARES) as usize * WAYS * 4);
        let fits: Vec<_> = fits.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let ways: Vec<_> = ways.as_chunks().0.iter().map(|b| u64::from_le_bytes(*b)).collect();
        Self::of(Ways::of_numbers(&ways), fits.as_chunks().0.to_vec())
    }

    /// How many days of summer there are in a year.
    fn summer(&self, spot: Spot) -> f32 {
        (0..self.year.len()).map(|d| self.growing(spot, d as f32)).sum()
    }

    /// How well a kind can live somewhere, 0 to 1.
    pub fn suits(&self, kind: usize, spot: Spot) -> f32 {
        let life = &KINDS[kind];
        if self.warmth(spot, WARMEST) > life.warmest || !self.lives(spot, life.goes) {
            return 0.0;
        }
        if life.eats_cold || life.lair {
            return 1.0;
        }
        // Hunters live where something else can.
        let fits = life.eats.map_or(1.0, |on| self.fits[square_of(spot)][on as usize]);
        fits * self.summer(spot) / self.year.len() as f32
    }

    /// How warm it usually is somewhere on a day, in °C.
    pub fn warmth(&self, spot: Spot, day: f32) -> f32 {
        let here = crate::climate::latitude_warmth((spot.1 * crate::chunk::SIZE) as f32);
        self.year[day.rem_euclid(self.year.len() as f32) as usize % self.year.len()] + here
    }

    /// How well things grow, 0 to 1.
    pub fn growing(&self, spot: Spot, day: f32) -> f32 {
        ((self.warmth(spot, day) - FROZEN) / WARMER).clamp(0.0, 1.0)
    }

    /// How much a kind can find to eat in a square.
    pub fn food(&mut self, spot: Spot, kind: usize, day: f32) -> f32 {
        let Some(on) = KINDS[kind].eats else { return 0.0 };
        let square = square_of(spot);
        let i = square * KINDS.len() + kind;
        let passed = day - self.grown[i];
        if passed > 0.2 {
            // It may have been long since anyone was here.
            let days = (passed.ceil() as i32).min(self.year.len() as i32);
            let grew: f32 = (0..days).map(|d| self.growing(spot, day - d as f32)).sum();
            let grew = grew * (passed / days as f32).min(1.0);
            let grows = self.fits[square][on as usize] * self.grows[kind];
            (self.left[i], self.grown[i]) = ((self.left[i] + grows * grew).min(grows * GROWS_BACK), day);
        }
        let snowed = matches!(on, Grows::Meadows | Grows::Ground) && self.growing(spot, day) == 0.0;
        let most = self.fits[square][on as usize] * self.grows[kind] * GROWS_BACK;
        (self.left[i] - if snowed { most * (1.0 - UNDER_SNOW) } else { 0.0 }).max(0.0)
    }

    /// Eat up to this much of it. Returns how much that was.
    pub fn eat(&mut self, spot: Spot, kind: usize, day: f32, most: f32) -> f32 {
        let eaten = most.min(self.food(spot, kind, day));
        self.left[square_of(spot) * KINDS.len() + kind] -= eaten;
        eaten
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
