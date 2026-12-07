//! Turns a chunk's blocks into the faces to draw.

use crate::light::{ChunkLight, Level, Light};
use crate::{crates, textures};
use glam::{IVec3, Mat3, Vec3};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;
use taiga_sim::block::{Bed, THIN_LOG};
use taiga_sim::chunk::{HEIGHT, SIZE};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::litter::{GRID, Litter};
use taiga_sim::noise::hash01;
use taiga_sim::{Block, Chunk, ChunkPos, Notch, World};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// Texture u and v (0 to 16), texture layer, brightness (0 to 255).
    pub tex: [u8; 4],
    /// Daylight and firelight, and how much of an animal is red (0 to 255). Smoke's third is alpha.
    pub level: [u8; 4],
}

/// How a surface is lit.
#[derive(Clone, Copy)]
pub struct Lit {
    /// How bright it is for the light it's in, 0 to 1.
    pub shade: f32,
    pub level: Level,
}

impl Lit {
    pub fn vertex(self, pos: Vec3, [u, v, layer]: [u8; 3]) -> Vertex {
        Vertex { pos: pos.to_array(), tex: [u, v, layer, (self.shade * 255.0) as u8], level: self.level.bytes() }
    }

    pub fn times(self, shade: f32) -> Self {
        Self { shade: self.shade * shade, ..self }
    }
}

/// Four vertices per face.
pub struct Mesh {
    pub solid: Vec<Vertex>,
    pub water: Vec<Vertex>,
    pub light: ChunkLight,
}

/// A chunk and the eight around it, which decide how its edges look.
pub struct Neighborhood {
    pos: ChunkPos,
    chunks: [Arc<Chunk>; 9],
    /// Layers of snow around what stands in it.
    buried: HashMap<IVec3, u8>,
    /// What's been cut out of trees.
    notches: HashMap<IVec3, Notch>,
}

impl Neighborhood {
    /// `None` until all nine are loaded, and it has its grass and snow.
    pub fn of(world: &World, pos: ChunkPos) -> Option<Self> {
        if !world.is_grown(pos) || !world.is_snowed(pos) {
            return None;
        }
        let mut chunks = Vec::with_capacity(9);
        for dx in -1..=1 {
            for dz in -1..=1 {
                chunks.push(world.chunk(ChunkPos::new(pos.x + dx, pos.z + dz))?.clone());
            }
        }
        Some(Self {
            pos,
            chunks: chunks.try_into().ok()?,
            buried: world.buried_in(pos),
            notches: world.notches_in(pos),
        })
    }

    pub fn mesh(&self) -> Mesh {
        let blocks = Padded::new(self);
        let mut mesh = Mesh { solid: Vec::new(), water: Vec::new(), light: blocks.light.middle() };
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
                        if let Some(&notch) = self.notches.get(&at).filter(|_| block.is_log()) {
                            add_chopped_log(&mut mesh, &blocks, at, p, block, notch);
                            if let Some(layers) = buried.filter(|&n| n > 0) {
                                add_layers(&mut mesh, &blocks, at - p, p, Block::of_snow(layers, false));
                            }
                            continue;
                        }
                        add_block(&mut mesh, &blocks, self.pos, p, block, buried.unwrap_or(0));
                    }
                }
            }
        }
        mesh
    }
}

/// What blocks look like by themselves, around where `at` zero is.
pub fn alone(blocks: &[(IVec3, Block)]) -> Vec<Vertex> {
    // Away from the edges, and the ground.
    let middle = IVec3::splat(8);
    let mut chunk = Chunk::default();
    for &(at, block) in blocks {
        let p = middle + at;
        chunk.set(p.x, p.y, p.z, block);
    }
    let air = Arc::new(Chunk::default());
    let mut chunks: [_; 9] = std::array::from_fn(|_| air.clone());
    chunks[4] = Arc::new(chunk);
    let mut faces =
        Neighborhood { pos: ChunkPos::new(0, 0), chunks, buried: HashMap::new(), notches: HashMap::new() }.mesh().solid;
    for vertex in &mut faces {
        vertex.pos = (Vec3::from(vertex.pos) - middle.as_vec3()).to_array();
    }
    faces
}

