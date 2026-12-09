use std::cell::RefCell;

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

/// The slopes of `noise` at the corners of a unit square, along x and z.
#[derive(Clone, Copy)]
struct Square {
    seed: u32,
    x: i32,
    z: i32,
    slopes: [(f32, f32); 4],
}

impl Square {
    fn new(seed: u32, x: i32, z: i32) -> Self {
        let slopes = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| {
            let angle = hash01(seed, x + dx, z + dz) * std::f32::consts::TAU;
            (angle.cos(), angle.sin())
        });
        Self { seed, x, z, slopes }
    }
}

/// How many squares each thread remembers. A power of 2.
const SQUARES: usize = 2048;

thread_local! {
    /// Each is where its hash says. Working out slopes takes long, and the same ones are needed over and over.
    static KNOWN: RefCell<Vec<Square>> = RefCell::new(vec![Square::new(0, 0, 0); SQUARES]);
}

fn slopes(seed: u32, x: i32, z: i32) -> [(f32, f32); 4] {
    KNOWN.with_borrow_mut(|known| {
        let square = &mut known[hash(seed, x, z) as usize % SQUARES];
        if (square.seed, square.x, square.z) != (seed, x, z) {
            *square = Square::new(seed, x, z);
        }
        square.slopes
    })
}

/// Smooth gradient noise, roughly -1 to 1, with features about one unit across.
pub fn noise(seed: u32, x: f32, z: f32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (x - x0, z - z0);
    let [a, b, c, d] = slopes(seed, x0 as i32, z0 as i32);
    let corner = |(cos, sin): (f32, f32), dx: f32, dz: f32| cos * (fx - dx) + sin * (fz - dz);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let (u, v) = (fade(fx), fade(fz));
    let near = lerp(corner(a, 0.0, 0.0), corner(b, 1.0, 0.0), u);
    let far = lerp(corner(c, 0.0, 1.0), corner(d, 1.0, 1.0), u);
    1.5 * lerp(near, far, v)
}

/// Several octaves of `noise`, roughly -1 to 1.
pub fn fractal(seed: u32, x: f32, z: f32, octaves: u32) -> f32 {
    let (mut sum, mut total, mut amplitude, mut frequency) = (0.0, 0.0, 1.0, 1.0);
    for i in 0..octaves {
        sum += amplitude * noise(seed.wrapping_add(i * 1013), x * frequency, z * frequency);
        total += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    sum / total
}

/// From 0 at `from` to 1 at `to`, gently.
pub fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
