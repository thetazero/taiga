//! Engine cars: a frame on wheels with a cab, and the boiler that's on it once an engine is fitted. Their wheels turn as far
//! as they roll.

use crate::light::Level;
use crate::mesh::{Lit, Vertex, add_beam, add_box};
use crate::textures;
use glam::{Quat, Vec3};
use std::f32::consts::{PI, TAU};
use taiga_sim::sleds::{BENCH, CAR_AXLE, CAR_FRAME};
use taiga_sim::trains::{ENGINE, GEAR, Motor};
use taiga_sim::{Block, Metal};

/// How often its wheels turn while its engine does once. It's a whole number, as `Motor::turned` starts over after a turn.
const TURNS: f32 = 10.0;
const WHEEL: f32 = GEAR / TURNS;
const AXLE: f32 = WHEEL + 0.01;
/// How far to the sides the wheels are, the rod that joins them, and the one that turns them.
const WHEELS: f32 = 0.31;
const JOINS: f32 = 0.42;
const DRIVES: f32 = 0.5;
/// How far from the middle of a wheel the rods hold it, and how long the one that turns it is.
const CRANK: f32 = 0.15;
const ROD: f32 = 1.95;
/// The floor of the cab, and what's beside the boiler, which is over the wheels.
const FLOOR: (f32, f32) = (0.83, 0.89);
/// The middle of the boiler, and where it ends in the cab.
const BOILER: f32 = 1.3;
const BOILER_BACK: f32 = 0.56;
/// Where the cab starts, how far to the sides its walls are, and how high they and its roof are.
const CAB: f32 = 0.62;
const CAB_WIDE: f32 = 0.88;
const WALLS: f32 = 1.5;
const ROOF: f32 = 2.74;
/// Where the top of the chimney is.
pub const CHIMNEY: Vec3 = Vec3::new(0.0, 2.52, -1.43);
/// How far apart the ends of the boxes that something round is made of are, so that they don't flicker.
const UNEVEN: f32 = 0.003;

struct Builder<'a, P> {
    out: &'a mut Vec<Vertex>,
    lit: Lit,
    place: P,
}

impl<P: Fn(Vec3) -> Vec3> Builder<'_, P> {
    fn add(&mut self, min: [f32; 3], max: [f32; 3], layer: u8, shade: f32) {
        add_box(self.out, min.into(), max.into(), layer, self.lit.times(shade), &self.place);
    }

    /// On one side: -1 or 1. `x` is how far out it starts and ends.
    fn beside(&mut self, side: f32, x: [f32; 2], y: [f32; 2], z: [f32; 2], layer: u8, shade: f32) {
        let [a, c] = x.map(|x| x * side);
        self.add([a.min(c), y[0], z[0]], [a.max(c), y[1], z[1]], layer, shade);
    }

    /// The same on both sides.
    fn both(&mut self, x: [f32; 2], y: [f32; 2], z: [f32; 2], layer: u8, shade: f32) {
        [-1.0, 1.0].into_iter().for_each(|side| self.beside(side, x, y, z, layer, shade));
    }

    /// Something round with twelve sides, from one point to another.
    fn round(&mut self, from: Vec3, to: Vec3, radius: f32, layer: u8, shade: f32) {
        const BOXES: u8 = 6;
        let (turn, long) = (Quat::from_rotation_arc(Vec3::Z, (to - from).normalize()), from.distance(to));
        let step = PI / f32::from(BOXES);
        let wide = radius * (step / 2.0).tan();
        for i in (0..BOXES).map(f32::from) {
            let around = turn * Quat::from_rotation_z(i * step);
            let (min, max) = (Vec3::new(-wide, -radius, i * UNEVEN), Vec3::new(wide, radius, long - i * UNEVEN));
            add_box(self.out, min, max, layer, self.lit.times(shade), |p| (self.place)(from + around * p));
        }
    }

    fn beam(&mut self, from: Vec3, to: Vec3, thick: f32, layer: u8, shade: f32) {
        add_beam(self.out, from, to, thick, layer, self.lit.times(shade), &self.place);
    }

    /// Embers, which are as bright in the dark.
    fn glow(&mut self, min: [f32; 3], max: [f32; 3]) {
        let lit = Lit { shade: 1.0, level: Level { sky: 0.0, fire: 1.0 } };
        add_box(self.out, min.into(), max.into(), textures::EMBERS, lit, &self.place);
    }

    /// A wheel with spokes, turned by so much.
    fn wheel(&mut self, x: f32, z: f32, angle: f32) {
        const SIDES: u8 = 12;
        let steel = textures::STEEL;
        let middle = Vec3::new(x, AXLE, z);
        // Its corners are as far out as it's round.
        let (wide, flat) = (PI / f32::from(SIDES)).sin_cos();
        let (wide, flat) = (WHEEL * wide, WHEEL * flat);
        for i in 0..SIDES {
            let turn = Quat::from_rotation_x(angle + f32::from(i) * TAU / f32::from(SIDES));
            let half = 0.045 - f32::from(i % 2) * UNEVEN;
            let place = |p: Vec3| (self.place)(middle + turn * p);
            let (min, max) = (Vec3::new(-half, flat - 0.07, -wide), Vec3::new(half, flat, wide));
            add_box(self.out, min, max, steel, self.lit.times(0.8), place);
            if i % 2 == 0 {
                let (min, max) = (Vec3::new(-0.02, 0.04, -0.022), Vec3::new(0.02, flat - 0.06, 0.022));
                add_box(self.out, min, max, steel, self.lit.times(0.55), place);
            }
        }
        self.round(middle - Vec3::X * 0.055, middle + Vec3::X * 0.055, 0.085, steel, 0.5);
    }
}

