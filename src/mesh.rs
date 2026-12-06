//! Turns a chunk's blocks into the faces to draw.

use crate::textures;
use glam::{IVec3, Vec3};
use std::collections::HashMap;
use std::sync::Arc;
use taiga_sim::block::Bed;
use taiga_sim::chunk::{HEIGHT, SIZE};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::litter::{GRID, Litter};
use taiga_sim::noise::hash01;
use taiga_sim::{Block, Chunk, ChunkPos, World};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// Texture u and v (0 to 16), texture layer, brightness (0 to 255).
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
    /// Layers of snow around what stands in it.
    buried: HashMap<IVec3, u8>,
}

impl Neighborhood {
    /// `None` until all nine are loaded, and it has its snow and grass.
    pub fn of(world: &World, pos: ChunkPos) -> Option<Self> {
        if !world.is_snowed(pos) || !world.is_grown(pos) {
            return None;
        }
        let mut chunks = Vec::with_capacity(9);
        for dx in -1..=1 {
            for dz in -1..=1 {
                chunks.push(world.chunk(ChunkPos::new(pos.x + dx, pos.z + dz))?.clone());
            }
        }
        Some(Self { pos, chunks: chunks.try_into().ok()?, buried: world.buried_in(pos) })
    }

    pub fn mesh(&self) -> Mesh {
        let blocks = Padded::new(self);
        let mut mesh = Mesh::default();
        for x in 0..SIZE {
            for z in 0..SIZE {
                let top = blocks.tops[Padded::column(IVec3::new(x, 0, z)) as usize];
                // Small things stand on top of the highest solid block; grass is two blocks high, and
                // snow can be deeper than what stands in it.
                for y in 0..=(top + 3).clamp(WATER_LEVEL, HEIGHT - 1) {
                    let p = IVec3::new(x, y, z);
                    let block = blocks.get(p);
                    if block != Block::Air {
                        let at = IVec3::new(self.pos.x * SIZE, 0, self.pos.z * SIZE) + p;
                        let buried = if block.stands_in_snow() { self.buried.get(&at).copied() } else { None };
                        add_block(&mut mesh, &blocks, self.pos, p, block, buried.unwrap_or(0));
                    }
                }
            }
        }
        mesh
    }
}

/// Whether it keeps light from what's around and under it. Fences are too thin to.
fn shades(block: Block) -> bool {
    block.is_solid() && !block.is_fence()
}

/// A chunk's blocks plus one more block on each side.
struct Padded {
    blocks: Vec<Block>,
    /// The highest solid block of each column, and the highest that shades what's under it.
    tops: Vec<i32>,
    shade: Vec<i32>,
}

impl Padded {
    const WIDTH: i32 = SIZE + 2;

    fn new(around: &Neighborhood) -> Self {
        let mut blocks = Vec::with_capacity((Self::WIDTH * Self::WIDTH * HEIGHT) as usize);
        let (mut tops, mut shade) = (Vec::new(), Vec::new());
        for x in -1..=SIZE {
            for z in -1..=SIZE {
                let index = (x.div_euclid(SIZE) + 1) * 3 + z.div_euclid(SIZE) + 1;
                let chunk = &around.chunks[index as usize];
                let (x, z) = (x.rem_euclid(SIZE), z.rem_euclid(SIZE));
                blocks.extend((0..HEIGHT).map(|y| chunk.get(x, y, z)));
                let top = chunk.top(x, z);
                tops.push(top);
                shade.push((0..=top).rev().find(|&y| shades(chunk.get(x, y, z))).unwrap_or(0));
            }
        }
        Self { blocks, tops, shade }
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
        p.y > self.shade[Self::column(p) as usize]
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

fn add_block(mesh: &mut Mesh, blocks: &Padded, chunk: ChunkPos, p: IVec3, block: Block, buried: u8) {
    let origin = IVec3::new(chunk.x * SIZE, 0, chunk.z * SIZE);
    let is_water = block == Block::Water;
    if block.is_thin_snow() {
        return add_layers(mesh, blocks, origin, p, block);
    }
    if buried > 0 {
        add_layers(mesh, blocks, origin, p, Block::of_snow(buried, false));
    }
    if block.is_plant() || block.is_campfire() {
        if let Some(layers) = block.snowy_grass() {
            add_layers(mesh, blocks, origin, p, Block::of_snow(layers, false));
        }
        if let Some(litter) = Litter::of(block, blocks.get(p - IVec3::Y), origin + p) {
            let layer = textures::layer(if block == Block::Pebbles { Block::Stone } else { block }, 0);
            return add_litter(mesh, litter, layer, plain_light(blocks, p));
        }
        return add_cross(mesh, blocks, origin, p, block);
    }
    if block == Block::OpenDoor {
        return add_open_door(mesh, blocks, origin, p);
    }
    if let Some(bed) = block.bed() {
        return add_bed(mesh, blocks, origin, p, bed);
    }
    if block == Block::Fence {
        return add_fence(mesh, blocks, origin, p, buried > 0);
    }
    if block.in_fence() {
        return add_gate(mesh, blocks, origin, p, block == Block::OpenGate, buried > 0);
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
                // The surface is a bit below the top of the block. Below it, water fills whole blocks.
                if pos.y > center.y && p.y == WATER_LEVEL {
                    pos -= Vec3::Y * 0.125;
                }
            } else {
                light *= corner_light(blocks, p + out, right * r, up * u);
            }
            let tex = [pixels(r > 0), pixels(u < 0), layer, (light * 255.0) as u8];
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

/// Where one end of a texture is: the first or the last.
fn pixels(last: bool) -> u8 {
    if last { GRID as u8 } else { 0 }
}

/// Snow that's a number of layers high.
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
        let lit = if out == IVec3::Y && height < 1.0 { p } else { next };
        mesh.solid.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let light = face_light * corner_light(blocks, lit, right * r, up * u);
            Vertex {
                pos: (center + half * (out + right * r + up * u).as_vec3()).to_array(),
                tex: [pixels(r > 0), pixels(u < 0), textures::layer(block, out.y), (light * 255.0) as u8],
            }
        }));
    }
}

