//! What players look like, with what they wear.

use crate::light::Level;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, FUR, LINEN, PALE_GLOW, TANNED, WARM_FUR, WOOLEN};
use glam::Vec3;
use taiga_sim::character::{Beard, Hair};
use taiga_sim::{ARMOR, Block, CLOTHES, Character, FUR_CLOTHES, Inventory, Item, LINEN_CLOTHES, Metal, WOOL_CLOTHES};

/// How high the middle is, in blocks.
const MIDDLE: f32 = 0.92;
/// How thick skis are, in blocks, which are under where the feet are.
pub const SKI: f32 = 0.05;
const OUTDOORS: Lit = Lit { shade: 1.0, level: Level::OUTDOORS };

/// What moves as one. The sides are those of the player: the right one is at less x.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Limb {
    Body,
    Head,
    RightArm,
    LeftArm,
    RightLeg,
    LeftLeg,
    /// They stay level, under the feet.
    RightSki,
    LeftSki,
}

const LEGS: [Limb; 2] = [Limb::LeftLeg, Limb::RightLeg];
const SKIS: [Limb; 2] = [Limb::LeftSki, Limb::RightSki];
const ARMS: [Limb; 2] = [Limb::LeftArm, Limb::RightArm];

/// Four vertices per face, around the middle, facing z. Boxes don't overlap, so that they can be sorted by depth.
pub fn faces(character: &Character, inventory: &Inventory) -> Vec<Vertex> {
    let mut out = Vec::new();
    paint(&mut out, character, inventory, OUTDOORS, |_, p| p - Vec3::Y * MIDDLE);
    paint_skis(&mut out, inventory, OUTDOORS, |_, p| p - Vec3::Y * MIDDLE);
    out
}

/// The same from the feet up, with its limbs where `place` says.
pub fn paint(
    out: &mut Vec<Vertex>,
    character: &Character,
    inventory: &Inventory,
    lit: Lit,
    place: impl Fn(Limb, Vec3) -> Vec3,
) {
    paint_body(out, character, inventory, lit, &place);
    paint_head(out, character, inventory, lit, |p| place(Limb::Head, p));
}

/// What the piece that's worn there is made of, if there's one: hat, coat, trousers or boots.
pub fn worn(inventory: &Inventory, i: usize) -> Option<u16> {
    match () {
        _ if inventory.wears(FUR_CLOTHES[i]) => Some(WARM_FUR),
        _ if inventory.wears(WOOL_CLOTHES[i]) => Some(WOOLEN),
        _ if inventory.wears(CLOTHES[i]) => Some(TANNED),
        _ if inventory.wears(LINEN_CLOTHES[i]) => Some(LINEN),
        _ => None,
    }
}

