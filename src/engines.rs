//! Steam engines, with their flywheel and piston as far along as the axle has turned.

use crate::light::Level;
use crate::mesh::{self, Lit, Vertex};
use crate::textures;
use glam::{IVec3, Mat3, Quat, Vec3};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use taiga_sim::block::{AXLE, EngineSize};
use taiga_sim::heat::lets_air_by;
use taiga_sim::{Block, Sim, World};

/// What's next to each other is a bit more or less thick, so that it doesn't flicker where it overlaps.
const UNEVEN: f32 = 0.004;
/// Instead of a texture: steel that's darker than the rest, for what's around and between that.
const TRIM: u8 = u8::MAX;

fn add_box(out: &mut Vec<Vertex>, min: Vec3, max: Vec3, layer: u8, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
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

/// The cell that smoke comes out into, if nothing's in the way there, or else the engine's own.
pub fn smokes_from(world: &World, at: IVec3, size: EngineSize, way: IVec3) -> IVec3 {
    let over = at + chimney_over(size, way);
    if world.at(over).is_some_and(lets_air_by) { over } else { at }
}

/// Where the cell with the chimney is from the one with the axle.
fn chimney_over(size: EngineSize, way: IVec3) -> IVec3 {
    let across = IVec3::Y.cross(way);
    match size {
        EngineSize::Small => IVec3::Y,
        EngineSize::Medium => across + IVec3::Y,
        EngineSize::Large => across + IVec3::Y * 2,
    }
}

pub fn state(sim: &Sim, at: IVec3, size: EngineSize, turned: f32) -> State {
    let Some(engine) = sim.engines.get(&at) else { return State { angle: 0.0, fuel: 0.0, chimney: false } };
    let is_along = engine.way.cmpge(IVec3::ZERO).all();
    State {
        angle: if is_along { turned } else { -turned },
        fuel: engine.fuel / size.holds(),
        chimney: sim.world.at(at + chimney_over(size, engine.way)).is_some_and(|b| !b.is_solid()),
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
    fn add(&mut self, min: [f32; 3], max: [f32; 3], layer: u8) {
        add_box(self.out, min.into(), max.into(), layer, self.lit, self.place);
    }

    /// Something round, from one point to another.
    fn round(&mut self, from: Vec3, to: Vec3, radius: f32, layer: u8) {
        let (turn, long) = (Quat::from_rotation_arc(Vec3::Z, (to - from).normalize()), from.distance(to));
        let wide = radius * (FRAC_PI_4 / 2.0).tan();
        for i in 0..4 {
            let (around, uneven) = (Quat::from_rotation_z(i as f32 * FRAC_PI_4), i as f32 * UNEVEN);
            let (min, max) = (Vec3::new(-wide, -radius, uneven), Vec3::new(wide, radius, long - uneven));
            add_box(self.out, min, max, layer, self.lit, |p| (self.place)(from + turn * (around * p)));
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

    /// The crank on the axle, the piston rod that turns it, and the cylinder that this goes into, on one side.
    fn piston(&mut self, angle: f32, side: f32, crank: f32, cylinder: [f32; 2], thick: f32) {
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
        let end = Vec3::X * side * (cylinder[1] - 0.03);
        bar(out, joint, end, 0.03, 0.055, TRIM);
        let [near, far] = cylinder.map(|x| Vec3::X * side * x);
        self.round(near, far, thick, textures::STEEL);
        self.round(near - Vec3::X * side * 0.01, near + Vec3::X * side * 0.04, thick + 0.025, TRIM);
    }

    /// The opening of the firebox at the back, with as much in it as there's fuel.
    fn door(&mut self, x: f32, bottom: f32, half: f32, high: f32, z: f32, fuel: f32) {
        self.add([x - half, bottom, z - 0.012], [x + half, bottom + high, z + 0.05], textures::CHAR);
        for side in [-1.0, 1.0] {
            let at = x + side * (half + 0.02);
            self.add([at - 0.025, bottom - 0.03, z - 0.03], [at + 0.025, bottom + high + 0.03, z + 0.05], TRIM);
        }
        for y in [bottom - 0.02, bottom + high + 0.02] {
            self.add([x - half, y - 0.025, z - 0.026], [x + half, y + 0.025, z + 0.05], TRIM);
        }
        if fuel > 0.0 {
            let lit = std::mem::replace(&mut self.lit, Lit { shade: 1.0, level: Level { sky: 0.0, fire: 1.0 } });
            let top = bottom + 0.005 + (high - 0.01) * (0.25 + 0.75 * fuel.min(1.0));
            self.add([x - half + 0.005, bottom + 0.005, z - 0.02], [x + half - 0.005, top, z], textures::EMBERS);
            self.lit = lit;
        }
    }

    /// The plates that it stands on and has on top, as far across and as high as it is, and the posts between them.
    fn frame(&mut self, right: f32, top: f32) {
        self.add([-0.48, -0.495, -0.47], [right - 0.02, -0.43, 0.47], TRIM);
        self.add([-0.48, top - 0.05, -0.47], [right - 0.02, top - 0.005, 0.47], textures::STEEL);
        for (x, z) in [-0.44, right - 0.06].into_iter().flat_map(|x| [-0.43, 0.43].map(move |z| (x, z))) {
            self.add([x - 0.03, -0.43, z - 0.03], [x + 0.03, top - 0.05, z + 0.03], TRIM);
        }
    }

    fn chimney(&mut self, x: f32, from: f32, high: f32, radius: f32) {
        let at = |y: f32| Vec3::new(x, from + y, 0.0);
        self.round(at(-0.02), at(high), radius, textures::STEEL);
        self.round(at(high - 0.12), at(high + 0.02), radius + 0.035, TRIM);
    }
}

pub fn build(
    out: &mut Vec<Vertex>,
    size: EngineSize,
    State { angle, fuel, chimney }: State,
    lit: Lit,
    place: impl Fn(Vec3) -> Vec3 + Copy,
) {
    let bricks = textures::layer(Block::ClayBricks, 0);
    let mut b = Builder { out, lit, place };
    // The axle, of steel inside.
    let spin = Mat3::from_rotation_z(angle);
    let half = AXLE / 2.0;
    for (half, from, to, layer) in [(half, 0.4, 0.5, textures::layer(Block::SpruceLog, 0)), (0.06, -0.42, 0.41, TRIM)] {
        add_box(b.out, Vec3::new(-half, -half, from), Vec3::new(half, half, to), layer, lit, |p| place(spin * p));
    }
    match size {
        EngineSize::Small => {
            b.frame(0.5, 0.5);
            b.add([-0.38, -0.43, -0.45], [0.38, -0.1, -0.02], bricks);
            b.door(0.0, -0.36, 0.2, 0.2, -0.45, fuel);
            b.round(Vec3::new(0.0, 0.265, -0.44), Vec3::new(0.0, 0.265, 0.22), 0.185, textures::STEEL);
            b.round(Vec3::new(0.0, 0.265, -0.2), Vec3::new(0.0, 0.265, -0.16), 0.2, TRIM);
            b.piston(angle, -1.0, 0.07, [0.21, 0.47], 0.07);
            b.flywheel(angle, 0.4, 0.33);
            if chimney {
                b.chimney(0.0, 0.5, 0.7, 0.09);
            }
        }
        EngineSize::Medium => {
            b.frame(1.5, 0.5);
            b.add([0.56, -0.43, -0.45], [1.43, -0.06, 0.45], bricks);
            b.door(1.0, -0.36, 0.27, 0.23, -0.45, fuel);
            b.round(Vec3::new(1.0, -0.07, 0.0), Vec3::new(1.0, 0.46, 0.0), 0.39, textures::STEEL);
            b.round(Vec3::new(1.0, 0.16, 0.0), Vec3::new(1.0, 0.22, 0.0), 0.41, TRIM);
            b.piston(angle, 1.0, 0.1, [0.28, 0.66], 0.12);
            b.flywheel(angle, 0.42, 0.33);
            b.flywheel(angle + FRAC_PI_4 / 2.0, 0.42, -0.33);
            if chimney {
                b.chimney(1.0, 0.5, 0.85, 0.13);
            }
        }
        EngineSize::Large => {
            b.frame(1.5, 1.5);
            b.add([0.56, -0.43, -0.45], [1.43, 0.56, 0.45], bricks);
            b.door(1.0, -0.34, 0.32, 0.55, -0.45, fuel);
            b.round(Vec3::new(-0.46, 1.0, 0.0), Vec3::new(1.46, 1.0, 0.0), 0.43, textures::STEEL);
            for x in [-0.4, 0.1, 0.6, 1.1, 1.36] {
                b.round(Vec3::new(x, 1.0, 0.0), Vec3::new(x + 0.05, 1.0, 0.0), 0.448, TRIM);
            }
            b.round(Vec3::new(0.42, 0.1, 0.0), Vec3::new(0.42, 0.65, 0.0), 0.05, TRIM);
            b.piston(angle, 1.0, 0.13, [0.3, 0.6], 0.16);
            b.flywheel(angle, 0.42, 0.33);
            b.flywheel(angle + FRAC_PI_2 / 4.0, 0.42, -0.33);
            if chimney {
                b.chimney(1.0, 1.5, 0.95, 0.19);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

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
    fn they_are_built_where_their_blocks_are() {
        for way in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            let place = placed(Vec3::ZERO, way);
            assert_eq!(place(Vec3::Z), way.as_vec3());
            assert_eq!(Some(place(Vec3::X)), EngineSize::Medium.rest(way).next().map(|c| c.as_vec3()));
        }
    }
}
