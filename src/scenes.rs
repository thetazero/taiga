//! Pictures of where things are made in the world, or come from, for the recipe book.

use crate::animals;
use crate::dragons;
use crate::hud::{Color, Painter, is_in};
use crate::light::Level;
use crate::mesh::{self, Lit, Vertex, add_box};
use crate::textures;
use glam::{IVec3, Mat3, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use taiga_sim::animals::Kind;
use taiga_sim::methods::Way;
use taiga_sim::{Block, Item, Sown};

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
/// An animal among others: each fills a slot of the big picture, as icons do.
pub const AMONG_OTHERS: Frame = Frame { block: 200.0, most: Vec2::splat(42.0) };

/// How much the clay of a forge hides of what's behind it, of 255.
const SEEN_THROUGH: u8 = 70;

/// A flame, from the top: how hot each of its pixels is. One is this big, next to a block.
const FLAME: [&str; 7] = ["   2   ", "   2 2 ", " 2 32  ", " 23332 ", " 33433 ", "2344432", " 34443 "];
const PIXEL: f32 = 0.1;
/// And a puff of smoke.
const SMOKE: [&str; 4] = [" 11 ", "1111", "1111", " 11 "];
const HEAT: [Color; 4] = [[190, 190, 190, 60], [225, 90, 30, 255], [250, 165, 50, 255], [255, 230, 130, 255]];

/// Farther in front than any scene reaches, in blocks.
const FAR: f32 = 100.0;

/// What a scene is of.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Of {
    Way(Way),
    Animal(Kind),
    /// Ripe, on tilled soil.
    Crop(Sown),
    Block(Block),
}

#[derive(Default)]
pub struct Scene {
    faces: Vec<Vertex>,
    /// What's behind and in front of that, and is seen through.
    behind: Vec<Vertex>,
    front: Vec<Vertex>,
    /// The bottoms of flames and puffs of smoke, and what they look like.
    sprites: Vec<(Vec3, &'static [&'static str])>,
    /// What's built for it and can be pointed at: see `corners`.
    blocks: [Vec<Corners>; 2],
    /// The middle of it all on the screen, and how big it is, in blocks.
    middle: Vec2,
    size: Vec2,
}