/// Where a rod holds the wheels on one side, from their middle. The other side is a quarter turn ahead, so that the engine
/// never gets stuck.
fn pin(angle: f32, side: f32) -> Vec3 {
    let angle = if side > 0.0 { angle } else { angle + PI / 2.0 };
    Quat::from_rotation_x(angle) * Vec3::Y * CRANK
}

/// Where what the rod is pushed by is along the car, if it holds the wheel there.
fn pushed_at(pin: Vec3) -> f32 {
    CAR_AXLE + pin.z - (ROD * ROD - pin.y * pin.y).sqrt()
}

/// How far around its wheels are, `t` (0 to 1) of the way from the last tick to this one. Forwards is along -z.
fn wheel_angle(motor: Option<Motor>, t: f32) -> f32 {
    motor.map_or(0.5, |motor| (-motor.turned(t) * TURNS).rem_euclid(TAU))
}

/// All but what's at both ends of a car.
pub fn build(out: &mut Vec<Vertex>, motor: Option<Motor>, t: f32, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let mut b = Builder { out, lit, place };
    let angle = wheel_angle(motor, t);
    chassis(&mut b, angle);
    cab(&mut b);
    if let Some(motor) = motor {
        cylinders(&mut b, angle);
        boiler(&mut b, motor.fuel / ENGINE.holds());
    }
}

fn chassis<P: Fn(Vec3) -> Vec3>(b: &mut Builder<P>, angle: f32) {
    let steel = textures::STEEL;
    let end = CAR_FRAME.1.z - 0.08;
    b.both([0.17, 0.23], [0.44, FLOOR.0 + 0.01], [-end, end], steel, 0.4);
    for z in [-CAR_AXLE, CAR_AXLE] {
        b.add([-WHEELS, AXLE - 0.04, z - 0.04], [WHEELS, AXLE + 0.04, z + 0.04], steel, 0.45);
        for side in [-1.0, 1.0] {
            b.wheel(side * WHEELS, z, angle);
            let pin = Vec3::new(0.0, AXLE, z) + pin(angle, side);
            let out_to = if z > 0.0 { DRIVES + 0.0405 } else { JOINS + 0.04 };
            b.round(pin + Vec3::X * side * 0.34, pin + Vec3::X * side * out_to, 0.04, steel, 0.6);
        }
    }
    for side in [-1.0, 1.0] {
        let held = Vec3::new(side * JOINS, AXLE, 0.0) + pin(angle, side);
        let long = Vec3::Z * (CAR_AXLE + 0.05);
        b.beam(held - long, held + long, 0.026, steel, 1.0);
    }
    // Beside the boiler, with an edge that hangs down.
    b.both([0.3, 0.82], FLOOR.into(), [-end, CAB], steel, 0.6);
    b.both([0.78, 0.825], [FLOOR.0 - 0.06, FLOOR.1 + 0.004], [-end - 0.004, CAB], steel, 0.8);
    // What the boiler rests on.
    for z in [-1.5, -0.1] {
        b.add([-0.3, FLOOR.0 - 0.1, z], [0.3, FLOOR.1 + 0.02, z + 0.16], steel, 0.5);
    }
    // In front: what pushes the snow aside.
    for side in [-1.0f32, 1.0] {
        let (tip, back) = (Vec3::new(0.0, 0.0, -1.93), Vec3::new(side * 0.72, 0.0, -1.68));
        let apart = if side > 0.0 { 0.002 } else { 0.0 };
        let turn = Quat::from_rotation_arc(Vec3::X * side, (back - tip).normalize());
        let long = tip.distance(back);
        for (i, y) in [0.07, 0.165, 0.26].map(|y| y + apart).into_iter().enumerate() {
            // Each is further back than the one below it.
            let z = 0.02 * i as f32 + apart;
            let (from, to) =
                (Vec3::new((side * long).min(0.0), y, z), Vec3::new((side * long).max(0.0), y + 0.09, z + 0.05));
            let shade = if i == 1 { 0.62 } else { 0.72 };
            add_box(b.out, from, to, steel, b.lit.times(shade), |p| (b.place)(tip + turn * p));
        }
    }
}