/// A chunk's blocks plus one more block on each side.
struct Padded {
    blocks: Vec<Block>,
    /// The highest solid block of each column, and the highest that shades what's under it.
    tops: Vec<i32>,
    shade: Vec<i32>,
    light: Light,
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
                shade.push((0..=top).rev().find(|&y| chunk.get(x, y, z).blocks_light()).unwrap_or(0));
            }
        }
        Self { blocks, tops, shade, light: Light::new(&around.chunks) }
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
    if block.is_campfire() {
        return add_campfire(mesh, blocks, origin, p, block);
    }
    if block.is_plant() {
        if let Some(layers) = block.snowy_grass() {
            add_layers(mesh, blocks, origin, p, Block::of_snow(layers, false));
        }
        if let Some(litter) = Litter::of(block, blocks.get(p - IVec3::Y), origin + p) {
            let layer = textures::layer(if block == Block::Pebbles { Block::Stone } else { block }, 0);
            return add_litter(mesh, litter, layer, plain_light(blocks, p));
        }
        return add_cross(mesh, blocks, origin, p, block);
    }
    if block.is_door() {
        return add_door(mesh, blocks, origin, p, block);
    }
    if let Some(bed) = block.bed() {
        return add_bed(mesh, blocks, origin, p, bed);
    }
    if block == Block::Crate {
        return add_crate(mesh, blocks, origin, p);
    }
    if block == Block::Rack {
        return add_rack(mesh, blocks, origin, p, buried > 0);
    }
    if block == Block::Fence {
        return add_fence(mesh, blocks, origin, p, buried > 0);
    }
    if block.in_fence() {
        return add_gate(mesh, blocks, origin, p, block == Block::OpenGate, buried > 0);
    }
    if block.is_thin_log() {
        return add_thin_log(mesh, blocks, origin, p, block);
    }
    let dark =
        is_water && (0..p.y).rev().map(|y| blocks.get(p.with_y(y))).find(|&b| b != Block::Water) == Some(Block::Peat);
    for (out, right, up, face_light) in FACES {
        let front = blocks.get(p + out);
        if front.is_opaque() || (is_water && front == Block::Water) {
            continue;
        }
        let axis = block.axis();
        let layer = if dark { textures::DARK_WATER } else { textures::layer(block, out.dot(axis)) };
        // The bark of a log on its side runs across the face.
        let across = right.abs() == axis;
        let center = (origin + p).as_vec3() + 0.5;
        let mut corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let mut pos = center + (out + right * r + up * u).as_vec3() * 0.5;
            let lit = if is_water {
                // The surface is a bit below the top of the block. Below it, water fills whole blocks.
                if pos.y > center.y && p.y == WATER_LEVEL {
                    pos -= Vec3::Y * 0.125;
                }
                Lit { shade: face_light, level: blocks.light.get(p + out) }
            } else {
                corner_light(blocks, p + out, out, right * r, up * u).times(face_light)
            };
            let [a, b] = [pixels(r > 0), pixels(u < 0)];
            lit.vertex(pos, if across { [b, a, layer] } else { [a, b, layer] })
        });
        // The face is split in two along the diagonal from the first corner;
        // the brighter diagonal keeps dark corners from smearing across.
        let light = |i: usize| {
            let Vertex { tex, level, .. } = corners[i];
            u32::from(tex[3]) * (u32::from(level[0]) + u32::from(level[1]))
        };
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
            corner_light(blocks, lit, out, right * r, up * u).times(face_light).vertex(
                center + half * (out + right * r + up * u).as_vec3(),
                [pixels(r > 0), pixels(u < 0), textures::layer(block, out.y)],
            )
        }));
    }
}

fn plain_light(blocks: &Padded, p: IVec3) -> Lit {
    Lit { shade: if blocks.sees_sky(p) { 1.0 } else { 0.62 }, level: blocks.light.get(p) }
}

