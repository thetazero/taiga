//! A picture of a whole world from afar, for looking at rather than playing: with shadows, clouds where they are then, air
//! and stars. `globe.rs` is the quick one. This follows every ray of light by itself, on the processor, and takes a while.

use crate::map::{self, WorldSnow};
use glam::{IVec2, Mat3, Vec2, Vec3, Vec3Swizzles, Vec4, Vec4Swizzles};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicUsize, Ordering};
use taiga_sim::generate::{self, WATER_LEVEL};
use taiga_sim::noise::{hash01, smoothstep};
use taiga_sim::torus::AROUND;
use taiga_sim::{DAY, Weather};

pub const USAGE: &str = "taiga donut FILE.png [--seed SEED] [--size WIDTH,HEIGHT] [--look YAW,PITCH] [--sun YAW,PITCH] [--far DISTANCE] [--hour HOUR] [--clouds 0-1] [--relief TIMES] [--detail BLOCKS] [--samples ROOT] [--turn PICTURES]
       (draws a whole world from afar, carefully, which can take minutes; the sun is where it is next to the one who looks;
        turning once takes that many pictures, which are numbered, like FILE-0001.png)";

/// How far the middle of the tube is from that of the world, and how thick it is.
const RING: f32 = 1.0;
const TUBE: f32 = 0.45;
/// How high a block is.
const BLOCK: f32 = 0.00014;
/// The least that mountains, and clouds, are lower than, in blocks.
const PEAKS: f32 = 260.0;
const CLOUDS_AT: f32 = 170.0;
/// How far up there's air to see, and how quickly it thins out.
const AIR: f32 = 0.08;
const THINS: f32 = 0.015;
const AIR_STEPS: usize = 20;
const FIELD_OF_VIEW: f32 = 32.0;
const SUNLIGHT: Vec3 = Vec3::new(3.3, 3.05, 2.7);
const SKYLIGHT: Vec3 = Vec3::new(0.16, 0.24, 0.4);
/// What air scatters of sunlight that goes through as much of it as there is at the ground, for 1.
const SCATTERS: Vec3 = Vec3::new(1.3, 3.0, 6.6);
/// How wide the sun is, which makes shadows soft.
const SUN_SIZE: f32 = 0.02;
/// How much of the sky is clear for each star there could be.
const STAR_CELLS: f32 = 260.0;

pub struct Options {
    file: String,
    seed: u32,
    size: (usize, usize),
    /// Degrees, as in `Globe::look_from`.
    look: Vec2,
    /// Where the sun is from there: to the right, and up.
    sun: Vec2,
    far: f32,
    hour: f64,
    /// How thick clouds are, where there are some.
    clouds: f32,
    /// How many times as high as they are mountains look.
    relief: f32,
    /// How many blocks each bit of the map is.
    detail: i32,
    /// Each pixel is this many rays wide and high.
    samples: usize,
    /// Draw this many, from all the way around.
    turn: Option<usize>,
}

impl Options {
    /// What comes after `donut`. Returns `None` if it doesn't make sense.
    pub fn parse(args: &[String]) -> Option<Self> {
        let (file, rest) = args.split_first()?;
        let mut options = Self {
            file: file.clone(),
            seed: 1,
            size: (2560, 1440),
            look: Vec2::new(20.0, 27.0),
            sun: Vec2::new(-60.0, 22.0),
            far: 4.7,
            hour: 10.0,
            clouds: 0.9,
            relief: 1.0,
            detail: 4,
            samples: 3,
            turn: None,
        };
        let pair = |s: &str| {
            let (a, b) = s.split_once(',')?;
            Some(Vec2::new(a.parse().ok()?, b.parse().ok()?))
        };
        for option in rest.chunks(2) {
            let [name, value] = option else { return None };
            match name.as_str() {
                "--seed" => options.seed = value.parse().ok()?,
                "--size" => options.size = pair(value).map(|v| (v.x as usize, v.y as usize))?,
                "--look" => options.look = pair(value)?,
                "--sun" => options.sun = pair(value)?,
                "--far" => options.far = value.parse().ok()?,
                "--hour" => options.hour = value.parse().ok()?,
                "--clouds" => options.clouds = value.parse().ok()?,
                "--relief" => options.relief = value.parse().ok()?,
                "--detail" => options.detail = value.parse().ok().filter(|d| *d > 0 && AROUND % d == 0)?,
                "--samples" => options.samples = value.parse().ok().filter(|s| *s > 0)?,
                "--turn" => options.turn = Some(value.parse().ok().filter(|t| *t > 0)?),
                _ => return None,
            }
        }
        (options.size.0 > 0 && options.size.1 > 0).then_some(options)
    }
}

