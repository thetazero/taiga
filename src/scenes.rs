//! Pictures of where things are made in the world, and of what gives them, for the recipe book and the recipe viewer. They can
//! tell what's at a point of them.

use crate::animals;
use crate::hud::{Color, Painter, is_in};
use crate::light::Level;
use crate::mesh::{self, Lit, Vertex, add_box};
use crate::textures;
use glam::{IVec3, Mat3, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use taiga_sim::animals::Kind;
use taiga_sim::methods::Way;
use taiga_sim::sources::Source;
use taiga_sim::{Block, Item};

/// How big a scene is drawn.
#[derive(Clone, Copy)]
pub struct Frame {
    /// How big a block is at most, and all of it.
    block: f32,
    most: Vec2,
}

/// Next to the cursor, and once it's clicked, where it has to fit between what goes in and what comes out.
pub const SMALL: Frame = Frame { block: 26.0, most: Vec2::new(90.0, 60.0) };
pub const LARGE: Frame = Frame { block: 64.0, most: Vec2::new(180.0, 140.0) };
/// In the recipe viewer: where something is made, and what gives something.
pub const PAGE: Frame = Frame { block: 44.0, most: Vec2::new(170.0, 110.0) };
pub const SOURCE: Frame = Frame { block: 24.0, most: Vec2::new(36.0, 34.0) };

/// How much the clay of a forge hides of what's behind it, of 255, and while it's pointed at.
const SEEN_THROUGH: u8 = 70;
const POINTED_THROUGH: u8 = 170;
/// How bright what isn't pointed at is, next to what is.
const DIMMED: f32 = 0.45;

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
    /// What's in it. If it's animals, there's nothing else.
    blocks: Vec<(IVec3, Block)>,
    animal: Option<Kind>,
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

    /// Only that.
    pub fn alone(source: Source) -> &'static Self {
        static MADE: LazyLock<Mutex<HashMap<Source, &'static Scene>>> = LazyLock::new(Default::default);
        let new = || match source {
            Source::Block(block) => Self::of_blocks(&[(IVec3::ZERO, block)]).framed(),
            Source::Animal(kind) => Self::of_animal(kind).framed(),
        };
        MADE.lock().unwrap().entry(source).or_insert_with(|| Box::leak(Box::new(new())))
    }

    fn of_blocks(blocks: &[(IVec3, Block)]) -> Self {
        Self { faces: mesh::alone(blocks), blocks: blocks.to_vec(), ..Self::default() }
    }

    fn of_animal(kind: Kind) -> Self {
        Self { faces: facing(kind, None), animal: Some(kind), ..Self::default() }
    }

    fn new(way: Way) -> Self {
        let on_fire = Vec3::new(0.5, 0.1, 0.5);
        let one = |block| Self::of_blocks(&[(IVec3::ZERO, block)]);
        let scene = match way {
            Way::Mill => one(Block::Mill),
            Way::Drying => one(Block::Rack),
            Way::Salt => Self::default(),
            Way::Water => {
                // Between its banks.
                let banks = [(-1, 0), (1, 0), (-1, -1), (0, -1), (1, -1)];
                let mut scene = Self::of_blocks(&banks.map(|(x, z)| (IVec3::new(x, 0, z), Block::Grass)));
                let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
                let top = Vec3::new(1.0, 0.8, 1.0);
                add_box(&mut scene.faces, Vec3::ZERO, top, textures::layer(Block::Water, 0), lit, |p| p);
                scene.blocks.push((IVec3::ZERO, Block::Water));
                scene
            }
            Way::Fire => Self { sprites: vec![(on_fire, &FLAME)], ..one(Block::LitCampfire) },
            Way::Boiling => {
                let blocks = [(IVec3::ZERO, Block::LitCampfire), (IVec3::Y, Block::PotOfWater)];
                Self { sprites: vec![(on_fire, &FLAME)], ..Self::of_blocks(&blocks) }
            }
            Way::Smoke => {
                let smoke = [(0.35, 2.0), (0.65, 2.35)].map(|(x, y)| (Vec3::new(x, y, 0.5), &SMOKE[..]));
                let sprites = [(on_fire, &FLAME[..])].into_iter().chain(smoke).collect();
                let blocks = [(IVec3::ZERO, Block::LitCampfire), (IVec3::Y, Block::Rack)];
                Self { sprites, ..Self::of_blocks(&blocks) }
            }
            Way::Retort => return Self::forge(Block::Retort),
            Way::Cast => return Self::forge(Block::Cast),
            Way::Sheep => Self::of_animal(Kind::Sheep),
            Way::Deer => {
                let mut scene = Self::of_animal(Kind::Deer);
                let beside = Vec3::new(1.1, 0.0, 0.3);
                scene.faces.extend(
                    facing(Kind::Deer, Some(0.55))
                        .into_iter()
                        .map(|v| Vertex { pos: (Vec3::from(v.pos) + beside).to_array(), ..v }),
                );
                scene
            }
        };
        scene.framed()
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
        let clay = |is: fn(IVec3) -> bool| cube().filter(|&p| is(p)).map(|p| (p, Block::Clay)).collect::<Vec<_>>();
        let (behind, front) = (clay(|p| p.z < 0 || p.y < 0), clay(|p| p.z >= 0 && p.y >= 0));
        Self {
            behind: mesh::alone(&behind),
            front: mesh::alone(&front),
            faces: mesh::alone(&inside),
            sprites: vec![(Vec3::new(0.5, 0.1, 0.5), &FLAME)],
            blocks: inside.into_iter().chain(behind).chain(front).collect(),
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

    /// What a face is of.
    fn part(&self, face: &[Vertex]) -> Option<Source> {
        if let Some(kind) = self.animal {
            return Some(Source::Animal(kind));
        }
        let [a, b, c, d] = std::array::from_fn(|i| Vec3::from(face[i].pos));
        // Just inside of it.
        let inside = (a + b + c + d) / 4.0 - (b - a).cross(c - a).normalize_or_zero() * 0.01;
        // Some stick out of their cell.
        let away = |cell: IVec3| (cell.as_vec3() + 0.5 - inside).abs().max_element();
        let nearest = self.blocks.iter().min_by(|a, b| away(a.0).total_cmp(&away(b.0)))?;
        Some(Source::Block(nearest.1))
    }

    /// What's at a point, from the top left. What's inside a forge comes before the clay that it's seen through.
    pub fn at(&self, point: Vec2, frame: Frame) -> Option<Source> {
        let p = (point - self.size(frame) / 2.0) / self.scale(frame) + self.middle;
        let on = |faces: &[Vertex]| {
            let hit = faces.chunks_exact(4).filter(|face| covers(face, p));
            let depth = |face: &[Vertex]| face.iter().map(|v| (turn() * Vec3::from(v.pos)).z).sum::<f32>();
            hit.max_by(|a, b| depth(a).total_cmp(&depth(b))).and_then(|face| self.part(face))
        };
        self.burning_at(p).or_else(|| on(&self.faces)).or_else(|| on(&self.front)).or_else(|| on(&self.behind))
    }

    /// What burns with the flame at a point, in blocks. A fire itself is too low to point at easily.
    fn burning_at(&self, p: Vec2) -> Option<Source> {
        let (bottom, _) = self.sprites.iter().find(|(bottom, rows)| {
            let size = Vec2::new(rows[0].len() as f32, rows.len() as f32) * PIXEL;
            let corner = on_screen(*bottom) - size * Vec2::new(0.5, 1.0);
            is_in(p, corner, size)
        })?;
        let block = self.blocks.iter().find(|(cell, _)| *cell == bottom.floor().as_ivec3())?;
        Some(Source::Block(block.1))
    }

    /// With its top left there. All but what's pointed at is darker, if anything is.
    pub fn paint(&self, ui: &mut Painter, at: Vec2, frame: Frame, pointed_at: Option<Source>) {
        let scale = self.scale(frame);
        let origin = at + self.size(frame) / 2.0 - self.middle * scale;
        let solid = |ui: &mut Painter, faces: &[Vertex]| {
            let mut faces = faces.to_vec();
            for face in faces.chunks_exact_mut(4) {
                if pointed_at.is_some() && self.part(face) != pointed_at {
                    face.iter_mut().for_each(|v| v.tex[3] = (f32::from(v.tex[3]) * DIMMED) as u8);
                }
            }
            ui.solid(&faces, origin, turn(), scale, [255; 3]);
        };
        let through = if pointed_at == Some(Source::Block(Block::Clay)) { POINTED_THROUGH } else { SEEN_THROUGH };
        let seen_through = |ui: &mut Painter, faces: &[Vertex]| {
            let first = ui.out.len();
            ui.solid(faces, origin, turn(), scale, [255; 3]);
            ui.out[first..].iter_mut().for_each(|vertex| vertex.color[3] = through);
        };
        seen_through(ui, &self.behind);
        solid(ui, &self.faces);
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

/// A flame by itself, with pixels this big. Only its left is there if it's less than a whole one, 0 to 1. The rest is dark.
pub fn paint_flame(ui: &mut Painter, at: Vec2, pixel: f32, share: f32) {
    let lit = share * FLAME[0].len() as f32;
    for (y, row) in FLAME.iter().enumerate() {
        for (x, heat) in row.bytes().enumerate().filter(|(_, b)| *b != b' ') {
            let color = if (x as f32) < lit { HEAT[usize::from(heat - b'1')] } else { [60, 64, 68, 255] };
            ui.boxed(at + Vec2::new(x as f32, y as f32) * pixel, Vec2::splat(pixel), None, color);
        }
    }
}

/// Whether a face that's seen from the front is at a point on the screen, in blocks.
fn covers(face: &[Vertex], p: Vec2) -> bool {
    let corners: [Vec2; 4] = std::array::from_fn(|i| on_screen(face[i].pos.into()));
    // They go around the other way, as down is up.
    (0..4).all(|i| (corners[(i + 1) % 4] - corners[i]).perp_dot(p - corners[i]) < 0.0)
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
            for frame in [SMALL, LARGE, PAGE] {
                assert!(!scene.faces.is_empty() && scene.size(frame).cmple(frame.most).all(), "{way:?}");
            }
        }
    }

    /// Where the middle of a cell is in a scene.
    fn middle(scene: &Scene, cell: Vec3) -> Vec2 {
        (on_screen(cell + 0.5) - scene.middle) * scene.scale(LARGE) + scene.size(LARGE) / 2.0
    }

    #[test]
    fn a_forge_tells_what_is_in_it_and_what_is_around_it() {
        let forge = Scene::of(Way::Retort).expect("there's one");
        let at = |x, y, z| forge.at(middle(forge, Vec3::new(x, y, z)), LARGE);
        // The clay in front is seen through.
        let inside = [at(-1.0, 0.0, 0.0), at(0.0, 0.0, 0.0), at(1.0, -0.2, 0.0)];
        assert_eq!(inside, [Block::Bellows, Block::LitCampfire, Block::Retort].map(|b| Some(Source::Block(b))));
        assert_eq!(at(1.0, 1.0, 0.0), Some(Source::Block(Block::Clay)));
        assert_eq!(forge.at(Vec2::splat(-5.0), LARGE), None);
    }

    #[test]
    fn whatever_gives_something_has_a_picture() {
        for item in taiga_sim::sources::found_items() {
            for &source in taiga_sim::sources::sources(item) {
                let scene = Scene::alone(source);
                let size = scene.size(SOURCE);
                assert!(size.cmpgt(Vec2::ZERO).all() && size.cmple(SOURCE.most).all(), "{source:?} is {size}");
            }
        }
    }
}
