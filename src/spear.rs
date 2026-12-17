//! What a spear looks like, other than in the inventory: much longer than a picture of it could be.

use crate::mesh::{Lit, Vertex, add_box};
use crate::textures;
use glam::Vec3;
use taiga_sim::{Block, Item};

/// In blocks.
pub const LENGTH: f32 = 1.9;
/// Half of how thick its shaft is.
pub const THICK: f32 = 0.02;

/// Its tip is at zero and points up, and `place` puts it in the world.
pub fn paint(out: &mut Vec<Vertex>, lit: Lit, spear: Item, place: impl Fn(Vec3) -> Vec3) {
    let head = textures::spear_head(spear);
    let [wood, wrap] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let mut add = |from: f32, to: f32, wide: f32, thick: f32, layer: u16| {
        add_box(out, Vec3::new(-wide, from, -thick), Vec3::new(wide, to, thick), layer, lit, &place);
    };
    // Two halves, so that the texture isn't stretched as much.
    let middle = -LENGTH / 2.0;
    add(-LENGTH, middle, THICK, THICK, wood);
    add(middle, -0.26, THICK, THICK, wood);
    // The head is tied on.
    add(-0.38, -0.28, 0.027, 0.027, wrap);
    add(-0.28, -0.17, 0.05, 0.018, head);
    add(-0.17, -0.08, 0.033, 0.015, head);
    add(-0.08, 0.0, 0.015, 0.01, head);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        let mut out = Vec::new();
        paint(&mut out, lit, Item::Spear, |p| p);
        assert_eq!(flicker::find(&out, vec![]), []);
    }
}
