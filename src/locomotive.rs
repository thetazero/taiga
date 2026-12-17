//! Engine cars: a frame on wheels with a cab, and the boiler that's on it once an engine is fitted. Their wheels turn as far
//! as they roll. All but the wheels is made of plain boxes, like the rest of the game.

use crate::light::Level;
use crate::mesh::{Lit, Vertex, add_beam, add_box};
use crate::sleds;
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
/// How high the top of the boiler is, how far to the sides it is, and where it ends in the cab.
const BOILER: f32 = 1.69;
const BOILER_WIDE: f32 = 0.4;
const BOILER_BACK: f32 = 0.56;
/// Where the cab starts, how far to the sides its walls are, and how high they and its roof are.
const CAB: f32 = 0.62;
const CAB_WIDE: f32 = 0.88;
const WALLS: f32 = 1.5;
const ROOF: f32 = 2.74;
/// Where the top of the chimney is.
pub const CHIMNEY: Vec3 = Vec3::new(0.0, 2.52, -1.38);

struct Builder<'a, P> {
    out: &'a mut Vec<Vertex>,
    lit: Lit,
    place: P,
}

impl<P: Fn(Vec3) -> Vec3> Builder<'_, P> {
    fn add(&mut self, min: [f32; 3], max: [f32; 3], layer: u16, shade: f32) {
        add_box(self.out, min.into(), max.into(), layer, self.lit.times(shade), &self.place);
    }

    /// On one side: -1 or 1. `x` is how far out it starts and ends.
    fn beside(&mut self, side: f32, x: [f32; 2], y: [f32; 2], z: [f32; 2], layer: u16, shade: f32) {
        let [a, c] = x.map(|x| x * side);
        self.add([a.min(c), y[0], z[0]], [a.max(c), y[1], z[1]], layer, shade);
    }

    /// The same on both sides.
    fn both(&mut self, x: [f32; 2], y: [f32; 2], z: [f32; 2], layer: u16, shade: f32) {
        [-1.0, 1.0].into_iter().for_each(|side| self.beside(side, x, y, z, layer, shade));
    }

    /// Something square that stands upright, around a point seen from above.
    fn upright(&mut self, [x, z]: [f32; 2], half: f32, y: [f32; 2], layer: u16, shade: f32) {
        self.add([x - half, y[0], z - half], [x + half, y[1], z + half], layer, shade);
    }

    fn beam(&mut self, from: Vec3, to: Vec3, thick: f32, layer: u16, shade: f32) {
        add_beam(self.out, from, to, thick, layer, self.lit.times(shade), &self.place);
    }

    /// Embers, which are as bright in the dark.
    fn glow(&mut self, min: [f32; 3], max: [f32; 3]) {
        let lit = Lit { shade: 1.0, level: Level { sky: 0.0, fire: 1.0 } };
        add_box(self.out, min.into(), max.into(), textures::EMBERS, lit, &self.place);
    }

    /// A wheel, turned by so much, with its hub.
    fn wheel(&mut self, x: f32, z: f32, angle: f32) {
        let middle = Vec3::new(x, AXLE, z);
        let place = |p: Vec3| (self.place)(middle + Quat::from_rotation_x(angle) * p);
        // Its corners are as far out as it's round.
        let flat = WHEEL * (PI / 8.0).cos();
        sleds::wheel(self.out, flat, textures::STEEL, self.lit.times(0.8), place);
        let half = Vec3::new(0.06, 0.09, 0.09);
        add_box(self.out, -half, half, textures::STEEL, self.lit.times(0.5), place);
    }

    /// What holds the rods on a wheel, which turns with it.
    fn pin(&mut self, side: f32, z: f32, angle: f32, out_to: f32) {
        let middle = Vec3::new(0.0, AXLE, z) + pin(angle, side);
        let place = |p: Vec3| (self.place)(middle + Quat::from_rotation_x(angle) * p);
        let [from, to] = [0.34, out_to].map(|x| x * side);
        let (min, max) = (Vec3::new(from.min(to), -0.05, -0.05), Vec3::new(from.max(to), 0.05, 0.05));
        add_box(self.out, min, max, textures::STEEL, self.lit.times(0.6), place);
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
            b.pin(side, z, angle, if z > 0.0 { DRIVES + 0.045 } else { JOINS + 0.045 });
        }
    }
    for side in [-1.0, 1.0] {
        let held = Vec3::new(side * JOINS, AXLE, 0.0) + pin(angle, side);
        let long = Vec3::Z * (CAR_AXLE + 0.05);
        b.beam(held - long, held + long, 0.032, steel, 1.0);
    }
    // Beside the boiler.
    b.both([0.3, 0.82], [FLOOR.0 - 0.04, FLOOR.1], [-end, CAB], steel, 0.7);
    // What the boiler rests on.
    for z in [-1.5, -0.1] {
        b.add([-0.3, FLOOR.0 - 0.1, z], [0.3, FLOOR.1 + 0.02, z + 0.16], steel, 0.5);
    }
    // In front: what pushes the snow aside, in steps.
    for (i, wide) in [0.24, 0.48, 0.72].into_iter().enumerate() {
        let i = i as f32;
        b.add(
            [-wide, 0.07 + i * 0.004, -1.94 + i * 0.08],
            [wide, 0.34 - i * 0.004, -1.66 - i * 0.004],
            steel,
            0.75 - i * 0.07,
        );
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
    // Its walls.
    let high = (WALLS - FLOOR.0) / 3.0;
    for y in (0..3).map(|i| FLOOR.0 - 0.01 + i as f32 * high) {
        let y = [y, y + high - 0.012];
        b.both([CAB_WIDE - 0.03, CAB_WIDE + 0.03], y, [CAB + 0.03, back - 0.03], boards, 0.95);
        b.add([-CAB_WIDE + 0.03, y[0], back - 0.06], [CAB_WIDE - 0.03, y[1], back], boards, 0.9);
    }
    // In front, it's open over the boiler and higher beside it.
    b.both([BOILER_WIDE + 0.05, CAB_WIDE - 0.03], [FLOOR.1, 1.76], [CAB - 0.01, CAB + 0.05], boards, 0.85);
    for z in [CAB + 0.02, back - 0.045] {
        b.both(
            [CAB_WIDE - 0.065, CAB_WIDE + 0.06],
            [FLOOR.0 - 0.05, ROOF - 0.01],
            [z - 0.0625, z + 0.0625],
            steel,
            0.5,
        );
    }
    // Its roof, which is higher in the middle.
    let (from, to) = (CAB - 0.12, back + 0.07);
    b.both([0.6, 0.99], [ROOF - 0.03, ROOF + 0.04], [from, to], steel, 0.55);
    b.add([-0.62, ROOF - 0.026, from - 0.005], [0.62, ROOF + 0.1, to + 0.005], steel, 0.65);
    // The driver's bench.
    let top = CAR_FRAME.1.y + BENCH;
    b.add([-0.45, top - 0.07, 1.14], [0.45, top, 1.62], boards, 1.0);
    b.both([0.3, 0.4], [FLOOR.1 - 0.005, top - 0.06], [1.18, 1.58], wood, 1.0);
}