/// Work something out for each of so many numbers, on every processor.
fn each<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let mut all: Vec<(usize, T)> = std::thread::scope(|scope| {
        let some = || {
            let numbers = std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)).filter(|i| *i < count));
            numbers.map(|i| (i, work(i))).collect::<Vec<_>>()
        };
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(some)).collect();
        workers.into_iter().flat_map(|w| w.join().expect("it can be drawn")).collect()
    });
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, t)| t).collect()
}

/// Something known all over the world, from the north west, which is the same again past its edges.
struct Field<T> {
    size: IVec2,
    all: Vec<T>,
}

impl<T: Copy + Send> Field<T> {
    /// `of` is given where in the world each is, in blocks.
    fn new(size: IVec2, of: impl Fn(Vec2) -> T + Sync) -> Self {
        let place =
            |x: i32, z: i32| (IVec2::new(x, z).as_vec2() + 0.5) / size.as_vec2() * AROUND as f32 - AROUND as f32 / 2.0;
        let rows = each(size.y as usize, |z| (0..size.x).map(|x| of(place(x, z as i32))).collect::<Vec<_>>());
        Self { size, all: rows.concat() }
    }

    /// The four around a place, from 0 to 1, and how far it is between those.
    fn around(&self, uv: Vec2) -> ([T; 4], Vec2) {
        let p = uv * self.size.as_vec2() - 0.5;
        let (corner, part) = (p.floor().as_ivec2(), p - p.floor());
        let at = |x: i32, z: i32| {
            let (x, z) = ((corner.x + x).rem_euclid(self.size.x), (corner.y + z).rem_euclid(self.size.y));
            self.all[(z * self.size.x + x) as usize]
        };
        ([at(0, 0), at(1, 0), at(0, 1), at(1, 1)], part)
    }
}

impl Field<f32> {
    fn at(&self, uv: Vec2) -> f32 {
        let ([a, b, c, d], part) = self.around(uv);
        let (north, south) = (a + (b - a) * part.x, c + (d - c) * part.x);
        north + (south - north) * part.y
    }
}

impl Field<[u8; 4]> {
    fn at(&self, uv: Vec2) -> Vec4 {
        let (all, part) = self.around(uv);
        let [a, b, c, d] = all.map(|c| Vec4::from_array(c.map(f32::from)) / 255.0);
        a.lerp(b, part.x).lerp(c.lerp(d, part.x), part.y)
    }
}

/// How far a point is over the surface of a world without mountains. It's less than 0 inside.
fn altitude(p: Vec3) -> f32 {
    Vec2::new(p.xz().length() - RING, p.y).length() - TUBE
}

/// Where in the map a point is over, as in `globe_axes` in the shader, and the directions out, east and south there.
fn place(p: Vec3) -> (Vec2, Mat3) {
    let (around, up) = (p.x.atan2(p.z), p.y.atan2(p.xz().length() - RING));
    let out = Vec3::new(around.sin(), 0.0, around.cos());
    let axes = Mat3::from_cols(
        out * up.cos() + Vec3::Y * up.sin(),
        Vec3::new(around.cos(), 0.0, -around.sin()),
        out * up.sin() - Vec3::Y * up.cos(),
    );
    (Vec2::new(around / TAU + 0.5, 0.5 - up / TAU), axes)
}

/// Where a ray gets this close to the world without mountains, and where it's farther away again for good.
fn shell(from: Vec3, way: Vec3, height: f32) -> Option<(f32, f32)> {
    // All of it is in a ball around the middle.
    let ball = RING + TUBE + height;
    let (middle, off) = (-from.dot(way), from.length_squared() - ball * ball);
    let half = (middle * middle - off).max(0.0).sqrt();
    let (near, far) = ((middle - half).max(0.0), middle + half);
    (half > 0.0 && far > near).then_some((near, far))
}

