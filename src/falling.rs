//! Blocks that fall because nothing holds them up, and the dust that comes off those that are about to.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::models::Model;
use crate::textures;
use glam::{IVec3, Vec3};
use taiga_sim::noise::hash01;
use taiga_sim::{Block, Item, Point, Sim, TICK};

/// How far off they're drawn, in blocks.
const SEEN: f32 = 64.0;
/// How many specks of dust are in the air, how many seconds they last, and how fast they fall, in blocks per second
/// squared.
const DUST: i32 = 40;
const LAST: f64 = 1.1;
const FALL: f32 = 5.0;

/// Where they are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for falling in sim.falling_blocks.iter().filter(|f| f.pos.distance(eye) < SEEN) {
        let middle = falling.previous_pos.lerp(falling.pos, t).raw() + 0.5;
        let lit = Lit { shade: 0.9, level: lights.at(middle) };
        // Not quite as big as its cell, so that its sides don't flicker against others.
        Model::of(Item::Block(falling.block)).paint(&mut out, lit, |p| middle + p * 0.98);
    }
    for creak in sim.creaks.iter().filter(|c| eye.distance(c.at.as_vec3()) < SEEN) {
        dust(&mut out, sim, lights, creak.at, t);
    }
    out
}

/// Out of the bottom of a block.
fn dust(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, from: IVec3, t: f32) {
    let Some(block) = sim.world.at(from).filter(|&b| b != Block::Air) else { return };
    let time = sim.time + f64::from(t * TICK);
    let layer = textures::layer(block, 0);
    for i in 0..DUST {
        let turns = time / LAST + f64::from(i) / f64::from(DUST);
        let seconds = (turns.fract() * LAST) as f32;
        let random = |n: u32| hash01(n, turns.floor() as i32 * DUST + i, from.x * 31 + from.z);
        // From around it too, as all of it bends.
        let aside = Vec3::new(random(0), 0.0, random(1)) * 2.0 - Vec3::new(0.5, 0.0, 0.5);
        let pos = from.as_vec3() + aside - Vec3::Y * (0.03 + FALL * seconds * seconds / 2.0);
        // Not out of the open, nor through the floor.
        let over = (pos.with_y(from.y as f32 + 0.5)).floor().as_ivec3();
        let is_free = |p: Vec3| sim.world.at(p.floor().as_ivec3()).is_some_and(|b| !b.is_solid());
        if !sim.world.at(over).is_some_and(Block::is_solid) || !is_free(pos) {
            continue;
        }
        let half = Vec3::splat(0.015 + 0.025 * random(2));
        let lit = Lit { shade: 0.9, level: lights.at(pos) };
        add_box(out, pos - half, pos + half, layer, lit, |p| p);
    }
}
