//! The shapes of lakes, and where they'd like to be. Ponds and big lakes are of one kind here: they're scattered at random,
//! in clumps, and the bigger, the rarer. A few huge ones are placed by `plan`, which also decides which of them there's room for.
//!
//! Those of at least `BIG` are big lakes, at `WATER_LEVEL`. Smaller ones are higher, and rivers run through them.
//!
//! They're in the coordinates of the plan, which land is bent from: see `plan::bend`.

use crate::noise::{along, fractal, fractal_over, hash, hash01, mix, smoothstep};
use crate::variety;
use glam::Vec2;
use std::f32::consts::{PI, TAU};

/// The area from which on a lake is big, in blocks: it takes any amount of water, and its level never changes.
pub const BIG: f32 = 20_000.0;
/// The areas of the smallest and the biggest that are scattered, roughly, and of huge ones.
const AREAS: [f32; 2] = [450.0, 200_000.0];
const HUGE: [f32; 2] = [900_000.0, 2_000_000.0];
/// Bays and headlands of huge lakes are as big as if those were only so wide, from the middle to a side.
pub(crate) const SWINGS: f32 = 230.0;
/// How much rarer bigger ones are: of those with twice the area, there are 2 to the power of this times fewer.
const RARER: f32 = 0.7;
/// How many there are in a square, on average, before those without room are left out, and how many times more where they're
/// the densest, at most.
const COUNT: f32 = 9.0;
const CLUMPS: f32 = 4.0;
/// Width of the squares that they're scattered in, in blocks. It's not seen: they're anywhere in those.
pub(crate) const SQUARE: i32 = 500;

/// Part of a lake: from one circle to another, from its middle.
#[derive(Clone, Copy)]
struct Part {
    ends: [Vec2; 2],
    radii: [f32; 2],
}

#[derive(Clone)]
pub(crate) struct Lake {
    pub middle: Vec2,
    parts: Vec<Part>,
    /// How far from the middle it gets at most, before its shore is ragged.
    pub extent: f32,
    /// Roughly, in blocks.
    pub area: f32,
    /// How wide it is, from the middle to a side.
    pub half: f32,
    pub salt: u32,
}

impl Lake {
    /// One of about this area, and at most so many times longer than wide.
    fn new(seed: u32, middle: Vec2, area: f32, longest: f32, salt: u32) -> Self {
        let mut count = 0;
        let mut random = || {
            count += 1;
            hash01(salt, count, 0x1A5E)
        };
        // Arms and the like make it bigger than it'd be as a circle.
        let radius = 0.92 * (area / PI).sqrt();
        // From round to long.
        let long = 1.0 + (longest - 1.0) * random().powf(1.5);
        let half = 0.8 * radius / long.sqrt();
        // Long ones mostly lie the same way as others around.
        let lies = fractal_over(seed ^ 0x1A61, middle.x, middle.y, 2600.0, 2) * TAU;
        let way = lies + (random() - 0.5) * 1.5;
        let mut parts = Vec::new();
        // Half of it each way from the middle, bending.
        let bend = (random() - 0.5) * 1.1;
        let mut spots = vec![(Vec2::ZERO, way)];
        for side in [0.0, PI] {
            let (mut at, mut heading, mut wide) = (Vec2::ZERO, way + side, half);
            for _ in 0..3 {
                heading += if side == 0.0 { bend } else { -bend * random() } + (random() - 0.5) * 0.8;
                let to = at + Vec2::from_angle(heading) * radius * (0.1 + 0.26 * long.sqrt());
                let end = half * (0.4 + 0.75 * random());
                parts.push(Part { ends: [at, to], radii: [wide, end] });
                (at, wide) = (to, end);
                spots.push((at, heading));
            }
        }
        // Arms off to the sides.
        for _ in 0..(random() * 4.0) as usize {
            let (at, heading) = spots[(random() * spots.len() as f32) as usize % spots.len()];
            let side = if random() < 0.5 { -1.0 } else { 1.0 };
            let heading = heading + side * (0.6 + 1.0 * random());
            let to = at + Vec2::from_angle(heading) * radius * (0.7 + 0.8 * random());
            parts.push(Part { ends: [at, to], radii: [half * 0.5, half * (0.15 + 0.3 * random())] });
        }
        let far = |p: &Part| (0..2).map(|i| p.ends[i].length() + p.radii[i]).fold(0.0, f32::max);
        let extent = parts.iter().map(far).fold(0.0, f32::max);
        Self { middle, parts, extent, area, half, salt }
    }