fn plain_light(blocks: &Padded, p: IVec3) -> f32 {
    if blocks.sees_sky(p) { 1.0 } else { 0.62 }
}

/// Two upright pictures that cross, seen from both sides.
fn add_cross(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let mut base = (origin + p).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let mut height = 0.9;
    if block.is_tall_grass() || block.snowy_grass().is_some() {
        // Not in rows. Both blocks of it have to meet.
        let shift = |seed| (hash01(seed, origin.x + p.x, origin.z + p.z) - 0.5) * 0.4;
        base += Vec3::new(shift(0x61), 0.0, shift(0x62));
        height = 1.0;
    }
    let light = (plain_light(blocks, p) * 0.95 * 255.0) as u8;
    let layer = match block.snowy_grass() {
        Some(_) => textures::snowy_grass(blocks.get(p + IVec3::Y)),
        None => textures::layer(block, 0),
    };
    for side in [Vec3::new(0.45, 0.0, 0.45), Vec3::new(0.45, 0.0, -0.45)] {
        for side in [side, -side] {
            mesh.solid.extend([(-1.0, 0.0), (1.0, 0.0), (1.0, 1.0), (-1.0, 1.0)].map(|(r, u): (f32, f32)| Vertex {
                pos: (base + side * r + Vec3::Y * u * height).to_array(),
                tex: [pixels(r > 0.0), pixels(u == 0.0), layer, light],
            }));
        }
    }
}

/// How bright scattered pieces are, in turn.
const PIECE_LIGHT: [f32; 4] = [0.92, 1.0, 1.0, 0.92];