fn cab<P: Fn(Vec3) -> Vec3>(b: &mut Builder<P>) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let steel = textures::STEEL;
    let back = CAR_FRAME.1.z - 0.02;
    for i in 0..5 {
        let z = CAB + i as f32 * 0.222;
        b.add([-CAB_WIDE, FLOOR.0, z], [CAB_WIDE, FLOOR.1, z + 0.212], boards, 0.9);
    }
    b.both(
        [CAB_WIDE - 0.01, CAB_WIDE + 0.045],
        [FLOOR.0 - 0.06, FLOOR.1 + 0.02],
        [CAB - 0.02, back + 0.01],
        steel,
        0.6,
    );
    // Its walls, with steel along the top.
    let high = (WALLS - FLOOR.1) / 3.0;
    for y in (0..3).map(|i| FLOOR.1 + i as f32 * high) {
        let y = [y, y + high - 0.012];
        b.both([CAB_WIDE - 0.02, CAB_WIDE + 0.03], y, [CAB + 0.03, back - 0.03], boards, 0.95);
        b.add([-CAB_WIDE + 0.03, y[0], back - 0.05], [CAB_WIDE - 0.03, y[1], back], boards, 0.9);
    }
    let top = [WALLS - 0.015, WALLS + 0.035];
    b.both([CAB_WIDE - 0.035, CAB_WIDE + 0.042], top, [CAB, back - 0.06], steel, 0.6);
    b.add([-CAB_WIDE, top[0] + 0.002, back - 0.065], [CAB_WIDE, top[1] + 0.002, back + 0.012], steel, 0.6);
    // In front, it's open over the boiler and higher beside it.
    b.both([0.5, CAB_WIDE - 0.03], [FLOOR.1, 1.76], [CAB - 0.01, CAB + 0.04], boards, 0.85);
    b.both([0.47, CAB_WIDE - 0.03], [1.75, 1.8], [CAB - 0.02, CAB + 0.055], steel, 0.6);
    for z in [CAB + 0.01, back - 0.035] {
        b.both([CAB_WIDE - 0.04, CAB_WIDE + 0.048], [FLOOR.1 - 0.01, ROOF - 0.01], [z - 0.04, z + 0.04], steel, 0.5);
        b.add([-CAB_WIDE, ROOF - 0.08, z - 0.03], [CAB_WIDE, ROOF - 0.006, z + 0.03], steel, 0.45);
    }
    // Its roof, which is higher in the middle.
    let (from, to) = (CAB - 0.12, back + 0.07);
    b.both([0.6, 0.99], [ROOF - 0.02, ROOF + 0.04], [from, to], steel, 0.55);
    b.add([-0.64, ROOF + 0.015, from - 0.005], [0.64, ROOF + 0.075, to + 0.005], steel, 0.62);
    b.add([-0.3, ROOF + 0.05, from - 0.01], [0.3, ROOF + 0.1, to + 0.01], steel, 0.68);
    // The driver's bench.
    let top = CAR_FRAME.1.y + BENCH;
    b.add([-0.45, top - 0.07, 1.14], [0.45, top, 1.62], boards, 1.0);
    b.both([0.3, 0.4], [FLOOR.1 - 0.005, top - 0.06], [1.18, 1.58], wood, 1.0);
}

