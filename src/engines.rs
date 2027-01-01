//! Steam engines, with their flywheel and piston as far along as the axle has turned. All that stands still is made of
//! whole pixels.

use crate::light::Level;
use crate::mesh::{self, Lit, Vertex};
use crate::textures;
use crate::turning::UNEVEN;
use glam::{IVec3, Mat3, Vec3, Vec3Swizzles};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use taiga_sim::block::{AXLE, EngineSize};
use taiga_sim::shape::PIXEL;
use taiga_sim::{Block, Sim};

/// Instead of a texture: steel that's darker than the rest, for what's around and between that.
const TRIM: u16 = u16::MAX;

fn add_box(out: &mut Vec<Vertex>, min: Vec3, max: Vec3, layer: u16, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let (layer, lit) = if layer == TRIM { (textures::STEEL, lit.times(0.5)) } else { (layer, lit) };
    mesh::add_box(out, min, max, layer, lit, place);
}

/// How one is right now.
#[derive(Clone, Copy)]
pub struct State {
    /// How far around its axle is, seen from its firebox, in radians.
    pub angle: f32,
    /// How much of the fuel that it holds is in it, 0 to 1. It burns if there's any.
    pub fuel: f32,
    /// Whether there's room over it for its chimney.
    pub chimney: bool,
}

pub fn state(sim: &Sim, at: IVec3, size: EngineSize, turned: f32) -> State {
    let Some(engine) = sim.engines.get(&at) else { return State { angle: 0.0, fuel: 0.0, chimney: false } };
    let is_along = engine.way.cmpge(IVec3::ZERO).all();
    State {
        angle: if is_along { turned } else { -turned },
        fuel: engine.fuel / size.holds(),
        chimney: sim.world.at(at + size.chimney(engine.way)).is_some_and(|b| !b.is_solid()),
    }
}

/// Where what `build` makes is, around the middle of the block with the axle.
pub fn placed(middle: Vec3, way: IVec3) -> impl Fn(Vec3) -> Vec3 + Copy {
    let turn = Mat3::from_cols(IVec3::Y.cross(way).as_vec3(), Vec3::Y, way.as_vec3());
    move |p| middle + turn * p
}

/// What an engine is built of. x goes across to the rest of it, and z from its firebox to where the axle comes out.
struct Builder<'a, P> {
    out: &'a mut Vec<Vertex>,
    lit: Lit,
    place: P,
}