/// Scattered rocks or sticks, cell by cell.
fn add_litter(mesh: &mut Mesh, litter: Litter, layer: u8, block_light: f32) {
    let cells: Vec<_> = (0..GRID.pow(3))
        .map(|i| IVec3::new(i / GRID / GRID, i / GRID % GRID, i % GRID))
        .map(|cell| litter.piece_in(cell))
        .collect();
    let piece = |c: IVec3| {
        let inside = c.cmpge(IVec3::ZERO).all() && c.cmplt(IVec3::splat(GRID)).all();
        if inside { cells[((c.x * GRID + c.y) * GRID + c.z) as usize] } else { None }
    };
    // The ground darkens what's on it too.
    let filled = |c: IVec3| c.y < 0 || piece(c).is_some();
    for (out, right, up, face_light) in FACES {
        // Along an axis that points backwards, cells count down from the end.
        let start = IVec3::select((right + up - out).cmplt(IVec3::ZERO), IVec3::splat(GRID - 1), IVec3::ZERO);
        // How bright a cell's face is, if it's seen. Each is one even color, like a pixel.
        let face = |cell: IVec3| {
            let shade = block_light * face_light * PIECE_LIGHT[piece(cell)? % PIECE_LIGHT.len()];
            let front = cell + out;
            if filled(front) {
                return None;
            }
            let walls = [right, -right, up, -up].into_iter().filter(|&side| filled(front + side)).count();
            Some((shade * (1.0 - 0.08 * walls as f32) * 255.0) as u8)
        };
        for depth in 0..GRID {
            for row in 0..GRID {
                let line = start - out * depth + up * row;
                let mut from = 0;
                while from < GRID {
                    let Some(light) = face(line + right * from) else {
                        from += 1;
                        continue;
                    };
                    // Faces in a row that are as bright are one.
                    let mut to = from + 1;
                    while to < GRID && face(line + right * to) == Some(light) {
                        to += 1;
                    }
                    let base = line.as_vec3() + 0.5 + (out - right - up).as_vec3() * 0.5;
                    mesh.solid.extend([(from, 0), (to, 0), (to, 1), (from, 1)].map(|(r, u)| {
                        let pos = (base + (right * r + up * u).as_vec3()) / GRID as f32;
                        Vertex {
                            pos: (litter.corner() + pos).to_array(),
                            tex: [r as u8, (GRID - row - u) as u8, layer, light],
                        }
                    }));
                    from = to;
                }
            }
        }
    }
}

/// A post, and rails to what's next to it, with some snow on top if it's `snowy`. No top is level with
/// snow around it, which would flicker.
fn add_fence(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, snowy: bool) {
    let base = (origin + p).as_vec3();
    let light = plain_light(blocks, p);
    let mut add = |min, max, capped: bool| add_wood(mesh, base, min, max, light, capped && snowy);
    let stacked = blocks.get(p + IVec3::Y) == Block::Fence;
    let top = if stacked { 1.0 } else { 0.97 };
    add(Vec3::new(0.375, 0.0, 0.375), Vec3::new(0.625, top, 0.625), !stacked);
    for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        let next = blocks.get(p + side);
        if next.in_fence() || next.is_opaque() {
            let (side, across) = (side.as_vec3(), (IVec3::ONE - side.abs()).with_y(0).as_vec3() * 0.06);
            for y in [0.33, 0.73] {
                let (a, b) = (Vec3::new(0.5, y, 0.5) + side * 0.125, Vec3::new(0.5, y + 0.15, 0.5) + side * 0.5);
                add(a.min(b) - across, a.max(b) + across, y > 0.5);
            }
        }
    }
}

/// Two posts with a leaf on each, like a fence's rails: closed, or swung out of the way.
fn add_gate(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, open: bool, snowy: bool) {
    // The fence it's in runs along x if that's where most of it is. Or the wall, but snow comes and goes.
    let joins = |side: IVec3| match blocks.get(p + side) {
        next if next.in_fence() => 2,
        next => u8::from(next.is_opaque() && !next.is_snow()),
    };
    let along_x = joins(IVec3::X) + joins(IVec3::NEG_X) >= joins(IVec3::Z) + joins(IVec3::NEG_Z);
    let base = (origin + p).as_vec3();
    let light = plain_light(blocks, p);
    // From and to where, along the fence, up, and across it.
    let mut add = |along: (f32, f32), up: (f32, f32), across: (f32, f32), capped: bool| {
        let place =
            |along, up, across| if along_x { Vec3::new(along, up, across) } else { Vec3::new(across, up, along) };
        let (min, max) = (place(along.0, up.0, across.0), place(along.1, up.1, across.1));
        add_wood(mesh, base, min, max, light, capped && snowy);
    };
    for far in [false, true] {
        let side = |(a, b): (f32, f32)| if far { (1.0 - b, 1.0 - a) } else { (a, b) };
        // Not quite at the edge, where the sides of snow are.
        add(side((0.005, 0.135)), (0.0, 0.97), (0.41, 0.59), true);
        // How far along the leaf its rails and its end are.
        let leaf = if open { [(0.59, 0.85), (0.85, 0.98)] } else { [(0.135, 0.37), (0.37, 0.49)] };
        let parts = [(leaf[0], (0.33, 0.48)), (leaf[0], (0.73, 0.88)), (leaf[1], (0.33, 0.88))];
        for (part, up) in parts {
            if open {
                add(side((0.02, 0.12)), up, part, up.1 > 0.5);
            } else {
                add(side(part), up, (0.44, 0.56), up.1 > 0.5);
            }
        }
    }
}

