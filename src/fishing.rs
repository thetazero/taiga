//! The rod, and its line and float once it's cast.

use crate::bow::{FINE, add_rod};
use crate::drops::BLOCK;
use crate::hand;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_beam, wave};
use crate::models::Model;
use crate::perspective::Viewpoint;
use crate::textures;
use glam::{Quat, Vec3};
use taiga_sim::{Bait, Block, Line, Sim, TICK};

/// How far its tip is from where it's held, in blocks.
pub const TIP: f32 = 43.0 * FINE;
/// How high the top of the float is over the water, where the line is tied to it.
const FLOAT: f32 = 10.0 * FINE;
/// Half of how thick the line is.
const THIN: f32 = 0.006;
/// How far a float dips with a bite, in blocks, and how much it bobs otherwise.
const DIPS: f32 = 0.45;
const BOBS: f32 = 0.02;

/// Its tip points up, and it's held at zero.
pub fn paint_rod(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [wood, wrap] = [textures::layer(Block::Planks, 0), textures::STRAW];
    // Two sticks, tied together.
    for (ends, thick, layer) in
        [([-10, 12], 1, wood), ([12, 16], 1, wrap), ([16, 30], 1, wood), ([30, 41], 1, wood), ([41, 43], 1, wrap)]
    {
        add_rod(out, lit, ends, thick, layer, &place);
    }
}

/// The float stands up in the water, around zero.
fn paint_float(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [bark, dark] = [Block::BirchLog, Block::SpruceLog].map(|block| textures::layer(block, 0));
    for (ends, thick, layer) in [([-6, -2], 3, dark), ([-2, 5], 5, bark), ([5, 10], 1, dark)] {
        add_rod(out, lit, ends, thick, layer, &place);
    }
}

/// The player's line, if it's out, as seen from their own eyes, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, view: &Viewpoint, t: f32) -> Vec<Vertex> {
    let from = || hand::in_world(sim, view.eye, hand::rod_tip(sim, view.hands, t), view.wider, t);
    let line = sim.entities.me.line.as_ref().filter(|_| sim.entities.me.death.is_none());
    line.map(|line| paint_line(sim, lights, line, from(), t)).unwrap_or_default()
}

/// A line that's out, from the tip of its rod.
pub fn paint_line(sim: &Sim, lights: &Lights, line: &Line, from: Vec3, t: f32) -> Vec<Vertex> {
    const PIECES: u32 = 10;
    let mut out = Vec::new();
    let mut pos = line.drawn_at(t).near(from);
    let lit = Lit::at(sim, lights, pos.floor().as_ivec3(), pos + Vec3::Y * 0.3);
    // Nothing weighs it down once the bait is gone, so it lies flat.
    let turn = if line.on.is_none() && !line.caught { Quat::from_rotation_z(1.45) } else { Quat::IDENTITY };
    match line.bitten {
        Some(bitten) => pos.y -= DIPS * (bitten * 10.0).min(1.0) * (0.8 + 0.2 * (bitten * 25.0).sin()),
        None if line.floats => pos.y += BOBS * wave(sim.time + f64::from(t * TICK), 2.5, 0.0),
        None => {}
    }
    paint_float(&mut out, lit, |p| pos + turn * p);
    if let Some(Bait { item, .. }) = line.on.filter(|_| !line.floats) {
        // It hangs from it.
        Model::of(item).paint(&mut out, lit, |p| pos - Vec3::Y * (0.2 + BLOCK / 2.0) + p * BLOCK);
    }
    let to = pos + turn * Vec3::Y * FLOAT;
    // It's slack, unless something pulls at it.
    let slack = if line.floats && line.bitten.is_none() { (0.05 * from.distance(to)).min(0.35) } else { 0.0 };
    let at = |i: u32| {
        let along = i as f32 / PIECES as f32;
        from.lerp(to, along) - Vec3::Y * 4.0 * slack * along * (1.0 - along)
    };
    for i in 0..PIECES {
        add_beam(&mut out, at(i), at(i + 1), THIN, textures::LINEN, lit, |p| p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bow::check_pixels;

    #[test]
    fn they_are_whole_pixels() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        let (mut rod, mut float) = (Vec::new(), Vec::new());
        paint_rod(&mut rod, lit, |p| p);
        paint_float(&mut float, lit, |p| p);
        check_pixels(&rod);
        check_pixels(&float);
    }
}
