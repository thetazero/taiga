//! What joins axles to the bellows and mills that they drive: a wheel with cogs on the end of the axle. On bellows, each
//! cog lifts a bar and lets go of it. On a mill, they turn another wheel, which is on the same post as the upper stone.

use crate::mesh::{Lit, Vertex, add_box};
use crate::textures;
use crate::turning::{UNEVEN, placed};
use glam::{IVec3, Mat3, Vec3};
use std::f32::consts::{FRAC_PI_4, TAU};
use taiga_sim::Block;
use taiga_sim::driving::{COGS, Driven};
use taiga_sim::shape::{self, MILL_WHEEL, MillPart};

/// How far the cogs are from the axis, and half of how wide they are.
const COGS_AT: f32 = 0.235;
const COG: f32 = 0.03;
/// How far from the axis the wheel that they're on reaches.
const WHEEL: f32 = 0.29;
/// How many teeth the wheel on a mill has. As they're twice as many, it goes half around when the axle goes around, after
/// which a millstone looks the same.
const TEETH: u32 = 2 * COGS;

/// `angle` is how far around the axle is, and `middle` is that of what it drives.
pub fn build(out: &mut Vec<Vertex>, driven: Driven, axis: IVec3, angle: f32, lit: Lit, middle: Vec3) {
    let end = middle + driven.side.as_vec3();
    // Along the axis, from the axle to what it drives.
    let way = -driven.side.dot(axis) as f32;
    if driven.block == Block::Mill {
        add_wheel(out, way, 0.36, lit, placed(end, axis, angle));
        add_millstone(out, driven.side, angle * way * COGS as f32 / TEETH as f32, lit, middle);
    } else {
        add_wheel(out, way, 0.24, lit, placed(end, axis, angle));
        add_bar(out, way, lifted(angle), lit, placed(end, axis, 0.0));
    }
}

/// A box that's from `from` to `to` along the axis, whichever way that goes.
fn along(way: f32, min: [f32; 2], max: [f32; 2], from: f32, to: f32) -> (Vec3, Vec3) {
    let (a, b) = (from * way, to * way);
    (Vec3::new(min[0], min[1], a.min(b)), Vec3::new(max[0], max[1], a.max(b)))
}

/// The wheel on the axle, that far out from the middle of the cell it's in, with its axis along z.
fn add_wheel(out: &mut Vec<Vertex>, way: f32, from: f32, lit: Lit, place: impl Fn(Vec3) -> Vec3 + Copy) {
    let [wood, boards] = [Block::SpruceLog, Block::Planks].map(|block| textures::layer(block, 0));
    for i in 0..4 {
        let turn = Mat3::from_rotation_z(i as f32 * FRAC_PI_4);
        let (wide, uneven) = (WHEEL * (FRAC_PI_4 / 2.0).tan(), i as f32 * UNEVEN);
        let (min, max) = along(way, [-wide, -WHEEL], [wide, WHEEL], from + uneven, from + 0.1 - uneven);
        add_box(out, min, max, boards, lit, |p| place(turn * p));
    }
    for i in 0..COGS {
        let turn = Mat3::from_rotation_z(i as f32 * TAU / COGS as f32);
        let (min, max) = along(way, [-COG, COGS_AT - COG], [COG, COGS_AT + COG], from + 0.05, from + 0.21);
        add_box(out, min, max, wood, lit, |p| place(turn * p));
    }
}

/// How high the cog that's under the bar is, from the axis.
fn lifted(angle: f32) -> f32 {
    let between = TAU / COGS as f32;
    COGS_AT * ((angle + between / 2.0).rem_euclid(between) - between / 2.0).sin()
}

