use crate::torus::{AROUND, wrap};
use glam::{Vec2, Vec3};
use std::sync::LazyLock;

/// A well-mixed hash of a column.
pub fn hash(seed: u32, x: i32, z: i32) -> u32 {
    let mut h = seed ^ (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77).rotate_left(13);
    h = (h ^ (h >> 16)).wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 13)).wrapping_mul(0xC2B2_AE35);
    h ^ (h >> 16)
}

/// Like `hash`, from 0 up to 1.
pub fn hash01(seed: u32, x: i32, z: i32) -> f32 {
    (hash(seed, x, z) >> 8) as f32 / (1 << 24) as f32
}

/// `hash` of a place: the same from all the way around the world. Give the corner of a cell for one of that, in blocks.
pub fn place_hash(seed: u32, x: i32, z: i32) -> u32 {
    hash(seed, wrap(x), wrap(z))
}

/// Like `place_hash`, from 0 up to 1.
pub fn place_hash01(seed: u32, x: i32, z: i32) -> f32 {
    hash01(seed, wrap(x), wrap(z))
}

/// Ways that `noise` can slope at a corner, along x and z. A power of 2.
const SLOPES: usize = 4096;

/// Working out sines and cosines would take most of the time.
static SLOPE: LazyLock<[(f32, f32); SLOPES]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let (sin, cos) = (i as f32 / SLOPES as f32 * std::f32::consts::TAU).sin_cos();
        (cos, sin)
    })
});

/// The slopes of `noise` at the corners of a unit square.
#[inline(always)]
fn slopes(seed: u32, x: i32, z: i32, around: i32) -> [(f32, f32); 4] {
    // Most of the time it's within that many already, which is quicker to see than to divide.
    let wrap = |v: i32| if around == 0 || (0..around).contains(&v) { v } else { v.rem_euclid(around) };
    let (xs, zs) = ([wrap(x), wrap(x + 1)], [wrap(z), wrap(z + 1)]);
    let all = &*SLOPE;
    let slope = |x: i32, z: i32| all[hash(seed, x, z) as usize >> (32 - SLOPES.ilog2())];
    [slope(xs[0], zs[0]), slope(xs[1], zs[0]), slope(xs[0], zs[1]), slope(xs[1], zs[1])]
}

/// `floor`, which is slow on processors that a game for all of them is built for. For numbers that fit into an `i32`.
pub fn floor(v: f32) -> i32 {
    let whole = v as i32;
    whole - i32::from(whole as f32 > v)
}

/// Smooth gradient noise, roughly -1 to 1, with features about one unit across.
pub fn noise(seed: u32, x: f32, z: f32) -> f32 {
    noise_around(seed, x, z, 0)
}

/// The same, but it starts over after so many units, along x and z.
pub fn noise_around(seed: u32, x: f32, z: f32, around: i32) -> f32 {
    let (x0, z0) = (floor(x), floor(z));
    within(slopes(seed, x0, z0, around), x - x0 as f32, z - z0 as f32)
}

/// What noise is in a unit square, given its slopes at the corners, this far from the lowest.
#[inline]
fn within([a, b, c, d]: [(f32, f32); 4], fx: f32, fz: f32) -> f32 {
    let corner = |(cos, sin): (f32, f32), dx: f32, dz: f32| cos * (fx - dx) + sin * (fz - dz);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let (u, v) = (fade(fx), fade(fz));
    let near = lerp(corner(a, 0.0, 0.0), corner(b, 1.0, 0.0), u);
    let far = lerp(corner(c, 0.0, 1.0), corner(d, 1.0, 1.0), u);
    1.5 * lerp(near, far, v)
}

/// Several octaves, roughly -1 to 1.
fn octaves(count: u32, noise: impl Fn(u32, i32) -> f32) -> f32 {
    let (mut sum, mut total, mut amplitude, mut frequency) = (0.0, 0.0, 1.0, 1);
    for i in 0..count {
        sum += amplitude * noise(i * 1013, frequency);
        total += amplitude;
        amplitude *= 0.5;
        frequency *= 2;
    }
    sum / total
}

/// Several octaves of `noise`.
pub fn fractal(seed: u32, x: f32, z: f32, count: u32) -> f32 {
    octaves(count, |salt, f| noise(seed.wrapping_add(salt), x * f as f32, z * f as f32))
}

/// The share of the way from one point to another, 0 to 1, where that's the closest to a third.
pub fn along([a, b]: [Vec2; 2], p: Vec2) -> f32 {
    ((p - a).dot(b - a) / (b - a).length_squared().max(0.01)).clamp(0.0, 1.0)
}

