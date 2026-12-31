//! Pictures of where things are made in the world, for the recipe book.

use crate::animals;
use crate::hud::{Color, Painter};
use crate::light::Level;
use crate::mesh::{self, Lit, Vertex, add_box};
use crate::textures;
use glam::{IVec3, Mat3, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use taiga_sim::animals::Kind;
use taiga_sim::methods::Way;
use taiga_sim::{Block, Item};

/// How big a scene is drawn.
#[derive(Clone, Copy)]
pub struct Frame {
    /// How big a block is at most, and all of it.
    block: f32,
    most: Vec2,
}

/// Next to the cursor, and once it's clicked.
pub const SMALL: Frame = Frame { block: 26.0, most: Vec2::new(90.0, 60.0) };
pub const LARGE: Frame = Frame { block: 64.0, most: Vec2::new(200.0, 140.0) };

/// How much the clay of a forge hides of what's behind it, of 255.
const SEEN_THROUGH: u8 = 70;

/// A flame, from the top: how hot each of its pixels is. One is this big, next to a block.
const FLAME: [&str; 7] = ["   2   ", "   2 2 ", " 2 32  ", " 23332 ", " 33433 ", "2344432", " 34443 "];
const PIXEL: f32 = 0.1;
/// And a puff of smoke.
const SMOKE: [&str; 4] = [" 11 ", "1111", "1111", " 11 "];
const HEAT: [Color; 4] = [[190, 190, 190, 60], [225, 90, 30, 255], [250, 165, 50, 255], [255, 230, 130, 255]];

#[derive(Default)]
pub struct Scene {
    faces: Vec<Vertex>,
    /// What's behind and in front of that, and is seen through.
    behind: Vec<Vertex>,
    front: Vec<Vertex>,
    /// The bottoms of flames and puffs of smoke, and what they look like.
    sprites: Vec<(Vec3, &'static [&'static str])>,
    /// The middle of it all on the screen, and how big it is, in blocks.
    middle: Vec2,
    size: Vec2,
}