struct World {
    /// Over the sea, in blocks.
    height: Field<f32>,
    /// The color, and whether it's open water.
    land: Field<[u8; 4]>,
    /// How cloudy it is, 0 to 1.
    clouds: Field<f32>,
    /// How high a block is.
    block: f32,
    cloudiness: f32,
    sun: Vec3,
    /// From the world to what's seen, for the stars: they stay where they are when it turns.
    seen: Mat3,
}

impl World {
    fn new(options: &Options) -> Self {
        let (seed, time) = (options.seed, options.hour / 24.0 * DAY);
        let snow = WorldSnow::new(seed, time);
        // The tube is less than half as long around as the ring is, on the outside.
        let size = IVec2::new(AROUND, AROUND * 5 / 8) / options.detail;
        let glimpses = Field::new(size, |p| {
            let p = p.as_ivec2();
            let glimpse = generate::glimpse(seed, p.x, p.y);
            let color = map::glimpse_color(&glimpse, p, snow.at(p));
            // Ice is brighter than any water.
            let open = glimpse.is_wet() && color.x < 100.0;
            let color = color.extend(if open { 255.0 } else { 0.0 }).to_array().map(|c| c as u8);
            ((glimpse.height - WATER_LEVEL as f32).max(0.0) + 5.0 * glimpse.wooded, color)
        });
        let weather = Weather::new(seed, time);
        let clouds = |p: Vec2| {
            let here = weather.at(Vec3::new(p.x, 60.0, p.y));
            cloud(0.75 * here.clouds + 0.25 * here.precipitation, billows(seed, p))
        };
        Self {
            height: Field { size, all: glimpses.all.iter().map(|g| g.0).collect() },
            land: Field { size, all: glimpses.all.iter().map(|g| g.1).collect() },
            clouds: Field::new(IVec2::new(8000, 5000), clouds),
            block: BLOCK * options.relief,
            cloudiness: options.clouds,
            sun: Vec3::Y,
            seen: Mat3::IDENTITY,
        }
    }

    /// Where a ray first meets the ground.
    fn hit(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let top = PEAKS * self.block;
        let (near, far) = shell(from, way, top)?;
        let mut t = near;
        while t < far {
            let p = from + way * t;
            let over = altitude(p);
            if over > top {
                t += (over - top).max(0.0002);
                continue;
            }
            let above = over - self.height.at(place(p).0) * self.block;
            if above < 0.00004 {
                return Some(t);
            }
            // Slopes are steep, so it may be closer to the side.
            t += (above * 0.35).max(0.00008);
        }
        None
    }

    /// How much of a cloud there is over a place.
    fn cloud(&self, uv: Vec2) -> f32 {
        self.clouds.at(uv) * self.cloudiness
    }

    /// Where a ray goes through the clouds, at most twice before `until`: how far that is.
    fn clouds_on(&self, from: Vec3, way: Vec3, until: f32) -> Vec<f32> {
        let up = CLOUDS_AT * self.block;
        // From a little over them, or where they're closest to that, they'd be missed.
        let Some((near, far)) = shell(from, way, up + 0.01) else { return Vec::new() };
        let (mut t, mut found) = (near, Vec::new());
        let mut was = altitude(from + way * t) - up;
        while t < far.min(until) && found.len() < 4 {
            let step = (was.abs() * 0.9).max(0.0015);
            let is = altitude(from + way * (t + step)) - up;
            if (is < 0.0) != (was < 0.0) {
                found.push(t + step * was / (was - is));
            }
            (t, was) = (t + step, is);
        }
        found.retain(|t| *t < until);
        found
    }

    /// How much sunlight gets to a point, 0 to 1 of each color.
    fn sunlight(&self, p: Vec3, sun: Vec3) -> Vec3 {
        if self.hit(p, sun).is_some() {
            return Vec3::ZERO;
        }
        let shade: f32 = self
            .clouds_on(p, sun, f32::INFINITY)
            .iter()
            .map(|t| 1.0 - 0.8 * self.cloud(place(p + sun * t).0))
            .product();
        // What goes through much air gets redder.
        (-SCATTERS * self.air(p, sun) * 0.5).exp() * shade
    }

