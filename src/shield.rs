//! What a shield looks like, other than in the inventory.

use crate::mesh::{Lit, Vertex, add_box};
use crate::textures;
use glam::Vec3;
use taiga_sim::{Block, Item};

/// Half of how wide and high it is, and how wide its rim is, in pixels.
const HALF: (f32, f32) = (6.0, 7.0);
const RIM: f32 = 1.0;

/// It's held at zero, by a grip behind it, upright, and faces -Z.
pub fn paint(out: &mut Vec<Vertex>, lit: Lit, shield: Item, place: impl Fn(Vec3) -> Vec3) {
    let [wood, bark] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let rim = if let Item::RimmedShield(metal) = shield { textures::metal(metal) } else { bark };
    // From front to back.
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16| {
        add_box(out, Vec3::from(min) / 16.0, Vec3::from(max) / 16.0, layer, lit, &place);
    };
    let (wide, high) = HALF;
    let (in_wide, in_high) = (wide - RIM, high - RIM);
    add([-in_wide, -in_high, -2.0], [in_wide, in_high, -1.0], wood);
    // The rim is thicker, and the boss sticks out.
    for side in [-1.0_f32, 1.0] {
        let (low, high_x) = ((side * wide).min(side * in_wide), (side * wide).max(side * in_wide));
        add([low, -high, -2.5], [high_x, high, -0.5], rim);
        let (low, high_y) = ((side * high).min(side * in_high), (side * high).max(side * in_high));
        add([-in_wide, low, -2.5], [in_wide, high_y, -0.5], rim);
    }
    add([-1.5, -1.5, -3.0], [1.5, 1.5, -1.5], rim);
    add([-0.5, -2.5, -1.5], [0.5, 2.5, 0.5], bark);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use taiga_sim::Metal;

    #[test]
    fn does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        for shield in [Item::Shield, Item::RimmedShield(Metal::Iron)] {
            let mut out = Vec::new();
            paint(&mut out, lit, shield, |p| p);
            assert_eq!(flicker::find(&out, vec![]), [], "{shield:?}");
        }
    }
}