/// All but the head.
pub fn paint_body(
    out: &mut Vec<Vertex>,
    character: &Character,
    inventory: &Inventory,
    lit: Lit,
    place: impl Fn(Limb, Vec3) -> Vec3,
) {
    let shirt = textures::cloth(character.shirt);
    let (mitten, cuff, dark) = (FUR[0], FUR[3], FUR[4]);
    let mut add = |limb: Limb, min: [f32; 3], max: [f32; 3], layer: u16| {
        // So that pieces of the same leather, fur, wool or linen can be told apart.
        let shade = if [TANNED, WARM_FUR, WOOLEN, LINEN].contains(&layer) && max[1] < 0.8 { 0.75 } else { 1.0 };
        add_box(out, min.into(), max.into(), layer, lit.times(shade), |p| place(limb, p));
    };
    // Both sides of something, from how far out to how far out.
    let mut pair = |limbs: [Limb; 2], [from, to]: [f32; 2], [bottom, top]: [f32; 2], [back, front]: [f32; 2], layer| {
        add(limbs[0], [from, bottom, back], [to, top, front], layer);
        add(limbs[1], [-to, bottom, back], [-from, top, front], layer);
    };

    let boots = worn(inventory, 3);
    if let Some(boots) = boots {
        pair(LEGS, [0.005, 0.265], [0.0, 0.34], [-0.14, 0.15], boots);
        pair(LEGS, [0.01, 0.26], [0.0, 0.12], [0.15, 0.25], boots);
    } else {
        pair(LEGS, [0.02, 0.24], [0.0, 0.1], [-0.12, 0.2], dark);
    }
    let trousers = worn(inventory, 2).unwrap_or(textures::cloth(character.trousers));
    pair(LEGS, [0.015, 0.245], [if boots.is_some() { 0.34 } else { 0.1 }, 0.76], [-0.12, 0.12], trousers);

    let coat = worn(inventory, 1);
    let (sleeve, wide) = coat.map_or((shirt, 0.0), |coat| (coat, 0.03));
    pair(ARMS, [0.3 + wide, 0.46 + wide], [0.7, 0.8], [-0.08, 0.08], mitten);
    pair(ARMS, [0.29 + wide, 0.47 + wide], [0.8, 0.85], [-0.1, 0.1], cuff);
    pair(ARMS, [0.29 + wide, 0.46 + wide * 2.0], [0.85, 1.35], [-0.09 - wide, 0.09 + wide], sleeve);

    if let Some(coat) = coat {
        // Fur is trimmed with paler fur.
        let hem = if coat == WARM_FUR { cuff } else { coat };
        add(Limb::Body, [-0.31, 0.6, -0.18], [0.31, 0.66, 0.18], hem);
        add(Limb::Body, [-0.31, 0.66, -0.18], [0.31, 0.82, 0.18], coat);
        // A belt.
        add(Limb::Body, [-0.31, 0.82, -0.18], [0.31, 0.89, 0.18], dark);
        add(Limb::Body, [-0.31, 0.89, -0.18], [0.31, 1.37, 0.18], coat);
    } else {
        add(Limb::Body, [-0.28, 0.76, -0.14], [0.28, 1.35, 0.14], shirt);
    }

    if let Some((Item::Armor(metal), _)) = inventory.slots()[ARMOR] {
        // Plates over the coat, in front and at the back, which stand out more at the chest, and on the shoulders.
        let (metal, out) = (textures::metal(metal), if coat.is_some() { 0.18 } else { 0.14 });
        for ([bottom, top], half, thick) in [([0.9, 1.1], 0.24, 0.03), ([1.1, 1.33], 0.27, 0.05)] {
            add(Limb::Body, [-half, bottom, out], [half, top, out + thick], metal);
            add(Limb::Body, [-half, bottom, -out - thick], [half, top, -out], metal);
        }
        let shoulder = [0.29 + wide, 0.49 + wide * 2.0];
        add(Limb::LeftArm, [shoulder[0], 1.35, -0.12 - wide], [shoulder[1], 1.41, 0.12 + wide], metal);
        add(Limb::RightArm, [-shoulder[1], 1.35, -0.12 - wide], [-shoulder[0], 1.41, 0.12 + wide], metal);
    }
}

/// The skis that they wear, if they do.
pub fn paint_skis(out: &mut Vec<Vertex>, inventory: &Inventory, lit: Lit, place: impl Fn(Limb, Vec3) -> Vec3) {
    if !inventory.wears(Item::Skis) {
        return;
    }
    let wood = textures::layer(Block::Planks, 0);
    for (limb, middle) in SKIS.into_iter().zip([0.14, -0.14]) {
        // The tips bend up.
        for (from, to, up) in [(-0.6, 0.75, 0.0), (0.75, 0.85, 0.03), (0.85, 0.93, 0.07)] {
            let (min, max) = (Vec3::new(middle - 0.06, up - SKI, from), Vec3::new(middle + 0.06, up, to));
            add_box(out, min, max, wood, lit, |p| place(limb, p));
        }
    }
}