/// What the steam pushes, and the rods that turn the wheels with that.
fn cylinders<P: Fn(Vec3) -> Vec3>(b: &mut Builder<P>, angle: f32) {
    let (steel, copper) = (textures::STEEL, textures::metal(Metal::Copper));
    for side in [-1.0, 1.0] {
        let at = |z: f32| Vec3::new(side * 0.58, AXLE + 0.02, z);
        b.round(at(-1.63), at(-1.24), 0.16, steel, 0.6);
        b.round(at(-1.645), at(-1.59), 0.175, copper, 0.9);
        b.round(at(-1.28), at(-1.225), 0.175, copper, 0.9);
        let on = |z: f32| Vec3::new(side * DRIVES, AXLE, z);
        let pin = pin(angle, side);
        let pushed = pushed_at(pin);
        b.beam(on(-1.26), on(pushed), 0.022, steel, 1.0);
        b.beam(on(pushed), on(CAR_AXLE) + pin.with_x(0.0), 0.03, steel, 0.95);
        let x = [DRIVES - 0.036, DRIVES + 0.036];
        b.beside(side, x, [AXLE - 0.05, AXLE + 0.05], [pushed - 0.06, pushed + 0.06], steel, 0.7);
        // What keeps it level.
        for y in [AXLE - 0.085, AXLE + 0.055] {
            b.beside(side, [DRIVES - 0.028, DRIVES + 0.028], [y, y + 0.03], [-1.25, -0.68], steel, 0.5);
        }
        b.beside(side, [DRIVES - 0.033, DRIVES + 0.033], [AXLE - 0.1, FLOOR.0 + 0.01], [-0.69, -0.64], steel, 0.5);
    }
    // The chests over them that let steam in.
    b.both([0.45, 0.71], [AXLE + 0.12, FLOOR.0 + 0.01], [-1.57, -1.3], steel, 0.5);
}