    /// A huge one, if it's this big from 0 to 1.
    pub fn huge(seed: u32, middle: Vec2, size: f32, salt: u32) -> Self {
        Self::new(seed, middle, mix(HUGE, size), 2.2, salt)
    }

    pub fn is_big(&self) -> bool {
        self.area >= BIG
    }

    pub fn is_huge(&self) -> bool {
        self.area >= HUGE[0]
    }

    /// How far a point is from it, less than 0 inside, before its shore is ragged. All points here are how far from its
    /// middle.
    pub fn smooth(&self, p: Vec2) -> f32 {
        let away = |part: &Part| {
            let along = along(part.ends, p);
            p.distance(part.ends[0].lerp(part.ends[1], along)) - mix(part.radii, along)
        };
        self.parts.iter().map(away).fold(f32::INFINITY, f32::min)
    }

    /// The same, with bays and headlands.
    pub fn away(&self, p: Vec2) -> f32 {
        let smooth = self.smooth(p);
        let near = smoothstep(2.5, 0.5, smooth / self.half);
        if near == 0.0 {
            return smooth;
        }
        let scale = (self.half * 1.3).clamp(14.0, 1.2 * SWINGS);
        let most = 0.75 * self.half.min(SWINGS);
        smooth + near * most * fractal(self.salt, p.x / scale, p.y / scale, 4)
    }

    /// How far it may reach from its middle.
    pub fn reach(&self) -> f32 {
        self.extent + self.half.min(SWINGS) * 0.5
    }

    /// How far the shores of two are from each other, given how far the other's middle is from this one's.
    pub fn apart(&self, other: &Self, off: Vec2) -> f32 {
        let ends = other.parts.iter().flat_map(|p| [0, 1].map(|i| (off + p.ends[i], p.radii[i])));
        ends.map(|(end, radius)| self.smooth(end) - radius).fold(f32::INFINITY, f32::min)
    }

    /// How deep the bottom is under its surface, so far out of it, less than 0 in it.
    pub fn deep(&self, away: f32) -> f32 {
        let (most, within) = match self.area {
            area if area >= HUGE[0] => (20.0, 130.0),
            area if area >= BIG => (8.0 + 4.0 * smoothstep(BIG, AREAS[1], area), (self.half * 0.7).clamp(16.0, 50.0)),
            area => (2.2 + 5.0 * (area / BIG).sqrt(), self.half.min(22.0)),
        };
        0.6 + most * smoothstep(0.0, -within, away)
    }
}

/// All lakes that might be in a square.
pub(crate) fn scattered(seed: u32, x: i32, z: i32) -> Vec<Lake> {
    let mut count = 0;
    let mut random = || {
        count += 1;
        hash01(seed ^ 0x1A7E ^ hash(count, 1, 0), x, z)
    };
    let mut lakes = Vec::new();
    let (least, power) = (AREAS[0].powf(-RARER), -1.0 / RARER);
    let corner = Vec2::new(x as f32, z as f32) * SQUARE as f32;
    let middle = corner + SQUARE as f32 / 2.0;
    let clump = fractal_over(seed ^ 0x1A7F, middle.x, middle.y, 2400.0, 3);
    let dense = (clump * 3.6 - 0.25).exp() * variety::lakes(variety::wetness(seed, middle.x, middle.y));
    for _ in 0..(COUNT * CLUMPS) as usize {
        let at = (corner + Vec2::new(random(), random()) * SQUARE as f32).floor();
        let (is_here, size) = (random() * CLUMPS < dense, random());
        if is_here {
            let area = (least - size * (least - AREAS[1].powf(-RARER))).powf(power);
            lakes.push(Lake::new(seed, at, area, 4.0, hash(seed ^ 0x1A80, at.x as i32, at.y as i32)));
        }
    }
    lakes
}