    /// How much air is on the way out from a point, where 1 is as much as there is at the ground in a distance of 1.
    fn air(&self, from: Vec3, way: Vec3) -> f32 {
        const STEPS: usize = 8;
        const REACH: f32 = 0.5;
        let of = |i: usize| {
            let part = (i as f32 + 0.5) / STEPS as f32;
            thickness(altitude(from + way * REACH * part * part)) * 2.0 * part
        };
        (0..STEPS).map(of).sum::<f32>() * REACH / STEPS as f32
    }

    /// The light from a place on the ground. `random` is 0 to 1.
    fn ground(&self, p: Vec3, way: Vec3, random: [f32; 4]) -> Vec3 {
        let (uv, axes) = place(p);
        let land = self.land.at(uv);
        let color = land.xyz().powf(2.2) * 0.72;
        let texel = 1.0 / self.height.size.as_vec2();
        let between = |by: Vec2| (self.height.at(uv + by) - self.height.at(uv - by)) * self.block;
        let rise = Vec2::new(between(Vec2::X * texel.x), between(Vec2::Y * texel.y));
        let apart = 2.0 * texel * TAU * Vec2::new(p.xz().length(), TUBE);
        let slope = rise / apart;
        let normal = (axes.x_axis - axes.y_axis * slope.x - axes.z_axis * slope.y).normalize();

        let from = p + axes.x_axis * 0.0004;
        let sun = (self.sun + in_ball(random[0], random[1]) * SUN_SIZE).normalize();
        let sunlight = match sun.dot(normal) {
            facing if facing > 0.0 && sun.dot(axes.x_axis) > -0.1 => SUNLIGHT * self.sunlight(from, sun) * facing,
            _ => Vec3::ZERO,
        };
        // Light from all of the sky, or from what's in the way of that: the other side of the ring.
        let up = (normal + in_ball(random[2], random[3]) * 0.999).normalize();
        let day = smoothstep(-0.25, 0.35, axes.x_axis.dot(self.sun));
        let around = match self.hit(from, up) {
            None => SKYLIGHT * (0.12 + 0.88 * day),
            Some(t) => {
                let there = from + up * t;
                let (uv, axes) = place(there);
                let lit = axes.x_axis.dot(self.sun).max(0.0) * 0.6;
                self.land.at(uv).xyz().powf(2.2) * (SUNLIGHT * lit * 0.5 + SKYLIGHT * 0.3)
            }
        };
        let light = color * (sunlight + around);
        // The sun glints in open water.
        let water = land.w;
        let mirrored = way - axes.x_axis * 2.0 * way.dot(axes.x_axis);
        let glint = mirrored.dot(sun).max(0.0).powf(90.0) * 2.2 + mirrored.dot(sun).max(0.0).powf(12.0) * 0.12;
        let grazing = 0.03 + 0.97 * (1.0 + way.dot(axes.x_axis)).clamp(0.0, 1.0).powi(5);
        light + water * (sunlight * glint + SKYLIGHT * day * grazing)
    }

    fn cloud_light(&self, p: Vec3) -> Vec3 {
        let (uv, axes) = place(p);
        let facing = axes.x_axis.dot(self.sun);
        // They're thicker in the middle, so one side of each is brighter.
        let toward = Vec2::new(axes.y_axis.dot(self.sun), axes.z_axis.dot(self.sun)) * Vec2::new(0.0007, 0.0016);
        let side = (self.clouds.at(uv) - self.clouds.at(uv + toward)).clamp(-0.6, 0.6);
        let lit = smoothstep(-0.08, 0.5, facing) * (0.72 + 0.55 * side).max(0.1);
        let sunlight = if facing > -0.1 { self.sunlight_over_clouds(p + axes.x_axis * 0.001) } else { Vec3::ZERO };
        SUNLIGHT * sunlight * lit * 0.8 + SKYLIGHT * (0.1 + 0.7 * smoothstep(-0.25, 0.35, facing))
    }