/// `t` (0 to 1) of the way between two numbers.
pub fn mix([a, b]: [f32; 2], t: f32) -> f32 {
    a + (b - a) * t
}

/// How many features about this many blocks across there are around the world.
fn features(across: f32) -> i32 {
    (AROUND as f32 / across + 0.5) as i32
}

/// `noise` of a place, with features about this many blocks across. It's the same from all the way around the world.
pub fn noise_over(seed: u32, x: f32, z: f32, across: f32) -> f32 {
    let around = features(across);
    let scale = around as f32 / AROUND as f32;
    noise_around(seed, x * scale, z * scale, around)
}

/// Smooth noise in all three directions, -1 to 1, with features about one unit across. It's not the same from around the
/// world, so it's for what's only worked out from one side.
pub fn noise_in(seed: u32, p: Vec3) -> f32 {
    let corner = p.floor();
    let fade = (p - corner) * (p - corner) * (3.0 - 2.0 * (p - corner));
    let [x, y, z] = corner.as_ivec3().to_array();
    let at = |dx: i32, dy: i32, dz: i32| hash01(seed ^ ((y + dy) as u32).wrapping_mul(0x9E37_79B1), x + dx, z + dz);
    let along_x = |dy, dz| mix([at(0, dy, dz), at(1, dy, dz)], fade.x);
    let along_z = |dy| mix([along_x(dy, 0), along_x(dy, 1)], fade.z);
    2.0 * mix([along_z(0), along_z(1)], fade.y) - 1.0
}

/// `noise_over` for places close to each other, one after the other, as along a line: that's quicker, as most have the same
/// corners around them as the last.
pub struct NoiseAlong {
    seed: u32,
    around: i32,
    scale: f32,
    last: Option<((i32, i32), [(f32, f32); 4])>,
}

impl NoiseAlong {
    pub fn new(seed: u32, across: f32) -> Self {
        let around = features(across);
        Self { seed, around, scale: around as f32 / AROUND as f32, last: None }
    }

    pub fn at(&mut self, x: f32, z: f32) -> f32 {
        let (x, z) = (x * self.scale, z * self.scale);
        let cell = (floor(x), floor(z));
        let corners = match self.last {
            Some((last, corners)) if last == cell => corners,
            _ => slopes(self.seed, cell.0, cell.1, self.around),
        };
        self.last = Some((cell, corners));
        within(corners, x - cell.0 as f32, z - cell.1 as f32)
    }
}

/// Several octaves of that.
pub fn fractal_over(seed: u32, x: f32, z: f32, across: f32, count: u32) -> f32 {
    let around = features(across);
    let scale = around as f32 / AROUND as f32;
    octaves(count, |salt, f| {
        let scale = scale * f as f32;
        noise_around(seed.wrapping_add(salt), x * scale, z * scale, around * f)
    })
}

/// From 0 at `from` to 1 at `to`, gently.
pub fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Random numbers one after another, not by place. The same start always gives the same ones.
#[derive(Clone)]
pub struct Random(pub u32);

impl Random {
    /// From 0 up to 1.
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(1);
        hash01(0xA11, self.0 as i32, 5)
    }

    pub fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floors_are_right() {
        for v in [-2.0, -1.5, -0.001, 0.0, 0.999, 1.0, 15999.5, -16000.0] {
            assert_eq!(floor(v), v.floor() as i32, "{v}");
        }
    }

    #[test]
    fn noise_starts_over_around_the_world() {
        for (x, z) in [(0.3, 9.7), (-7.2, 3.1), (24.0, -30.5)] {
            let here = noise_around(3, x, z, 10);
            assert!((here - noise_around(3, x + 10.0, z - 20.0, 10)).abs() < 1e-4);
        }
    }

    #[test]
    fn noise_along_a_line_is_the_same_as_at_each_place() {
        let mut along = NoiseAlong::new(5, 56.0);
        for i in -400..400 {
            let (x, z) = (15_900.0 + i as f32 * 1.3, 70.0 - i as f32);
            assert_eq!(along.at(x, z), noise_over(5, x, z, 56.0), "{x} {z}");
        }
    }

    #[test]
    fn noise_in_all_directions_is_smooth_and_changes_along_each() {
        for along in [Vec3::X, Vec3::Y, Vec3::Z] {
            let line: Vec<_> = (0..2000).map(|i| noise_in(5, Vec3::splat(0.2) + along * i as f32 / 20.0)).collect();
            assert!(line.iter().all(|n| (-1.0..=1.0).contains(n)));
            assert!(line.iter().any(|&n| n < -0.4) && line.iter().any(|&n| n > 0.4));
            assert!(line.windows(2).all(|w| (w[0] - w[1]).abs() < 0.2));
        }
    }
}
