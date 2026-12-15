//! The rod, and its line and float once it's cast.

use crate::drops::BLOCK;
use crate::hand;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::models::Model;
use crate::textures;
use glam::{Quat, Vec3};
use taiga_sim::{Block, Line, Point, Sim};

/// How far its tip is from where it's held, in blocks.
pub const TIP: f32 = 1.35;
/// Half of how thick the line is.
const THIN: f32 = 0.006;
/// How far a float dips with a bite, in blocks, and how much it bobs otherwise.
const DIPS: f32 = 0.45;
const BOBS: f32 = 0.02;

/// Its tip points up, and it's held at zero.
pub fn paint_rod(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [wood, wrap] = [textures::layer(Block::Planks, 0), textures::STRAW];
    let mut add = |from: f32, to: f32, thick: f32, layer: u8| {
        add_box(out, Vec3::new(-thick, from, -thick), Vec3::new(thick, to, thick), layer, lit, &place);
    };
    add(-0.3, 0.45, 0.02, wood);
    // Two sticks, tied together.
    add(0.38, 0.5, 0.026, wrap);
    add(0.45, 0.95, 0.014, wood);
    add(0.95, TIP, 0.009, wood);
    add(TIP - 0.05, TIP + 0.002, 0.012, wrap);
}

/// The float stands up in the water, around zero.
fn paint_float(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [bark, dark] = [Block::BirchLog, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let mut add = |from: f32, to: f32, wide: f32, layer: u8| {
        add_box(out, Vec3::new(-wide, from, -wide), Vec3::new(wide, to, wide), layer, lit, &place);
    };
    add(-0.18, -0.06, 0.045, dark);
    add(-0.06, 0.15, 0.09, bark);
    add(0.15, 0.3, 0.03, dark);
}

/// A thin, straight piece of line.
fn paint_string(out: &mut Vec<Vertex>, lit: Lit, a: Vec3, b: Vec3) {
    let turn = Quat::from_rotation_arc(Vec3::Z, (b - a).normalize_or(Vec3::Z));
    let half = Vec3::new(THIN, THIN, a.distance(b) / 2.0);
    add_box(out, -half, half, textures::LINEN, lit, |p| (a + b) / 2.0 + turn * p);
}

/// The player's line, if it's out, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, wider: f32, t: f32) -> Vec<Vertex> {
    let from = || hand::in_world(sim, eye, hand::rod_tip(sim, t), wider, t);
    let line = sim.line.as_ref().filter(|_| sim.death.is_none());
    line.map(|line| paint_line(sim, lights, line, from(), t)).unwrap_or_default()
}

/// A line that's out, from the tip of its rod.
pub fn paint_line(sim: &Sim, lights: &Lights, line: &Line, from: Vec3, t: f32) -> Vec<Vertex> {
    const PIECES: u32 = 10;
    let mut out = Vec::new();
    let mut pos = line.previous_pos.lerp(line.pos, t).near(from);
    let shade = if sim.world.sees_sky(pos.floor().as_ivec3()) { 1.0 } else { 0.8 };
    let lit = Lit { shade, level: lights.at(pos + Vec3::Y * 0.3) };
    // Nothing weighs it down once the bait is gone, so it lies flat.
    let turn = if line.on.is_none() { Quat::from_rotation_z(1.45) } else { Quat::IDENTITY };
    let time = sim.time as f32 % 1000.0;
    match line.bitten {
        Some(bitten) => pos.y -= DIPS * (bitten * 10.0).min(1.0) * (0.8 + 0.2 * (bitten * 25.0).sin()),
        None if line.floats => pos.y += BOBS * (time * 2.5).sin(),
        None => {}
    }
    paint_float(&mut out, lit, |p| pos + turn * p);
    if let Some((item, _)) = line.on.filter(|_| !line.floats || line.caught) {
        // It hangs from it.
        let scale = if line.caught { 0.6 } else { BLOCK };
        Model::of(item).paint(&mut out, lit, |p| pos - Vec3::Y * (0.2 + scale / 2.0) + p * scale);
    }
    let to = pos + turn * Vec3::Y * 0.3;
    // It's slack, unless something pulls at it.
    let slack = if line.floats && line.bitten.is_none() { (0.05 * from.distance(to)).min(0.35) } else { 0.0 };
    let at = |i: u32| {
        let along = i as f32 / PIECES as f32;
        from.lerp(to, along) - Vec3::Y * 4.0 * slack * along * (1.0 - along)
    };
    for i in 0..PIECES {
        paint_string(&mut out, lit, at(i), at(i + 1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        let (mut rod, mut float) = (Vec::new(), Vec::new());
        paint_rod(&mut rod, lit, |p| p);
        paint_float(&mut float, lit, |p| p);
        assert_eq!(flicker::find(&rod, vec![]), []);
        assert_eq!(flicker::find(&float, vec![]), []);
    }
}
