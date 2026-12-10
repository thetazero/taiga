//! What the player looks like, with what they wear.

use crate::light::Level;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{CLOTH, FACE, FUR, TANNED, WARM_FUR};
use glam::Vec3;
use taiga_sim::{Inventory, Item};

/// How high the middle is, in blocks.
const MIDDLE: f32 = 0.92;

/// Four vertices per face, around the middle, facing z. Boxes don't overlap, so that they can be sorted by depth.
pub fn faces(inventory: &Inventory) -> Vec<Vertex> {
    let (mitten, cuff, dark) = (FUR[0], FUR[3], FUR[4]);
    let mut out = Vec::new();
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u8| {
        // So that pieces of the same leather or fur can be told apart.
        let shade = if [TANNED, WARM_FUR].contains(&layer) && max[1] < 0.8 { 0.75 } else { 1.0 };
        let lit = Lit { shade, level: Level::OUTDOORS };
        add_box(&mut out, min.into(), max.into(), layer, lit, |p| p - Vec3::Y * MIDDLE);
    };
    // Both sides of something, from how far out to how far out.
    let mut pair = |[from, to]: [f32; 2], [bottom, top]: [f32; 2], [back, front]: [f32; 2], layer: u8| {
        add([from, bottom, back], [to, top, front], layer);
        add([-to, bottom, back], [-from, top, front], layer);
    };
    // What's worn of these two is made of, if one is.
    let worn = |leather, fur| match () {
        _ if inventory.wears(fur) => Some(WARM_FUR),
        _ if inventory.wears(leather) => Some(TANNED),
        _ => None,
    };

    let boots = worn(Item::LeatherBoots, Item::FurBoots);
    if let Some(boots) = boots {
        pair([0.005, 0.265], [0.0, 0.34], [-0.14, 0.15], boots);
        pair([0.01, 0.26], [0.0, 0.12], [0.15, 0.25], boots);
    } else {
        pair([0.02, 0.24], [0.0, 0.1], [-0.12, 0.2], dark);
    }
    let trousers = worn(Item::LeatherTrousers, Item::FurTrousers).unwrap_or(CLOTH);
    pair([0.015, 0.245], [if boots.is_some() { 0.34 } else { 0.1 }, 0.76], [-0.12, 0.12], trousers);

    let coat = worn(Item::LeatherCoat, Item::FurCoat);
    let (sleeve, wide) = coat.map_or((CLOTH, 0.0), |coat| (coat, 0.03));
    pair([0.3 + wide, 0.46 + wide], [0.7, 0.8], [-0.08, 0.08], mitten);
    pair([0.29 + wide, 0.47 + wide], [0.8, 0.85], [-0.1, 0.1], cuff);
    pair([0.29 + wide, 0.46 + wide * 2.0], [0.85, 1.35], [-0.09 - wide, 0.09 + wide], sleeve);

    if let Some(coat) = coat {
        // Fur is trimmed with paler fur.
        let hem = if coat == WARM_FUR { cuff } else { coat };
        add([-0.31, 0.6, -0.18], [0.31, 0.66, 0.18], hem);
        add([-0.31, 0.66, -0.18], [0.31, 0.82, 0.18], coat);
        // A belt.
        add([-0.31, 0.82, -0.18], [0.31, 0.89, 0.18], dark);
        add([-0.31, 0.89, -0.18], [0.31, 1.37, 0.18], coat);
    } else {
        add([-0.28, 0.76, -0.14], [0.28, 1.35, 0.14], CLOTH);
    }
    let hat = worn(Item::LeatherHat, Item::FurHat);
    add([-0.2, 1.38, -0.2], [0.2, if hat.is_some() { 1.66 } else { 1.7 }, 0.2], FACE);
    if let Some(hat) = hat {
        add([-0.24, 1.66, -0.24], [0.24, 1.72, 0.24], cuff);
        add([-0.24, 1.72, -0.24], [0.24, 1.88, 0.24], hat);
        // Over the ears.
        add([0.2, 1.44, -0.12], [0.24, 1.66, 0.1], hat);
        add([-0.24, 1.44, -0.12], [-0.2, 1.66, 0.1], hat);
    } else {
        // Hair.
        add([-0.21, 1.7, -0.21], [0.21, 1.79, 0.21], dark);
    }
    out
}

/// The eyes, which go on top of all that.
pub fn eyes() -> Vec<Vertex> {
    let mut out = Vec::new();
    let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
    for x in [-0.11, 0.06] {
        let (min, max) = (Vec3::new(x, 1.55, 0.2), Vec3::new(x + 0.05, 1.6, 0.2));
        add_box(&mut out, min, max, FUR[4], lit, |p| p - Vec3::Y * MIDDLE);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn the_player_does_not_flicker() {
        let sets = [
            [Item::LeatherHat, Item::LeatherCoat, Item::LeatherTrousers, Item::LeatherBoots],
            [Item::FurHat, Item::FurCoat, Item::FurTrousers, Item::FurBoots],
        ];
        for (worn, set) in (0..16).flat_map(|worn| sets.map(|set| (worn, set))) {
            let mut inventory = Inventory::default();
            for item in (0..4).filter(|i| worn >> i & 1 > 0).map(|i| set[i]) {
                inventory.add(item, 1);
                inventory.send_across(0);
                assert!(inventory.wears(item));
            }
            let found = flicker::find(&faces(&inventory), vec![]);
            assert!(found.is_empty(), "{worn:b} of {set:?}: {found:?}");
        }
    }
}