    fn sunlight_over_clouds(&self, p: Vec3) -> Vec3 {
        if self.hit(p, self.sun).is_some() { Vec3::ZERO } else { (-SCATTERS * self.air(p, self.sun) * 0.5).exp() }
    }

    /// What's seen that way.
    fn look(&self, from: Vec3, way: Vec3, random: [f32; 4], jitter: f32) -> Vec3 {
        let hit = self.hit(from, way);
        let mut light = match hit {
            Some(t) => self.ground(from + way * t, way, random),
            None => stars(self.seen * way),
        };
        for t in self.clouds_on(from, way, hit.unwrap_or(f32::INFINITY)).into_iter().rev() {
            let p = from + way * t;
            let (uv, axes) = place(p);
            // There's more of a cloud to look through from the side.
            let through = (way.dot(axes.x_axis).abs() + 0.35).min(1.0);
            let hides = 1.0 - (1.0 - 0.97 * self.cloud(uv)).powf(1.0 / through);
            light = light.lerp(self.cloud_light(p), hides);
        }
        let Some((near, far)) = shell(from, way, AIR) else { return light };
        let far = hit.unwrap_or(far).min(far);
        let step = (far - near) / AIR_STEPS as f32;
        let (mut passed, mut scattered) = (0.0, Vec3::ZERO);
        // Half of the ways there are to the sun are shared, as it's slow to tell whether there's something in between.
        for i in 0..AIR_STEPS {
            let p = from + way * (near + (i as f32 + jitter) * step);
            let thick = thickness(altitude(p)) * step;
            if thick < 1e-6 {
                continue;
            }
            passed += thick;
            if self.hit(p, self.sun).is_none() {
                scattered += (-SCATTERS * (passed + self.air(p, self.sun))).exp() * thick;
            }
        }
        // More of it goes on ahead, and back.
        let phase = 0.75 * (1.0 + way.dot(self.sun).powi(2));
        light * (-SCATTERS * passed * 0.6).exp() + scattered * SCATTERS * SUNLIGHT * phase * 0.3
    }
}

fn thickness(altitude: f32) -> f32 {
    (-altitude.max(0.0) / THINS).exp() * smoothstep(AIR, AIR * 0.7, altitude)
}

/// A direction and a length of at most 1, from two random numbers. They're even in all directions.
fn in_ball(a: f32, b: f32) -> Vec3 {
    let (y, around) = (1.0 - 2.0 * a, b * TAU);
    let flat = (1.0 - y * y).max(0.0).sqrt();
    Vec3::new(flat * around.cos(), y, flat * around.sin())
}

/// Smooth noise from 0 to 1 that repeats every so many cells.
fn wrapped(seed: u32, p: Vec2, cells: IVec2) -> f32 {
    let (corner, part) = (p.floor().as_ivec2(), p - p.floor());
    let part = part * part * (3.0 - 2.0 * part);
    let at = |x: i32, z: i32| hash01(seed, (corner.x + x).rem_euclid(cells.x), (corner.y + z).rem_euclid(cells.y));
    let (north, south) = (at(0, 0) + (at(1, 0) - at(0, 0)) * part.x, at(0, 1) + (at(1, 1) - at(0, 1)) * part.x);
    north + (south - north) * part.y
}

/// How clouds are spread within those of the weather, 0 to 1 and mostly around the middle.
fn billows(seed: u32, p: Vec2) -> f32 {
    let uv = p / AROUND as f32 + 0.5;
    // The tube isn't as long around as the ring, so they'd be flat if there were as many that way.
    let octaves = |uv: Vec2, seed: u32, first: i32, count: i32, rough: f32| {
        let octave = |i: i32| {
            let cells = IVec2::new(2 * first, first) << i;
            (wrapped(seed ^ (i as u32) << 8, uv * cells.as_vec2(), cells) - 0.5) * rough.powi(i)
        };
        (0..count).map(octave).sum::<f32>()
    };
    // Bent a little, so that they're in swirls.
    let bend = Vec2::new(octaves(uv, seed ^ 0xC1, 6, 5, 0.5), octaves(uv, seed ^ 0xC2, 6, 5, 0.5));
    (0.5 + 0.95 * octaves(uv + bend * Vec2::new(0.02, 0.035), seed ^ 0xC3, 8, 9, 0.66)).clamp(0.0, 1.0)
}

