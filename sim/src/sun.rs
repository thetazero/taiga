//! The sun: where it is, and the heat it radiates. Clouds keep that out, and so does the air, more so the lower the sun
//! is. Whatever it shines on gets warmer than the air. Glass, ice, windows and leaves let a part of it through, but none of what flames
//! radiate, which isn't light.
//!
//! What's simulated block by block gets it by rays, see `heat.rs`. The rest, like the snow, ice, water and ground all over the
//! land, is only kept from it by what's right over it: shadows aren't known for when nobody was there. How much each block lets
//! through is the same for both, see `pane`.

use crate::block::Table;
use crate::chunk::{ChunkPos, SIZE};
use crate::climate::winteriness;
use crate::hands::march;
use crate::heat::{AIR_RESISTANCE, Hit, hit_by};
use crate::torus::AROUND;
use crate::world::Lookup;
use crate::{Block, DAY, Point, Weather, World};
use glam::{IVec3, Vec3};
use std::f32::consts::TAU;
use std::sync::LazyLock;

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
/// How much of it snow takes in. It reflects the rest.
pub(crate) const SNOW_TAKES: f32 = 0.2;

/// How much of it a block lets through and takes in. The rest is reflected.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Pane {
    lets_by: f32,
    pub takes: f32,
}

const OPEN: Pane = Pane { lets_by: 1.0, takes: 0.0 };
const SOLID: Pane = Pane { lets_by: 0.0, takes: 1.0 };
const SNOW: Pane = Pane { lets_by: 0.0, takes: SNOW_TAKES };
const GLASS: Pane = Pane { lets_by: 0.8, takes: 0.0 };
pub(crate) const ICE: Pane = Pane { lets_by: 0.4, takes: 0.5 };
/// Of rawhide.
const WINDOW: Pane = Pane { lets_by: 0.5, takes: 0.2 };
/// All of a tree's that are in the way, not each block of them.
const LEAVES: Pane = Pane { lets_by: 0.5, takes: 0.5 };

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

/// What a block does with the sun's heat. Those next to each other that do the same are one piece.
#[inline]
fn pane(block: Block) -> Pane {
    // It's asked all the time.
    static PANES: LazyLock<Table<Pane>> = LazyLock::new(|| Block::table(find_pane));
    PANES[block as usize]
}

fn find_pane(block: Block) -> Pane {
    match block {
        _ if block.is_snow() => SNOW,
        // Light gets into it, but the heat stays there.
        _ if block.is_water() => SOLID,
        _ if block.is_any_ice() => ICE,
        _ if block.is_leaves() => LEAVES,
        _ if block.in_spruce() == Block::Window => WINDOW,
        Block::Glass => GLASS,
        _ if block.lets_daylight_by() => OPEN,
        _ => SOLID,
    }
}

/// How far back towards the sun there could be something that keeps it out.
pub(crate) fn shade_reach(sun: Vec3) -> f32 {
    (SHADE_HEIGHT / sun.y).min(SHADE_REACH)
}

/// Follow a ray of sunlight. `catch` gets all that it runs into, and how much of the ray that takes in. Returns how much of it
/// is left at the end. What isn't loaded keeps none out.
pub(crate) fn shines_on(
    world: &World,
    from: impl Into<Point>,
    direction: Vec3,
    reach: f32,
    mut catch: impl FnMut(Hit, f32),
) -> f32 {
    let from = from.into();
    let (mut left, mut within) = (1.0, OPEN);
    let blocks = Lookup::new(world);
    for step in march(from, direction, reach) {
        // Most of it is air.
        let block = blocks.at(step.pos).unwrap_or(Block::Air);
        let before = std::mem::replace(&mut within, pane(block));
        if block == Block::Air {
            continue;
        }
        let hit = match hit_by(world, &step, block, from, direction) {
            Some(hit) => hit,
            // It goes over the snow in there.
            None if block.is_snow() => {
                within = OPEN;
                continue;
            }
            // Air gets through a pile of branches, but no light.
            None if within != OPEN => Hit { pos: step.pos, front: step.front, snow: false },
            None => continue,
        };
        if hit.snow {
            within = SNOW;
        }
        if within != before {
            catch(hit, left * within.takes);
            left *= within.lets_by;
        }
        if left == 0.0 {
            break;
        }
    }
    left
}