/// Half of a bed: a frame on legs with a board at its end, and a mattress, a blanket and a pillow.
fn add_bed(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, bed: Bed) {
    let light = plain_light(blocks, p);
    let middle = (origin + p).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let (way, side) = (bed.way.as_vec3(), bed.way.as_vec3().cross(Vec3::Y));
    // From and to where, from this half's foot end to its head end, up, and how far to both sides.
    let mut add = |layer: u8, along: (f32, f32), up: (f32, f32), wide: f32| {
        let at = |along: f32, up: f32, across: f32| middle + way * (along - 0.5) + side * across + Vec3::Y * up;
        let (a, b) = (at(along.0, up.0, -wide), at(along.1, up.1, wide));
        add_box(&mut mesh.solid, a.min(b), a.max(b), layer, light, |p| p);
    };
    let wood = textures::layer(Block::Fence, 0);
    let top = Block::Bed.height();
    // Not quite at the edge, where the sides of snow are.
    if bed.is_head {
        add(wood, (0.91, 0.98), (0.0, 0.9), 0.48);
        add(wood, (0.0, 0.91), (0.14, 0.3), 0.46);
        add(textures::STRAW, (0.0, 0.91), (0.3, 0.47), 0.43);
        add(textures::BLANKET, (0.0, 0.4), (0.26, top), 0.47);
        add(textures::LINEN, (0.48, 0.86), (0.47, 0.59), 0.32);
    } else {
        add(wood, (0.02, 0.09), (0.0, 0.66), 0.48);
        add(wood, (0.09, 1.0), (0.14, 0.3), 0.46);
        add(textures::BLANKET, (0.09, 1.0), (0.26, top), 0.47);
    }
}

/// A piece of a fence, with some snow on top if it's `snowy`.
fn add_wood(mesh: &mut Mesh, base: Vec3, min: Vec3, max: Vec3, light: f32, snowy: bool) {
    let (wood, snow) = (textures::layer(Block::Fence, 0), textures::layer(Block::Snow, 0));
    add_box(&mut mesh.solid, min, max, wood, light, |p| base + p);
    if snowy {
        let (min, max) = (min.with_y(max.y), max + Vec3::Y * 0.06);
        let wider = Vec3::new(0.01, 0.0, 0.01);
        add_box(&mut mesh.solid, min - wider, max + wider, snow, light, |p| base + p);
    }
}

/// A box from corner to corner, put in the world by `place`.
pub fn add_box(out: &mut Vec<Vertex>, min: Vec3, max: Vec3, layer: u8, light: f32, place: impl Fn(Vec3) -> Vec3) {
    let (center, half) = ((min + max) / 2.0, (max - min) / 2.0);
    for (face, right, up, face_light) in FACES {
        let pixels = |along: IVec3| ((half * along.as_vec3()).length() * 32.0).round().clamp(1.0, 16.0) as u8;
        let (width, height) = (pixels(right), pixels(up));
        out.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| Vertex {
            pos: place(center + half * (face + right * r + up * u).as_vec3()).to_array(),
            tex: [
                if r > 0 { width } else { 0 },
                if u < 0 { height } else { 0 },
                layer,
                (light * face_light * 255.0) as u8,
            ],
        }));
    }
}

/// A thin panel, swung out of the way.
fn add_open_door(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3) {
    // The wall it's in runs along x if that's where its neighbors are.
    let along_x = blocks.get(p + IVec3::X).is_solid() || blocks.get(p - IVec3::X).is_solid();
    let half = if along_x { Vec3::new(0.06, 0.5, 0.5) } else { Vec3::new(0.5, 0.5, 0.06) };
    // Not quite at the edge, where the sides of snow are.
    let center = (origin + p).as_vec3() + half + (Vec3::ONE - half * 2.0).with_y(0.0) * 0.01;
    let light = plain_light(blocks, p);
    for (out, right, up, face_light) in FACES {
        mesh.solid.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| Vertex {
            pos: (center + half * (out + right * r + up * u).as_vec3()).to_array(),
            tex: [
                pixels(r > 0),
                pixels(u < 0),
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
    let solid = cells.map(|c| shades(blocks.get(c)));
    // Nothing shows through between two sides that meet.
    let blocked = if solid[1] && solid[2] { 3 } else { solid[1..].iter().filter(|&&s| s).count() };
    let open = cells.iter().filter(|&&c| blocks.sees_sky(c)).count();
    (1.0 - 0.17 * blocked as f32) * (0.62 + 0.38 * open as f32 / 4.0)
}