/// What goes up and down on the side of bellows: a bar that a cog is under, and a board from there to the handle.
fn add_bar(out: &mut Vec<Vertex>, way: f32, up: f32, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [wood, boards] = [Block::SpruceLog, Block::Planks].map(|block| textures::layer(block, 0));
    let up = up + COG;
    // From the axis, and up from the cog, in pixels. Only how high it is isn't on the grid, as it moves.
    for (min, max, layer) in
        [([2.0, 0.0], [5.0, 1.0], wood), ([5.0, 0.0], [7.0, 5.0], boards), ([-6.0, 5.0], [7.0, 6.0], wood)]
    {
        let [min, max] = [min, max].map(|[x, y]| [x * shape::PIXEL, up + y * shape::PIXEL]);
        let (min, max) = along(way, min, max, 0.5 - 2.0 * shape::PIXEL, 0.5);
        add_box(out, min, max, layer, lit, &place);
    }
}

/// The upper stone of a mill, and the wheel over it, which has gone that far around since a gap between its teeth was on
/// this side.
fn add_millstone(out: &mut Vec<Vertex>, side: IVec3, angle: f32, lit: Lit, middle: Vec3) {
    let [stone, wood, boards] = [Block::Mill, Block::SpruceLog, Block::Planks].map(|block| textures::layer(block, 0));
    let to_side = (side.x as f32).atan2(side.z as f32);
    let add = |out: &mut Vec<Vertex>, turn: f32, min: Vec3, max: Vec3, layer: u16| {
        let turn = Mat3::from_rotation_y(turn + angle);
        add_box(out, min, max, layer, lit, |p| middle + turn * (p - 0.5));
    };
    let parts = shape::mill(true).into_iter().filter(|(kind, _)| *kind != MillPart::Lower);
    // All but the wheel, which is last.
    let still = parts.clone().count() - 1;
    for (kind, part) in parts.take(still) {
        add(out, 0.0, part.min, part.max, if kind == MillPart::Upper { stone } else { wood });
    }
    let (radius, bottom, top) = MILL_WHEEL;
    let (inner, high) = (radius - 0.08, (bottom, top));
    for i in 0..4 {
        let (wide, uneven) = (inner * (FRAC_PI_4 / 2.0).tan(), i as f32 * UNEVEN);
        let min = Vec3::new(0.5 - wide, high.0 + uneven, 0.5 - inner);
        add(out, to_side + i as f32 * FRAC_PI_4, min, Vec3::new(0.5 + wide, high.1 - uneven, 0.5 + inner), boards);
    }
    for i in 0..TEETH {
        let turn = to_side + (i as f32 + 0.5) * TAU / TEETH as f32;
        let min = Vec3::new(0.47, high.0 + 0.015, 0.5 + inner - 0.04);
        add(out, turn, min, Vec3::new(0.53, high.1 - 0.015, 0.5 + radius), wood);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use crate::light::Level;

    fn built(block: Block, side: IVec3, angle: f32) -> Vec<Vertex> {
        let mut out = Vec::new();
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        build(&mut out, Driven { at: IVec3::ZERO, block, side }, side.abs(), angle, lit, Vec3::splat(0.5));
        out
    }

    #[test]
    fn they_do_not_flicker() {
        for block in [Block::Mill, Block::Bellows] {
            for side in [IVec3::X, IVec3::NEG_Z] {
                for angle in [0.0, 0.3, 2.0] {
                    assert_eq!(flicker::find(&built(block, side, angle), vec![]), [], "{block:?} {side} {angle}");
                }
            }
        }
    }

    #[test]
    fn a_bar_goes_up_and_down_once_for_each_cog() {
        let between = TAU / COGS as f32;
        for angle in [-1.0, 0.1, 0.35] {
            assert!((lifted(angle) - lifted(angle + between)).abs() < 1e-5);
        }
        assert!(lifted(between * 0.49) > 0.08 && lifted(between * 0.51) < -0.08);
    }

    #[test]
    fn teeth_go_the_way_that_the_cogs_push_them() {
        // The topmost cog, and the middle of the mill's side that's next to it.
        for (side, axis) in [(IVec3::X, IVec3::X), (IVec3::NEG_X, IVec3::X), (IVec3::NEG_Z, IVec3::Z)] {
            let way = -side.dot(axis) as f32;
            let cog = axis.as_vec3().cross(Vec3::Y);
            let tooth = Vec3::Y.cross(side.as_vec3()) * way;
            assert!(cog.dot(tooth) > 0.0, "{side}");
        }
    }
}