impl<P: Fn(Vec3) -> Vec3 + Copy> Builder<'_, P> {
    /// From and to these pixels from the middle of the axle's cell, as is all else that stands still.
    fn add(&mut self, min: [i32; 3], max: [i32; 3], layer: u16) {
        let [min, max] = [min, max].map(|p| IVec3::from(p).as_vec3() * PIXEL);
        add_box(self.out, min, max, layer, self.lit, self.place);
    }

    /// Something round along one of the axes, around a point: `radius` pixels to all sides, and from one place to another.
    fn round(&mut self, along: Axis, [across, up]: [i32; 2], radius: i32, [from, to]: [i32; 2], layer: u16) {
        for [min, max] in disc(radius) {
            let [min, max] = [(min, from), (max, to)].map(|([a, b], c)| IVec3::new(across + a, up + b, c));
            let turned = |p: IVec3| match along {
                Axis::X => p.zyx(),
                Axis::Y => p.xzy(),
                Axis::Z => p,
            };
            self.add(turned(min).to_array(), turned(max).to_array(), layer);
        }
    }

    /// A wheel around the axle, from the middle of its cell.
    fn flywheel(&mut self, angle: f32, radius: f32, z: f32) {
        for i in 0..8 {
            let turn = Mat3::from_rotation_z(angle + i as f32 * FRAC_PI_4);
            let uneven = (i % 2) as f32 * UNEVEN;
            let wide = radius * (FRAC_PI_4 / 2.0).tan();
            let mut add = |min: [f32; 3], max: [f32; 3], layer| {
                add_box(self.out, min.into(), max.into(), layer, self.lit, |p| (self.place)(turn * p));
            };
            add([-wide, radius - 0.09, z - 0.05 + uneven], [wide, radius - uneven, z + 0.05 - uneven], TRIM);
            if i % 2 == 0 {
                add([-0.025, 0.05, z - 0.02], [0.025, radius - 0.08, z + 0.02], TRIM);
            }
        }
    }

    /// The crank on the axle, the piston rod that turns it, and the cylinder that this goes into, on one side. That's from
    /// one place to another, in pixels, and has a cap at the near end.
    fn piston(&mut self, angle: f32, side: i32, crank: f32, [near, far]: [i32; 2], [thick, cap]: [i32; 2]) {
        let mut round = |a: i32, b: i32, radius: i32, layer: u16| {
            self.round(Axis::X, [0, 0], radius, [(side * a).min(side * b), (side * a).max(side * b)], layer);
        };
        round(near, near + 1, cap, TRIM);
        round(near + 1, far, thick, textures::STEEL);
        let (side, cylinder) = (side as f32, [near, far].map(|x| x as f32 * PIXEL));
        let pin = Vec3::new(angle.cos(), angle.sin(), 0.0) * crank;
        let rod = cylinder[0] - 0.02;
        // It's held level where it goes into the cylinder.
        let joint = Vec3::new(pin.x + side * (rod * rod - pin.y * pin.y).sqrt(), 0.0, 0.0);
        let (out, lit, place) = (&mut *self.out, self.lit, self.place);
        let bar = |out: &mut Vec<Vertex>, from: Vec3, to: Vec3, half: f32, z: f32, layer| {
            let along = to - from;
            let turn = Mat3::from_rotation_z(along.y.atan2(along.x));
            let (min, max) = (Vec3::new(-half, -half, z - 0.025), Vec3::new(along.length() + half, half, z + 0.025));
            add_box(out, min, max, layer, lit, |p| place(from + turn * p));
        };
        bar(out, Vec3::ZERO, pin, 0.045, -0.055, TRIM);
        bar(out, pin, joint, 0.025, 0.0, textures::STEEL);
        let end = Vec3::X * side * (cylinder[1] - 0.06);
        bar(out, joint, end, 0.03, 0.055, TRIM);
    }

    /// A firebox of bricks. In the middle of its back is an opening with a frame around it, a pixel deep, with as much in
    /// it as there's fuel. The opening is `half` to both sides, and that high.
    fn firebox(&mut self, min: [i32; 3], max: [i32; 3], [half, bottom, high]: [i32; 3], fuel: f32) {
        let bricks = textures::layer(Block::ClayBricks, 0);
        let ([left, low, back], [right, top, _]) = (min, max);
        let (x, over) = ((left + right) / 2, bottom + high);
        self.add([left, low, back + 1], max, bricks);
        // Around the opening, and the frame on that.
        self.add([left, low, back], [x - half, top, back + 1], bricks);
        self.add([x + half, low, back], [right, top, back + 1], bricks);
        self.add([x - half, low, back], [x + half, bottom, back + 1], bricks);
        self.add([x - half, over, back], [x + half, top, back + 1], bricks);
        self.add([x - half - 1, bottom - 1, back - 1], [x - half, over + 1, back], TRIM);
        self.add([x + half, bottom - 1, back - 1], [x + half + 1, over + 1, back], TRIM);
        self.add([x - half, bottom - 1, back - 1], [x + half, bottom, back], TRIM);
        self.add([x - half, over, back - 1], [x + half, over + 1, back], TRIM);
        let full = bottom + full(fuel, high);
        if full > bottom {
            let lit = std::mem::replace(&mut self.lit, Lit { shade: 1.0, level: Level::FIRE });
            self.add([x - half, bottom, back], [x + half, full, back + 1], textures::EMBERS);
            self.lit = lit;
        }
        if full < over {
            self.add([x - half, full, back], [x + half, over, back + 1], textures::CHAR);
        }
    }

    /// The plates that it stands on and has on top, as far across and as high as it is, and the posts between them.
    fn frame(&mut self, right: i32, top: i32) {
        self.add([-8, -8, -8], [right, -7, 8], TRIM);
        self.add([-8, top - 1, -8], [right, top, 8], textures::STEEL);
        for (x, z) in [-8, right - 1].into_iter().flat_map(|x| [-8, 7].map(move |z| (x, z))) {
            self.add([x, -7, z], [x + 1, top - 1, z + 1], TRIM);
        }
    }

    /// On top of it all, with a wider end.
    fn chimney(&mut self, x: i32, from: i32, high: i32, radius: i32) {
        self.round(Axis::Y, [x, 0], radius, [from, from + high - 2], textures::STEEL);
        self.round(Axis::Y, [x, 0], radius + 1, [from + high - 2, from + high], TRIM);
    }
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
    Z,
}