/// With its firebox at the cab, and its chimney in front. `fuel` is how much of what it holds is in it, 0 to 1.
fn boiler<P: Fn(Vec3) -> Vec3>(b: &mut Builder<P>, fuel: f32) {
    let (steel, copper) = (textures::STEEL, textures::metal(Metal::Copper));
    let at = |z: f32| Vec3::new(0.0, BOILER, z);
    b.round(at(-1.18), at(0.0), 0.41, steel, 0.5);
    for z in [-1.12, -0.76, -0.4, -0.08] {
        b.round(at(z), at(z + 0.05), 0.425, copper, 0.9);
    }
    // In front, where the smoke goes up, with its door.
    b.round(at(-1.66), at(-1.16), 0.44, steel, 0.3);
    b.round(at(-1.69), at(-1.6), 0.36, steel, 0.42);
    b.round(at(-1.72), at(-1.65), 0.07, copper, 0.9);
    for y in [-0.16, 0.12] {
        b.add([-0.34, BOILER + y, -1.705], [0.12, BOILER + y + 0.04, -1.64], steel, 0.75);
    }
    b.beam(at(-1.73) + Vec3::new(-0.1, -0.1, 0.0), at(-1.73) + Vec3::new(0.1, 0.1, 0.0), 0.014, steel, 1.0);
    let up = |y: f32, z: f32| Vec3::new(0.0, y, z);
    let (top, z) = (CHIMNEY.y, CHIMNEY.z);
    b.round(up(1.68, z), up(1.8, z), 0.17, steel, 0.4);
    b.round(up(1.75, z), up(top - 0.05, z), 0.125, steel, 0.35);
    b.round(up(top - 0.14, z), up(top, z), 0.175, copper, 0.9);
    b.round(up(top - 0.06, z), up(top + 0.0195, z), 0.12, textures::CHAR, 0.6);
    // The dome, where the steam gathers, and what lets out too much of it.
    b.round(up(1.66, -0.56), up(1.75, -0.56), 0.214, copper, 0.75);
    b.round(up(1.7, -0.56), up(1.92, -0.56), 0.17, copper, 0.95);
    b.round(up(1.88, -0.56), up(1.98, -0.56), 0.11, copper, 1.0);
    for x in [-0.09, 0.09] {
        let at = |y: f32| Vec3::new(x, y, 0.26);
        b.round(at(1.7), at(1.88), 0.04, copper, 0.9);
        b.round(at(1.86), at(1.91), 0.055, steel, 0.6);
    }
    // Rails to hold on to.
    for side in [-1.0, 1.0] {
        let at = |z: f32| Vec3::new(side * 0.49, BOILER + 0.16, z);
        b.beam(at(-1.5), at(CAB), 0.014, steel, 1.0);
        for z in [-1.4, -0.6, 0.2] {
            b.beam(at(z) - Vec3::X * side * 0.12, at(z), 0.018, steel, 0.8);
        }
    }
    // The firebox, down to its grate, which glows between the wheels.
    b.round(at(-0.03), at(BOILER_BACK), 0.46, steel, 0.4);
    b.add([-0.455, FLOOR.0 + 0.02, -0.02], [0.455, BOILER, BOILER_BACK - 0.02], steel, 0.4);
    b.add([-0.34, 0.5, 0.02], [0.34, FLOOR.0 + 0.03, 0.52], steel, 0.35);
    // And its door, which the driver feeds it through.
    let (bottom, half, high, z) = (BOILER - 0.3, 0.17, 0.22, BOILER_BACK);
    b.add([-half, bottom, z - 0.05], [half, bottom + high, z + 0.012], textures::CHAR, 1.0);
    b.both([half - 0.005, half + 0.04], [bottom - 0.04, bottom + high + 0.04], [z - 0.05, z + 0.035], steel, 0.7);
    for y in [bottom - 0.035, bottom + high - 0.005] {
        b.add([-half, y, z - 0.05], [half, y + 0.04, z + 0.03], steel, 0.7);
    }
    if fuel > 0.0 {
        let top = bottom + 0.01 + (high - 0.02) * (0.25 + 0.75 * fuel.min(1.0));
        b.glow([-half + 0.006, bottom + 0.006, z - 0.03], [half - 0.006, top, z + 0.02]);
        for z in [0.07, 0.22, 0.37] {
            b.glow([-0.345, 0.58, z], [0.345, 0.68, z + 0.1]);
        }
    }
    // A gauge, whose needle goes from the left to the right with how much fuel there is.
    let gauge = |z: f32| Vec3::new(0.0, BOILER + 0.2, BOILER_BACK + z);
    b.round(gauge(-0.03), gauge(0.05), 0.085, copper, 0.95);
    b.round(gauge(0.0), gauge(0.0705), 0.065, textures::EGGSHELL, 1.0);
    let (up, right) = (PI * (1.0 - fuel.clamp(0.0, 1.0))).sin_cos();
    b.beam(gauge(0.074), gauge(0.074) + Vec3::new(right, up, 0.0) * 0.05, 0.008, textures::CHAR, 0.6);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use taiga_sim::trains::HIGHEST;

    fn built(motor: Option<Motor>, angle: f32) -> Vec<Vertex> {
        let mut out = Vec::new();
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        let mut b = Builder { out: &mut out, lit, place: |p| p };
        chassis(&mut b, angle);
        cab(&mut b);
        if motor.is_some() {
            cylinders(&mut b, angle);
            boiler(&mut b, 0.5);
        }
        out
    }

    #[test]
    fn does_not_flicker_and_fits_through_where_trains_do() {
        for i in 0..8 {
            for motor in [None, Some(Motor::new(1.0))] {
                let out = built(motor, 0.1 + i as f32 * 0.8);
                assert_eq!(flicker::find(&out, vec![]), [], "{i}");
                for p in out.iter().map(|v| Vec3::from(v.pos)) {
                    assert!(p.x.abs() <= 1.0 && p.y > 0.0 && p.y < HIGHEST + 0.06 && p.z.abs() < 2.0, "{p}");
                }
            }
        }
    }

    #[test]
    fn wheels_go_on_where_the_engine_starts_over() {
        assert!((WHEEL * TURNS - GEAR).abs() < 1e-5 && TURNS.fract() == 0.0);
    }

    #[test]
    fn the_rod_stays_as_long_as_it_is() {
        for i in 0..16 {
            let pin = pin(i as f32 * 0.4, 1.0);
            let from = Vec3::new(0.0, 0.0, pushed_at(pin));
            assert!((from.distance(Vec3::Z * CAR_AXLE + pin) - ROD).abs() < 1e-4);
        }
    }
}
