//! Axles, water wheels and windmills, the engines on them, and what joins them to what they drive, as far around as
//! they've turned.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures;
use crate::{cogs, engines};
use glam::{IVec3, Mat3, Vec3};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use taiga_sim::block::{AXLE, Turner};
use taiga_sim::turning::{PADDLES, SAILS};
use taiga_sim::{Block, Point, Sim};

/// How far away axles are drawn, in blocks. Wheels are wherever the world is.
const SEEN: f32 = 96.0;
/// How far the sides of a water wheel are from its middle, and their rims from the axis.
const SIDE: f32 = 0.32;
const RIM: f32 = 1.2;
/// How far sails are turned into the wind, in radians.
const PITCH: f32 = 0.3;
/// What's next to each other is a bit more or less thick, so that it doesn't flicker where it overlaps.
pub const UNEVEN: f32 = 0.004;

/// `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for shaft in &sim.shafts {
        for driven in shaft.drives(&sim.world) {
            let middle = Point::from(driven.at.as_vec3() + 0.5);
            if middle.distance(eye) < SEEN {
                // As light as it is over a mill, or beside bellows.
                let at = driven.at + driven.side;
                let shade = if sim.world.sees_sky(at) { 1.0 } else { 0.8 };
                let middle = middle.near(eye);
                let lit = Lit { shade, level: lights.at(middle + driven.side.as_vec3()) };
                cogs::build(&mut out, driven, shaft.axis(), shaft.turned(t), lit, middle);
            }
        }
        for p in shaft.cells() {
            let middle = Point::from(p.as_vec3() + 0.5);
            // It may just have been broken.
            let turner = sim.world.turner_at(p, &sim.engines).filter(|t| t.1 == shaft.axis()).map(|t| t.0);
            let Some(turner) = turner.filter(|&t| t != Turner::Axle || middle.distance(eye) < SEEN) else { continue };
            let middle = middle.near(eye);
            let shade = if sim.world.sees_sky(p) { 1.0 } else { 0.8 };
            let lit = Lit { shade, level: lights.at(middle) };
            if let (Turner::Engine(size), Some(engine)) = (turner, sim.engines.get(&p)) {
                let state = engines::state(sim, p, size, shaft.turned(t));
                engines::build(&mut out, size, state, lit, engines::placed(middle, engine.way));
                continue;
            }
            build(&mut out, turner, lit, placed(middle, shaft.axis(), shaft.turned(t)));
        }
    }
    out
}

/// Where what `build` makes is, around a point, once it has turned that far.
pub fn placed(middle: Vec3, axis: IVec3, angle: f32) -> impl Fn(Vec3) -> Vec3 + Copy {
    let along = if axis == IVec3::X { Mat3::from_cols(Vec3::NEG_Z, Vec3::Y, Vec3::X) } else { Mat3::IDENTITY };
    let turn = along * Mat3::from_rotation_z(angle);
    move |p| middle + turn * p
}

/// Around the middle of its cell, with its axis along z. Engines are up to `engines.rs`.
pub fn build(out: &mut Vec<Vertex>, turner: Turner, lit: Lit, place: impl Fn(Vec3) -> Vec3 + Copy) {
    let [wood, boards] = [Block::SpruceLog, Block::Planks].map(|block| textures::layer(block, 0));
    let half = Vec3::new(AXLE / 2.0, AXLE / 2.0, 0.5);
    add_box(out, -half, half, wood, lit, place);
    // From the axis out along y, and turned by that many radians.
    let mut add = |turn: f32, min: Vec3, max: Vec3, layer: u8| {
        let turn = Mat3::from_rotation_z(turn);
        add_box(out, min, max, layer, lit, |p| place(turn * p));
    };
    match turner {
        Turner::Axle | Turner::Engine(_) => {}
        Turner::WaterWheel => {
            for i in 0..8 {
                let turn = i as f32 * FRAC_PI_4;
                let uneven = (i % 2) as f32 * UNEVEN;
                for side in [-SIDE, SIDE] {
                    // Spokes, and the rim between them.
                    let spoke = Vec3::new(0.05, 0.0, 0.03 - uneven);
                    let z = Vec3::Z * side;
                    add(turn, z - spoke + Vec3::Y * 0.13, z + spoke + Vec3::Y * RIM, wood);
                    let rim = Vec3::new(RIM * (FRAC_PI_4 / 2.0).tan() + 0.02, 0.07, 0.045 - uneven);
                    add(
                        turn + FRAC_PI_4 / 2.0,
                        z - rim + Vec3::Y * (RIM - 0.09),
                        z + rim + Vec3::Y * (RIM - 0.09),
                        boards,
                    );
                }
                let wide = SIDE - 0.046;
                add(turn, Vec3::new(-0.03, 0.87, -wide), Vec3::new(0.03, PADDLES, wide), boards);
            }
        }
        Turner::Windmill => {
            let hub = Vec3::new(0.21, 0.21, 0.24);
            add(0.0, -hub, hub, boards);
            for i in 0..4 {
                let arm = Mat3::from_rotation_z(i as f32 * FRAC_PI_2) * Mat3::from_rotation_y(PITCH);
                let mut add = |min: [f32; 3], max: [f32; 3], layer: u8| {
                    add_box(out, min.into(), max.into(), layer, lit, |p| place(arm * p));
                };
                add([-0.06, 0.15, -0.06], [0.06, SAILS, 0.06], wood);
                // Cloth, on laths that it's tied to.
                add([0.06, 0.8, -0.012], [0.72, SAILS - 0.1, 0.012], textures::LINEN);
                for lath in 0..6 {
                    let y = 0.84 + lath as f32 * 0.48;
                    add([-0.12, y, -0.035], [0.76, y + 0.05, 0.035], boards);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use crate::light::Level;

    #[test]
    fn wheels_do_not_flicker() {
        for turner in [Turner::Axle, Turner::WaterWheel, Turner::Windmill] {
            let mut out = Vec::new();
            build(&mut out, turner, Lit { shade: 1.0, level: Level::OUTDOORS }, |p| p);
            assert_eq!(flicker::find(&out, vec![]), [], "{turner:?}");
        }
    }

    #[test]
    fn they_turn_to_the_right_along_their_axis() {
        for axis in [IVec3::X, IVec3::Z] {
            let place = placed(Vec3::ZERO, axis, 0.1);
            assert!(place(Vec3::Z).distance(axis.as_vec3()) < 1e-5);
            let (before, after) = (Vec3::Y, place(Vec3::Y));
            assert!(before.cross(after).dot(axis.as_vec3()) > 0.0, "{axis}");
        }
    }
}
