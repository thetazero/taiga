//! Trees that are falling.

use crate::drops::BLOCK;
use crate::light::{Level, Lights};
use crate::mesh::{Lit, Vertex, add_box, notched_log};
use crate::models::Model;
use crate::textures;
use glam::Vec3;
use taiga_sim::{FallingTree, Item, Sim};

/// How bright it is at first, in its own shade.
const STANDING: f32 = 0.65;
/// How bright leaves are, which shade each other.
const LEAVES: f32 = 0.8;

/// Where they are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for tree in &sim.falling_trees {
        paint_one(&mut out, lights, tree, t);
    }
    out
}

/// The light on part of a tree. Where the trunk was, and in the ground, it's dark, so it's that next to it.
fn light(lights: &Lights, at: Vec3, across: Vec3) -> Level {
    let around = [at, at + Vec3::Y, at + across, at - across].map(|p| lights.at(p));
    let most = |of: fn(&Level) -> f32| around.iter().map(of).fold(0.0, f32::max);
    Level { sky: most(|l| l.sky), fire: most(|l| l.fire) }
}

fn paint_one(out: &mut Vec<Vertex>, lights: &Lights, tree: &FallingTree, t: f32) {
    let (turn, place) = tree.placed(t);
    for &(p, block) in &tree.blocks {
        let middle = place(p.as_vec3() + 0.5);
        // Logs become items, and the rest goes.
        let end = if block.is_log() { BLOCK } else { 0.0 };
        let size = 1.0 + (end - 1.0) * tree.shrunk();
        let put = |from_middle: Vec3| middle + turn * from_middle * size;
        let shade = if block.is_leaves() { LEAVES } else { STANDING + (1.0 - STANDING) * tree.fallen() };
        let lit = Lit { shade, level: light(lights, middle, tree.across()) };
        if let Some(&notch) = tree.notches.get(&p) {
            out.extend(
                notched_log(block, notch, |_, _| lit)
                    .into_iter()
                    .map(|vertex| Vertex { pos: put(Vec3::from(vertex.pos) - 0.5).to_array(), ..vertex }),
            );
        } else if block.is_snow() {
            let (min, max) = (Vec3::splat(-0.5), Vec3::new(0.5, block.height() - 0.5, 0.5));
            add_box(out, min, max, textures::layer(block, 0), lit, put);
        } else {
            Model::of(Item::Block(block)).paint(out, lit, put);
        }
    }
}