/// How much of a cloud there is, 0 to 1, where it's so cloudy, from how clouds are spread. Where it's overcast, there are
/// hardly any gaps, and where it's clear, there are only a few wisps.
fn cloud(cloudy: f32, billows: f32) -> f32 {
    let over = billows - 0.68 + 0.42 * cloudy;
    0.95 * smoothstep(0.0, 0.5, over)
}

/// What's behind the world.
fn stars(way: Vec3) -> Vec3 {
    let p = Vec2::new(way.x.atan2(way.z), way.y.clamp(-1.0, 1.0).asin()) * STAR_CELLS / PI;
    let cell = p.floor().as_ivec2();
    let random = |salt: u32| hash01(0x57A2 ^ salt, cell.x, cell.y);
    let space = Vec3::new(0.0022, 0.003, 0.0065);
    if random(0) > 0.06 {
        return space;
    }
    let at = cell.as_vec2() + Vec2::new(0.2 + 0.6 * random(1), 0.2 + 0.6 * random(2));
    let bright = random(3).powi(5) * 1.6 + 0.05;
    let tint = Vec3::new(1.0, 0.85, 0.7).lerp(Vec3::new(0.7, 0.85, 1.0), random(4));
    space + tint * bright * smoothstep(0.08, 0.02, (p - at).length())
}

/// As light is seen, 0 to 1: the brightest parts keep their shades.
fn develop(light: Vec3) -> Vec3 {
    let x = light * 0.42;
    let film = x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14);
    film.clamp(Vec3::ZERO, Vec3::ONE).powf(1.0 / 2.2)
}

/// Draw it, as rows of pixels, after it turned by so many degrees.
fn draw(options: &Options, world: &mut World, turned: f32) -> Vec<[u8; 4]> {
    let (width, height) = options.size;
    // It spins to the east, as if the one who looks went west.
    let look = (options.look - Vec2::X * turned) * PI / 180.0;
    let turn = Mat3::from_rotation_y(look.x) * Mat3::from_rotation_x(-look.y);
    let sun = options.sun * PI / 180.0;
    world.sun = turn * (Mat3::from_rotation_y(sun.x) * Mat3::from_rotation_x(-sun.y) * Vec3::Z);
    world.seen = turn.transpose();
    let world = &*world;
    let eye = turn * Vec3::Z * options.far;
    let wide = (FIELD_OF_VIEW / 2.0).to_radians().tan() * 2.0 / height as f32;
    let samples = options.samples;
    let pixel = |x: usize, y: usize| {
        let mut light = Vec3::ZERO;
        for i in 0..samples * samples {
            let salt = (i * 8) as u32;
            let random = |n: u32| hash01(salt + n, x as i32, y as i32);
            // Even over the pixel.
            let within = (Vec2::new((i % samples) as f32, (i / samples) as f32) + Vec2::new(random(0), random(1)))
                / samples as f32;
            let at = Vec2::new(x as f32, y as f32) + within - Vec2::new(width as f32, height as f32) / 2.0;
            let way = (turn * Vec3::new(at.x * wide, -at.y * wide, -1.0)).normalize();
            // Each by itself, or one glint would outshine the others.
            light += develop(world.look(eye, way, [random(2), random(3), random(4), random(5)], random(6)));
        }
        let color = light / (samples * samples) as f32 * 255.0 + 0.5;
        color.extend(255.0).to_array().map(|c| c as u8)
    };
    each(height, |y| (0..width).map(|x| pixel(x, y)).collect::<Vec<_>>()).concat()
}

pub fn run(options: &Options) {
    let mut world = World::new(options);
    let size = (options.size.0 as u32, options.size.1 as u32);
    let mut take = |file: &str, turned: f32| {
        crate::screenshot::write(file, size, bytemuck::cast_slice(&draw(options, &mut world, turned)));
    };
    match options.turn {
        Some(count) => (0..count).for_each(|i| take(&numbered(&options.file, i), i as f32 / count as f32 * 360.0)),
        None => take(&options.file, 0.0),
    }
}