impl Scene {
    pub fn of(what: Of) -> &'static Self {
        static MADE: LazyLock<Mutex<HashMap<Of, &'static Scene>>> = LazyLock::new(Default::default);
        MADE.lock().unwrap().entry(what).or_insert_with(|| Box::leak(Box::new(Self::new(what))))
    }

    fn new(what: Of) -> Self {
        let built = |blocks: &[(IVec3, Block)]| Self { faces: mesh::alone(blocks), ..Self::default() }.framed();
        match what {
            Of::Way(way) => Self::of_way(way),
            Of::Animal(kind) => Self { faces: facing(kind, None), ..Self::default() }.framed(),
            Of::Crop(sown) => built(&[(IVec3::ZERO, Block::Soil), (IVec3::Y, sown.stage(3))]),
            Of::Block(block) => built(&[(IVec3::ZERO, block)]),
        }
    }

    fn of_way(way: Way) -> Self {
        let on_fire = Vec3::new(0.5, 0.1, 0.5);
        let mut sprites: Vec<(Vec3, &[&str])> = Vec::new();
        let mut built = Default::default();
        let mut build = |blocks: &[(IVec3, Block)]| {
            built = corners(blocks);
            mesh::alone(blocks)
        };
        let faces = match way {
            Way::Mill => build(&[(IVec3::ZERO, Block::Mill)]),
            Way::Drying => build(&[(IVec3::ZERO, Block::Rack)]),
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
                build(&[(IVec3::ZERO, Block::LitCampfire)])
            }
            Way::Boiling => {
                sprites.push((on_fire, &FLAME));
                build(&[(IVec3::ZERO, Block::LitCampfire), (IVec3::Y, Block::PotOfWater)])
            }
            Way::Smoke => {
                sprites.push((on_fire, &FLAME));
                sprites.extend([(0.35, 2.0), (0.65, 2.35)].map(|(x, y)| (Vec3::new(x, y, 0.5), &SMOKE[..])));
                build(&[(IVec3::ZERO, Block::LitCampfire), (IVec3::Y, Block::Rack)])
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
        Self { faces, sprites, blocks: built, ..Self::default() }.framed()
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
            blocks: corners(&inside),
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

    /// The nearest block at a point, from the top left. Not clay, which is seen through.
    pub fn block_at(&self, p: Vec2, frame: Frame) -> Option<Block> {
        let p = (p - self.size(frame) / 2.0) / self.scale(frame) + self.middle;
        // Flames are drawn over blocks.
        let is_in_flame = |(bottom, rows): &(Vec3, &[&str])| {
            let size = Vec2::new(rows[0].len() as f32, rows.len() as f32) * PIXEL;
            is_in(p, on_screen(*bottom) - Vec2::new(size.x / 2.0, size.y), size)
        };
        if self.sprites.iter().any(|sprite| sprite.1 == FLAME && is_in_flame(sprite)) {
            return Some(Block::LitCampfire);
        }
        // From far in front, straight into the picture.
        let back = turn().transpose();
        let (from, way) = (back * Vec3::new(p.x, -p.y, FAR), back * Vec3::NEG_Z);
        let distance = |min: Vec3, max: Vec3| {
            let (a, b) = ((min - from) / way, (max - from) / way);
            let (enters, leaves) = (a.min(b).max_element(), a.max(b).min_element());
            (enters <= leaves).then_some(enters)
        };
        self.blocks.iter().find_map(|corners| {
            let hit = corners.iter().filter_map(|&(block, min, max)| Some((block, distance(min, max)?)));
            hit.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(block, _)| block)
        })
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

/// A block, and the corners of some of it that are the least and the most.
type Corners = (Block, Vec3, Vec3);

/// Each side that's drawn of these blocks, so that what's behind an open door is found, and then all of each block, for
/// the gaps in a rack.
fn corners(blocks: &[(IVec3, Block)]) -> [Vec<Corners>; 2] {
    let whole = |&(at, block): &(IVec3, Block)| (block, at.as_vec3(), at.as_vec3() + 1.0);
    let sides = |built: &(IVec3, Block)| {
        let side = |face: &[Vertex]| {
            let corners = face.iter().map(|v| Vec3::from(v.pos));
            let (min, max) = corners.fold((Vec3::MAX, Vec3::MIN), |(min, max), p| (min.min(p), max.max(p)));
            (built.1, min, max)
        };
        mesh::alone(&[*built]).chunks_exact(4).map(side).collect::<Vec<_>>()
    };
    [blocks.iter().flat_map(sides).collect(), blocks.iter().map(whole).collect()]
}

/// An animal that faces whoever looks. A young one is this big, next to a grown one.
fn facing(kind: Kind, young: Option<f32>) -> Vec<Vertex> {
    let turned = |v: Vertex| Vertex { pos: [-v.pos[0], v.pos[1], -v.pos[2]], ..v };
    let faces = if kind == Kind::IceDragon { dragons::standing() } else { animals::standing(kind, young) };
    faces.into_iter().map(turned).collect()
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
    use taiga_sim::sources::{SOURCES, Source};

    #[test]
    fn every_way_has_a_scene_that_fits() {
        for way in Way::ALL {
            let scene = Scene::of(Of::Way(way));
            for frame in [SMALL, LARGE] {
                assert!(!scene.faces.is_empty() && scene.size(frame).cmple(frame.most).all(), "{way:?}");
            }
        }
    }

    #[test]
    fn whatever_something_comes_from_can_be_seen() {
        let is_seen = |of| !Scene::of(of).faces.is_empty();
        for (item, source) in SOURCES.iter() {
            let all = match source {
                Source::Animals(kinds) => kinds.iter().all(|&kind| is_seen(Of::Animal(kind))),
                Source::Sown(sown) => is_seen(Of::Crop(*sown)),
                Source::In(block) => is_seen(Of::Block(*block)),
                Source::Trees(_) | Source::Found(_) => true,
            };
            assert!(all, "{item:?}");
        }
    }

    #[test]
    fn each_block_of_a_forge_is_found_where_it_is_drawn() {
        let scene = Scene::of(Of::Way(Way::Cast));
        let at = |p: Vec3| {
            let p = (on_screen(p) - scene.middle) * scene.scale(LARGE) + scene.size(LARGE) / 2.0;
            scene.block_at(p, LARGE)
        };
        // The middles of their fronts, and the flames.
        assert_eq!(at(Vec3::new(-0.5, 0.5, 1.0)), Some(Block::Bellows));
        assert_eq!(at(Vec3::new(0.5, 0.5, 0.5)), Some(Block::LitCampfire));
        assert_eq!(at(Vec3::new(1.5, 0.5, 1.0)), Some(Block::Cast));
        // Clay.
        assert_eq!(at(Vec3::new(-0.5, 1.9, 0.5)), None);
    }
}