/// Two upright pictures that cross, seen from both sides.
fn add_cross(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let mut base = (origin + p).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let mut height = 0.9;
    if block.is_tall_grass() || block.snowy_grass().is_some() || block == Block::Sedge {
        // Not in rows. Both blocks of it have to meet.
        let shift = |seed| (hash01(seed, origin.x + p.x, origin.z + p.z) - 0.5) * 0.4;
        base += Vec3::new(shift(0x61), 0.0, shift(0x62));
        height = 1.0;
    }
    let lit = plain_light(blocks, p).times(0.95);
    let layer = match block.snowy_grass() {
        Some(_) => textures::snowy_grass(blocks.get(p + IVec3::Y)),
        None => textures::layer(block, 0),
    };
    if matches!(block, Block::Shrub | Block::BerryBush) {
        // From above, they'd be no more than a cross.
        for (y, size) in [(0.18, 1.0f32), (0.34, 0.75)] {
            for up in [1.0, -1.0] {
                mesh.solid.extend([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(r, u): (f32, f32)| {
                    let pos = base + Vec3::new(r * 0.5 * size, y, -u * up * 0.5 * size);
                    lit.times(0.66 + y).vertex(pos, [pixels(r > 0.0), pixels(u < 0.0), textures::SHRUB_TOP])
                }));
            }
        }
    }
    for side in [Vec3::new(0.45, 0.0, 0.45), Vec3::new(0.45, 0.0, -0.45)] {
        for side in [side, -side] {
            mesh.solid.extend([(-1.0, 0.0), (1.0, 0.0), (1.0, 1.0), (-1.0, 1.0)].map(|(r, u): (f32, f32)| {
                lit.vertex(base + side * r + Vec3::Y * u * height, [pixels(r > 0.0), pixels(u == 0.0), layer])
            }));
        }
    }
}

/// How bright scattered pieces are, in turn.
const PIECE_LIGHT: [f32; 4] = [0.92, 1.0, 1.0, 0.92];

/// Scattered rocks or sticks, cell by cell.
fn add_litter(mesh: &mut Mesh, litter: Litter, layer: u8, lit: Lit) {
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
            let shade = lit.shade * face_light * PIECE_LIGHT[piece(cell)? % PIECE_LIGHT.len()];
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
                            level: lit.level.bytes(),
                        }
                    }));
                    from = to;
                }
            }
        }
    }
}

/// A trunk that doesn't fill its cell.
fn add_thin_log(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let light = plain_light(blocks, p);
    let axis = block.axis();
    let half = Vec3::splat(THIN_LOG / 2.0) + axis.as_vec3() * (0.5 - THIN_LOG / 2.0);
    let center = (origin + p).as_vec3() + 0.5;
    // The middle of the texture.
    let edge = (GRID as f32 * (1.0 - THIN_LOG) / 2.0) as u8;
    for (out, right, up, face_light) in FACES {
        let next = blocks.get(p + out);
        let is_end = out.dot(axis) != 0;
        let goes_on = next.is_thin_log() && next.axis() == axis;
        if is_end && (goes_on || next.is_opaque()) {
            continue;
        }
        let along = |dir: IVec3, last: bool| match last {
            _ if dir.abs() == axis => pixels(last),
            true => GRID as u8 - edge,
            false => edge,
        };
        let layer = textures::layer(block, out.dot(axis));
        mesh.solid.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let [a, b] = [along(right, r > 0), along(up, u < 0)];
            // The bark of one on its side runs across the face.
            let texture = if right.abs() == axis { [b, a, layer] } else { [a, b, layer] };
            light.times(face_light).vertex(center + half * (out + right * r + up * u).as_vec3(), texture)
        }));
    }
}

/// How deep a notch is in each row of pixels from the bottom up, in pixels. It never reaches the first or last.
fn notch_depths(notch: Notch, wide: f32) -> [u8; GRID as usize] {
    let size = f32::from(notch.size()) / f32::from(Notch::SIZES);
    let (deepest, half_height) = ((size * 0.75 * wide).max(1.0), 2.0 + 4.5 * size);
    std::array::from_fn(|row| {
        let off = (row as f32 + 0.5 - GRID as f32 / 2.0).abs() / half_height;
        (deepest * (1.0 - off).max(0.0)).round() as u8
    })
}

