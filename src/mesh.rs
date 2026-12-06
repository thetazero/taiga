//! Turns a chunk's blocks into the faces to draw.

use crate::textures;
use glam::{IVec3, Vec3};
use std::sync::Arc;
use taiga_sim::chunk::{HEIGHT, SIZE};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::{Block, Chunk, ChunkPos, World};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// Texture u and v (0 or 1), texture layer, brightness (0 to 255).
    pub tex: [u8; 4],
}

/// Four vertices per face.
#[derive(Default)]
pub struct Mesh {
    pub solid: Vec<Vertex>,
    pub water: Vec<Vertex>,
}

/// A chunk and the eight around it, which decide how its edges look.
pub struct Neighborhood {
    pos: ChunkPos,
    chunks: [Arc<Chunk>; 9],
}

impl Neighborhood {
    /// `None` until all nine are loaded, and it has its snow.
    pub fn of(world: &World, pos: ChunkPos) -> Option<Self> {
        if !world.is_snowed(pos) {
            return None;
        }
        let mut chunks = Vec::with_capacity(9);
        for dx in -1..=1 {
            for dz in -1..=1 {
                chunks.push(world.chunk(ChunkPos::new(pos.x + dx, pos.z + dz))?.clone());
            }
        }
        Some(Self { pos, chunks: chunks.try_into().ok()? })
    }

    pub fn mesh(&self) -> Mesh {
        let blocks = Padded::new(self);
        let mut mesh = Mesh::default();
        for x in 0..SIZE {
            for z in 0..SIZE {
                let top = blocks.tops[Padded::column(IVec3::new(x, 0, z)) as usize];
                // Small things stand on top of the highest solid block.
                for y in 0..=(top + 1).clamp(WATER_LEVEL, HEIGHT - 1) {
                    let p = IVec3::new(x, y, z);
                    let block = blocks.get(p);
                    if block != Block::Air {
                        add_block(&mut mesh, &blocks, self.pos, p, block);
                    }
                }
            }
        }
        mesh
    }
}

/// A chunk's blocks plus one more block on each side.
struct Padded {
    blocks: Vec<Block>,
    /// The highest solid block of each column.
    tops: Vec<i32>,
}

impl Padded {
    const WIDTH: i32 = SIZE + 2;

    fn new(around: &Neighborhood) -> Self {
        let mut blocks = Vec::with_capacity((Self::WIDTH * Self::WIDTH * HEIGHT) as usize);
        let mut tops = Vec::new();
        for x in -1..=SIZE {
            for z in -1..=SIZE {
                let index = (x.div_euclid(SIZE) + 1) * 3 + z.div_euclid(SIZE) + 1;
                let chunk = &around.chunks[index as usize];
                let (x, z) = (x.rem_euclid(SIZE), z.rem_euclid(SIZE));
                blocks.extend((0..HEIGHT).map(|y| chunk.get(x, y, z)));
                tops.push(chunk.top(x, z));
            }
        }
        Self { blocks, tops }
    }

    fn column(p: IVec3) -> i32 {
        (p.x + 1) * Self::WIDTH + p.z + 1
    }

    fn get(&self, p: IVec3) -> Block {
        match p.y {
            // The underside of the world is never seen.
            ..0 => Block::Stone,
            HEIGHT.. => Block::Air,
            y => self.blocks[(Self::column(p) * HEIGHT + y) as usize],
        }
    }

    fn sees_sky(&self, p: IVec3) -> bool {
        p.y > self.tops[Self::column(p) as usize]
    }
}

/// Each face's outward direction, and the directions right and up across it as
/// seen from outside, and how bright it is.
pub const FACES: [(IVec3, IVec3, IVec3, f32); 6] = [
    (IVec3::Y, IVec3::X, IVec3::NEG_Z, 1.0),
    (IVec3::NEG_Y, IVec3::X, IVec3::Z, 0.5),
    (IVec3::X, IVec3::NEG_Z, IVec3::Y, 0.68),
    (IVec3::NEG_X, IVec3::Z, IVec3::Y, 0.68),
    (IVec3::Z, IVec3::X, IVec3::Y, 0.84),
    (IVec3::NEG_Z, IVec3::NEG_X, IVec3::Y, 0.84),
];