fn paint_head(
    out: &mut Vec<Vertex>,
    character: &Character,
    inventory: &Inventory,
    lit: Lit,
    place: impl Fn(Vec3) -> Vec3,
) {
    let (cuff, hair) = (FUR[3], textures::hair(character.hair_color));
    let mut add = |min: [f32; 3], max: [f32; 3], layer| add_box(out, min.into(), max.into(), layer, lit, &place);
    let helmet = inventory.wears(Item::MinersHelmet).then(|| textures::metal(Metal::Iron));
    let hat = worn(inventory, 0).or(helmet);
    add([-0.2, 1.38, -0.2], [0.2, if hat.is_some() { 1.66 } else { 1.7 }, 0.2], textures::skin(character.skin));
    if let Some(iron) = helmet {
        // A brim, the top, and the lamp in front.
        add([-0.27, 1.66, -0.27], [0.27, 1.7, 0.29], iron);
        add([-0.23, 1.7, -0.23], [0.23, 1.86, 0.23], iron);
        add([-0.08, 1.71, 0.23], [0.08, 1.83, 0.27], FUR[4]);
    } else if let Some(hat) = hat {
        add([-0.24, 1.66, -0.24], [0.24, 1.72, 0.24], cuff);
        add([-0.24, 1.72, -0.24], [0.24, 1.88, 0.24], hat);
        // Over the ears.
        add([0.2, 1.44, -0.12], [0.24, 1.66, 0.1], hat);
        add([-0.24, 1.44, -0.12], [-0.2, 1.66, 0.1], hat);
    }
    match character.hair {
        Hair::Bald => {}
        Hair::Cropped if hat.is_some() => {}
        Hair::Cropped => add([-0.205, 1.7, -0.205], [0.205, 1.73, 0.205], hair),
        Hair::Short | Hair::Tied | Hair::Long => {
            // Down the back.
            add([-0.2, 1.42, -0.23], [0.2, 1.65, -0.2], hair);
            if hat.is_none() {
                add([-0.21, 1.65, -0.24], [0.21, 1.7, -0.2], hair);
                add([-0.21, 1.7, -0.24], [0.21, 1.79, 0.21], hair);
            }
        }
    }
    // Clear of armor at the back.
    match character.hair {
        Hair::Tied => add([-0.06, 1.16, -0.3], [0.06, 1.58, -0.235], hair),
        Hair::Long => {
            add([-0.2, 1.12, -0.28], [0.2, 1.645, -0.235], hair);
            if hat.is_none() {
                for side in [-0.24, 0.2] {
                    add([side, 1.385, -0.2], [side + 0.04, 1.7, 0.06], hair);
                }
            }
        }
        _ => {}
    }
    match character.beard {
        Beard::Shaven => {}
        Beard::Mustache => add([-0.1, 1.47, 0.2], [0.1, 1.51, 0.22], hair),
        Beard::Short => add([-0.2, 1.38, 0.2], [0.2, 1.48, 0.225], hair),
        Beard::Long => {
            add([-0.2, 1.385, 0.2], [0.2, 1.49, 0.235], hair);
            add([-0.13, 1.18, 0.235], [0.13, 1.45, 0.275], hair);
        }
    }
    if helmet.is_some() {
        let glow = Lit { shade: 1.0, level: Level::PALE };
        add_box(out, Vec3::new(-0.055, 1.735, 0.27), Vec3::new(0.055, 1.805, 0.285), PALE_GLOW, glow, &place);
    }
}

/// The eyes, which go on top of all that.
pub fn eyes() -> Vec<Vertex> {
    let mut out = Vec::new();
    paint_eyes(&mut out, OUTDOORS, |p| p - Vec3::Y * MIDDLE);
    out
}

/// The same from the feet up, where `place` says.
pub fn paint_eyes(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    for x in [-0.11, 0.06] {
        let (min, max) = (Vec3::new(x, 1.55, 0.2), Vec3::new(x + 0.05, 1.6, 0.2));
        add_box(out, min, max, FUR[4], lit, &place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn the_player_does_not_flicker() {
        let miner = [Item::MinersHelmet, CLOTHES[1], CLOTHES[2], CLOTHES[3]];
        let sets = [CLOTHES, FUR_CLOTHES, WOOL_CLOTHES, LINEN_CLOTHES, miner];
        for (worn, set) in (0..64).flat_map(|worn| sets.map(|set| (worn, set))) {
            let mut inventory = Inventory::default();
            let [hat, coat, trousers, boots] = set;
            let pieces = [hat, coat, trousers, boots, Item::Armor(taiga_sim::Metal::Iron), Item::Skis];
            // Skis and boots go in the same place.
            for item in (0..6).filter(|i| worn >> i & 1 > 0 && !(*i == 3 && worn >> 5 > 0)).map(|i| pieces[i]) {
                inventory.add(item, 1);
                inventory.send_across(0);
                assert!(inventory.wears(item));
            }
            // Hair and beards are at opposite sides of the head.
            let hair = Hair::ALL.iter().map(|&hair| Character { hair, ..Character::default() });
            let beards = Beard::ALL.iter().map(|&beard| Character { beard, ..Character::default() });
            for character in hair.chain(beards) {
                let found = flicker::find(&faces(&character, &inventory), vec![]);
                assert!(found.is_empty(), "{character:?} in {worn:b} of {set:?}: {found:?}");
            }
        }
    }
}