/// An upright log with a notch, from its cell's corner. `lit` is how a face that looks some way is lit at a point.
pub fn notched_log(block: Block, notch: Notch, lit: impl Fn(IVec3, Vec3) -> Lit) -> Vec<Vertex> {
    let mut faces = Vec::new();
    let wide = if block.is_thin_log() { THIN_LOG } else { 1.0 };
    let depths = notch_depths(notch, wide * GRID as f32);
    let (bark, wood) = (textures::layer(block, 0), textures::layer(block, 1));
    let grid = GRID as f32;
    let side = notch.side;
    let mut quad = |(out, right, up, face_light): (IVec3, IVec3, IVec3, f32), min: Vec3, max: Vec3, cut: f32| {
        // What's cut is lit from the side that it's open to, and darker farther in.
        let (layer, from) = if cut > 0.0 { (wood, side) } else { (bark, out) };
        let layer = if out.y != 0 { wood } else { layer };
        let (center, half) = ((min + max) / 2.0, (max - min) / 2.0);
        faces.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let pos = center + half * (out + right * r + up * u).as_vec3();
            let pixel = |along: IVec3| ((pos - 0.5).dot(along.as_vec3()) + 0.5) * grid;
            let texture = [pixel(right).round() as u8, (grid - pixel(up)).round() as u8, layer];
            lit(from, pos).times(face_light * (1.0 - 0.25 * cut)).vertex(pos, texture)
        }));
    };
    let mut from = 0;
    while from < depths.len() {
        let depth = depths[from];
        // Rows that are as deep are one.
        let to = (from..depths.len()).find(|&row| depths[row] != depth).unwrap_or(depths.len());
        // What's left of it there, if this many pixels are gone.
        let part = |depth: u8| {
            let half = Vec3::new(wide, 0.0, wide) / 2.0;
            let (mut min, mut max) = (Vec3::splat(0.5) - half, Vec3::splat(0.5) + half);
            (min.y, max.y) = (from as f32 / grid, to as f32 / grid);
            let gone = side.as_vec3() * f32::from(depth) / grid;
            (min - gone.min(Vec3::ZERO), max - gone.max(Vec3::ZERO))
        };
        let (min, max) = part(depth);
        for face in FACES {
            let cut = f32::from(depth) / grid;
            match face.0.y {
                0 => quad(face, min, max, if face.0 == side { cut } else { 0.0 }),
                // The rest of its top and bottom only shows where the next rows are deeper, or there are none.
                1 => quad(face, min, max, if to < depths.len() { cut.max(0.01) } else { 0.0 }),
                _ => quad(face, min, max, if from > 0 { cut.max(0.01) } else { 0.0 }),
            }
        }
        from = to;
    }
    faces
}