/// The name of one of many files.
fn numbered(file: &str, i: usize) -> String {
    format!("{}-{i:04}.png", file.trim_end_matches(".png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_on_the_map_are_where_the_globe_has_them() {
        // Where the player starts is on the outside, and the frozen north is on top.
        let (start, axes) = place(Vec3::new(0.0, 0.0, RING + TUBE));
        assert!(start.abs_diff_eq(Vec2::splat(0.5), 1e-5) && axes.x_axis.abs_diff_eq(Vec3::Z, 1e-5));
        assert!((place(Vec3::new(0.0, TUBE, RING)).0.y - 0.25).abs() < 1e-5);
        assert!(altitude(Vec3::new(0.0, TUBE, RING)).abs() < 1e-5 && altitude(Vec3::ZERO) > 0.5);
    }

    #[test]
    fn its_the_same_all_the_way_around() {
        let field = Field::new(IVec2::new(64, 40), |p| p.x.abs());
        assert!((field.at(Vec2::new(0.0, 0.3)) - field.at(Vec2::new(1.0, 1.3))).abs() < 0.1);
        let west = Vec2::new(-AROUND as f32 / 2.0, 700.0);
        assert!((billows(1, west) - billows(1, west + Vec2::X * AROUND as f32)).abs() < 0.01);
    }

    #[test]
    fn its_as_cloudy_as_the_weather() {
        let share = |cloudy: f32| (0..100).map(|i| cloud(cloudy, i as f32 / 100.0)).sum::<f32>() / 100.0;
        assert!(share(0.0) < 0.15 && share(1.0) > 2.0 * share(0.0) && share(1.0) <= 1.0);
    }

    #[test]
    fn a_small_one_has_a_hole_and_stars_around_it() {
        let options = ["x.png", "--size", "60,40", "--look", "0,80", "--samples", "1"];
        let options = Options::parse(&options.map(String::from)).unwrap();
        // Flat and clear, and the same everywhere.
        let size = IVec2::new(8, 5);
        let mut world = World {
            height: Field::new(size, |_| 0.0),
            land: Field::new(size, |_| [120, 140, 110, 0]),
            clouds: Field::new(size, |_| 0.0),
            block: BLOCK,
            cloudiness: options.clouds,
            sun: Vec3::Y,
            seen: Mat3::IDENTITY,
        };
        let pixels = draw(&options, &mut world, 0.0);
        let light = |x: usize, y: usize| pixels[y * 60 + x][..3].iter().map(|c| u32::from(*c)).sum::<u32>();
        let most = |row: std::ops::Range<usize>| row.map(|x| light(x, 20)).max().unwrap();
        assert!(most(15..45) > 300, "it's lit");
        assert!(light(30, 20) < most(15..45) / 2 && light(0, 0) < most(15..45) / 2);
    }

    #[test]
    fn clouds_are_met_wherever_one_looks() {
        let world = World {
            height: Field { size: IVec2::ONE, all: vec![0.0] },
            land: Field { size: IVec2::ONE, all: vec![[0; 4]] },
            clouds: Field { size: IVec2::ONE, all: vec![1.0] },
            block: BLOCK,
            cloudiness: 1.0,
            sun: Vec3::Y,
            seen: Mat3::IDENTITY,
        };
        // All over the outside of the ring, also right where it's the closest.
        for i in -100..=100 {
            let at = Vec3::new(0.0, i as f32 * 0.003, 5.0);
            assert_eq!(world.clouds_on(at, -Vec3::Z, 4.0).len(), 1, "{at}");
        }
    }

    #[test]
    fn many_are_numbered() {
        assert_eq!(numbered("a/b.png", 7), "a/b-0007.png");
    }

    #[test]
    fn options_that_make_no_sense_are_refused() {
        for wrong in [&["x.png", "--size", "0,5"][..], &["x.png", "--detail", "7"], &["x.png", "--seed"], &[]] {
            assert!(Options::parse(&wrong.iter().map(|s| s.to_string()).collect::<Vec<_>>()).is_none());
        }
    }
}
