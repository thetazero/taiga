//! What a spear looks like, other than in the inventory: much longer than a picture of it could be.

use crate::bow::{FINE, add_rod};
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures;
use glam::Vec3;
use taiga_sim::{Block, Item};

/// In blocks.
pub const LENGTH: f32 = 61.0 * FINE;
/// Half of how thick its shaft is.
pub const THICK: f32 = FINE / 2.0;

/// Its tip is at zero and points up, and `place` puts it in the world.
pub fn paint(out: &mut Vec<Vertex>, lit: Lit, spear: Item, place: impl Fn(Vec3) -> Vec3) {
    let head = textures::spear_head(spear);
    let [wood, wrap] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    // Two halves, so that the texture isn't stretched.
    add_rod(out, lit, [-61, -36], 1, wood, &place);
    add_rod(out, lit, [-36, -12], 1, wood, &place);
    // The head is tied on. It's flat.
    add_rod(out, lit, [-12, -8], 1, wrap, &place);
    let blade = Vec3::new(1.5, 0.0, 0.5);
    add_box(out, (-blade - Vec3::Y * 8.0) * FINE, (blade - Vec3::Y * 3.0) * FINE, head, lit, &place);
    add_rod(out, lit, [-3, 0], 1, head, &place);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_whole_pixels() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        let mut out = Vec::new();
        paint(&mut out, lit, Item::Spear, |p| p);
        crate::bow::check_pixels(&out);
    }
}