/// A block of a tree that's being chopped.
fn add_chopped_log(mesh: &mut Mesh, blocks: &Padded, at: IVec3, p: IVec3, block: Block, notch: Notch) {
    let faces = notched_log(block, notch, |out, pos| {
        if block.is_thin_log() {
            return plain_light(blocks, p);
        }
        // In between the corners of the block's face.
        let Some((_, right, up, _)) = FACES.into_iter().find(|f| f.0 == out) else { return plain_light(blocks, p) };
        let along = |dir: IVec3| (pos - 0.5).dot(dir.as_vec3()) + 0.5;
        let mut sum = Lit { shade: 0.0, level: Level { sky: 0.0, fire: 0.0 } };
        for (r, u) in [(-1, -1), (1, -1), (1, 1), (-1, 1)] {
            let share = |dir: IVec3, sign: i32| if sign > 0 { along(dir) } else { 1.0 - along(dir) };
            let share = share(right, r) * share(up, u);
            let corner = corner_light(blocks, p + out, out, right * r, up * u);
            sum.shade += corner.shade * share;
            sum.level.sky += corner.level.sky * share;
            sum.level.fire += corner.level.fire * share;
        }
        sum
    });
    mesh.solid.extend(
        faces.into_iter().map(|vertex| Vertex { pos: (at.as_vec3() + Vec3::from(vertex.pos)).to_array(), ..vertex }),
    );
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

/// A ring of stones, with logs that lean together in it. The flames are drawn by `flames.rs`.
fn add_campfire(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    const STONES: u32 = 10;
    const LOGS: u32 = 6;
    let light = plain_light(blocks, p);
    let at = origin + p;
    let middle = at.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let between = |seed: u32, from: f32, to: f32| from + (to - from) * hash01(seed, at.x, at.z);
    let (stone, bark) = (textures::layer(Block::Stone, 0), textures::layer(Block::SpruceLog, 0));
    let ash = match block {
        Block::Campfire => textures::CHAR,
        Block::DyingCoals => textures::COALS,
        _ => textures::EMBERS,
    };
    for i in 0..STONES {
        let seed = 0xCA00 + i * 8;
        let turn = Mat3::from_rotation_y((i as f32 + between(seed, -0.15, 0.15)) / STONES as f32 * TAU);
        let half =
            Vec3::new(between(seed + 1, 0.075, 0.11), between(seed + 2, 0.06, 0.1), between(seed + 3, 0.06, 0.08));
        let tilt = turn * Mat3::from_rotation_y(between(seed + 4, -0.25, 0.25));
        let place = turn * Vec3::new(0.0, half.y - 0.01, 0.385);
        let shade = light.times(between(seed + 5, 0.5, 0.8));
        add_box(&mut mesh.solid, -half, half, stone, shade, |p| middle + place + tilt * p);
    }
    let mut bed = |wide: f32, high: f32, turn: f32| {
        let turn = Mat3::from_rotation_y(turn);
        let (min, max) = (Vec3::new(-wide, 0.0, -wide), Vec3::new(wide, high, wide));
        add_box(&mut mesh.solid, min, max, ash, light, |p| middle + turn * p);
    };
    bed(0.27, 0.03, 0.4);
    bed(0.16, 0.08, 1.1);
    for i in 0..LOGS {
        let seed = 0xCB00 + i * 8;
        let around = Mat3::from_rotation_y((i as f32 + between(seed, -0.2, 0.2)) / LOGS as f32 * TAU);
        // They pass each other at the top.
        let turn = around * Mat3::from_rotation_z(between(seed + 1, 0.12, 0.25)) * Mat3::from_rotation_x(-0.72);
        let foot = around * Vec3::new(0.0, 0.03, 0.33);
        let (wide, long) = (between(seed + 2, 0.038, 0.052), between(seed + 3, 0.46, 0.58));
        // The upper end is burnt. Even once it's out, or the wood would be whole again.
        let burnt = long * between(seed + 4, 0.35, 0.5);
        let mut add = |from: f32, to: f32, wide: f32, layer: u8| {
            let (min, max) = (Vec3::new(-wide, from, -wide), Vec3::new(wide, to, wide));
            add_box(&mut mesh.solid, min, max, layer, light, |p| middle + foot + turn * p);
        };
        add(0.0, burnt, wide, bark);
        let end = match block {
            _ if i % 2 == 1 => textures::CHAR,
            Block::Coals => textures::COALS,
            _ if block.has_flames() => textures::EMBERS,
            _ => textures::CHAR,
        };
        add(burnt, long, wide * 0.9, end);
    }
}

/// A box of boards, with a rim around the top. What's in it is drawn by `crates.rs`.
fn add_crate(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3) {
    let light = plain_light(blocks, p);
    let base = (origin + p).as_vec3();
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u8, shade: f32| {
        add_box(&mut mesh.solid, Vec3::from(min), Vec3::from(max), layer, light.times(shade), |p| base + p);
    };
    let (boards, posts) = (textures::layer(Block::Planks, 0), textures::layer(Block::SpruceLog, 0));
    // Not quite at the edge, where the sides of snow are.
    let (a, b, thick) = (0.03, 0.97, 0.08);
    add([a + 0.01, 0.7, a + 0.01], [b - 0.01, crates::BOTTOM, b - 0.01], boards, 0.75);
    for (from, to) in [(a, a + thick), (b - thick, b)] {
        add([from, 0.0, a], [to, 0.97, b], boards, 1.0);
        add([a + thick, 0.0, from], [b - thick, 0.97, to], boards, 1.0);
        for (from_z, to_z) in [(a, a + thick), (b - thick, b)] {
            let grow = 0.02;
            add([from - grow, 0.0, from_z - grow], [to + grow, 0.99, to_z + grow], posts, 1.1);
        }
    }
}

/// Whether the bar of a rack is along x, rather than z: in line with the racks next to it.
pub fn is_rack_along_x(is_rack: impl Fn(IVec3) -> bool) -> bool {
    let next = |side: IVec3| u8::from(is_rack(side)) + u8::from(is_rack(-side));
    next(IVec3::X) >= next(IVec3::Z)
}

/// Two posts and a bar, with some snow on top if it's `snowy`. What hangs on it is drawn by `crates.rs`.
fn add_rack(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, snowy: bool) {
    let along_x = is_rack_along_x(|side| blocks.get(p + side) == Block::Rack);
    let base = (origin + p).as_vec3();
    let light = plain_light(blocks, p);
    let mut add = |min: Vec3, max: Vec3, capped: bool| {
        let turned = |v: Vec3| if along_x { v } else { Vec3::new(v.z, v.y, v.x) };
        add_wood(mesh, base, turned(min), turned(max), light, capped && snowy);
    };
    // Not quite at the edge, where the sides of snow are.
    for x in [0.005, 0.895] {
        add(Vec3::new(x, 0.0, 0.44), Vec3::new(x + 0.1, 0.97, 0.56), false);
    }
    add(Vec3::new(0.005, crates::BAR, 0.46), Vec3::new(0.995, crates::BAR + 0.08, 0.54), true);
}

/// A piece of a fence, with some snow on top if it's `snowy`.
fn add_wood(mesh: &mut Mesh, base: Vec3, min: Vec3, max: Vec3, light: Lit, snowy: bool) {
    let (wood, snow) = (textures::layer(Block::Fence, 0), textures::layer(Block::Snow, 0));
    add_box(&mut mesh.solid, min, max, wood, light, |p| base + p);
    if snowy {
        let (min, max) = (min.with_y(max.y), max + Vec3::Y * 0.06);
        let wider = Vec3::new(0.01, 0.0, 0.01);
        add_box(&mut mesh.solid, min - wider, max + wider, snow, light, |p| base + p);
    }
}

/// A box from corner to corner, put in the world by `place`.
pub fn add_box(out: &mut Vec<Vertex>, min: Vec3, max: Vec3, layer: u8, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let (center, half) = ((min + max) / 2.0, (max - min) / 2.0);
    for (face, right, up, face_light) in FACES {
        let pixels = |along: IVec3| ((half * along.as_vec3()).length() * 32.0).round().clamp(1.0, 16.0) as u8;
        let (width, height) = (pixels(right), pixels(up));
        out.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let pos = place(center + half * (face + right * r + up * u).as_vec3());
            lit.times(face_light).vertex(pos, [if r > 0 { width } else { 0 }, if u < 0 { height } else { 0 }, layer])
        }));
    }
}

