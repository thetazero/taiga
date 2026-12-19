//! What tame animals are missing, on signs over their heads: a picture of hay if one is hungry, and of the bed that one
//! without any needs.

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
/// How far apart the middles of two signs are, in blocks.
const APART: f32 = 0.48;

/// What an animal needs, if anything.
fn needs(animal: &Animal) -> impl Iterator<Item = Item> {
    let food = animal.wants_food().then_some(Item::Fiber);
    let bed = animal.kind.needs_bed().filter(|_| animal.wants_bed()).map(Item::Block);
    food.into_iter().chain(bed)
}

/// How far to the right of the middle each of this many signs is, so that they're next to each other.
fn beside(count: usize) -> impl Iterator<Item = f32> {
    (0..count).map(move |i| (i as f32 - (count as f32 - 1.0) / 2.0) * APART)
}

/// They face the eye.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for animal in &sim.animals.all {
        let pos = animal.previous_pos.lerp(animal.pos, t);
        if pos.distance(eye) >= SEEN {
            continue;
        }
        let at = pos + Vec3::Y * (animal.size().1 + OVER);
        let to = eye - at;
        let turn = Mat3::from_rotation_y(to.x.atan2(to.z));
        for (item, x) in needs(animal).zip(beside(needs(animal).count())) {
            let lit = Lit { shade: 1.0, level: lights.at(at.raw()) };
            paint_sign(&mut out, item, lit, |p| at.raw() + turn * (p + Vec3::X * x));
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
        let needs = |animal: &Animal| needs(animal).collect::<Vec<_>>();
        assert_eq!(needs(&of(Kind::Deer, false, 0.8)), []);
        let mut deer = of(Kind::Deer, true, 0.8);
        assert_eq!(needs(&deer), [Item::Block(Block::LargeBed)]);
        deer.health = 0.0;
        assert_eq!(needs(&deer), []);
        assert_eq!(needs(&of(Kind::Goose, true, 0.8)), [Item::Block(Block::SmallBed)]);
    }

    #[test]
    fn only_tame_ones_that_are_hungry_need_food() {
        let hungry = |animal: &Animal| needs(animal).any(|item| item == Item::Fiber);
        for kind in [Kind::Deer, Kind::Goose] {
            assert!(kind.likes(Item::Fiber));
            assert!(!hungry(&of(kind, false, 0.1)), "it's wild");
            let mut animal = of(kind, true, 0.1);
            assert!(hungry(&animal));
            animal.food = 0.7;
            assert!(!hungry(&animal), "it has eaten");
            (animal.food, animal.health) = (0.1, 0.0);
            assert!(!hungry(&animal), "it's dead");
        }
    }

    #[test]
    fn signs_are_next_to_each_other() {
        let at = |count| beside(count).collect::<Vec<_>>();
        assert_eq!(at(1), [0.0]);
        assert_eq!(at(2), [-APART / 2.0, APART / 2.0]);
        assert!(APART > 2.0 * SIGN.x);
    }
}