fn add_block(mesh: &mut Mesh, blocks: &Padded, chunk: ChunkPos, p: IVec3, block: Block) {
    let origin = IVec3::new(chunk.x * SIZE, 0, chunk.z * SIZE);
    let is_water = block == Block::Water;
    if block.is_thin_snow() {
        return add_layers(mesh, blocks, origin, p, block);
    }
    if block.is_plant() || block.is_campfire() {
        if block.is_plant() {
            // Snow lies around it.
            let around = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z].map(|side| blocks.get(p + side));
            let layers = around.iter().filter_map(|b| b.snow()).map(|(layers, _)| layers).max();
            if let Some(layers) = layers {
                add_layers(mesh, blocks, origin, p, Block::of_snow(layers.min(4), false));
            }
        }
        return add_cross(mesh, blocks, origin, p, block);
    }
    if block == Block::OpenDoor {
        return add_open_door(mesh, blocks, origin, p);
    }
    for (out, right, up, face_light) in FACES {
        let front = blocks.get(p + out);
        if front.is_opaque() || (is_water && front == Block::Water) {
            continue;
        }
        let layer = textures::layer(block, out.y);
        let center = (origin + p).as_vec3() + 0.5;
        let mut corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let mut pos = center + (out + right * r + up * u).as_vec3() * 0.5;
            let mut light = face_light;
            if is_water {
                // The surface is a bit below the top of the block.
                if pos.y > center.y && blocks.get(p + IVec3::Y) != Block::Water {
                    pos -= Vec3::Y * 0.125;
                }
            } else {
                light *= corner_light(blocks, p + out, right * r, up * u);
            }
            let tex = [u8::from(r > 0), u8::from(u < 0), layer, (light * 255.0) as u8];
            Vertex { pos: pos.to_array(), tex }
        });
        // The face is split in two along the diagonal from the first corner;
        // the brighter diagonal keeps dark corners from smearing across.
        let light = |i: usize| u32::from(corners[i].tex[3]);
        if light(0) + light(2) < light(1) + light(3) {
            corners.rotate_left(1);
        }
        if is_water { &mut mesh.water } else { &mut mesh.solid }.extend(corners);
    }
}

/// Snow less than a block high.
fn add_layers(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let height = block.height();
    let half = Vec3::new(0.5, height / 2.0, 0.5);
    let center = (origin + p).as_vec3() + half;
    for (out, right, up, face_light) in FACES {
        let next = p + out;
        let front = blocks.get(next);
        // Snow in the next chunk may change without this one being drawn anew.
        let in_chunk = (0..SIZE).contains(&next.x) && (0..SIZE).contains(&next.z);
        let hidden = front.is_opaque() || (in_chunk && front.is_thin_snow() && front.height() >= height);
        if out == IVec3::NEG_Y || (out != IVec3::Y && hidden) {
            continue;
        }
        let lit = if out == IVec3::Y { p } else { next };
        mesh.solid.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let light = face_light * corner_light(blocks, lit, right * r, up * u);
            Vertex {
                pos: (center + half * (out + right * r + up * u).as_vec3()).to_array(),
                tex: [u8::from(r > 0), u8::from(u < 0), textures::layer(block, out.y), (light * 255.0) as u8],
            }
        }));
    }
}

fn plain_light(blocks: &Padded, p: IVec3) -> f32 {
    if blocks.sees_sky(p) { 1.0 } else { 0.62 }
}

/// Two upright pictures that cross, seen from both sides.
fn add_cross(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let base = (origin + p).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let light = (plain_light(blocks, p) * 0.95 * 255.0) as u8;
    let layer = textures::layer(block, 0);
    for side in [Vec3::new(0.45, 0.0, 0.45), Vec3::new(0.45, 0.0, -0.45)] {
        for side in [side, -side] {
            mesh.solid.extend([(-1.0, 0.0), (1.0, 0.0), (1.0, 1.0), (-1.0, 1.0)].map(|(r, u): (f32, f32)| Vertex {
                pos: (base + side * r + Vec3::Y * u * 0.9).to_array(),
                tex: [u8::from(r > 0.0), u8::from(u == 0.0), layer, light],
            }));
        }
    }
}

/// A thin panel, swung out of the way.
fn add_open_door(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3) {
    // The wall it's in runs along x if that's where its neighbors are.
    let along_x = blocks.get(p + IVec3::X).is_solid() || blocks.get(p - IVec3::X).is_solid();
    let half = if along_x { Vec3::new(0.06, 0.5, 0.5) } else { Vec3::new(0.5, 0.5, 0.06) };
    let center = (origin + p).as_vec3() + half;
    let light = plain_light(blocks, p);
    for (out, right, up, face_light) in FACES {
        mesh.solid.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| Vertex {
            pos: (center + half * (out + right * r + up * u).as_vec3()).to_array(),
            tex: [
                u8::from(r > 0),
                u8::from(u < 0),
                textures::layer(Block::OpenDoor, 0),
                (light * face_light * 255.0) as u8,
            ],
        }));
    }
}

/// How bright the corner of a face is, from the four cells in front that meet
/// there: darker in crevices and under cover.
fn corner_light(blocks: &Padded, front: IVec3, side_a: IVec3, side_b: IVec3) -> f32 {
    let cells = [front, front + side_a, front + side_b, front + side_a + side_b];
    let solid = cells.map(|c| blocks.get(c).is_solid());
    // Nothing shows through between two sides that meet.
    let blocked = if solid[1] && solid[2] { 3 } else { solid[1..].iter().filter(|&&s| s).count() };
    let open = cells.iter().filter(|&&c| blocks.sees_sky(c)).count();
    (1.0 - 0.17 * blocked as f32) * (0.62 + 0.38 * open as f32 / 4.0)
}