impl World {
    /// How much of the sun's heat gets to what's under a cell from right above, 0 to 1. The snow that lies on it doesn't count.
    pub(crate) fn open_to_sun(&self, p: IVec3) -> f32 {
        let Some(chunk) = self.chunk(ChunkPos::of_block(p.x, p.z)) else { return 1.0 };
        let from = (p.y + 1).max(0);
        let (mut open, mut within, mut in_own_snow) = (1.0, OPEN, true);
        for (y, &block) in (from..).zip(chunk.under_sky(p.x, p.z).iter().skip(from as usize)) {
            if block == Block::Air {
                (within, in_own_snow) = (OPEN, false);
                continue;
            }
            // Also among what stands there, like a fence.
            let is_snowy = block.is_snow() || self.snow_at(IVec3::new(p.x, y, p.z)).is_some();
            in_own_snow &= is_snowy;
            let pane = match () {
                _ if in_own_snow && block.is_snow() => OPEN,
                _ if is_snowy && !in_own_snow => SNOW,
                _ => pane(block),
            };
            if pane != within {
                open *= pane.lets_by;
            }
            if open == 0.0 {
                return 0.0;
            }
            within = pane;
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
        // It only faces it with a quarter of its surface, as balls do.
        0.25 * feels_like(beam * shines_on(self, body, sun, shade_reach(sun), |_, _| {}))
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
    use crate::heat::lets_air_by;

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
    fn heat_gets_through_only_with_daylight_and_rays_run_into_all_that_isnt_open() {
        for &block in Block::ALL {
            let Pane { lets_by, takes } = pane(block);
            assert!(lets_by + takes <= 1.0, "{block:?}");
            // Snow and water are bright, but keep the heat.
            let keeps_heat = block.is_snow() || block.is_water();
            assert_eq!(lets_by > 0.0, block.lets_daylight_by() && !keeps_heat, "{block:?}");
            // Rays run into all but what's open.
            assert!(pane(block) != OPEN || lets_air_by(block), "{block:?}");
        }
    }

    #[test]
    fn rays_and_what_is_right_above_agree() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, 200, 8);
        let stacks: [&[Block]; 8] = [
            &[Block::SpruceLeaves],
            &[Block::SpruceLeaves, Block::SpruceLeaves],
            &[Block::SpruceLeaves, Block::Snow2],
            &[Block::Glass, Block::Snow1],
            &[Block::Window, Block::SpruceLeaves],
            &[Block::Fence],
            &[Block::Branches],
            &[Block::Planks],
        ];
        for stack in stacks {
            (2..6).for_each(|y| world.set(p + IVec3::Y * y, Block::Air));
            (2..).zip(stack).for_each(|(y, &block)| world.set(p + IVec3::Y * y, block));
            let from = p.as_vec3() + Vec3::new(0.5, 10.0, 0.5);
            assert_eq!(shines_on(&world, from, Vec3::NEG_Y, 9.5, |_, _| {}), world.open_to_sun(p), "{stack:?}");
        }
    }

    #[test]
    fn rays_that_go_over_thin_snow_still_run_into_what_is_next() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, 200, 8);
        (0..2).for_each(|x| world.set(p + IVec3::X * x, Block::Snow2));
        // It's over the first one's snow, and gets into the second's.
        let (from, down) = (p.as_vec3() + Vec3::new(0.1, 0.6, 0.5), Vec3::new(1.0, -0.3, 0.0).normalize());
        let mut hits = vec![];
        let left = shines_on(&world, from, down, 1.8, |hit, taken| hits.push((hit.pos, taken)));
        assert_eq!((left, hits), (0.0, vec![(p + IVec3::X, SNOW_TAKES)]));
    }

    #[test]
    fn clear_blocks_on_each_other_are_one_piece_and_snow_on_top_is_no_roof() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, 200, 8);
        let mut under = |blocks: &[Block]| {
            (1..6).for_each(|y| world.set(p + IVec3::Y * y, Block::Air));
            (1..).zip(blocks).for_each(|(y, &block)| world.set(p + IVec3::Y * y, block));
            world.open_to_sun(p)
        };
        assert_eq!(under(&[]), 1.0);
        assert_eq!(under(&[Block::Glass, Block::Glass]), GLASS.lets_by);
        assert_eq!(under(&[Block::Glass, Block::Air, Block::Glass]), GLASS.lets_by * GLASS.lets_by);
        assert_eq!(under(&[Block::IceBlock, Block::Window]), ICE.lets_by * WINDOW.lets_by);
        assert_eq!(under(&[Block::SpruceLeaves, Block::SpruceLeaves]), LEAVES.lets_by);
        assert_eq!(under(&[Block::PackedSnow]), 1.0);
        assert_eq!(under(&[Block::Air, Block::PackedSnow]), 0.0);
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
