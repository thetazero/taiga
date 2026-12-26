//! What tame animals are missing, on a sign over their heads: a picture of hay if one is hungry, and otherwise of the bed
//! that one without any needs. And what they're called.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::models::Model;
use crate::textures;
use glam::{Mat3, Vec3};
use taiga_sim::{Animal, Item, Point, Sim};

/// How far off they're drawn, in blocks.
const SEEN: f32 = 24.0;
/// How far over its back the middle of a sign is, and how big half of that and the picture on it are, in blocks.
const OVER: f32 = 0.65;
const SIGN: Vec3 = Vec3::new(0.21, 0.21, 0.01);
const PICTURE: f32 = 0.34;

/// What an animal needs most, if anything.
fn need(animal: &Animal) -> Option<Item> {
    let bed = || animal.kind.needs_bed().filter(|_| animal.wants_bed()).map(Item::Block);
    animal.wants_food().then_some(Item::Fiber).or_else(bed)
}

/// How far over its back the name of one goes: over the sign, also when there's none, so that it doesn't jump.
const NAME: f32 = OVER + SIGN.y + 0.08;

/// What tame animals that the eye can see are called, and where that goes, from the eye.
pub fn names(sim: &Sim, eye: Point, t: f32) -> Vec<(Vec3, String)> {
    let named = sim.animals.all.iter().filter_map(|animal| Some((animal, sim.name_of(animal)?)));
    let placed = named.filter_map(|(animal, name)| {
        let (pos, height) = (animal.previous_pos.lerp(animal.pos, t), animal.size().1);
        let is_seen = pos.distance(eye) < SEEN && sim.is_clear(eye, pos + Vec3::Y * height * 0.8);
        is_seen.then(|| (pos + Vec3::Y * (height + NAME) - eye, name.into()))
    });
    placed.collect()
}

/// They face the eye.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for animal in &sim.animals.all {
        let pos = animal.previous_pos.lerp(animal.pos, t);
        if let Some(item) = need(animal).filter(|_| pos.distance(eye) < SEEN) {
            let at = pos + Vec3::Y * (animal.size().1 + OVER);
            let to = eye - at;
            let turn = Mat3::from_rotation_y(to.x.atan2(to.z));
            let lit = Lit { shade: 1.0, level: lights.at(at.raw()) };
            paint_sign(&mut out, item, lit, |p| at.raw() + turn * p);
        }
    }
    out
}

fn paint_sign(out: &mut Vec<Vertex>, item: Item, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    add_box(out, -SIGN, SIGN, textures::LINEN, lit, &place);
    let front = Vec3::Z * SIGN.z;
    Model::picture(item).paint(out, lit, |p| place(front + p * PICTURE));
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::Block;
    use taiga_sim::animals::Kind;

    fn of(kind: Kind, tame: bool, food: f32) -> Animal {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        (animal.life.tame, animal.food) = (tame, food);
        animal
    }

    #[test]
    fn only_tame_ones_without_a_bed_need_one() {
        assert_eq!(need(&of(Kind::Deer, false, 0.8)), None);
        let mut deer = of(Kind::Deer, true, 0.8);
        assert_eq!(need(&deer), Some(Item::Block(Block::LargeBed)));
        deer.health = 0.0;
        assert_eq!(need(&deer), None);
        assert_eq!(need(&of(Kind::Goose, true, 0.8)), Some(Item::Block(Block::SmallBed)));
    }

    #[test]
    fn only_tame_ones_that_are_hungry_need_food_and_that_comes_first() {
        for kind in [Kind::Deer, Kind::Goose, Kind::Hare] {
            assert!(kind.likes(Item::Fiber));
            assert_eq!(need(&of(kind, false, 0.1)), None, "it's wild");
            let mut animal = of(kind, true, 0.1);
            assert_eq!(need(&animal), Some(Item::Fiber));
            animal.food = 0.7;
            assert_eq!(need(&animal), kind.needs_bed().map(Item::Block), "it has eaten");
            (animal.food, animal.health) = (0.1, 0.0);
            assert_eq!(need(&animal), None, "it's dead");
        }
    }
}