/// Half of a door in its frame: boards held together by ledges, with a latch. An open one is swung
/// against a side of the frame.
fn add_door(mesh: &mut Mesh, blocks: &Padded, origin: IVec3, p: IVec3, block: Block) {
    let open = block.is_open_door();
    // Doors of one block each, from before they were two high, look like one if they're stacked.
    let below = blocks.get(p - IVec3::Y);
    let above = blocks.get(p + IVec3::Y);
    let is_top = block.is_door_top() || (below.is_door() && !below.is_door_top() && !above.is_door_top());
    let has_top = !is_top && above.is_door();
    let cells = match () {
        _ if is_top => [p, p - IVec3::Y],
        _ if has_top => [p, p + IVec3::Y],
        _ => [p, p],
    };
    // The wall it's in runs along x if that's where most of it is. Snow comes and goes.
    let is_wall = |side: IVec3| {
        let walls = cells.iter().filter(|&&c| {
            let next = blocks.get(c + side);
            next.is_door() || (next.is_opaque() && !next.is_snow())
        });
        walls.count()
    };
    let along_x = is_wall(IVec3::X) + is_wall(IVec3::NEG_X) >= is_wall(IVec3::Z) + is_wall(IVec3::NEG_Z);
    let (along, out) = if along_x { (IVec3::X, IVec3::Z) } else { (IVec3::Z, IVec3::X) };
    // Of two doors side by side, each hangs on its own side.
    let mirrored = blocks.get(p - along).is_door() && !blocks.get(p + along).is_door();
    let base = (origin + p).as_vec3();
    // From the hinges to the latch, up, and through the wall.
    let place = |v: Vec3| {
        let a = if mirrored { 1.0 - v.x } else { v.x };
        base + along.as_vec3() * a + Vec3::Y * v.y + out.as_vec3() * v.z
    };
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u8, lit: Lit| {
        let (a, b) = (place(min.into()), place(max.into()));
        add_box(&mut mesh.solid, a.min(b), a.max(b), layer, lit, |p| p);
    };
    // There's no light in a closed door, so each half of its thickness is lit from that side.
    let light = |at: IVec3, front: bool| match open {
        true => plain_light(blocks, at),
        false => plain_light(blocks, if front { at + out } else { at - out }),
    };
    let (boards, iron) = (textures::layer(block, 0), textures::CHAR);
    let wood = textures::layer(Block::Planks, 0);

    let (bottom, top) = (if is_top { 0.0 } else { 0.03 }, if has_top { 1.0 } else { 0.91 });
    // An open one isn't quite at the edge, where the sides of snow are.
    let edge = if open { 0.01 } else { 0.0 };
    for front in [false, true] {
        let (from, to) = if front { (0.5, 1.0 - edge) } else { (edge, 0.5) };
        let lit = light(p, front).times(0.62);
        add([0.0, 0.0, from], [0.08, 1.0, to], boards, lit);
        add([0.92, 0.0, from], [1.0, 1.0, to], boards, lit);
        if !has_top {
            add([0.08, top, from], [0.92, 1.0, to], boards, lit);
        }
        if !is_top {
            add([0.08, 0.0, from], [0.92, bottom, to], boards, lit);
        }
    }

    // The leaf, as if it were closed: how far from the hinges, up, and out from the middle of the boards.
    const THICK: f32 = 0.05;
    let leaf = |v: Vec3| {
        if open { Vec3::new(0.16 + v.z, v.y, 0.08 + v.x) } else { Vec3::new(0.08 + v.x, v.y, 0.5 + v.z) }
    };
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u8, lit: Lit| {
        add(leaf(min.into()).to_array(), leaf(max.into()).to_array(), layer, lit);
    };
    for front in [false, true] {
        let lit = light(p, front);
        // Out from the middle, on this side.
        let z = |from: f32, to: f32| if front { (from, to) } else { (-to, -from) };
        let (a, b) = z(0.0, THICK);
        add([0.0, bottom, a], [0.84, top, b], boards, lit);
        let (a, b) = z(THICK, THICK + 0.03);
        let ledge = if is_top { (0.62, 0.76) } else { (0.16, 0.3) };
        add([0.04, ledge.0, a], [0.8, ledge.1, b], wood, lit.times(0.75));
        // A strap from the hinge.
        let (c, d) = z(THICK + 0.03, THICK + 0.045);
        let middle = (ledge.0 + ledge.1) / 2.0;
        add([0.0, middle - 0.03, c], [0.36, middle + 0.03, d], iron, lit);
        // The latch is at the height of a hand.
        if !is_top {
            let y = if has_top { 0.86 } else { 0.5 };
            let (c, d) = z(THICK, THICK + 0.02);
            add([0.69, y, c], [0.77, y + 0.13, d], iron, lit);
            let (c, d) = z(THICK + 0.02, THICK + 0.07);
            add([0.705, y + 0.03, c], [0.755, y + 0.1, d], iron, lit);
        }
    }
}

