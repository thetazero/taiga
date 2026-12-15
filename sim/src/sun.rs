//! The sun: where it is, and the heat it radiates. Clouds keep that out, and so does the air, more so the lower the sun
//! is. Whatever it shines on gets warmer than the air. Glass lets most of it through, but none of what flames radiate, which
//! isn't light.
//!
//! What's simulated block by block gets it by rays, see `heat.rs`. The rest, like the snow, ice, water and ground all over the
//! land, is taken to be in the sun unless there's a roof over it: shadows aren't known for when nobody was there.

use crate::chunk::{ChunkPos, SIZE};
use crate::climate::winteriness;
use crate::hands::march;
use crate::heat::{AIR_RESISTANCE, Hit, hit_by};
use crate::torus::AROUND;
use crate::world::Lookup;
use crate::{Block, DAY, Point, Weather, World};
use glam::{IVec3, Vec3};
use std::f32::consts::TAU;

/// How far north this is, and how far north of the equator the sun is in summer, or south in winter, in degrees.
/// In winter, it's never higher than 17 degrees, and up from about 8:30 to 17:30; in summer, 39, and 5:30 to 20:30.
const LATITUDE: f32 = 62.0;
const TILT: f32 = 11.4;
/// When the sun is highest.
pub const NOON: f64 = 13.0 / 24.0;

/// The heat that a face turned to the sun would get over the air, per second. It's about what it really is, next to what air passes
/// to a face per degree.
const SUN_HEAT: f32 = 50.0;
/// How much of that gets through the air if the sun is right overhead.
const AIR_LETS_BY: f32 = 0.7;
/// How high it has to be, as the sine of that, for there to be any to speak of.
const LOWEST: f32 = 0.1;
/// How much of it glass lets through. The rest is reflected.
const GLASS_LETS_BY: f32 = 0.8;
/// How much of it snow and bare ice take in. They reflect the rest. Anything else reflects little.
pub(crate) const SNOW_TAKES: f32 = 0.2;
pub(crate) const ICE_TAKES: f32 = 0.5;
/// How much higher than something what keeps the sun off it can be, in blocks, and how far away.
const SHADE_HEIGHT: f32 = 40.0;
const SHADE_REACH: f32 = 128.0;

/// The axis that the sky turns around.
pub fn pole() -> Vec3 {
    let (up, south) = LATITUDE.to_radians().sin_cos();
    Vec3::new(0.0, up, -south)
}

/// Where something in the sky is that's this far past its highest, and this far north of the equator, in radians.
pub fn direction(turn: f32, north: f32) -> Vec3 {
    let pole = pole();
    let south = Vec3::new(0.0, -pole.z, pole.y);
    let around = south * turn.cos() - Vec3::X * turn.sin();
    around * north.cos() + pole * north.sin()
}

/// How far the sky has turned since the sun was highest, and how far north of the equator the sun is, in radians.
pub fn turned(time: f64) -> (f32, f32) {
    let turn = ((time / DAY - NOON).rem_euclid(1.0)) as f32 * TAU;
    (turn, TILT.to_radians() * (1.0 - 2.0 * winteriness(time)))
}

/// Which way the sun is. East is +x, and south is +z.
pub fn sun(time: f64) -> Vec3 {
    let (turn, north) = turned(time);
    direction(turn, north)
}

/// The heat that a face turned to the sun gets under a clear sky, per second.
pub(crate) fn beam(sun: Vec3) -> f32 {
    if sun.y < LOWEST { 0.0 } else { SUN_HEAT * AIR_LETS_BY.powf(1.0 / sun.y) }
}

/// How much warmer the air would have to be to pass something as much heat as this, which the sun or flames radiate to each
/// block of its surface.
pub(crate) fn feels_like(heat: f32) -> f32 {
    heat * AIR_RESISTANCE
}

/// How much of the sun's heat a block takes in.
pub(crate) fn takes(block: Block) -> f32 {
    match block {
        _ if block.is_snow() => SNOW_TAKES,
        _ if block.is_any_ice() => ICE_TAKES,
        _ => 1.0,
    }
}

/// How far back towards the sun there could be something that keeps it out.
pub(crate) fn shade_reach(sun: Vec3) -> f32 {
    (SHADE_HEIGHT / sun.y).min(SHADE_REACH)
}

/// What a ray of sunlight runs into first that isn't glass, and how much of it gets there. What isn't loaded keeps none out.
pub(crate) fn shines_on(world: &World, from: impl Into<Point>, direction: Vec3, reach: f32) -> (Option<Hit>, f32) {
    let from = from.into();
    let mut left = 1.0;
    let mut in_glass = false;
    let blocks = Lookup::new(world, from.floor().as_ivec3());
    for step in march(from, direction, reach) {
        // Most of it is air.
        let block = blocks.at(step.pos).unwrap_or(Block::Air);
        if block != Block::Air
            && let Some(hit) = hit_by(world, &step, block, from, direction)
            && (hit.snow || block != Block::Glass)
        {
            return (Some(hit), left);
        }
        left *= glass_lets_by(block, &mut in_glass);
    }
    (None, left)
}

/// How much of it gets on into a block that isn't a wall, or is of glass. Blocks of that next to each other are one piece.
fn glass_lets_by(block: Block, in_glass: &mut bool) -> f32 {
    let was = std::mem::replace(in_glass, block == Block::Glass);
    if *in_glass && !was { GLASS_LETS_BY } else { 1.0 }
}

