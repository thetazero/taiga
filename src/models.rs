//! What items look like: blocks as they are in the world, and other things as thick pictures.

use crate::light::Level;
use crate::mesh::{self, FACES, Lit, Vertex};
use crate::textures::{self, SPRITE};
use glam::{IVec3, Vec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use taiga_sim::{Block, Item};

pub struct Model {
    /// Four vertices per face, around the middle. A block is one unit, and so is a picture, which faces z.
    /// They aren't lit yet.
    pub faces: Vec<Vertex>,
    pub size: Vec3,
    /// The longest side.
    pub longest: f32,
    /// Whether it's a picture.
    pub is_flat: bool,
    /// How low the lowest of it is. Pictures may be empty at the bottom.
    pub lowest: f32,
}

impl Model {
    pub fn of(item: Item) -> &'static Self {
        static MADE: LazyLock<Mutex<HashMap<Item, &'static Model>>> = LazyLock::new(Default::default);
        MADE.lock().unwrap().entry(item).or_insert_with(|| Box::leak(Box::new(Self::new(item))))
    }

    /// A block as it is in its cell, around the middle of that.
    pub fn in_cell(block: Block) -> &'static Self {
        static MADE: LazyLock<Mutex<HashMap<Block, &'static Model>>> = LazyLock::new(Default::default);
        if block.in_engine() || block.turner().is_some() {
            return Self::of(Item::Block(block));
        }
        MADE.lock().unwrap().entry(block).or_insert_with(|| {
            let mut faces = mesh::alone(&[(IVec3::ZERO, block)]);
            for vertex in &mut faces {
                vertex.pos = (Vec3::from(vertex.pos) - 0.5).to_array();
            }
            Box::leak(Box::new(Self { faces, size: Vec3::ONE, longest: 1.0, is_flat: false, lowest: -0.5 }))
        })
    }

    /// The picture of an item, also if that's a block.
    pub fn picture(item: Item) -> &'static Self {
        static MADE: LazyLock<Mutex<HashMap<Item, &'static Model>>> = LazyLock::new(Default::default);
        let new = || Self::with_faces(thick_picture(textures::icon(item)), true);
        MADE.lock().unwrap().entry(item).or_insert_with(|| Box::leak(Box::new(new())))
    }

    fn new(item: Item) -> Self {
        let block = match item {
            // They're far bigger than a block, or have parts too fine to be this small.
            Item::Block(Block::WaterWheel | Block::WaterWheelX | Block::Windmill | Block::WindmillX) => None,
            Item::Block(block) if block.in_engine() => None,
            Item::Block(block) if block.is_solid() || block.is_snow() || block.is_campfire() => Some(block),
            Item::Block(block) if block == Block::Rug || block.is_animal_bed() || block.is_sign() => Some(block),
            _ => None,
        };
        let faces = block.map_or_else(|| thick_picture(textures::icon(item)), block_faces);
        Self::with_faces(faces, block.is_none())
    }

    fn with_faces(mut faces: Vec<Vertex>, is_flat: bool) -> Self {
        let corners = || faces.iter().map(|v| Vec3::from(v.pos));
        let (min, max) = (corners().fold(Vec3::MAX, Vec3::min), corners().fold(Vec3::MIN, Vec3::max));
        let mut size = max - min;
        if is_flat {
            // Whatever is in it, so that pictures are all as big.
            size = Vec3::new(1.0, 1.0, size.z);
        } else {
            for vertex in &mut faces {
                vertex.pos = (Vec3::from(vertex.pos) - (min + max) / 2.0).to_array();
            }
        }
        // The front and back of a picture are whole squares, also where there's nothing in it.
        let is_side = |face: &&[Vertex]| face.iter().any(|v| v.pos[2] != face[0].pos[2]);
        let lowest = faces.chunks(4).filter(is_side).flatten().map(|v| v.pos[1]).fold(0.0, f32::min);
        Self { faces, size, longest: size.max_element(), is_flat, lowest }
    }

    /// Put it where `place` says.
    pub fn paint(&self, out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
        out.extend(self.faces.iter().map(|vertex| {
            let [u, v, low, light] = vertex.tex;
            let (uv, layer) = textures::from_corner([u, v, low]);
            // It shines by itself, wherever it is.
            let lit = if layer == textures::PALE_GLOW { Lit { shade: 1.0, level: Level::PALE } } else { lit };
            lit.times(f32::from(light) / 255.0).vertex(place(vertex.pos.into()), uv, layer)
        }));
    }
}