impl Scene {
    /// None if it's made by hand.
    pub fn of(way: Way) -> Option<&'static Self> {
        static MADE: LazyLock<Mutex<HashMap<Way, &'static Scene>>> = LazyLock::new(Default::default);
        if way == Way::Salt {
            return None;
        }
        Some(MADE.lock().unwrap().entry(way).or_insert_with(|| Box::leak(Box::new(Self::new(way)))))
    }

    fn new(way: Way) -> Self {
        let on_fire = Vec3::new(0.5, 0.1, 0.5);
        let mut sprites: Vec<(Vec3, &[&str])> = Vec::new();
        let one = |block| mesh::alone(&[(IVec3::ZERO, block)]);
        let faces = match way {
            Way::Mill => one(Block::Mill),
            Way::Drying => one(Block::Rack),
            Way::Salt => Vec::new(),
            Way::Water => {
                // Between its banks.
                let banks = [(-1, 0), (1, 0), (-1, -1), (0, -1), (1, -1)];
                let mut out = mesh::alone(&banks.map(|(x, z)| (IVec3::new(x, 0, z), Block::Grass)));
                let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
                add_box(&mut out, Vec3::ZERO, Vec3::new(1.0, 0.8, 1.0), textures::layer(Block::Water, 0), lit, |p| p);
                out
            }
            Way::Fire => {
                sprites.push((on_fire, &FLAME));
                one(Block::LitCampfire)
            }
            Way::Boiling => {
                sprites.push((on_fire, &FLAME));
                mesh::alone(&[(IVec3::ZERO, Block::LitCampfire), (IVec3::Y, Block::PotOfWater)])
            }
            Way::Smoke => {
                sprites.push((on_fire, &FLAME));
                sprites.extend([(0.35, 2.0), (0.65, 2.35)].map(|(x, y)| (Vec3::new(x, y, 0.5), &SMOKE[..])));
                mesh::alone(&[(IVec3::ZERO, Block::LitCampfire), (IVec3::Y, Block::Rack)])
            }
            Way::Retort => return Self::forge(Block::Retort),
            Way::Cast => return Self::forge(Block::Cast),
            Way::Sheep => facing(Kind::Sheep, None),
            Way::Deer => {
                let mut out = facing(Kind::Deer, None);
                let beside = Vec3::new(1.1, 0.0, 0.3);
                out.extend(
                    facing(Kind::Deer, Some(0.55))
                        .into_iter()
                        .map(|v| Vertex { pos: (Vec3::from(v.pos) + beside).to_array(), ..v }),
                );
                out
            }
        };
        Self { faces, sprites, ..Self::default() }.framed()
    }

    /// A fire, with bellows and what it heats in the walls on both sides, and clay around all the rest, which is seen through:
    /// it has to be closed.
    fn forge(holds: Block) -> Self {
        let at = |x, y, z| IVec3::new(x, y, z);
        let inside = [
            (at(-1, 0, 0), Block::Bellows),
            (at(0, 0, 0), Block::LitCampfire),
            (at(1, 0, 0), holds),
            // Its front is towards whoever looks.
            (at(0, 0, 1), Block::OpenForgeDoor),
        ];
        // The rest of a cube, or it wouldn't get hot enough.
        let cube = || (0..27).map(|i| at(i % 3, i / 3 % 3, i / 9) - 1).filter(|p| inside.iter().all(|i| i.0 != *p));
        let clay = |is: fn(IVec3) -> bool| {
            mesh::alone(&cube().filter(|&p| is(p)).map(|p| (p, Block::Clay)).collect::<Vec<_>>())
        };
        Self {
            behind: clay(|p| p.z < 0 || p.y < 0),
            front: clay(|p| p.z >= 0 && p.y >= 0),
            faces: mesh::alone(&inside),
            sprites: vec![(Vec3::new(0.5, 0.1, 0.5), &FLAME)],
            ..Self::default()
        }
        .framed()
    }

    /// Find out how big it is.
    fn framed(self) -> Self {
        let drawn = self.behind.iter().chain(&self.faces).chain(&self.front).map(|v| on_screen(v.pos.into()));
        let tops = self.sprites.iter().map(|(p, rows)| on_screen(*p) - Vec2::Y * rows.len() as f32 * PIXEL);
        let (min, max) = drawn.chain(tops).fold((Vec2::MAX, Vec2::MIN), |(min, max), p| (min.min(p), max.max(p)));
        Self { middle: (min + max) / 2.0, size: max - min, ..self }
    }

    /// How big a block is.
    fn scale(&self, frame: Frame) -> f32 {
        (frame.most / self.size).min_element().min(frame.block)
    }

    pub fn size(&self, frame: Frame) -> Vec2 {
        (self.size * self.scale(frame)).round()
    }

    /// With its top left there.
    pub fn paint(&self, ui: &mut Painter, at: Vec2, frame: Frame) {
        let scale = self.scale(frame);
        let origin = at + self.size(frame) / 2.0 - self.middle * scale;
        let seen_through = |ui: &mut Painter, faces: &[Vertex]| {
            let first = ui.out.len();
            ui.solid(faces, origin, turn(), scale, [255; 3]);
            ui.out[first..].iter_mut().for_each(|vertex| vertex.color[3] = SEEN_THROUGH);
        };
        seen_through(ui, &self.behind);
        ui.solid(&self.faces, origin, turn(), scale, [255; 3]);
        for (bottom, rows) in &self.sprites {
            let wide = rows[0].len() as f32;
            let corner = origin + (on_screen(*bottom) - Vec2::new(wide / 2.0, rows.len() as f32) * PIXEL) * scale;
            for (y, row) in rows.iter().enumerate() {
                for (x, heat) in row.bytes().enumerate().filter(|(_, b)| *b != b' ') {
                    let pixel = corner + Vec2::new(x as f32, y as f32) * PIXEL * scale;
                    ui.boxed(pixel, Vec2::splat(PIXEL * scale), None, HEAT[usize::from(heat - b'1')]);
                }
            }
        }
        seen_through(ui, &self.front);
    }
}

/// An animal that faces whoever looks. A young one is this big, next to a grown one.
fn facing(kind: Kind, young: Option<f32>) -> Vec<Vertex> {
    let turned = |v: Vertex| Vertex { pos: [-v.pos[0], v.pos[1], -v.pos[2]], ..v };
    animals::standing(kind, young).into_iter().map(turned).collect()
}

/// From the front, a bit from above and from the right.
fn turn() -> Mat3 {
    Mat3::from_rotation_x(25_f32.to_radians()) * Mat3::from_rotation_y(-25_f32.to_radians())
}

/// Where a point is, in blocks right and down.
fn on_screen(p: Vec3) -> Vec2 {
    let p = turn() * p;
    Vec2::new(p.x, -p.y)
}

/// What stands for a way to make something, next to what's made.
pub fn sign(way: Way) -> Option<Item> {
    let block = match way {
        Way::Mill => Block::Mill,
        Way::Water => Block::Water,
        Way::Fire => Block::LitCampfire,
        Way::Boiling => Block::PotOfWater,
        Way::Salt => return Some(Item::Salt),
        Way::Drying | Way::Smoke => Block::Rack,
        Way::Retort => Block::Retort,
        Way::Cast => Block::Cast,
        // What it's in says enough.
        Way::Deer | Way::Sheep => return None,
    };
    Some(Item::Block(block))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_but_by_hand_has_a_scene_that_fits() {
        for way in Way::ALL.into_iter().filter(|w| *w != Way::Salt) {
            let scene = Scene::of(way).expect("there's one");
            for frame in [SMALL, LARGE] {
                assert!(!scene.faces.is_empty() && scene.size(frame).cmple(frame.most).all(), "{way:?}");
            }
        }
    }
}