impl World {
    /// How much of the sun's heat gets to what's under a cell from right above, 0 to 1: through leaves, as they let some by
    /// at any angle, and snow on those, but not through a roof.
    pub(crate) fn open_to_sun(&self, p: IVec3) -> f32 {
        let Some(chunk) = self.chunk(ChunkPos::of_block(p.x, p.z)) else { return 1.0 };
        let column = chunk.under_sky(p.x.rem_euclid(SIZE), p.z.rem_euclid(SIZE));
        let (mut open, mut in_glass) = (1.0, false);
        for &block in column.iter().skip((p.y + 1).max(0) as usize) {
            if !block.lets_daylight_by() {
                return 0.0;
            }
            open *= glass_lets_by(block, &mut in_glass);
        }
        open
    }

    /// How much warmer a body feels for being in the sun, in degrees.
    pub(crate) fn sun_on_body(&self, weather: &Weather, body: impl Into<Point>) -> f32 {
        let body = body.into();
        let sun = weather.sun();
        let beam = beam(sun) * weather.at(body).sunshine;
        if beam <= 0.0 {
            return 0.0;
        }
        match shines_on(self, body, sun, shade_reach(sun)) {
            // It only faces it with a quarter of its surface, as balls do.
            (None, left) => 0.25 * feels_like(beam * left),
            _ => 0.0,
        }
    }
}

/// The rays that go through some cubes of `SIZE`, by where they start, and how far each has to go. They're `apart` blocks
/// from each other along the ground, and moved by some share of that. None goes through twice.
pub(crate) fn rays(
    cubes: impl Iterator<Item = IVec3>,
    sun: Vec3,
    apart: f32,
    moved: [f32; 2],
) -> impl Iterator<Item = (Vec3, f32)> {
    let mut found = crate::hash::HashMap::<(i32, i32), (f32, f32)>::default();
    // How far along x and z they go for each block up.
    let slope = sun / sun.y;
    let through = move |x: i32, z: i32| Vec3::new((x as f32 + moved[0]) * apart, 0.0, (z as f32 + moved[1]) * apart);
    // Those that are a lap apart are one.
    let around = (AROUND as f32 / apart) as i32;
    debug_assert!(around as f32 * apart == AROUND as f32);
    for cube in cubes {
        let low = (cube * SIZE).as_vec3();
        let high = low + SIZE as f32;
        // Where those that could go through it are at a height of 0.
        let range = |axis: usize, moved: f32| {
            let (a, b) = (slope[axis] * low.y, slope[axis] * high.y);
            let (from, to) = (low[axis] - a.max(b), high[axis] - a.min(b));
            (from / apart - moved).floor() as i32..=(to / apart - moved).ceil() as i32
        };
        for x in range(0, moved[0]) {
            for z in range(2, moved[1]) {
                let at = through(x, z);
                // The heights at which it's in there.
                let (mut from, mut to) = (low.y, high.y);
                for axis in [0, 2] {
                    if slope[axis].abs() < 1e-4 {
                        if !(low[axis]..high[axis]).contains(&at[axis]) {
                            to = from;
                        }
                        continue;
                    }
                    let (a, b) = ((low[axis] - at[axis]) / slope[axis], (high[axis] - at[axis]) / slope[axis]);
                    (from, to) = (from.max(a.min(b)), to.min(a.max(b)));
                }
                if from < to {
                    let heights = found.entry((x.rem_euclid(around), z.rem_euclid(around))).or_insert((from, to));
                    *heights = (heights.0.min(from), heights.1.max(to));
                }
            }
        }
    }
    let back = shade_reach(sun);
    found.into_iter().map(move |((x, z), (from, to))| {
        let enters = through(x, z) + slope * to;
        (enters + sun * back, back + (to - from) / sun.y)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gives_more_heat_the_higher_it_is_and_none_at_night() {
        let heat = |day: f64, hour: f64| {
            let sun = sun((day + hour / 24.0) * DAY);
            beam(sun) * sun.y.max(0.0)
        };
        assert!(heat(1.0, 13.0) > heat(1.0, 9.0) && heat(1.0, 9.0) > 0.0);
        assert!(heat(1.0, 13.0) > 2.0 * heat(14.0, 13.0) && heat(14.0, 13.0) > 0.0);
        assert_eq!((heat(1.0, 0.0), heat(14.0, 7.0)), (0.0, 0.0));
    }

    #[test]
    fn rays_go_through_cubes_across_the_seam_once() {
        let sun = Vec3::new(0.8, 0.3, 0.2).normalize();
        let half = AROUND / SIZE / 2;
        let count = |cubes: [i32; 2]| rays(cubes.into_iter().map(|x| IVec3::X * x), sun, 2.0, [0.3, 0.6]).count();
        assert!(count([half - 1, -half]) < count([0, 5]));
        assert!(count([half - 1, -half]).abs_diff(count([0, 1])) < 20);
    }

    #[test]
    fn rays_go_through_each_cube_once() {
        for sun in [Vec3::Y, Vec3::new(0.5, 0.4, 0.7).normalize(), Vec3::new(-0.9, 0.2, 0.1).normalize()] {
            let cubes = [IVec3::ZERO, IVec3::X, IVec3::Y, IVec3::new(5, 0, 2)];
            let all: Vec<_> = rays(cubes.into_iter(), sun, 2.0, [0.3, 0.6]).collect();
            // As many as the cubes' shadows are big, at most.
            let alone = |c: IVec3| rays([c].into_iter(), sun, 2.0, [0.3, 0.6]).count() as f32;
            let side = SIZE as f32;
            let shadow = side * side * (1.0 + (sun.x.abs() + sun.z.abs()) / sun.y);
            assert!((alone(IVec3::ZERO) * 4.0 / shadow - 1.0).abs() < 0.1, "{sun}: {}", alone(IVec3::ZERO));
            assert!((all.len() as f32) < cubes.map(alone).iter().sum::<f32>() - 1.0, "{sun}");
            assert!(all.iter().all(|r| r.1 >= shade_reach(sun)), "{sun}");
        }
    }
}