/// How the corner of a face is lit, from the four cells in front that meet
/// there: darker in crevices and under cover. `out` is which way it faces.
fn corner_light(blocks: &Padded, front: IVec3, out: IVec3, side_a: IVec3, side_b: IVec3) -> Lit {
    let cells = [front, front + side_a, front + side_b, front + side_a + side_b];
    let solid = cells.map(|c| blocks.get(c).blocks_light());
    // Nothing shows through between two sides that meet.
    let blocked = if solid[1] && solid[2] { 3 } else { solid[1..].iter().filter(|&&s| s).count() };
    let open = cells.iter().filter(|&&c| blocks.sees_sky(c)).count();
    let shade = (1.0 - 0.17 * blocked as f32) * (0.62 + 0.38 * open as f32 / 4.0);

    // The average of those that light gets to this one through. Leaves are lit from the other side too.
    let in_leaves = blocks.get(front).is_leaves();
    let connected = cells.map(|c| {
        let block = blocks.get(c);
        !block.blocks_light() || (in_leaves && block.is_leaves())
    });
    let (mut sum, mut count) = (Level { sky: 0.0, fire: 0.0 }, 0.0);
    for (i, &cell) in cells.iter().enumerate() {
        if i == 0 || (connected[i] && (i < 3 || connected[1] || connected[2])) {
            let level = blocks.light.get(cell);
            sum.sky += level.sky;
            sum.fire += level.fire * facing_fire(blocks, cell, out);
            count += 1.0;
        }
    }
    Lit { shade, level: Level { sky: sum.sky / count, fire: sum.fire / count } }
}

/// How much of the firelight in a cell falls on a wall that faces `out` into it, 0 to 1: little if it
/// comes from behind the wall, as it does next to a doorway.
fn facing_fire(blocks: &Padded, cell: IVec3, out: IVec3) -> f32 {
    let (here, ahead) = (blocks.light.get(cell).fire, blocks.light.get(cell + out).fire);
    // The floor and ceiling get it from all around. There's none ahead if there's a block.
    if out.y != 0 || ahead == 0.0 {
        return 1.0;
    }
    ((ahead - here) * 12.0 + 0.75).clamp(0.45, 1.0)
}
