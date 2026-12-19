//! What tame animals are missing, on a sign over their heads: a picture of the bed that one without any needs.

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

/// What an animal needs, if anything.
fn need(animal: &Animal) -> Option<Item> {
    animal.kind.needs_bed().filter(|_| animal.wants_bed()).map(Item::Block)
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

    #[test]
    fn only_tame_ones_without_a_bed_need_one() {
        let mut deer = Animal::at(Kind::Deer, Vec3::ZERO);
        assert_eq!(need(&deer), None);
        deer.life.tame = true;
        assert_eq!(need(&deer), Some(Item::Block(Block::LargeBed)));
        deer.health = 0.0;
        assert_eq!(need(&deer), None);
        let mut goose = Animal::at(Kind::Goose, Vec3::ZERO);
        goose.life.tame = true;
        assert_eq!(need(&goose), Some(Item::Block(Block::SmallBed)));
    }
}