/// The pixels of a disc, as boxes that only meet: from one corner to the other.
fn disc(radius: i32) -> Vec<[[i32; 2]; 2]> {
    // Half of how wide it is, in a row of pixels that far from the middle.
    let wide = |row: i32| {
        let row = row as f32 + 0.5;
        ((radius * radius) as f32 - row * row).sqrt().round() as i32
    };
    let rows: Vec<_> = (0..radius).map(|row| (row, wide(row))).collect();
    let alike: Vec<_> = rows.chunk_by(|a, b| a.1 == b.1).map(|rows| (rows[0].0, rows[rows.len() - 1].0 + 1)).collect();
    let boxes = alike.into_iter().flat_map(|(from, to)| {
        let wide = wide(from);
        // The middle is one box.
        let sides = if from == 0 { vec![(-to, to)] } else { vec![(from, to), (-to, -from)] };
        sides.into_iter().map(move |(from, to)| [[-wide, from], [wide, to]])
    });
    boxes.collect()
}

/// How many pixels of the opening of a firebox glow. If there's any fuel, some do.
fn full(fuel: f32, high: i32) -> i32 {
    if fuel > 0.0 { ((high as f32 * fuel).ceil() as i32).clamp(1, high) } else { 0 }
}

pub fn build(
    out: &mut Vec<Vertex>,
    size: EngineSize,
    State { angle, fuel, chimney }: State,
    lit: Lit,
    place: impl Fn(Vec3) -> Vec3 + Copy,
) {
    let mut b = Builder { out, lit, place };
    // The axle, of steel inside.
    let spin = Mat3::from_rotation_z(angle);
    let half = AXLE / 2.0;
    for (half, from, to, layer) in [(half, 0.4, 0.5, textures::layer(Block::SpruceLog, 0)), (0.06, -0.42, 0.41, TRIM)] {
        add_box(b.out, Vec3::new(-half, -half, from), Vec3::new(half, half, to), layer, lit, |p| place(spin * p));
    }
    match size {
        EngineSize::Small => {
            b.frame(8, 8);
            b.firebox([-6, -7, -7], [6, -2, 0], [3, -6, 3], fuel);
            for (from, to, layer) in [(-7, -4, textures::STEEL), (-4, -3, TRIM), (-3, 4, textures::STEEL)] {
                b.round(Axis::Z, [0, 4], 3, [from, to], layer);
            }
            b.piston(angle, -1, 0.075, [3, 7], [1, 2]);
            b.flywheel(angle, 0.4, 0.33);
            if chimney {
                b.chimney(0, 8, 11, 1);
            }
        }
        EngineSize::Medium => {
            b.frame(24, 8);
            b.firebox([9, -7, -7], [23, -2, 7], [4, -6, 3], fuel);
            for (from, to, radius, layer) in [(-2, 2, 6, textures::STEEL), (2, 3, 7, TRIM), (3, 7, 6, textures::STEEL)]
            {
                b.round(Axis::Y, [16, 0], radius, [from, to], layer);
            }
            b.piston(angle, 1, 0.1, [5, 10], [2, 3]);
            b.flywheel(angle, 0.42, 0.33);
            b.flywheel(angle + FRAC_PI_4 / 2.0, 0.42, -0.33);
            if chimney {
                b.chimney(16, 8, 14, 2);
            }
        }
        EngineSize::Large => {
            b.frame(24, 24);
            b.firebox([9, -7, -7], [23, 9, 7], [5, -6, 9], fuel);
            // The boiler, with bands around it.
            let ends = [-7, -6, -5, 1, 2, 9, 10, 17, 18, 21, 22, 23];
            for (i, ends) in ends.windows(2).enumerate() {
                let layer = if i % 2 == 1 { TRIM } else { textures::STEEL };
                b.round(Axis::X, [0, 16], 7, [ends[0], ends[1]], layer);
            }
            // From the cylinder up to it.
            b.round(Axis::Y, [7, 0], 1, [3, 9], TRIM);
            b.piston(angle, 1, 0.13, [5, 9], [3, 4]);
            b.flywheel(angle, 0.42, 0.33);
            b.flywheel(angle + FRAC_PI_2 / 4.0, 0.42, -0.33);
            if chimney {
                b.chimney(16, 24, 15, 3);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use taiga_sim::FLAT_SIDES;

    #[test]
    fn engines_do_not_flicker_and_stay_in_their_blocks() {
        for size in EngineSize::ALL {
            for i in 0..8 {
                let state = State { angle: 0.1 + i as f32 * 0.8, fuel: 0.5, chimney: false };
                let mut out = Vec::new();
                build(&mut out, size, state, Lit { shade: 1.0, level: Level::OUTDOORS }, |p| p);
                assert_eq!(flicker::find(&out, vec![]), [], "{size:?} at {}", state.angle);
                let cells: Vec<_> = size.rest(IVec3::Z).chain([IVec3::ZERO]).map(|c| c.as_vec3()).collect();
                let max = cells.iter().copied().fold(Vec3::ZERO, Vec3::max) + 0.5001;
                for v in &out {
                    let p = Vec3::from(v.pos);
                    assert!(p.cmpge(Vec3::splat(-0.5001)).all() && p.cmple(max).all(), "{size:?}: {p}");
                }
            }
        }
    }

    #[test]
    fn what_stands_still_is_on_the_grid_and_only_meets() {
        for size in EngineSize::ALL {
            // What's in the same place, however far around it is.
            let [mut still, turned] = [0.0, 0.3].map(|angle| {
                let mut out = Vec::new();
                let state = State { angle, fuel: 0.5, chimney: true };
                build(&mut out, size, state, Lit { shade: 1.0, level: Level::OUTDOORS }, |p| p);
                out
            });
            let is_same = |a: &[Vertex], b: &[Vertex]| a.iter().zip(b).all(|(a, b)| a.pos == b.pos);
            let boxes = still.chunks(24).zip(turned.chunks(24)).filter(|(a, b)| is_same(a, b));
            still = boxes.flat_map(|(a, _)| a.iter().copied()).collect();
            assert!(still.len() > 20 * 24, "{size:?}");
            let is_off = |p: &Vec3| (*p * 16.0 - (*p * 16.0).round()).abs().max_element() > 1e-3;
            assert_eq!(still.iter().map(|v| Vec3::from(v.pos)).find(is_off), None, "{size:?}");
            assert_eq!(flicker::overlaps(&still), [], "{size:?}");
        }
    }

    #[test]
    fn embers_are_as_high_as_there_is_fuel() {
        assert_eq!([0.0, 0.01, 0.5, 1.0].map(|fuel| full(fuel, 4)), [0, 1, 2, 4]);
    }

    #[test]
    fn they_are_built_where_their_blocks_are() {
        for way in FLAT_SIDES {
            let place = placed(Vec3::ZERO, way);
            assert_eq!(place(Vec3::Z), way.as_vec3());
            assert_eq!(Some(place(Vec3::X)), EngineSize::Medium.rest(way).next().map(|c| c.as_vec3()));
        }
    }
}