/// What the steam pushes, and the rods that turn the wheels with that.
fn cylinders<P: Fn(Vec3) -> Vec3>(b: &mut Builder<P>, angle: f32) {
    let steel = textures::STEEL;
    b.both([0.45, 0.73], [AXLE - 0.15, FLOOR.0 - 0.03], [-1.63, -1.22], steel, 0.5);
    for side in [-1.0, 1.0] {
        let on = |z: f32| Vec3::new(side * DRIVES, AXLE, z);
        let pin = pin(angle, side);
        let pushed = pushed_at(pin);
        b.beam(on(-1.26), on(pushed), 0.028, steel, 1.0);
        b.beam(on(pushed), on(CAR_AXLE) + pin.with_x(0.0), 0.035, steel, 0.95);
        let x = [DRIVES - 0.045, DRIVES + 0.045];
        b.beside(side, x, [AXLE - 0.06, AXLE + 0.06], [pushed - 0.06, pushed + 0.06], steel, 0.7);
    }
}

/// With its firebox at the cab, and its chimney in front. `fuel` is how much of what it holds is in it, 0 to 1.
fn boiler<P: Fn(Vec3) -> Vec3>(b: &mut Builder<P>, fuel: f32) {
    let (steel, copper) = (textures::STEEL, textures::metal(Metal::Copper));
    let mut along = |wide: f32, z: [f32; 2], layer: u16, shade: f32| {
        // What's wider is higher as well.
        let over = wide - BOILER_WIDE;
        b.add([-wide, FLOOR.1 - 0.02 - over, z[0]], [wide, BOILER + over, z[1]], layer, shade);
    };
    along(BOILER_WIDE, [-1.12, 0.0], steel, 0.55);
    for z in [-1.0, -0.2] {
        along(BOILER_WIDE + 0.03, [z, z + 0.0625], copper, 0.9);
    }
    // In front, where the smoke goes up, and at the cab, where the fire is.
    along(BOILER_WIDE + 0.05, [-1.66, -1.1], steel, 0.33);
    along(BOILER_WIDE + 0.05, [-0.06, BOILER_BACK], steel, 0.42);
    // The door in front, with its knob.
    let middle = (FLOOR.1 + BOILER) / 2.0;
    b.add([-0.3, middle - 0.28, -1.7], [0.3, middle + 0.28, -1.64], steel, 0.5);
    b.add([-0.0625, middle - 0.0625, -1.75], [0.0625, middle + 0.0625, -1.69], copper, 0.9);
    let (top, at) = (CHIMNEY.y, [CHIMNEY.x, CHIMNEY.z]);
    b.upright(at, 0.125, [BOILER, top - 0.05], steel, 0.35);
    b.upright(at, 0.1875, [top - 0.1875, top], copper, 0.9);
    b.upright(at, 0.125, [top - 0.06, top + 0.01], textures::CHAR, 0.6);
    // The dome, where the steam gathers.
    b.upright([0.0, -0.56], 0.1875, [BOILER - 0.01, BOILER + 0.25], copper, 0.95);
    // The grate, which glows between the wheels.
    b.add([-0.34, 0.5, 0.02], [0.34, FLOOR.0 + 0.03, 0.52], steel, 0.35);
    // The firebox's door, which the driver feeds it through.
    let (bottom, half, high, z) = (1.0, 0.17, 0.22, BOILER_BACK);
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
    let gauge = |z: f32| Vec3::new(0.0, 1.5, BOILER_BACK + z);
    for (half, from, to, layer) in [(0.095, -0.03, 0.05, copper), (0.07, 0.0, 0.07, textures::EGGSHELL)] {
        b.add(
            (gauge(from) - Vec3::new(half, half, 0.0)).into(),
            (gauge(to) + Vec3::new(half, half, 0.0)).into(),
            layer,
            1.0,
        );
    }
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