fn block_faces(block: Block) -> Vec<Vertex> {
    match block.in_spruce() {
        // One post would hardly look like a fence.
        Block::Fence => mesh::alone(&[(IVec3::ZERO, block), (IVec3::X, block)]),
        Block::Bed => mesh::alone(&[(IVec3::ZERO, block), (IVec3::NEG_Z, Block::BedHead)]),
        Block::LargeBed => mesh::alone(&[(IVec3::ZERO, block), (IVec3::NEG_Z, Block::LargeBedSouth)]),
        // Without its frame, which is as thick as a wall.
        Block::Door => {
            let faces = mesh::alone(&[(IVec3::ZERO, block), (IVec3::Y, block.in_its_wood(|_| Block::DoorTop))]);
            let in_leaf = |face: &&[Vertex]| face.iter().all(|v| (v.pos[2] - 0.5).abs() < 0.2);
            faces.chunks(4).filter(in_leaf).flatten().copied().collect()
        }
        // Thick enough to be seen when it's lying around.
        Block::Snow1 => mesh::alone(&[(IVec3::ZERO, Block::Snow3)]),
        Block::IceLayer1 => mesh::alone(&[(IVec3::ZERO, Block::IceLayer3)]),
        // With a post at one end.
        _ if block.is_brick_wall() => mesh::alone(&[(IVec3::ZERO, block), (IVec3::X, block)]),
        _ => mesh::alone(&[(IVec3::ZERO, block)]),
    }
}

/// A picture that's one of its pixels thick.
fn thick_picture(layer: u16) -> Vec<Vertex> {
    let mut out = Vec::new();
    let pixel = 1.0 / SPRITE as f32;
    // Texture coordinates of a pixel.
    let texels = 16 / SPRITE;
    let mut add = |center: Vec3,
                   half: Vec3,
                   (out_of, right, up, _): (IVec3, IVec3, IVec3, f32),
                   light: f32,
                   uv: [[i32; 2]; 4]| {
        let corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
        out.extend(corners.into_iter().zip(uv).map(|((r, u), [x, y])| {
            let [x, y, layer] = textures::corner([x as u8, y as u8], layer);
            Vertex {
                pos: (center + half * (out_of + right * r + up * u).as_vec3()).to_array(),
                tex: [x, y, layer, (light * 255.0) as u8],
                level: [0; 4],
            }
        }));
    };
    for face in FACES {
        let side = face.0;
        if side.z != 0 {
            let (left, right) = if side.z > 0 { (0, 16) } else { (16, 0) };
            let uv = [[left, 16], [right, 16], [right, 0], [left, 0]];
            add(Vec3::ZERO, Vec3::new(0.5, 0.5, pixel / 2.0), face, 1.0, uv);
            continue;
        }
        for (x, y) in (0..SPRITE).flat_map(|x| (0..SPRITE).map(move |y| (x, y))) {
            // Textures count down from the top.
            if textures::is_filled(layer, x, y) && !textures::is_filled(layer, x + side.x, y - side.y) {
                let center =
                    Vec3::new(x as f32 + 0.5, (SPRITE - y) as f32 - 0.5, 0.0) * pixel - Vec3::new(0.5, 0.5, 0.0);
                let (x, y) = (x * texels, y * texels);
                let uv = [[x, y + texels], [x + texels, y + texels], [x + texels, y], [x, y]];
                add(center, Vec3::splat(pixel / 2.0), face, 0.75, uv);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pale_lanterns_shine_in_the_dark_as_items() {
        let mut out = Vec::new();
        let dark = Lit { shade: 1.0, level: Level::DARK };
        Model::of(Item::Block(Block::PaleLantern)).paint(&mut out, dark, |p| p);
        let (glow, frame): (Vec<&Vertex>, Vec<&Vertex>) = out.iter().partition(|v| v.layer() == textures::PALE_GLOW);
        assert!(!glow.is_empty() && glow.iter().all(|v| v.level == Level::PALE.bytes()));
        assert!(!frame.is_empty() && frame.iter().all(|v| v.level == Level::DARK.bytes()));
    }
    use taiga_sim::{RECIPES, Recipe};

    #[test]
    fn items_that_can_be_made_have_a_shape() {
        for item in RECIPES.iter().flat_map(Recipe::items) {
            let model = Model::of(item);
            assert!(model.faces.len() >= 5 * 4, "{item:?}");
            let half = model.size / 2.0 + 0.01;
            assert!(model.faces.iter().all(|v| Vec3::from(v.pos).abs().cmple(half).all()), "{item:?}");
        }
        assert!(!Model::of(Item::Block(Block::SpruceLog)).is_flat);
    }

    #[test]
    fn blocks_stay_where_they_are_in_their_cell() {
        let high = |block| {
            let ys = Model::in_cell(block).faces.iter().map(|v| v.pos[1]);
            ys.fold((1.0_f32, -1.0_f32), |(low, high), y| (low.min(y), high.max(y)))
        };
        let slabs = [Block::Slab, Block::TopSlab].map(high);
        assert_eq!(slabs, [(-0.5, 0.0), (0.0, 0.5)]);
        assert!(!Model::in_cell(Block::OpenGate).is_flat);
    }

    #[test]
    fn items_do_not_flicker() {
        let made = RECIPES.iter().flat_map(Recipe::items);
        let blocks =
            Block::ALL.iter().filter(|b| **b != Block::Air && b.to_other_half().is_none()).map(|&b| Item::Block(b));
        for item in made.chain(blocks).chain(Item::meats()) {
            let found = crate::flicker::find_from_above(&Model::of(item).faces);
            assert!(found.is_empty(), "{item:?}: {found:?}");
        }
    }
}
